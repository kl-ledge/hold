//! The sessions through a bastion (spec `2026-12-29-hold-bastions-design.md`): the bastion asks
//! first, then the server, and each gets its own answers. The helpers any session needs are
//! those of [`super::session_tests`].

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::session_tests::{C1, PASSWORD, go, question, session, trial, type_in, www};
use super::tests::{Feed, dir, tab_view};
use super::*;
use crate::remote::connection::SftpAuth;
use crate::remote::{
    Connection, ConnectionId, ConnectionSettings, MemoryStore, Refusal, RemoteKind, Secret,
    SecretSlot, SecretStore,
};
use crate::settings::Settings;

pub(super) const BASTION_PASSWORD: &str = "rebond-Kp4";
pub(super) const B1_PASSWORD: &str = "Hold/b1/password";
const PRIVATE: &str = "srv-interne.exemple.lan";

/// srv-interne, a password, by `bastion`.
fn private(bastion: Option<&str>) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), "srv-interne", RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: PRIVATE.into(),
        port: 22,
        user: "deploy".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    c.bastion = bastion.map(str::to_string);
    c
}

/// The bastions of the tests: « Bastion prod » (b1) and « Bastion client » (b2), a password each.
pub(super) fn two_bastions() -> serde_json::Value {
    let one = |id: &str, name: &str, host: &str| {
        serde_json::json!({ "id": id, "name": name, "host": host, "port": 22,
            "user": "alice", "auth": "password", "key": "", "remember": true })
    };
    serde_json::json!([
        one("b1", "Bastion prod", "bastion.exemple.fr"),
        one("b2", "Bastion client", "client.exemple.fr"),
    ])
}

/// A state on `D:\Projets` with srv-interne (`c1`) by `bastion`, no secret kept, and `config`
/// as `~/.ssh/config`.
pub(super) fn behind(bastion: Option<&str>, config: &'static str) -> (Core, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        offered: &[RemoteKind::Sftp, RemoteKind::S3],
        ssh_config: Arc::new(move || config.to_string()),
        ..Env::plain()
    };
    let settings = Settings {
        bastions: two_bastions(),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    let (id, _) = core.connection_create(private(bastion), None).unwrap();
    assert_eq!(id, C1);
    (core, store)
}

/// `bastions` applied, as `settings.json` read again.
fn set_bastions(core: &mut Core, bastions: serde_json::Value) {
    let settings = Settings {
        bastions,
        ..Settings::default()
    };
    core.bastions = crate::remote::Bastions::read(&settings);
}

pub(super) fn at_bastion(refusal: Refusal) -> Refusal {
    Refusal::AtBastion {
        name: "Bastion prod".into(),
        address: "bastion.exemple.fr:22".into(),
        refusal: Box::new(refusal),
    }
}

pub(super) fn needs() -> Refusal {
    Refusal::NeedsSecret { tried: None }
}

pub(super) fn unknown(host: &str, key: &str) -> Refusal {
    Refusal::UnknownHost {
        host: host.into(),
        key: key.into(),
        known_hosts: r"C:\Users\Alice\.ssh\known_hosts".into(),
    }
}

/// What a job gives: the server's secret and key, then the bastion's.
#[derive(Debug, PartialEq)]
struct Given {
    secret: Option<String>,
    trust: Option<String>,
    hop: String,
    hop_secret: Option<String>,
    hop_trust: Option<String>,
}

fn given(fx: &Effects) -> Given {
    let own = |s: &Option<Secret>| s.as_ref().map(|s| s.expose().to_string());
    let job = &fx.connect[0];
    let hop = job.hop.as_ref().expect("through a bastion");
    Given {
        secret: own(&job.secret),
        trust: job.trust.clone(),
        hop: hop.hop.server(),
        hop_secret: own(&hop.secret),
        hop_trust: hop.trust.clone(),
    }
}

/// The session's answer to the last attempt of `fx`.
fn answer(core: &mut Core, fx: &Effects, result: Result<(), Refusal>) -> Effects {
    core.on_remote_open(C1, fx.connect[0].attempt, result)
}

fn submit(core: &mut Core, secret: &str, remember: bool) -> Effects {
    let q = question(core);
    core.remote_submit(C1, q.attempt, Secret::new(secret), remember)
}

#[test]
fn the_bastion_asks_first() {
    let (mut core, _) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/var/www"));
    let nothing = given(&fx);
    assert_eq!(nothing.hop, "ssh://alice@bastion.exemple.fr:22");
    assert_eq!((nothing.secret, nothing.hop_secret), (None, None));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::Secret);
    assert_eq!(q.title, "Se connecter au bastion Bastion prod");
    assert_eq!(q.text.text(), "Mot de passe de alice@bastion.exemple.fr :");
    assert_eq!(q.text.subject, "alice@bastion.exemple.fr");
    assert!(q.remember.unwrap().checked);
    let fx = submit(&mut core, BASTION_PASSWORD, false);
    let one = given(&fx);
    assert_eq!(one.hop_secret.as_deref(), Some(BASTION_PASSWORD));
    assert_eq!(one.secret, None, "never to the server");
    answer(&mut core, &fx, Err(needs()));
    let q = question(&core);
    assert_eq!(q.title, "Se connecter à srv-interne");
    assert_eq!(
        q.text.text(),
        "Mot de passe de deploy@srv-interne.exemple.lan :"
    );
    let fx = submit(&mut core, PASSWORD, false);
    let both = given(&fx);
    assert_eq!(both.hop_secret.as_deref(), Some(BASTION_PASSWORD));
    assert_eq!(both.secret.as_deref(), Some(PASSWORD));
    let shown = serde_json::to_string(&core.snapshot()).unwrap();
    let logged = format!("{fx:?} {:?} {shown}", core.sessions);
    assert!(!logged.contains(PASSWORD) && !logged.contains(BASTION_PASSWORD));
    let fx = answer(&mut core, &fx, Ok(()));
    assert_eq!(fx.list[0].dir, www("/var/www"));
    // lost, then « Reconnecter »: the bastion's is not asked again
    let again = given(&core.remote_reconnect(C1));
    assert_eq!(again.hop_secret.as_deref(), Some(BASTION_PASSWORD));
    assert_eq!(again.secret, None, "the server's was not to be kept");
}

#[test]
fn the_bastion_asks_for_its_own_keys_passphrase() {
    let (mut core, _) = behind(Some("b1"), "");
    let mut keyed = two_bastions();
    keyed[0]["auth"] = "key".into();
    keyed[0]["key"] = "~/.ssh/id_bastion".into();
    set_bastions(&mut core, keyed);
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.text.text(), "Phrase de passe de id_bastion :");
    assert!(q.remember.unwrap().label.contains("la phrase de passe"));
}

/// « Clé » without a path signs in with the usual keys, then a password: it is asked, and kept,
/// as one.
#[test]
fn a_bastion_with_a_key_but_no_path_asks_for_a_password() {
    let (mut core, store) = behind(Some("b1"), "");
    let mut keyless = two_bastions();
    keyless[0]["auth"] = "key".into();
    set_bastions(&mut core, keyless);
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.text.text(), "Mot de passe de alice@bastion.exemple.fr :");
    assert!(q.remember.unwrap().label.contains("le mot de passe"));
    let fx = submit(&mut core, "faux", true);
    answer(&mut core, &fx, Err(at_bastion(Refusal::SecretRefused)));
    assert_eq!(
        question(&core).refusal.as_deref(),
        Some("Mot de passe refusé par le bastion Bastion prod.")
    );
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    answer(&mut core, &fx, Ok(()));
    assert_eq!(store.targets(), [B1_PASSWORD]);
}

#[test]
fn a_secret_typed_for_the_server_waits_for_the_bastion() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(needs()));
    let fx = submit(&mut core, PASSWORD, true);
    // the bastion now asks: the server was not tried, its answer stays
    answer(&mut core, &fx, Err(at_bastion(needs())));
    assert_eq!(
        question(&core).title,
        "Se connecter au bastion Bastion prod"
    );
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    let both = given(&fx);
    assert_eq!(both.secret.as_deref(), Some(PASSWORD));
    assert_eq!(both.hop_secret.as_deref(), Some(BASTION_PASSWORD));
    answer(&mut core, &fx, Ok(()));
    assert_eq!(store.targets(), [B1_PASSWORD, "Hold/c1/password"]);
}

#[test]
fn a_bastions_key() {
    let (mut core, _) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    let key = "ED25519 SHA256:k3J0";
    answer(
        &mut core,
        &fx,
        Err(at_bastion(unknown("bastion.exemple.fr:22", key))),
    );
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::HostNew);
    assert_eq!(q.title, "Première connexion au bastion Bastion prod");
    assert_eq!(q.keys[0].value, "bastion.exemple.fr:22");
    let fx = core.remote_trust(C1, q.attempt);
    let trusting = given(&fx);
    assert_eq!(trusting.hop_trust.as_deref(), Some(key));
    assert_eq!(trusting.trust, None);
    // then the server's, for the server only
    let own = "ED25519 SHA256:m7Qx";
    answer(
        &mut core,
        &fx,
        Err(unknown("srv-interne.exemple.lan:22", own)),
    );
    let q = question(&core);
    assert_eq!(q.title, "Première connexion à srv-interne");
    let fx = core.remote_trust(C1, q.attempt);
    let trusting = given(&fx);
    assert_eq!(trusting.trust.as_deref(), Some(own));
    assert_eq!(trusting.hop_trust, None);
    // changed: a second confirmation
    let changed = Refusal::KeyChanged {
        known: key.into(),
        received: "ED25519 SHA256:nouvelle".into(),
    };
    answer(&mut core, &fx, Err(at_bastion(changed)));
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::KeyChanged);
    assert_eq!(q.title, "L'empreinte du bastion Bastion prod a changé");
    assert!(core.remote_trust(C1, q.attempt).connect.is_empty());
    assert_eq!(question(&core).confirm, "Remplacer");
    let trusting = given(&core.remote_trust(C1, q.attempt));
    assert_eq!(
        trusting.hop_trust.as_deref(),
        Some("ED25519 SHA256:nouvelle")
    );
    assert_eq!(trusting.trust, None);
}

#[test]
fn keeps_the_bastions_secret() {
    let refused = || Refusal::Refused {
        why: "compte verrouillé".into(),
    };
    let forbids = || Refusal::BastionForbids {
        name: "Bastion prod".into(),
        to: "srv-interne.exemple.lan:22".into(),
    };
    let cannot = || Refusal::BastionCannotReach {
        name: "Bastion prod".into(),
        to: "srv-interne.exemple.lan:22".into(),
    };
    // accepted by the bastion, whatever the server says after
    for result in [
        Ok(()),
        Err(needs()),
        Err(refused()),
        Err(forbids()),
        Err(cannot()),
    ] {
        let (mut core, store) = behind(Some("b1"), "");
        let fx = go(&mut core, www("/"));
        answer(&mut core, &fx, Err(at_bastion(needs())));
        let fx = submit(&mut core, BASTION_PASSWORD, true);
        assert!(store.targets().is_empty(), "not before it is accepted");
        answer(&mut core, &fx, result.clone());
        assert_eq!(store.targets(), [B1_PASSWORD], "{result:?}");
        let kept = store.get(B1_PASSWORD, "ssh://alice@bastion.exemple.fr:22");
        assert_eq!(
            kept.unwrap().as_ref().map(Secret::expose),
            Some(BASTION_PASSWORD)
        );
        // the next session has it
        core.remote_cancel(C1);
        core.remote_disconnect();
        let fx = go(&mut core, www("/"));
        assert_eq!(given(&fx).hop_secret.as_deref(), Some(BASTION_PASSWORD));
    }
    // refused, or not ticked: nothing
    for (ticked, result) in [
        (true, Err(at_bastion(Refusal::SecretRefused))),
        (true, Err(at_bastion(Refusal::Unreachable))),
        // (the engine could not even start: nothing says the bastion took it)
        (true, Err(Refusal::Unreachable)),
        (false, Ok(())),
    ] {
        let (mut core, store) = behind(Some("b1"), "");
        let fx = go(&mut core, www("/"));
        answer(&mut core, &fx, Err(at_bastion(needs())));
        let fx = submit(&mut core, BASTION_PASSWORD, ticked);
        answer(&mut core, &fx, result.clone());
        assert!(store.targets().is_empty(), "{result:?}");
    }
}

#[test]
fn a_proxy_jump_keeps_no_secret() {
    let config = "Host *.exemple.lan\n ProxyJump bob@rebond.exemple.fr\n";
    let (mut core, store) = behind(None, config);
    let fx = go(&mut core, www("/"));
    assert_eq!(given(&fx).hop, "ssh://bob@rebond.exemple.fr:22");
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.title, "Se connecter au bastion rebond.exemple.fr");
    assert_eq!(q.remember, None);
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    assert_eq!(given(&fx).hop_secret.as_deref(), Some(BASTION_PASSWORD));
    answer(&mut core, &fx, Ok(()));
    assert!(store.targets().is_empty());
    // an address typed goes the same way
    let fx = type_in(&mut core, "sftp://ops@autre.exemple.lan/srv");
    assert_eq!(given(&fx).hop, "ssh://bob@rebond.exemple.fr:22");
}

#[test]
fn a_kept_secret_the_bastion_refuses_is_asked_once() {
    let (mut core, store) = behind(Some("b1"), "");
    let server = "ssh://alice@bastion.exemple.fr:22";
    store
        .put(B1_PASSWORD, server, &Secret::new("ancien"))
        .unwrap();
    let fx = go(&mut core, www("/"));
    assert_eq!(given(&fx).hop_secret.as_deref(), Some("ancien"));
    let fx = answer(&mut core, &fx, Err(at_bastion(Refusal::SecretRefused)));
    assert!(fx.connect.is_empty());
    let q = question(&core);
    assert_eq!(q.title, "Se connecter au bastion Bastion prod");
    assert_eq!(
        q.refusal.as_deref(),
        Some("Mot de passe refusé par le bastion Bastion prod.")
    );
    let fx = submit(&mut core, "nouveau", true);
    assert!(question(&core).busy.is_some());
    assert_eq!(given(&fx).hop_secret.as_deref(), Some("nouveau"));
    // the server's own refusal then says the server, not the bastion
    answer(&mut core, &fx, Err(Refusal::SecretRefused));
    let q = question(&core);
    assert_eq!(q.title, "Se connecter à srv-interne");
    assert_eq!(
        q.refusal.as_deref(),
        Some("Mot de passe refusé par srv-interne.")
    );
    let kept = store.get(B1_PASSWORD, server).unwrap();
    assert_eq!(kept.as_ref().map(Secret::expose), Some("nouveau"));
}

#[test]
fn a_secret_kept_behind_another_bastion_is_not_sent() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(needs()));
    let fx = submit(&mut core, PASSWORD, true);
    answer(&mut core, &fx, Ok(()));
    core.remote_disconnect();
    let fx = go(&mut core, www("/"));
    assert_eq!(given(&fx).secret.as_deref(), Some(PASSWORD));
    core.remote_cancel(C1);
    // applied without the form: the label alone refuses it
    core.connection_apply(C1, private(Some("b2"))).unwrap();
    let fx = go(&mut core, www("/"));
    let by_b2 = given(&fx);
    assert_eq!(by_b2.hop, "ssh://alice@client.exemple.fr:22");
    assert_eq!(by_b2.secret, None);
    assert!(store.targets().is_empty());
}

#[test]
fn a_secret_kept_without_a_bastion_is_still_found() {
    let (mut core, store) = behind(None, "");
    // as the version before kept it
    let server = "sftp://deploy@srv-interne.exemple.lan:22";
    store
        .put("Hold/c1/password", server, &Secret::new(PASSWORD))
        .unwrap();
    let fx = go(&mut core, www("/"));
    assert!(fx.connect[0].hop.is_none());
    assert_eq!(
        fx.connect[0].secret.as_ref().map(Secret::expose),
        Some(PASSWORD)
    );
}

#[test]
fn no_route_no_connection() {
    let gone =
        "Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion.";
    let many =
        "~/.ssh/config fait passer srv-interne par plusieurs bastions : Hold n'en suit qu'un.";
    let two = "Host *.exemple.lan\n ProxyJump a.exemple.fr,b.exemple.fr\n";
    for (bastion, config, said) in [(Some("b9"), "", gone), (None, two, many)] {
        let (mut core, _) = behind(bastion, config);
        let fx = go(&mut core, www("/var/www"));
        assert!(fx.connect.is_empty(), "{said}");
        let tab = tab_view(&core);
        assert_eq!(tab.path, r"D:\Projets");
        assert_eq!(tab.alert.map(|a| a.text()).as_deref(), Some(said));
        assert!(core.snapshot().connections.sessions.is_empty());
        // « Reconnecter » without a session, and « Tester »: nothing either
        assert!(core.remote_reconnect(C1).connect.is_empty());
        assert!(core.snapshot().connections.sessions.is_empty());
        let mut form = private(bastion);
        form.id = C1;
        assert!(core.connection_test(form, None).test.is_empty());
        let t = trial(&core);
        assert!(t.failed && !t.busy);
        assert_eq!(t.line.unwrap().text(), said);
    }
}

#[test]
fn the_route_is_frozen() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    assert!(!session(&core).old_settings);
    // renamed: the same way
    let mut renamed = two_bastions();
    renamed[0]["name"] = "Bastion principal".into();
    set_bastions(&mut core, renamed);
    assert!(!session(&core).old_settings);
    let mut moved = two_bastions();
    moved[0]["host"] = "neuf.exemple.fr".into();
    set_bastions(&mut core, moved);
    assert!(session(&core).old_settings);
    set_bastions(&mut core, serde_json::json!([]));
    assert!(session(&core).old_settings);
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    assert_eq!(given(&fx).hop, "ssh://alice@bastion.exemple.fr:22");
    answer(&mut core, &fx, Ok(()));
    assert!(
        store.targets().is_empty(),
        "nothing kept for a bastion that is gone"
    );
    let fx = core.remote_reconnect(C1);
    assert_eq!(given(&fx).hop, "ssh://alice@bastion.exemple.fr:22");
}

#[test]
fn a_frozen_route_leaves_the_new_bastions_secret_alone() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let mut moved = two_bastions();
    moved[0]["host"] = "neuf.exemple.fr".into();
    set_bastions(&mut core, moved);
    let new = "ssh://alice@neuf.exemple.fr:22";
    store.put(B1_PASSWORD, new, &Secret::new("neuf")).unwrap();
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    answer(&mut core, &fx, Ok(()));
    core.remote_reconnect(C1);
    let kept = store.get(B1_PASSWORD, new).unwrap();
    assert_eq!(kept.as_ref().map(Secret::expose), Some("neuf"));
}

/// A session on old settings neither erases nor replaces the server's secret kept since for the
/// new ones: another bastion chosen, another host, or a `ProxyJump` edited meanwhile.
#[test]
fn a_frozen_route_leaves_the_new_server_secret_alone() {
    let mut moved_host = private(Some("b1"));
    if let ConnectionSettings::Sftp { host, .. } = &mut moved_host.settings {
        *host = "neuf.exemple.lan".into();
    }
    let jump = "Host *.exemple.lan\n ProxyJump bob@rebond.exemple.fr\n";
    for (bastion, applied, config) in [
        (Some("b1"), private(Some("b2")), ""),
        (Some("b1"), moved_host, ""),
        (None, private(None), jump),
    ] {
        // kept since, then the old session connects again; and a secret typed in it
        for typed in [false, true] {
            let (mut core, store) = behind(bastion, "");
            let fx = go(&mut core, www("/"));
            let fx = match typed {
                true => {
                    answer(&mut core, &fx, Err(needs()));
                    submit(&mut core, "ancien", true)
                }
                false => fx,
            };
            core.env.ssh_config = Arc::new(move || config.to_string());
            core.connection_apply(C1, applied.clone()).unwrap();
            core.connection_remember(C1, Secret::new("neuf"));
            answer(&mut core, &fx, Ok(()));
            let again = core.remote_reconnect(C1);
            assert!(again.connect[0].secret.is_none(), "not the new one");
            core.remote_cancel(C1);
            let fx = go(&mut core, www("/etc"));
            let kept = fx.connect[0].secret.as_ref().map(Secret::expose);
            assert_eq!(kept, Some("neuf"), "{applied:?}, typed: {typed}");
            assert_eq!(store.targets(), ["Hold/c1/password"]);
        }
    }
}

/// A password typed with « Retenir » while the connection has no way to go is not kept, and the
/// alert line says why; the connection is saved all the same.
#[test]
fn a_password_without_a_route_is_not_kept_and_said() {
    let gone =
        "Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion.";
    let typed = || Some(Secret::new(PASSWORD));
    let (mut core, store) = behind(None, "");
    let (applied, _) = core.connection_apply_form(C1, private(Some("b9")), typed(), false);
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    let said = |core: &Core| tab_view(core).alert.map(|a| a.text());
    assert_eq!(said(&core).as_deref(), Some(gone));
    let mut other = private(Some("b9"));
    other.name = "srv-deux".into();
    let (created, _) = core.connection_create_form(other, typed(), false);
    assert!(created.id.is_some() && created.refusals.is_empty());
    assert_eq!(said(&core), Some(gone.replace("srv-interne", "srv-deux")));
    assert!(store.targets().is_empty());
}

#[test]
fn the_snapshot_never_reads_the_ssh_config() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut core, _) = behind(Some("b1"), "");
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    core.env.ssh_config = Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        String::new()
    });
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    answer(&mut core, &fx, Ok(()));
    let before = reads.load(Ordering::Relaxed);
    assert!(before > 0, "as it opens");
    core.snapshot();
    assert_eq!(reads.load(Ordering::Relaxed), before);
}

#[test]
fn cancel_at_the_bastion() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    let attempt = fx.connect[0].attempt;
    core.on_remote_step(C1, attempt, "Connexion au bastion Bastion prod");
    assert_eq!(core.remote_cancel(C1).disconnect, [(C1, attempt)]);
    let late = answer(&mut core, &fx, Ok(()));
    assert!(late.is_empty());
    assert!(core.snapshot().connections.sessions.is_empty());
    assert!(store.targets().is_empty());
    let tab = tab_view(&core);
    assert_eq!((tab.path.as_str(), tab.alert), (r"D:\Projets", None));
}

#[test]
fn retry_is_offered_when_the_bastion_or_its_way_does_not_answer() {
    let cannot = Refusal::BastionCannotReach {
        name: "Bastion prod".into(),
        to: "srv-interne.exemple.lan:22".into(),
    };
    let forbids = Refusal::BastionForbids {
        name: "Bastion prod".into(),
        to: "srv-interne.exemple.lan:22".into(),
    };
    for (refusal, offered) in [
        (at_bastion(Refusal::Unreachable), true),
        (at_bastion(Refusal::NameNotFound), true),
        (cannot, true),
        (forbids, false),
        (at_bastion(Refusal::Refused { why: "non".into() }), false),
    ] {
        let (mut core, _) = behind(Some("b1"), "");
        let fx = go(&mut core, www("/var/www"));
        answer(&mut core, &fx, Err(refusal.clone()));
        let tab = tab_view(&core);
        assert_eq!(tab.path, r"D:\Projets");
        assert_eq!(tab.retry.is_some(), offered, "{refusal:?}");
        if offered {
            let fx = core.alert_retry(tab.id);
            assert_eq!(given(&fx).hop, "ssh://alice@bastion.exemple.fr:22");
        }
    }
}

#[test]
fn test_goes_through() {
    let (mut core, store) = behind(Some("b1"), "");
    let bastion = "ssh://alice@bastion.exemple.fr:22";
    store
        .put(B1_PASSWORD, bastion, &Secret::new(BASTION_PASSWORD))
        .unwrap();
    core.connection_remember(C1, Secret::new(PASSWORD));
    let mut form = private(Some("b1"));
    form.id = C1;
    let tried = |fx: &Effects| {
        let own = |s: &Option<Secret>| s.as_ref().map(|s| s.expose().to_string());
        let job = &fx.test[0];
        let hop = job.hop.as_ref().expect("through a bastion");
        assert_eq!(hop.trust, None);
        (hop.hop.server(), own(&hop.secret), own(&job.secret))
    };
    let fx = core.connection_test(form.clone(), None);
    assert_eq!(
        tried(&fx),
        (
            bastion.into(),
            Some(BASTION_PASSWORD.into()),
            Some(PASSWORD.into())
        )
    );
    core.on_connection_test(fx.test[0].attempt, Ok(Duration::from_millis(180)));
    assert_eq!(
        trial(&core).line.unwrap().text(),
        "Connexion réussie par Bastion prod, en 0,2 s."
    );
    // another bastion in the form, not applied: neither secret, and nothing erased
    let mut other = private(Some("b2"));
    other.id = C1;
    let fx = core.connection_test(other, None);
    assert_eq!(
        tried(&fx),
        ("ssh://alice@client.exemple.fr:22".into(), None, None)
    );
    assert_eq!(store.targets(), [B1_PASSWORD, "Hold/c1/password"]);
    // a key not known, the bastion's or the server's: the pane asks, not the test
    for (refusal, said) in [
        (
            at_bastion(unknown("bastion.exemple.fr:22", "ED25519 SHA256:k3J0")),
            "Première connexion au bastion Bastion prod : ouvrez-la dans le volet pour vérifier son empreinte.",
        ),
        (
            unknown("srv-interne.exemple.lan:22", "ED25519 SHA256:m7Qx"),
            "Première connexion à srv-interne : ouvrez-la dans le volet pour vérifier son empreinte.",
        ),
    ] {
        let fx = core.connection_test(form.clone(), None);
        core.on_connection_test(
            fx.test[0].attempt,
            Err::<Duration, _>(TrialFailure::Refused(refusal)),
        );
        assert_eq!(trial(&core).line.unwrap().text(), said);
        assert!(core.snapshot().connections.sessions.is_empty());
    }
}

/// srv-interne's pane, open on `/srv` by `bastion`.
fn on_private(bastion: Option<&str>) -> Core {
    let (mut core, _) = behind(bastion, "");
    let fx = go(&mut core, www("/srv"));
    answer(&mut core, &fx, Ok(()));
    core
}

fn ssh_config(core: &mut Core, config: &'static str) {
    core.env.ssh_config = Arc::new(move || config.to_string());
}

fn terminal(core: &mut Core) -> Option<crate::terminal::Ssh> {
    core.act(crate::keymap::Action::OpenTerminal, 10, 1)
        .terminal
        .map(|job| job.ssh.expect("ssh on the server"))
}

#[test]
fn ctrl_alt_t_goes_through_the_bastion_chosen() {
    let mut core = on_private(Some("b1"));
    let ssh = terminal(&mut core).unwrap();
    let hop = ssh.bastion.unwrap();
    assert_eq!(
        (hop.name.as_str(), hop.host.as_str()),
        ("Bastion prod", "bastion.exemple.fr")
    );
}

#[test]
fn ctrl_alt_t_without_a_bastion_chosen_leaves_the_file_to_ssh() {
    let mut core = on_private(None);
    // a chain written since: ssh.exe follows it, Hold does not even read it
    core.env.ssh_config = Arc::new(|| panic!("~/.ssh/config read"));
    assert_eq!(terminal(&mut core).unwrap().bastion, None);
    assert!(tab_view(&core).alert.is_none());
}

#[test]
fn ctrl_alt_t_never_opens_a_terminal_that_would_go_direct() {
    let said = |core: &mut Core| {
        assert_eq!(terminal(core), None);
        tab_view(core).alert.map(|a| a.text()).unwrap()
    };
    let mut core = on_private(Some("b1"));
    set_bastions(&mut core, serde_json::json!([]));
    assert_eq!(
        said(&mut core),
        "Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion."
    );
    let mut core = on_private(Some("b1"));
    ssh_config(
        &mut core,
        "Host bastion.exemple.fr\n ProxyJump a.exemple.fr\n",
    );
    assert_eq!(
        said(&mut core),
        "~/.ssh/config fait passer srv-interne par plusieurs bastions : Hold n'en suit qu'un."
    );
    let mut core = on_private(Some("b1"));
    let mut keyed = two_bastions();
    keyed[0]["auth"] = "key".into();
    keyed[0]["key"] = "C:\\clés\\a\"b".into();
    set_bastions(&mut core, keyed);
    assert_eq!(
        said(&mut core),
        "Le terminal ne peut pas utiliser la clé du bastion Bastion prod : son chemin contient un \
         caractère que ssh ne lit pas."
    );
}

/// An S3 connection by `bastion`, its key typed and kept.
fn bucket(bastion: Option<&str>) -> (Core, ConnectionId, Arc<MemoryStore>) {
    let (mut core, store) = behind(None, "Host *\n ProxyJump rebond.exemple.fr\n");
    let mut c = Connection::new(ConnectionId::Saved(0), "photos", RemoteKind::S3);
    if let ConnectionSettings::S3 {
        access,
        access_key_id,
        ..
    } = &mut c.settings
    {
        *access = crate::remote::connection::S3Access::Keys;
        *access_key_id = "exemple".into();
    }
    c.remember = true;
    c.bastion = bastion.map(str::to_string);
    let (id, _) = core
        .connection_create(c, Some((SecretSlot::SecretKey, Secret::new(PASSWORD))))
        .unwrap();
    (core, id, store)
}

fn at(id: ConnectionId) -> PathBuf {
    crate::remote::RemoteLocation {
        kind: RemoteKind::S3,
        connection: id,
        path: "/".into(),
    }
    .to_path()
    .unwrap()
}

#[test]
fn an_s3_connection_goes_through_the_bastion_chosen() {
    let (mut core, id, _) = bucket(Some("b1"));
    core.bastions = crate::remote::Bastions::read(&Settings {
        bastions: two_bastions(),
        ..Settings::default()
    });
    // (its `ProxyJump` is of every host: the bastion would be behind another)
    let fx = go(&mut core, at(id));
    assert!(fx.connect.is_empty(), "a chain, never a direct connection");
    // chosen and gone: nothing asked of the engine either
    let (mut core, id, _) = bucket(Some("b9"));
    assert!(go(&mut core, at(id)).connect.is_empty());
    // none chosen: directly, whatever ~/.ssh/config says of its hosts
    let (mut core, id, _) = bucket(None);
    let fx = go(&mut core, at(id));
    assert!(fx.connect[0].hop.is_none());
    let (mut core, id, _) = bucket(Some("b1"));
    core.env.ssh_config = Arc::new(String::new);
    let fx = go(&mut core, at(id));
    let job = given(&fx);
    assert_eq!(job.hop, "ssh://alice@bastion.exemple.fr:22");
    assert_eq!(job.secret.as_deref(), Some(PASSWORD), "kept by any way");
    core.on_remote_open(id, fx.connect[0].attempt, Err(at_bastion(needs())));
    assert_eq!(
        question(&core).title,
        "Se connecter au bastion Bastion prod"
    );
}

#[test]
fn an_s3_key_stays_kept_when_its_bastion_changes_or_goes() {
    let (mut core, id, store) = bucket(Some("b1"));
    let kept = store.targets();
    assert_eq!(kept.len(), 1);
    for bastion in ["b2", "b9"] {
        let mut form = core.connection_form(id).unwrap();
        form["bastion"] = serde_json::json!(bastion);
        let draft = connection_draft(&form).unwrap();
        core.connection_apply_form(id, draft, None, false);
        assert_eq!(store.targets(), kept, "{bastion}");
    }
}
