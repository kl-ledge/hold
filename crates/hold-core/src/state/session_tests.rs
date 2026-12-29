//! The remote sessions in the state (sources distantes, PR 2c): a tab sent to a remote folder
//! waits for its connection to open, then lists it; refused, it goes back with the alert of the
//! spec; the session's states are in the snapshot, never a secret.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::tests::{Feed, dir, file, tab_view};
use super::*;
use crate::listing::ListError;
use crate::remote::connection::SftpAuth;
use crate::remote::session::LOST_TRIES;
use crate::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, MemoryStore, Refusal, RemoteKind,
    RemoteLocation, Secret, SecretSlot, SecretStore, SessionState,
};
use crate::settings::Settings;

const PASSWORD: &str = "hunter2-Zq9";
const C1: ConnectionId = ConnectionId::Saved(1);

pub(super) fn vps() -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), "vps-prod", RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: "vps-prod.exemple.fr".into(),
        port: 22,
        user: "deploy".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    c
}

fn www(path: &str) -> PathBuf {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: C1,
        path: path.into(),
    }
    .to_path()
    .unwrap()
}

/// A state on `D:\Projets`, listed, with connection `c1` (vps-prod) whose password the store
/// keeps.
fn core() -> (Core, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth"), file("a.txt", 3)], true);
    let password = Some((SecretSlot::Password, Secret::new(PASSWORD)));
    let (id, _) = core.connection_create(vps(), password).unwrap();
    assert_eq!(id, C1);
    (core, store)
}

/// The active tab goes to `to`, by its path (as the history and the favourites keep it).
fn go(core: &mut Core, to: PathBuf) -> Effects {
    let tab = tab_view(core).id;
    core.navigate(tab, to.to_str().unwrap())
}

fn session(core: &Core) -> SessionView {
    let mut sessions = core.snapshot().connections.sessions;
    assert_eq!(sessions.len(), 1, "{sessions:?}");
    sessions.remove(0)
}

#[test]
fn a_remote_folder_waits_for_its_session_then_lists() {
    let (mut core, _) = core();
    let fx = go(&mut core, www("/var/www"));
    assert!(fx.list.is_empty(), "nothing lists before the session opens");
    let job = &fx.connect[0];
    assert_eq!(job.connection.id, C1);
    assert_eq!(
        job.secret.as_ref().map(Secret::expose),
        Some(PASSWORD),
        "the password kept for its server"
    );
    let attempt = job.attempt;
    let s = session(&core);
    assert_eq!(s.state, SessionState::Connecting { step: None });
    assert_eq!(s.title.as_deref(), Some("Connexion à vps-prod…"));
    core.on_remote_step(C1, attempt, "Authentification par mot de passe");
    assert_eq!(
        session(&core).state,
        SessionState::Connecting {
            step: Some("Authentification par mot de passe".into())
        }
    );
    let fx = core.on_remote_open(C1, attempt, Ok(()));
    let job = &fx.list[0];
    assert_eq!(job.dir, www("/var/www"));
    assert_eq!(session(&core).state, SessionState::Open);
    assert_eq!(session(&core).title, None);
    // open, the next folder lists at once
    let fx = go(&mut core, www("/var/www/css"));
    assert!(fx.connect.is_empty());
    assert_eq!(fx.list[0].dir, www("/var/www/css"));
}

#[test]
fn an_older_attempt_s_answer_is_dropped() {
    let (mut core, _) = core();
    let first = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, first, Err(Refusal::Unreachable));
    let second = go(&mut core, www("/var/www")).connect[0].attempt;
    assert_ne!(first, second);
    assert!(core.on_remote_open(C1, first, Ok(())).list.is_empty());
    core.on_remote_step(C1, first, "Connexion");
    assert_eq!(
        session(&core).state,
        SessionState::Connecting { step: None }
    );
}

#[test]
fn an_unreachable_host_leaves_the_tab_where_it_was() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::Unreachable));
    let tab = tab_view(&core);
    assert_eq!(tab.path, r"D:\Projets");
    assert_eq!(
        tab.alert.map(|a| a.text()).as_deref(),
        Some("vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé).")
    );
    assert!(core.snapshot().connections.sessions.is_empty());
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::NameNotFound));
    let alert = tab_view(&core).alert.unwrap();
    assert_eq!(
        alert.subject, "vps-prod.exemple.fr",
        "the host in Geist Mono"
    );
    assert_eq!(alert.text(), "Nom d'hôte introuvable : vps-prod.exemple.fr");
}

/// The tab's alert line (decision 163) for an FTPS server that refuses to encrypt: `AUTH TLS`
/// refused, or the files' encryption refused after it.
#[test]
fn an_ftps_server_that_refuses_to_encrypt_says_what_it_refused() {
    for (refusal, said) in [
        (
            Refusal::NoEncryption,
            "Ce serveur ne propose pas le chiffrement.",
        ),
        (
            Refusal::FilesNotEncrypted,
            "Ce serveur chiffre la connexion, mais refuse de chiffrer les fichiers : Hold ne s'est pas connecté.",
        ),
    ] {
        let (mut core, _) = core();
        let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
        core.on_remote_open(C1, attempt, Err(refusal));
        let tab = tab_view(&core);
        assert_eq!(tab.path, r"D:\Projets");
        assert_eq!(tab.alert.map(|a| a.text()).as_deref(), Some(said));
        assert!(core.snapshot().connections.sessions.is_empty());
    }
}

#[test]
fn a_lost_session_says_its_tries_and_the_listings_wait_for_its_return() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    core.on_remote_health(C1, Health::Lost { tries: 1 });
    let s = session(&core);
    assert_eq!(s.state, SessionState::Lost { tries: 1 });
    assert_eq!(
        s.line.as_deref(),
        Some("La connexion à vps-prod est perdue. Nouvel essai dans 5 s.")
    );
    assert_eq!(
        s.button.as_deref(),
        Some("Reconnecter"),
        "beside the next try"
    );
    let fx = go(&mut core, www("/var/www/img"));
    assert!(fx.list.is_empty() && fx.connect.is_empty(), "it waits");
    let fx = core.on_remote_health(C1, Health::Open);
    assert_eq!(fx.list[0].dir, www("/var/www/img"));
    core.on_remote_health(C1, Health::Lost { tries: LOST_TRIES });
    let s = session(&core);
    assert_eq!(
        s.line.as_deref(),
        Some("La connexion à vps-prod est perdue.")
    );
    assert_eq!(s.button.as_deref(), Some("Reconnecter"));
    let fx = core.remote_reconnect(C1);
    assert_eq!(fx.disconnect, [C1]);
    assert_eq!(fx.connect[0].connection.id, C1);
    assert_eq!(
        session(&core).state,
        SessionState::Connecting { step: None }
    );
}

#[test]
fn a_slow_session_says_so_after_the_count() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    core.on_remote_health(C1, Health::Slow);
    let s = session(&core);
    assert_eq!(s.state, SessionState::Slow);
    assert_eq!(s.note.as_deref(), Some(" · vps-prod répond lentement"));
    assert_eq!(go(&mut core, www("/tmp")).list.len(), 1, "slow still lists");
}

#[test]
fn no_secret_reaches_the_snapshot_or_the_settings() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_step(C1, attempt, "Authentification par mot de passe");
    let connecting = serde_json::to_string(&core.snapshot()).unwrap();
    core.on_remote_open(
        C1,
        attempt,
        Err(Refusal::Refused {
            why: "compte bloqué".into(),
        }),
    );
    let refused = serde_json::to_string(&core.snapshot()).unwrap();
    let settings = serde_json::to_string(&core.settings()).unwrap();
    for (what, text) in [
        ("connecting", connecting),
        ("refused", refused),
        ("settings", settings),
    ] {
        assert!(!text.contains(PASSWORD), "{what}");
        assert!(!text.contains("hunter2"), "{what}");
    }
}

#[test]
fn inert_while_its_kind_is_not_offered() {
    let (mut core, _) = core();
    // (SFTP not offered, as before its view: SMB alone)
    core.env.offered = &[RemoteKind::Smb];
    let fx = go(&mut core, www("/var/www"));
    assert!(fx.connect.is_empty() && fx.list.is_empty());
    let tab = tab_view(&core);
    assert_eq!(tab.path, r"D:\Projets");
    assert!(
        tab.alert
            .unwrap()
            .text()
            .starts_with("Ce chemin n'est pas valide")
    );
    assert!(core.snapshot().connections.sessions.is_empty());
}

fn question(core: &Core) -> RemoteQuestion {
    session(core).question.expect("a question")
}

#[test]
fn a_secret_asked_is_tried_then_kept_once_the_server_takes_it() {
    let (mut core, store) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    let tried = Some("La clé id_ed25519 n'a pas suffi.".to_string());
    assert!(
        core.on_remote_open(C1, attempt, Err(Refusal::NeedsSecret { tried }))
            .is_empty()
    );
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::Secret);
    assert_eq!(q.title, "Se connecter à vps-prod");
    assert_eq!(
        q.text.text(),
        "La clé id_ed25519 n'a pas suffi. Mot de passe de deploy@vps-prod.exemple.fr :"
    );
    assert!(q.field && q.refusal.is_none() && q.busy.is_none());
    assert_eq!(
        (q.confirm.as_str(), q.cancel.as_str(), q.cancel_default),
        ("Se connecter", "Annuler", false)
    );
    let remember = q.remember.unwrap();
    assert_eq!(
        remember.label,
        "Retenir le mot de passe dans le Gestionnaire d'identification de Windows"
    );
    // a wrong one: refused, asked again
    let fx = core.remote_submit(C1, q.attempt, Secret::new("faux-1"), true);
    let again = fx.connect[0].attempt;
    assert_eq!(
        fx.connect[0].secret.as_ref().map(Secret::expose),
        Some("faux-1")
    );
    assert_eq!(
        question(&core).busy.as_deref(),
        Some("Connexion à vps-prod…")
    );
    assert!(
        core.remote_submit(C1, again, Secret::new("x"), true)
            .is_empty(),
        "not while it is tried"
    );
    core.on_remote_open(C1, again, Err(Refusal::SecretRefused));
    let q = question(&core);
    assert_eq!(
        q.refusal.as_deref(),
        Some("Mot de passe refusé par vps-prod.")
    );
    assert_eq!(q.busy, None);
    // the right one, kept: the tab lists
    let fx = core.remote_submit(C1, q.attempt, Secret::new("bon-2"), true);
    let last = fx.connect[0].attempt;
    let fx = core.on_remote_open(C1, last, Ok(()));
    assert_eq!(fx.list[0].dir, www("/var/www"));
    assert_eq!(session(&core).question, None);
    let target = SecretSlot::Password.target(C1).unwrap();
    let kept = store.get(&target, &vps_server(&core)).unwrap();
    assert_eq!(kept.as_ref().map(Secret::expose), Some("bon-2"));
}

fn vps_server(core: &Core) -> String {
    core.connection(C1).unwrap().server()
}

#[test]
fn a_secret_not_ticked_is_not_kept() {
    let (mut core, store) = core();
    let target = SecretSlot::Password.target(C1).unwrap();
    store.delete(&target).unwrap();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    assert!(
        go(&mut core, www("/var/www")).connect.is_empty(),
        "one at a time"
    );
    core.on_remote_open(C1, attempt, Err(Refusal::NeedsSecret { tried: None }));
    let q = question(&core);
    assert_eq!(
        q.text.text(),
        "Mot de passe de deploy@vps-prod.exemple.fr :"
    );
    let last = core
        .remote_submit(C1, q.attempt, Secret::new("bon-2"), false)
        .connect[0]
        .attempt;
    core.on_remote_open(C1, last, Ok(()));
    assert_eq!(store.get(&target, &vps_server(&core)).unwrap(), None);
}

#[test]
fn a_new_host_is_trusted_then_connected() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    let key = "ED25519 SHA256:k3J0wqQ8m2vZx9TfL4bN7cR1yU6pE5sA0dH8gK2jW3o";
    core.on_remote_open(
        C1,
        attempt,
        Err(Refusal::UnknownHost {
            host: "vps-prod.exemple.fr:22 (203.0.113.10)".into(),
            key: key.into(),
            known_hosts: r"C:\Users\moi\.ssh\known_hosts".into(),
        }),
    );
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::HostNew);
    assert_eq!(q.title, "Première connexion à vps-prod");
    assert_eq!(
        q.text.text(),
        "Hold ne connaît pas encore ce serveur. Vérifiez que son empreinte est bien celle que donne son administrateur :"
    );
    assert_eq!(q.keys[0].label, "Hôte");
    assert_eq!(q.keys[1].value, key);
    assert_eq!(
        q.note.unwrap().text(),
        r"Faire confiance l'ajoute à C:\Users\moi\.ssh\known_hosts, comme le fait ssh."
    );
    assert_eq!(q.confirm, "Faire confiance et se connecter");
    assert!(
        core.remote_trust(C1, q.attempt + 99).is_empty(),
        "an older question"
    );
    let fx = core.remote_trust(C1, q.attempt);
    assert_eq!(fx.connect[0].trust.as_deref(), Some(key));
    assert_eq!(session(&core).question, None);
}

#[test]
fn a_changed_key_is_replaced_only_after_a_second_confirmation() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(
        C1,
        attempt,
        Err(Refusal::KeyChanged {
            known: "ED25519 SHA256:ancienne".into(),
            received: "ED25519 SHA256:nouvelle".into(),
        }),
    );
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::KeyChanged);
    assert_eq!(q.title, "L'empreinte de vps-prod a changé");
    assert!(q.warn && q.cancel_default && !q.danger);
    assert_eq!(
        (q.confirm.as_str(), q.cancel.as_str()),
        ("Remplacer l'empreinte…", "Ne pas se connecter")
    );
    assert!(q.keys[1].coral && !q.keys[0].coral);
    assert!(
        core.remote_trust(C1, q.attempt).connect.is_empty(),
        "asks again"
    );
    let q = question(&core);
    assert_eq!((q.confirm.as_str(), q.danger), ("Remplacer", true));
    let fx = core.remote_trust(C1, q.attempt);
    assert_eq!(
        fx.connect[0].trust.as_deref(),
        Some("ED25519 SHA256:nouvelle")
    );
}

/// « Nom » of a refused certificate: its names in Geist Mono, in coral when at fault; with no
/// name read, « Noms illisibles » muted (the normal font, the secondary ink), never in coral.
#[test]
fn the_name_line_of_a_certificate_with_no_name_read_is_muted_never_coral() {
    use crate::remote::certificate::{BadCertificate, CertReason};
    let nom = |names: Vec<String>| {
        let (mut core, _) = core();
        let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
        core.on_remote_open(
            C1,
            attempt,
            Err(Refusal::Certificate(Box::new(BadCertificate {
                host: "vps-prod.exemple.fr".into(),
                names: names.clone(),
                valid_from: "13/08/2026".into(),
                valid_to: "12/11/2027".into(),
                fingerprint: crate::remote::certificate::fingerprint(&[0xAB; 32]),
                reasons: vec![CertReason::WrongName {
                    issued_for: names,
                    expected: "vps-prod.exemple.fr".into(),
                }],
                trust_changed: false,
            }))),
        );
        let q = question(&core);
        assert!(q.keys[1..].iter().all(|k| !k.muted), "only « Nom »");
        let k = &q.keys[0];
        (k.label.clone(), k.value.clone(), k.coral, k.muted)
    };
    assert_eq!(
        nom(Vec::new()),
        ("Nom".into(), "Noms illisibles".into(), false, true)
    );
    assert_eq!(
        nom(vec!["*.autre.fr".into()]),
        ("Nom".into(), "*.autre.fr".into(), true, false)
    );
}

#[test]
fn a_refused_certificate_is_trusted_only_after_a_second_confirmation_and_noted() {
    use crate::remote::certificate::{BadCertificate, CertReason};
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    let fingerprint = crate::remote::certificate::fingerprint(&[0xAB; 32]);
    core.on_remote_open(
        C1,
        attempt,
        Err(Refusal::Certificate(Box::new(BadCertificate {
            host: "vps-prod.exemple.fr".into(),
            names: vec!["*.autre.fr".into()],
            valid_from: "13/08/2026".into(),
            valid_to: "12/11/2027".into(),
            fingerprint: fingerprint.clone(),
            reasons: vec![
                CertReason::SelfSigned,
                CertReason::WrongName {
                    issued_for: vec!["*.autre.fr".into()],
                    expected: "vps-prod.exemple.fr".into(),
                },
            ],
            trust_changed: false,
        }))),
    );
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::Certificate);
    assert_eq!(
        q.title,
        "Le certificat de vps-prod.exemple.fr n'est pas valide"
    );
    assert_eq!(
        q.text.before,
        "Le certificat est émis pour *.autre.fr, pas pour vps-prod.exemple.fr. Le certificat est signé par le serveur lui-même. Hold ne s'est pas connecté."
    );
    assert!(q.warn && q.cancel_default && !q.danger);
    assert_eq!(
        (q.confirm.as_str(), q.cancel.as_str()),
        ("Faire confiance à ce certificat…", "Ne pas se connecter")
    );
    let labels: Vec<_> = q.keys.iter().map(|k| (k.label.as_str(), k.coral)).collect();
    assert_eq!(
        labels,
        [
            ("Nom", true),
            ("Valide", false),
            ("SHA-256", false),
            ("\u{a0}", false)
        ]
    );
    assert_eq!(q.keys[1].value, "du 13/08/2026 au 12/11/2027");
    assert_eq!(
        format!("{}:{}", q.keys[2].value, q.keys[3].value),
        fingerprint
    );
    assert!(
        core.remote_trust(C1, q.attempt).connect.is_empty(),
        "asks again"
    );
    let q = question(&core);
    assert_eq!(
        (q.confirm.as_str(), q.danger),
        ("Faire confiance et se connecter", true)
    );
    let fx = core.remote_trust(C1, q.attempt);
    // the session connects with the trust noted; the connection keeps it (`trustedCert`)
    assert_eq!(fx.connect[0].trust, None);
    assert_eq!(
        fx.connect[0].connection.trusted_cert.as_deref(),
        Some(fingerprint.as_str())
    );
    assert_eq!(
        core.connection(C1).unwrap().trusted_cert.as_deref(),
        Some(fingerprint.as_str())
    );
    assert_eq!(session(&core).question, None);
}

#[test]
fn cancelling_leaves_the_tab_where_it_was_without_an_alert() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::NeedsSecret { tried: None }));
    let fx = core.remote_cancel(C1);
    assert_eq!(fx.disconnect, [C1]);
    let tab = tab_view(&core);
    assert_eq!((tab.path.as_str(), tab.alert), (r"D:\Projets", None));
    assert!(core.snapshot().connections.sessions.is_empty());
    // while it connects too; nothing for a session open
    go(&mut core, www("/var/www"));
    core.remote_cancel(C1);
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    assert!(core.remote_cancel(C1).is_empty());
}

#[test]
fn a_secret_typed_never_reaches_the_snapshot() {
    let (mut core, _) = core();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::NeedsSecret { tried: None }));
    let q = question(&core);
    core.remote_submit(C1, q.attempt, Secret::new("tape-Xq7"), true);
    let snapshot = serde_json::to_string(&core.snapshot()).unwrap();
    assert!(!snapshot.contains("tape-Xq7"));
    assert!(!snapshot.contains(PASSWORD));
}

#[test]
fn a_password_typed_after_the_agent_is_kept_and_sent_next_time() {
    let (mut core, store) = core();
    let mut agent = core.connection(C1).unwrap().clone();
    if let ConnectionSettings::Sftp { auth, .. } = &mut agent.settings {
        *auth = SftpAuth::Agent;
    }
    core.connection_apply(C1, agent).unwrap();
    let target = SecretSlot::Password.target(C1).unwrap();
    store.delete(&target).unwrap();
    let attempt = go(&mut core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::NeedsSecret { tried: None }));
    let q = question(&core);
    let last = core
        .remote_submit(C1, q.attempt, Secret::new("repli-3"), true)
        .connect[0]
        .attempt;
    core.on_remote_open(C1, last, Ok(()));
    let kept = store.get(&target, &vps_server(&core)).unwrap();
    assert_eq!(kept.as_ref().map(Secret::expose), Some("repli-3"));
    let fx = core.remote_reconnect(C1);
    assert_eq!(
        fx.connect[0].secret.as_ref().map(Secret::expose),
        Some("repli-3")
    );
}

const T1: ConnectionId = ConnectionId::Typed(1);

/// The active tab gets `text` typed in its path line.
fn type_in(core: &mut Core, text: &str) -> Effects {
    let tab = tab_view(core).id;
    core.navigate(tab, text)
}

#[test]
fn a_typed_address_opens_as_a_connection_of_a_day_then_offers_to_keep_it_once() {
    let (mut core, _) = core();
    let fx = type_in(&mut core, "sftp://ops@backup.exemple.fr:2222/srv");
    let job = &fx.connect[0];
    assert_eq!(job.connection.id, T1);
    assert_eq!(job.connection.name, "backup.exemple.fr");
    assert_eq!(job.connection.target(), "ops@backup.exemple.fr:2222");
    assert!(job.secret.is_none(), "a day keeps no secret");
    let attempt = job.attempt;
    assert_eq!(session(&core).keep, None, "not before it opens");
    let fx = core.on_remote_open(T1, attempt, Ok(()));
    let at = RemoteLocation::from_path(&fx.list[0].dir).unwrap();
    assert_eq!((at.connection, at.path.as_str()), (T1, "/srv"));
    assert_eq!(
        session(&core).keep.as_deref(),
        Some("Garder backup.exemple.fr comme connexion")
    );
    assert!(
        core.snapshot().connections.list.len() == 1,
        "nothing saved by opening"
    );
    // the same server typed again is the same day, and offers nothing more
    let fx = type_in(&mut core, "sftp://ops@backup.exemple.fr:2222/srv/www");
    assert!(fx.connect.is_empty(), "its session is open");
    let at = RemoteLocation::from_path(&fx.list[0].dir).unwrap();
    assert_eq!(at.connection, T1);
    // « Garder » gives « Nouvelle connexion » filled in, once
    let draft = core.remote_keep(T1).unwrap();
    assert_eq!(draft.name, "backup.exemple.fr");
    assert_eq!(draft.target(), "ops@backup.exemple.fr:2222");
    assert_eq!(session(&core).keep, None);
    assert!(core.remote_keep(T1).is_none());
    let (id, _) = core.connection_create(draft, None).unwrap();
    assert_eq!(id, ConnectionId::Saved(2));
    // kept, the address is its connection's
    let fx = type_in(&mut core, "sftp://ops@backup.exemple.fr:2222/srv");
    assert_eq!(fx.connect[0].connection.id, ConnectionId::Saved(2));
}

/// The command line and the title bar give a connection of a day's address as it was typed:
/// its user, and its port when it is not the default one, as the Copy window's field does
/// (design-ux (a)); never `t1`.
#[test]
fn the_command_line_writes_a_connection_of_a_day_as_it_was_typed() {
    let address = |typed: &str, folder: &str| {
        let (mut core, _) = core();
        core.env.offered = &[RemoteKind::Sftp, RemoteKind::Ftp];
        let attempt = type_in(&mut core, typed).connect[0].attempt;
        core.on_remote_open(T1, attempt, Ok(()));
        let pane = core
            .remote_pane(std::path::Path::new(folder))
            .expect("a remote pane");
        pane.address
    };
    assert_eq!(
        address("sftp://ops@backup.exemple.fr:2222/srv", "<sftp t1>/srv"),
        "sftp://ops@backup.exemple.fr:2222/srv"
    );
    assert_eq!(
        address("sftp://backup.exemple.fr/srv", "<sftp t1>/srv"),
        "sftp://backup.exemple.fr/srv",
        "the default port and no user: the host alone"
    );
    assert_eq!(
        address("ftps://alice@ftp.exemple.org:2121/pub", "<ftp t1>/pub"),
        "ftps://alice@ftp.exemple.org:2121/pub"
    );
}

#[test]
fn the_offer_closed_does_not_come_back() {
    let (mut core, _) = core();
    let attempt = type_in(&mut core, "sftp://backup.exemple.fr/").connect[0].attempt;
    core.on_remote_open(T1, attempt, Ok(()));
    core.remote_keep_dismiss(T1);
    assert_eq!(session(&core).keep, None);
    assert!(core.remote_keep(T1).is_none());
    // closed and opened again: still nothing
    let attempt = core.remote_reconnect(T1).connect[0].attempt;
    core.on_remote_open(T1, attempt, Ok(()));
    assert_eq!(session(&core).keep, None);
}

#[test]
fn a_typed_address_of_a_saved_server_opens_its_connection_without_an_offer() {
    for text in [
        "sftp://deploy@vps-prod.exemple.fr/var/www",
        "sftp://vps-prod/var/www",
    ] {
        let (mut core, _) = core();
        let fx = type_in(&mut core, text);
        let job = &fx.connect[0];
        assert_eq!(job.connection.id, C1, "{text}");
        assert_eq!(job.secret.as_ref().map(Secret::expose), Some(PASSWORD));
        let fx = core.on_remote_open(C1, job.attempt, Ok(()));
        assert_eq!(fx.list[0].dir, www("/var/www"));
        assert_eq!(session(&core).keep, None, "{text}");
    }
}

#[test]
fn a_typed_address_of_a_kind_not_offered_is_a_path() {
    let (mut core, _) = core();
    core.env.offered = &[];
    let fx = type_in(&mut core, "sftp://ops@backup.exemple.fr/srv");
    assert!(fx.connect.is_empty());
    assert!(core.snapshot().connections.sessions.is_empty());
}

#[test]
fn a_connection_of_a_day_takes_what_its_address_says() {
    let at = |text: &str| crate::remote::Address::parse(text).unwrap();
    let ftp = Connection::typed(T1, &at("ftp://ftp.exemple.org/pub"));
    let ConnectionSettings::Ftp {
        host,
        port,
        anonymous,
        tls,
        ..
    } = &ftp.settings
    else {
        panic!("{ftp:?}")
    };
    assert_eq!(
        (host.as_str(), tls.port(*port), *anonymous),
        ("ftp.exemple.org", 21, true)
    );
    assert_eq!(
        *tls,
        crate::remote::connection::FtpTls::None,
        "ftp:// is plain, as typed"
    );
    let ftps = Connection::typed(T1, &at("ftps://moi@ovh.exemple.fr:990/"));
    let ConnectionSettings::Ftp {
        user,
        anonymous,
        tls,
        ..
    } = &ftps.settings
    else {
        panic!("{ftps:?}")
    };
    assert_eq!((user.as_str(), *anonymous), ("moi", false));
    assert_eq!(*tls, crate::remote::connection::FtpTls::Explicit);
    let s3 = Connection::typed(T1, &at("s3://photos-famille/2026"));
    let ConnectionSettings::S3 { bucket, .. } = &s3.settings else {
        panic!("{s3:?}")
    };
    assert_eq!(bucket, "photos-famille");
    let sftp = Connection::typed(T1, &at("sftp://vps.exemple.fr/"));
    assert_eq!(sftp.secret_slot(), None, "the SSH agent first, as ssh");
}

/// The active tab's folder.
fn here(core: &Core) -> PathBuf {
    let (p, t) = core.active();
    core.tab(p, t).path().to_path_buf()
}

/// `D:\Projets`, then vps-prod's `/var/www` then `/var/www/css`, its session open.
fn on_vps(core: &mut Core) {
    let attempt = go(core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    go(core, www("/var/www/css"));
}

#[test]
fn shift_f5_on_a_server_that_cannot_duplicate_says_so_and_opens_nothing() {
    let (mut core, _) = core();
    on_vps(&mut core);
    core.act(crate::keymap::Action::Duplicate, 10, 1);
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            "vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis \
             renvoyez-le."
        )
    );
    assert!(core.snapshot().dialog.is_none());
}

/// Recette 3.7: the cursor on a file, Shift F5 opens no « Dupliquer » window on SFTP.
#[test]
fn shift_f5_on_a_file_of_such_a_server_opens_no_window() {
    let (mut core, _) = core();
    on_vps_file(&mut core, &["index.html", "site.css"], "site.css");
    let fx = core.act(crate::keymap::Action::Duplicate, 10, 1);
    assert!(fx.ops.is_empty(), "nothing started");
    assert!(core.snapshot().dialog.is_none(), "no window");
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            "vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis \
             renvoyez-le."
        )
    );
}

/// Recette 3.8: Ctrl C and Ctrl X on SFTP give nothing to other programs, and say why.
#[test]
fn ctrl_c_and_ctrl_x_on_such_a_server_say_how_to_take_the_files_out() {
    use crate::keymap::Action;
    for action in [Action::ClipCopy, Action::ClipCut] {
        let (mut core, _) = core();
        on_vps_file(&mut core, &["index.html", "site.css"], "site.css");
        let fx = core.act(action, 10, 1);
        assert!(fx.clip.is_empty(), "{action:?}: nothing to the clipboard");
        assert_eq!(
            tab_view(&core).alert.map(|a| a.text()).as_deref(),
            Some("Pour sortir ces fichiers de vps-prod, copiez-les vers l'autre volet."),
            "{action:?}"
        );
    }
}

#[test]
fn f5_into_the_folder_it_is_in_on_such_a_server_says_the_same() {
    use crate::keymap::Action;
    use crate::ops::OnConflict;
    let (mut core, _) = core();
    on_vps_file(&mut core, &["index.html", "site.css"], "site.css");
    // (the other pane on /var/www/css too: F5 proposes it, written as the view shows it)
    core.act(Action::OtherPane, 10, 1);
    go(&mut core, www("/var/www/css"));
    core.act(Action::OtherPane, 10, 1);
    core.act(Action::CopyToOther, 10, 1);
    let proposed = core.snapshot().dialog.unwrap().field.unwrap().value;
    let fx = core.dialog_submit(&proposed, OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.ops.is_empty(), "nothing started");
    assert_eq!(
        core.snapshot().dialog.and_then(|d| d.refusal).as_deref(),
        Some(
            "vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis \
             renvoyez-le."
        )
    );
}

#[test]
fn a_ctrl_drop_into_the_folder_it_is_in_on_such_a_server_says_the_same() {
    use crate::dnd::DropKeys;
    let (mut core, _) = core();
    on_vps_file(&mut core, &["index.html", "site.css"], "site.css");
    let tab = tab_view(&core).id;
    let ctrl = DropKeys {
        ctrl: true,
        shift: false,
        alt: false,
    };
    let items = vec![(www("/var/www/css/site.css"), false)];
    let fx = core.on_drop(tab, None, items, ctrl);
    assert!(fx.ops.is_empty(), "nothing started");
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            "vps-prod ne sait pas dupliquer un fichier : copiez-le vers l'autre volet, puis \
             renvoyez-le."
        )
    );
}

/// A copy of the person through vps-prod, under way.
fn copy_through_vps(core: &mut Core) -> crate::ops::OpId {
    core.act(crate::keymap::Action::Down, 10, 1); // (off `..`)
    let job = super::ops_tests::copy_to(core, r"E:\sauvegarde");
    let lanes = crate::ops::queue::Lanes {
        disks: vec![1],
        network: false,
        connections: vec![C1],
    };
    assert!(core.on_op_lanes(job.id, lanes).op_run.contains(&job.id));
    job.id
}

#[test]
fn leaving_a_connection_sends_its_tabs_back_to_their_last_local_folder() {
    let (mut core, _) = core();
    on_vps(&mut core);
    // a locked tab goes back too, in its place
    let (p, t) = core.active();
    core.tab_mut(p, t).locked = true;
    let fx = core.remote_disconnect();
    assert_eq!(fx.disconnect, vec![C1]);
    assert_eq!(here(&core), PathBuf::from(r"D:\Projets"));
    assert_eq!(core.panes[p].tabs.len(), 1, "no tab opened beside it");
    assert!(core.tab(p, t).locked);
    assert!(core.snapshot().connections.sessions.is_empty());
    assert!(tab_view(&core).alert.is_none());
    // its remote places stay: Alt ← goes back, connecting again
    let back: Vec<_> = core.tab(p, t).history.back_entries().collect();
    assert_eq!(back[0], www("/var/www/css"));
    // nothing on a local folder
    let fx = core.remote_disconnect();
    assert!(fx.disconnect.is_empty() && fx.list.is_empty());
}

#[test]
fn ctrl_shift_f_leaves_the_connection_of_the_pane() {
    let (mut core, _) = core();
    on_vps(&mut core);
    let fx = core.act(crate::keymap::Action::Disconnect, 10, 1);
    assert_eq!(fx.disconnect, vec![C1]);
    assert_eq!(here(&core), PathBuf::from(r"D:\Projets"));
    // nothing on a local folder
    let fx = core.act(crate::keymap::Action::Disconnect, 10, 1);
    assert!(fx.disconnect.is_empty());
}

#[test]
fn ctrl_alt_t_on_an_sftp_pane_is_ssh_in_its_folder() {
    let (mut core, _) = core();
    on_vps(&mut core);
    let job = core
        .act(crate::keymap::Action::OpenTerminal, 10, 1)
        .terminal
        .unwrap();
    // the terminal starts in the last local folder of the tab
    assert_eq!(job.dir, PathBuf::from(r"D:\Projets"));
    let ssh = job.ssh.expect("ssh on the server");
    assert_eq!(
        (
            ssh.host.as_str(),
            ssh.port,
            ssh.user.as_str(),
            ssh.key,
            ssh.dir.as_str()
        ),
        ("vps-prod.exemple.fr", 22, "deploy", None, "/var/www/css")
    );
    // on a local folder, the terminal as before
    core.act(crate::keymap::Action::Disconnect, 10, 1);
    let job = core
        .act(crate::keymap::Action::OpenTerminal, 10, 1)
        .terminal
        .unwrap();
    assert!(job.ssh.is_none());
    assert_eq!(job.dir, PathBuf::from(r"D:\Projets"));
}

#[test]
fn ctrl_z_of_a_folder_made_on_a_server_asks_its_permanent_deletion() {
    use crate::keymap::Action;
    use crate::ops::{Done, OnConflict, Outcome, Stamp, Work};
    let (mut core, _) = core();
    on_vps(&mut core);
    core.act(Action::NewFolder, 10, 1);
    let fx = core.dialog_submit("img", OnConflict::Ask, false, core.dialog_shown());
    let job = fx.ops[0].clone();
    let img = www("/var/www/css/img");
    assert_eq!(job.work, Work::NewFolder { path: img.clone() });
    let stamp = Stamp {
        dir: true,
        size: 0,
        modified_ms: 7,
        id: None,
    };
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Created { path: img.clone() }],
            seen: vec![(img.clone(), stamp)],
            ..Outcome::default()
        },
    );
    // no recycle bin there: the « Supprimer définitivement » window, nothing started yet
    let fx = core.act(Action::Undo, 10, 1);
    assert!(fx.ops.is_empty());
    let d = core.snapshot().dialog.expect("the window");
    assert_eq!(d.kind, crate::ops::view::DialogKind::Delete);
    // closed without deleting: the undo can be asked again
    core.dialog_cancel(core.dialog_shown());
    assert!(core.snapshot().ops.can_undo);
    core.act(Action::Undo, 10, 1);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    // (the undo's steps, the folder's with what it was left as: the server deletes it only so)
    assert_eq!(
        fx.ops[0].work,
        Work::Steps(vec![crate::ops::Step::Recycle(img, Some(stamp))])
    );
    assert!(!core.snapshot().ops.can_undo);
}

/// A folder `img` made on vps-prod, its operation done, with `stamp` if any.
fn made_on_vps(core: &mut Core, stamp: Option<crate::ops::Stamp>) -> PathBuf {
    use crate::keymap::Action;
    use crate::ops::{Done, OnConflict, Outcome};
    core.act(Action::NewFolder, 10, 1);
    let fx = core.dialog_submit("img", OnConflict::Ask, false, core.dialog_shown());
    let img = www("/var/www/css/img");
    core.on_op_done(
        fx.ops[0].id,
        Outcome {
            done: vec![Done::Created { path: img.clone() }],
            seen: stamp.into_iter().map(|s| (img.clone(), s)).collect(),
            ..Outcome::default()
        },
    );
    img
}

#[test]
fn ctrl_z_of_a_server_s_folder_never_deletes_in_the_archive_of_the_active_tab() {
    use crate::keymap::Action;
    use crate::ops::{OnConflict, Stamp, Work};
    let (mut core, _) = core();
    on_vps(&mut core);
    made_on_vps(
        &mut core,
        Some(Stamp {
            dir: true,
            size: 0,
            modified_ms: 7,
            id: None,
        }),
    );
    // the active tab now in an archive that can be changed, with an `img` in it
    let (p, t) = core.active();
    let tab = core.tab_mut(p, t);
    tab.place = crate::archive::Place::Archive(crate::archive::ArchivePlace {
        file: PathBuf::from(r"D:\a.zip"),
        inner: "css".into(),
        kind: "zip".into(),
        editable: true,
    });
    core.act(Action::Undo, 10, 1);
    let fx = core.dialog_submit("", OnConflict::Ask, false, core.dialog_shown());
    assert_eq!(fx.ops.len(), 1, "{fx:?}");
    assert!(
        matches!(&fx.ops[0].work, Work::Steps(_)),
        "never the archive's: {:?}",
        fx.ops[0].work
    );
}

#[test]
fn ctrl_z_of_what_a_server_gave_no_trace_of_still_moves_the_history_on() {
    use crate::keymap::Action;
    let (mut core, _) = core();
    on_vps(&mut core);
    made_on_vps(&mut core, None);
    // nothing to ask about: the steps go, and say what they left
    let fx = core.act(Action::Undo, 10, 1);
    assert!(core.snapshot().dialog.is_none());
    assert!(matches!(&fx.ops[0].work, crate::ops::Work::Steps(_)));
    assert!(!core.snapshot().ops.can_undo, "not given back for ever");
}

#[test]
fn leaving_with_copies_under_way_asks_first() {
    let (mut core, _) = core();
    let op = copy_through_vps(&mut core);
    on_vps(&mut core);
    let fx = core.remote_disconnect();
    assert!(fx.disconnect.is_empty(), "asked first");
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::Leave);
    assert_eq!(q.title, "Se déconnecter de vps-prod");
    assert_eq!(q.text.before, "1 copie avec vps-prod est en cours.");
    assert_eq!(
        (q.confirm.as_str(), q.cancel.as_str(), q.cancel_default),
        (
            "Mettre en pause et se déconnecter",
            "Continuer les copies",
            true
        )
    );
    // « Continuer les copies »: nothing changes
    core.remote_cancel(C1);
    assert_eq!(session(&core).question, None);
    assert_eq!(session(&core).state, SessionState::Open);
    assert_eq!(here(&core), www("/var/www/css"));
    // « Mettre en pause et se déconnecter »
    core.remote_disconnect();
    let attempt = question(&core).attempt;
    assert!(
        core.remote_leave(C1, attempt + 1).disconnect.is_empty(),
        "an older question"
    );
    let fx = core.remote_leave(C1, attempt);
    assert_eq!(fx.disconnect, vec![C1]);
    assert!(fx.op_control.contains(&(op, OpControl::Pause)));
    assert_eq!(here(&core), PathBuf::from(r"D:\Projets"));
}

#[test]
fn leaving_while_it_connects_gives_it_up() {
    let (mut core, _) = core();
    go(&mut core, www("/var/www"));
    let fx = core.remote_disconnect();
    assert_eq!(fx.disconnect, vec![C1]);
    assert_eq!(here(&core), PathBuf::from(r"D:\Projets"));
    assert!(tab_view(&core).alert.is_none());
}

#[test]
fn removing_a_connection_counts_its_tabs_and_sends_them_back() {
    let (mut core, _) = core();
    on_vps(&mut core);
    let q = core.connection_delete_question(C1).unwrap();
    assert!(
        q.starts_with("Supprimer vps-prod ? 1 onglet y est ouvert."),
        "{q}"
    );
    let fx = core.connection_delete(C1, false).unwrap();
    assert_eq!(fx.disconnect, vec![C1]);
    assert_eq!(here(&core), PathBuf::from(r"D:\Projets"));
    assert!(core.snapshot().connections.sessions.is_empty());
}

/// vps-prod's form, as saved, starting at `/var/www`.
fn vps_form() -> Connection {
    let mut c = vps();
    c.id = C1;
    c.start = "/var/www".into();
    c
}

fn trial(core: &Core) -> TrialView {
    core.snapshot().connections.trial.expect("a test")
}

#[test]
fn a_test_says_how_long_it_took_and_opens_no_session() {
    let (mut core, _) = core();
    assert_eq!(core.snapshot().connections.trial, None);
    let fx = core.connection_test(vps_form(), None);
    let job = &fx.test[0];
    assert_eq!(
        job.secret.as_ref().map(Secret::expose),
        Some(PASSWORD),
        "the password kept for its server"
    );
    let attempt = job.attempt;
    let t = trial(&core);
    assert_eq!(
        (t.button.as_str(), t.busy, t.line.clone()),
        ("Test…", true, None)
    );
    core.on_connection_test(attempt + 1, Ok(Duration::from_millis(900)));
    assert!(trial(&core).busy, "an older test's answer is dropped");
    core.on_connection_test(attempt, Ok(Duration::from_millis(412)));
    let t = trial(&core);
    assert_eq!(
        (t.button.as_str(), t.busy, t.failed),
        ("Tester", false, false)
    );
    assert_eq!(t.line.unwrap().text(), "Connexion réussie en 0,4 s.");
    assert!(core.snapshot().connections.sessions.is_empty());
    core.connection_test_clear();
    assert_eq!(core.snapshot().connections.trial, None);
}

/// A self-signed certificate Windows refuses; `changed`: the connection trusted another.
fn cert(changed: bool) -> crate::remote::certificate::BadCertificate {
    crate::remote::certificate::BadCertificate {
        host: "ftps.exemple.lan".into(),
        names: vec!["ftps.exemple.lan".into()],
        valid_from: "01/12/2026".into(),
        valid_to: "01/12/2027".into(),
        fingerprint: crate::remote::certificate::fingerprint(&[0x7F; 32]),
        reasons: vec![crate::remote::certificate::CertReason::SelfSigned],
        trust_changed: changed,
    }
}

#[test]
fn a_test_that_does_not_do_says_why_in_coral() {
    let mut fresh = vps();
    fresh.start = "/var/www".into();
    // a key's passphrase has no field in the form: the line says what was asked, no more
    let mut keyed = fresh.clone();
    if let ConnectionSettings::Sftp { auth, .. } = &mut keyed.settings {
        *auth = SftpAuth::Key;
    }
    let cases = [
        (
            keyed,
            TrialFailure::Refused(Refusal::NeedsSecret { tried: None }),
            "Phrase de passe demandée par vps-prod.",
        ),
        (
            vps_form(),
            TrialFailure::Refused(Refusal::Unreachable),
            "vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé).",
        ),
        (
            fresh.clone(),
            TrialFailure::Refused(Refusal::NeedsSecret { tried: None }),
            "Mot de passe demandé par vps-prod : indiquez-le ci-dessus pour tester.",
        ),
        (
            vps_form(),
            TrialFailure::Refused(Refusal::SecretRefused),
            "Mot de passe refusé par vps-prod.",
        ),
        (
            vps_form(),
            TrialFailure::Refused(Refusal::NoEncryption),
            "Ce serveur ne propose pas le chiffrement.",
        ),
        (
            vps_form(),
            TrialFailure::Refused(Refusal::FilesNotEncrypted),
            "Ce serveur chiffre la connexion, mais refuse de chiffrer les fichiers : Hold ne s'est pas connecté.",
        ),
        (
            fresh,
            TrialFailure::Refused(Refusal::UnknownHost {
                host: "vps-prod.exemple.fr".into(),
                key: "ED25519 SHA256:k3J0".into(),
                known_hosts: r"C:\Users\moi\.ssh\known_hosts".into(),
            }),
            "Première connexion à vps-prod : ouvrez-la dans le volet pour vérifier son empreinte.",
        ),
        // (a certificate never trusted, then one that replaces a trusted one: acceptance 1.7)
        (
            vps_form(),
            TrialFailure::Refused(Refusal::Certificate(Box::new(cert(false)))),
            "Première connexion à vps-prod : ouvrez-la dans le volet pour vérifier son certificat.",
        ),
        (
            vps_form(),
            TrialFailure::Refused(Refusal::Certificate(Box::new(cert(true)))),
            "Le certificat de vps-prod a changé : Hold ne s'est pas connecté.",
        ),
        (
            vps_form(),
            TrialFailure::List(ListError::NotFound),
            "Ce dossier n'existe plus : sftp://vps-prod/var/www",
        ),
    ];
    for (form, failure, said) in cases {
        let (mut core, _) = core();
        let attempt = core.connection_test(form, None).test[0].attempt;
        core.on_connection_test(attempt, Err::<Duration, _>(failure));
        let t = trial(&core);
        assert!(t.failed, "{said}");
        assert_eq!(t.line.unwrap().text(), said);
    }
}

#[test]
fn a_test_of_a_new_connection_says_to_create_it_before_opening_it() {
    // « Ouvrir dans le volet » is greyed until « Créer »: the line says that step first
    let cases = [
        (
            Refusal::UnknownHost {
                host: "vps-prod.exemple.fr".into(),
                key: "ED25519 SHA256:k3J0".into(),
                known_hosts: r"C:\Users\moi\.ssh\known_hosts".into(),
            },
            "Première connexion à vps-prod : créez-la, puis ouvrez-la dans le volet pour vérifier son empreinte.",
        ),
        (
            Refusal::Certificate(Box::new(cert(false))),
            "Première connexion à vps-prod : créez-la, puis ouvrez-la dans le volet pour vérifier son certificat.",
        ),
    ];
    for (refusal, said) in cases {
        let (mut core, _) = core();
        let attempt = core.connection_test_new(vps_form(), None).test[0].attempt;
        core.on_connection_test(attempt, Err::<Duration, _>(TrialFailure::Refused(refusal)));
        assert_eq!(trial(&core).line.unwrap().text(), said);
    }
}

#[test]
fn a_test_of_a_form_changed_to_another_server_keeps_the_saved_secret() {
    // the form of vps-prod (saved, its password kept), its host changed and not applied:
    // « Tester » gives it no secret, and erases none (review-qa, M1)
    let (mut core, _store) = core();
    let mut form = vps_form();
    if let ConnectionSettings::Sftp { host, .. } = &mut form.settings {
        *host = "autre.exemple.fr".into();
    }
    let fx = core.connection_test(form, None);
    assert!(fx.test[0].secret.is_none(), "no secret for another server");
    core.connection_test_clear();
    // the form closed without applying: vps-prod opens with its password, as before
    let fx = go(&mut core, www("/var/www"));
    let kept = fx.connect[0].secret.as_ref().map(Secret::expose);
    assert_eq!(kept, Some(PASSWORD), "« Tester » erased the saved password");
    // and the form as saved is tried with it
    let fx = core.connection_test(vps_form(), None);
    assert_eq!(
        fx.test[0].secret.as_ref().map(Secret::expose),
        Some(PASSWORD)
    );
}

#[test]
fn a_new_connection_s_test_never_gets_a_saved_one_s_secret() {
    // a new connection's draft has the book's next identifier, perhaps vps-prod's, on the same
    // server: only what is typed is tried (review-qa m-a)
    let (mut core, _store) = core();
    let fx = core.connection_test_new(vps_form(), None);
    assert!(
        fx.test[0].secret.is_none(),
        "vps-prod's password given to a new one"
    );
    let fx = core.connection_test_new(vps_form(), Some(Secret::new("tapé")));
    assert_eq!(fx.test[0].secret.as_ref().map(Secret::expose), Some("tapé"));
}

#[test]
fn a_secret_typed_for_a_test_never_reaches_the_snapshot() {
    let (mut core, _) = core();
    let typed = "typed-in-the-form-7Xq";
    let fx = core.connection_test(vps_form(), Some(Secret::new(typed)));
    assert_eq!(fx.test[0].secret.as_ref().map(Secret::expose), Some(typed));
    let attempt = fx.test[0].attempt;
    core.on_connection_test(
        attempt,
        Err::<Duration, _>(TrialFailure::Refused(Refusal::SecretRefused)),
    );
    let shown = serde_json::to_string(&core.snapshot()).unwrap();
    assert!(!shown.contains(typed) && !shown.contains(PASSWORD));
}

/// vps-prod's `/var/www/css`, listed with `names`, the cursor on `name`.
fn on_vps_file(core: &mut Core, names: &[&str], name: &str) {
    let attempt = go(core, www("/var/www")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    let fx = go(core, www("/var/www/css"));
    let entries = names.iter().map(|n| file(n, 6)).collect();
    Feed::of(&fx).batch(core, entries, true);
    let (p, t) = core.active();
    // (a server's folder has its `..` row only when it has one)
    let up = u32::from(core.tab(p, t).up());
    let row = names.iter().position(|n| *n == name).unwrap() as u32 + up;
    core.tab_mut(p, t).cursor.row = row;
}

#[test]
fn enter_on_a_file_of_a_server_receives_it_then_opens_the_copy() {
    let (mut core, _) = core();
    on_vps_file(&mut core, &["index.html", "site.css"], "site.css");
    let fx = core.act(crate::keymap::Action::Open, 10, 1);
    assert!(fx.open.is_empty(), "nothing opens before it is received");
    let job = &fx.ops[0];
    assert_eq!(
        job.work,
        crate::ops::Work::Receive {
            file: www("/var/www/css/site.css"),
            size: 6
        }
    );
    // « Recevoir site.css pour l'ouvrir »
    assert_eq!(
        crate::ops::messages::title(&job.work),
        "Recevoir site.css pour l'ouvrir"
    );
    let id = job.id;
    let lanes = crate::ops::queue::Lanes {
        connections: vec![C1],
        ..Default::default()
    };
    core.on_op_lanes(id, lanes);
    let copy = PathBuf::from(r"C:\Temp\Hold\1-2\1\site.css");
    let fx = core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(copy.clone()),
            ..Default::default()
        },
    );
    assert_eq!(fx.open.len(), 1);
    assert_eq!(fx.open[0].path, copy);
    assert_eq!(fx.open[0].name, "site.css");
    assert!(fx.open[0].from_archive, "a read-only temporary copy");
    // (nothing to undo: it changed nothing of the person's)
    assert!(!core.snapshot().ops.can_undo);
}

#[test]
fn enter_on_a_program_of_a_server_receives_nothing_and_says_why() {
    let (mut core, _) = core();
    on_vps_file(&mut core, &["deploy.bat", "setup.exe"], "setup.exe");
    let fx = core.act(crate::keymap::Action::Open, 10, 1);
    assert!(fx.ops.is_empty() && fx.open.is_empty(), "{fx:?}");
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            "Ce programme est sur vps-prod : copiez-le d'abord dans un dossier local pour le lancer."
        )
    );
}

/// F4 on `site.css` of vps-prod, received in an edition: its folder and copy.
fn f4_received(core: &mut Core) -> (PathBuf, crate::ops::OpId) {
    on_vps_file(core, &["index.html", "site.css"], "site.css");
    let fx = core.act(crate::keymap::Action::Edit, 10, 1);
    assert!(fx.edit.is_empty(), "nothing opens before it is received");
    let job = &fx.ops[0];
    assert_eq!(
        job.work,
        crate::ops::Work::ReceiveToEdit {
            file: www("/var/www/css/site.css"),
            size: 6
        }
    );
    assert_eq!(
        crate::ops::messages::title(&job.work),
        "Recevoir site.css pour le modifier"
    );
    let id = job.id;
    let lanes = crate::ops::queue::Lanes {
        connections: vec![C1],
        ..Default::default()
    };
    core.on_op_lanes(id, lanes);
    let dir = PathBuf::from(r"C:\Users\a\AppData\Local\dev.hold.app\Édition\1-2-0");
    (dir, id)
}

fn send_done(core: &mut Core, id: crate::ops::OpId, end: crate::ops::SendBackEnd) -> Effects {
    core.on_op_done(
        id,
        crate::ops::Outcome {
            send_back: Some(end),
            ..Default::default()
        },
    )
}

/// The send back the effects start: its number.
fn sent(core: &mut Core, fx: &Effects) -> crate::ops::OpId {
    let job = fx.ops.first().expect("a send back");
    assert!(
        matches!(job.work, crate::ops::Work::SendBack { .. }),
        "{:?}",
        job.work
    );
    let lanes = crate::ops::queue::Lanes {
        connections: vec![C1],
        ..Default::default()
    };
    core.on_op_lanes(job.id, lanes);
    job.id
}

#[test]
fn f4_on_a_file_of_a_server_receives_it_opens_the_copy_and_watches_it() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    let copy = dir.join("site.css");
    let fx = core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(copy.clone()),
            ..Default::default()
        },
    );
    assert_eq!(fx.edit.len(), 1);
    assert_eq!(fx.edit[0].path, copy);
    assert_eq!(fx.watch_editions, vec![copy]);
    assert!(fx.open.is_empty());
    assert!(!core.snapshot().ops.can_undo);
    assert_eq!(core.editions_open().len(), 1);
}

#[test]
fn each_save_sends_the_copy_back_one_at_a_time_and_a_save_during_a_send_goes_after() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let first = sent(&mut core, &fx);
    assert_eq!(
        fx.ops[0].work,
        crate::ops::Work::SendBack {
            edition: dir.clone(),
            file: www("/var/www/css/site.css"),
        }
    );
    assert_eq!(
        crate::ops::messages::title(&fx.ops[0].work),
        "Renvoyer site.css"
    );
    // (saved twice more during the send: one send after it, of the last state)
    assert!(core.on_edition_saved(&dir).ops.is_empty());
    assert!(core.on_edition_saved(&dir).ops.is_empty());
    let to = crate::ops::SendBackEnd::Sent {
        to: www("/var/www/css/site.css"),
    };
    let fx = send_done(&mut core, first, to);
    let second = sent(&mut core, &fx);
    assert_ne!(first, second);
    let fx = send_done(&mut core, second, crate::ops::SendBackEnd::Nothing);
    assert!(fx.ops.is_empty(), "nothing saved meanwhile: no third send");
    // (an edition this Hold does not know is left alone)
    assert!(
        core.on_edition_saved(&PathBuf::from(r"C:\x"))
            .ops
            .is_empty()
    );
}

/// review-qa M1: a send back is « Not undone ». Its outcome names what it copied to the server,
/// and Ctrl Z must not turn that into deleting the server's file just sent.
#[test]
fn a_send_back_done_is_not_undone() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let first = sent(&mut core, &fx);
    let to = www("/var/www/css/site.css");
    core.on_op_done(
        first,
        crate::ops::Outcome {
            send_back: Some(crate::ops::SendBackEnd::Sent { to: to.clone() }),
            done: vec![crate::ops::Done::Copied {
                from: dir.join("site.css"),
                to,
                made: None,
            }],
            ..Default::default()
        },
    );
    assert!(!core.snapshot().ops.can_undo);
    assert!(core.act(crate::keymap::Action::Undo, 10, 1).ops.is_empty());
}

#[test]
fn keep_both_moves_where_the_next_saves_go() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let first = sent(&mut core, &fx);
    let both = www("/var/www/css/site (2).css");
    send_done(
        &mut core,
        first,
        crate::ops::SendBackEnd::Sent { to: both.clone() },
    );
    let fx = core.on_edition_saved(&dir);
    assert!(
        matches!(&fx.ops[0].work, crate::ops::Work::SendBack { file, .. } if *file == both),
        "{:?}",
        fx.ops[0].work
    );
}

#[test]
fn a_send_back_that_asks_shows_its_question_and_annuler_ends_it_not_sent() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let op = sent(&mut core, &fx);
    core.on_op_send_back(op, crate::ops::SendBackQuestion::Changed, "site (2).css");
    let question = core.snapshot().ops.question.expect("the question");
    assert_eq!(
        question,
        crate::ops::view::QuestionView::SendBack {
            op,
            why: crate::ops::SendBackQuestion::Changed,
            title: "Renvoyer site.css → vps-prod".into(),
            text: "site.css a changé sur vps-prod depuis que vous l'avez ouvert.".into(),
            note: None,
            replace: "Remplacer quand même".into(),
            free_name: "site (2).css".into(),
        }
    );
    let fx = core.answer_send_back(op, None);
    assert_eq!(fx.op_answers, vec![(op, OpAnswer::SendBack(None))]);
    assert!(core.snapshot().ops.question.is_none());
}

#[test]
fn the_question_when_hold_cannot_know_says_why_in_a_second_line() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let op = sent(&mut core, &fx);
    core.on_op_send_back(op, crate::ops::SendBackQuestion::CannotKnow, "site (2).css");
    let Some(crate::ops::view::QuestionView::SendBack {
        text,
        note,
        replace,
        ..
    }) = core.snapshot().ops.question
    else {
        panic!("the question");
    };
    assert_eq!(
        text,
        "Hold ne peut pas savoir si site.css a changé sur vps-prod."
    );
    assert_eq!(
        note.as_deref(),
        Some(
            "Le fichier fait plus de 16 Mo et vps-prod n'en donne pas d'empreinte : Hold le demande à chaque renvoi."
        )
    );
    assert_eq!(replace, "Remplacer");
    let fx = core.answer_send_back(op, Some(SendBackChoice::KeepBoth));
    assert_eq!(
        fx.op_answers,
        vec![(op, OpAnswer::SendBack(Some(crate::ops::Resolve::KeepBoth)))]
    );
}

/// vps-prod's applied fields, with another host (`touch`) and the name `name`.
fn vps_changed(core: &Core, name: &str, touch: bool) -> Connection {
    let mut draft = core.connection(C1).unwrap().clone();
    draft.name = name.into();
    if touch && let ConnectionSettings::Sftp { host, .. } = &mut draft.settings {
        *host = "vps-neuf.exemple.fr".into();
    }
    draft
}

fn host_of(connection: &Connection) -> String {
    let ConnectionSettings::Sftp { host, .. } = &connection.settings else {
        panic!("sftp")
    };
    host.clone()
}

#[test]
fn applying_to_an_open_connection_keeps_its_session_on_the_old_settings() {
    let (mut core, _) = core();
    on_vps(&mut core);
    let draft = vps_changed(&core, "vps-main", true);
    assert_eq!(
        core.connection_apply(C1, draft).unwrap(),
        "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion."
    );
    // the name changes at once, everywhere, the session's too
    assert_eq!(session(&core).name, "vps-main");
    assert_eq!(core.session_state(C1), Some(&SessionState::Open));
    // the drives' window says « connectée · anciens réglages »
    assert!(session(&core).old_settings);
    // « Reconnecter » goes on with the old host; once disconnected, the new one
    let fx = core.remote_reconnect(C1);
    assert_eq!(host_of(&fx.connect[0].connection), "vps-prod.exemple.fr");
    core.on_remote_open(C1, fx.connect[0].attempt, Ok(()));
    assert!(session(&core).old_settings);
    core.remote_disconnect();
    let fx = go(&mut core, www("/var/www"));
    assert_eq!(host_of(&fx.connect[0].connection), "vps-neuf.exemple.fr");
    assert!(!session(&core).old_settings);
}

#[test]
fn applying_a_new_name_only_to_an_open_connection_just_says_applied() {
    let (mut core, _) = core();
    on_vps(&mut core);
    let draft = vps_changed(&core, "vps-main", false);
    assert_eq!(core.connection_apply(C1, draft).unwrap(), "Appliqué.");
    assert_eq!(session(&core).name, "vps-main");
    assert!(!session(&core).old_settings);
}

#[test]
fn applying_to_a_connection_with_a_copy_under_way_counts_it() {
    let (mut core, _) = core();
    copy_through_vps(&mut core);
    on_vps(&mut core);
    let draft = vps_changed(&core, "vps-prod", true);
    assert_eq!(
        core.connection_apply(C1, draft).unwrap(),
        "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion · 1 copie en cours continue."
    );
}

#[test]
fn applying_to_a_closed_connection_just_says_applied() {
    let (mut core, _) = core();
    let draft = vps_changed(&core, "vps-prod", true);
    assert_eq!(core.connection_apply(C1, draft).unwrap(), "Appliqué.");
}

/// The pane of a tab that waits for its session says « Connexion à vps-prod… », the address
/// and the step, as the drives' window does; nothing once it is open.
#[test]
fn a_tab_waiting_for_its_session_shows_it_connecting() {
    let (mut core, _) = core();
    let fx = go(&mut core, www("/var/www"));
    let attempt = fx.connect[0].attempt;
    let step = "Authentification par mot de passe";
    core.on_remote_step(C1, attempt, step);
    let connecting = tab_view(&core).connecting.expect("connecting");
    let s = session(&core);
    assert_eq!(Some(connecting.title), s.title);
    assert_eq!(Some(connecting.target), s.target);
    assert_eq!(connecting.step.as_deref(), Some(step));
    assert_eq!(connecting.connection, Some(C1));
    core.on_remote_open(C1, attempt, Ok(()));
    assert_eq!(tab_view(&core).connecting, None);
}

/// 27/12/2026 10:00 UTC (the tests' time zone), when the start found the editions.
const FOUND_MS: i64 = 1_798_365_600_000;

/// An edition of nginx.conf on vps-prod, kept, its copy changed at `changed` (ms).
fn kept_edition(dir: &str, changed: u64, maybe_sent: bool) -> crate::state::UnsentFound {
    crate::state::UnsentFound {
        dir: PathBuf::from(dir),
        edition: Some(crate::state::UnsentEdition {
            connection: C1,
            remote: "/etc/nginx/nginx.conf".into(),
            copy: "nginx.conf".into(),
            maybe_sent,
        }),
        files: vec![("nginx.conf".into(), Some(changed))],
        bin: true,
    }
}

fn kept_orphan(dir: &str, files: usize) -> crate::state::UnsentFound {
    crate::state::UnsentFound {
        dir: PathBuf::from(dir),
        edition: None,
        files: (0..files)
            .map(|i| {
                (
                    format!("f{i}.txt"),
                    Some(1_798_196_280_000 + i as u64 * 60_000),
                )
            })
            .collect(),
        bin: true,
    }
}

const ED1: &str = r"C:\Users\a\AppData\Local\dev.hold.app\Édition\1";
const ED2: &str = r"C:\Users\a\AppData\Local\dev.hold.app\Édition\2";
const ED3: &str = r"C:\Users\a\AppData\Local\dev.hold.app\Édition\3";

/// PR 8b2: at the start, the editions kept come one window at a time, those with a journal
/// first, the oldest change first, then the folders without one; the title counts them.
#[test]
fn the_unsent_window_shows_the_kept_editions_one_at_a_time_with_their_counter() {
    let (mut core, _) = core();
    let earlier = (FOUND_MS - 3_600_000) as u64;
    core.on_unsent(
        vec![
            kept_orphan(ED3, 7),
            kept_edition(ED2, earlier + 60_000, false),
            kept_edition(ED1, earlier, true),
        ],
        FOUND_MS,
    );
    let s = core.snapshot();
    assert!(s.unsent_shown);
    assert_eq!(
        s.unsent_title.as_deref(),
        Some("Modifications non renvoyées (1 sur 3)")
    );
    let ids: Vec<String> = s
        .unsent
        .iter()
        .map(|u| match u {
            crate::state::UnsentView::Edition { id, copy, .. } => format!("{id} {copy}"),
            crate::state::UnsentView::Orphan { id, folder, .. } => format!("{id} {folder}"),
        })
        .collect();
    assert_eq!(
        ids,
        [
            format!(r"u1 {ED1}\nginx.conf"),
            format!(r"u2 {ED2}\nginx.conf"),
            format!("u3 {ED3}"),
        ]
    );
    let crate::state::UnsentView::Edition {
        file,
        modified,
        to,
        maybe_sent,
        text,
        ..
    } = &s.unsent[0]
    else {
        panic!("{:?}", s.unsent[0]);
    };
    assert_eq!(file, "nginx.conf");
    assert_eq!(modified, "09:00", "today: its hour only");
    assert_eq!(to, "sftp://vps-prod/etc/nginx/nginx.conf");
    assert!(maybe_sent);
    assert_eq!(
        text,
        "Hold s'est fermé avant de renvoyer ce fichier modifié. Rien n'a été effacé. Le renvoi a peut-être eu lieu : Hold compare avec le serveur avant de renvoyer."
    );
    let crate::state::UnsentView::Orphan { files, more, .. } = &s.unsent[2] else {
        panic!("{:?}", s.unsent[2]);
    };
    assert_eq!(files.len(), 5);
    assert_eq!(files[0], "f6.txt · modifié le 25/12/2026 à 11:04");
    assert_eq!(more.as_deref(), Some("et 2 autres fichiers"));
    // « Garder pour plus tard »: the next one; the cross: all the next ones
    core.unsent_later("u1");
    let s = core.snapshot();
    assert_eq!(s.unsent_current.as_deref(), Some("u2"));
    assert_eq!(
        s.unsent_title.as_deref(),
        Some("Modifications non renvoyées (2 sur 3)")
    );
    core.unsent_later("u2");
    assert_eq!(
        core.snapshot().unsent_title.as_deref(),
        Some("Copie d'édition sans journal (3 sur 3)")
    );
    core.unsent_later_all();
    let s = core.snapshot();
    assert!(!s.unsent_shown && s.unsent_title.is_none());
    assert_eq!(s.unsent.len(), 3, "the Settings section still lists them");
}

/// « Abandonner… » only asks; « Annuler » goes back to the window, « Abandonner » gives the
/// folder to the engine (to the recycle bin) and shows the next one.
#[test]
fn abandoning_an_unsent_edition_asks_first_then_bins_it() {
    let (mut core, _) = core();
    core.on_unsent(
        vec![
            kept_edition(ED1, (FOUND_MS - 60_000) as u64, false),
            kept_orphan(ED3, 2),
        ],
        FOUND_MS,
    );
    let fx = core.unsent_abandon("u1");
    assert!(fx.ops.is_empty());
    assert_eq!(
        core.snapshot().ops.question,
        Some(crate::ops::view::QuestionView::UnsentAbandon {
            id: "u1".into(),
            title: "Abandonner les modifications de nginx.conf ?".into(),
            text: "La copie modifiée va à la corbeille ; sftp://vps-prod/etc/nginx/nginx.conf ne change pas.".into(),
            mono: Some("sftp://vps-prod/etc/nginx/nginx.conf".into()),
            confirm: "Abandonner".into(),
        })
    );
    let fx = core.answer_unsent_abandon("u1", false);
    assert!(fx.ops.is_empty());
    assert_eq!(core.snapshot().ops.question, None);
    assert_eq!(core.snapshot().unsent_current.as_deref(), Some("u1"));
    core.unsent_abandon("u1");
    let fx = core.answer_unsent_abandon("u1", true);
    let crate::ops::Work::Recycle { sources } = &fx.ops[0].work else {
        panic!("{:?}", fx.ops[0].work);
    };
    assert_eq!(sources[0].path, PathBuf::from(ED1));
    assert!(sources[0].is_dir);
    let s = core.snapshot();
    assert_eq!(s.unsent.len(), 1);
    assert_eq!(s.unsent_current.as_deref(), Some("u2"));
    assert_eq!(
        s.unsent_title.as_deref(),
        Some("Copie d'édition sans journal (2 sur 2)")
    );
    core.unsent_abandon("u2");
    let Some(crate::ops::view::QuestionView::UnsentAbandon {
        title,
        text,
        confirm,
        ..
    }) = core.snapshot().ops.question
    else {
        panic!("the folder's confirmation");
    };
    assert_eq!(
        (title.as_str(), text.as_str(), confirm.as_str()),
        (
            "Supprimer ce dossier d'édition ?",
            "Ses 2 fichiers vont à la corbeille.",
            "Supprimer"
        )
    );
}

/// « Renvoyer… » sends through the 8b1's check; sent, the edition leaves the list and its
/// folder goes to the engine to be removed if settled. Not sent, it stays.
#[test]
fn sending_an_unsent_edition_back_removes_it_once_sent() {
    let (mut core, _) = core();
    core.on_unsent(
        vec![
            kept_edition(ED1, (FOUND_MS - 60_000) as u64, false),
            kept_edition(ED2, (FOUND_MS - 30_000) as u64, false),
        ],
        FOUND_MS,
    );
    let fx = core.unsent_send("u1");
    let first = sent(&mut core, &fx);
    assert_eq!(
        fx.ops[0].work,
        crate::ops::Work::SendBack {
            edition: PathBuf::from(ED1),
            file: www("/etc/nginx/nginx.conf"),
        }
    );
    assert_eq!(core.snapshot().unsent_current.as_deref(), Some("u2"));
    let fx = send_done(&mut core, first, crate::ops::SendBackEnd::Declined);
    assert!(fx.unsent_settle.is_empty());
    assert_eq!(core.snapshot().unsent.len(), 2, "not sent: it stays");
    let fx = core.unsent_send("u1");
    let again = sent(&mut core, &fx);
    let to = crate::ops::SendBackEnd::Sent {
        to: www("/etc/nginx/nginx.conf"),
    };
    let fx = send_done(&mut core, again, to);
    assert_eq!(fx.unsent_settle, vec![PathBuf::from(ED1)]);
    assert_eq!(core.snapshot().unsent.len(), 1);
}

/// Whether the snapshot says « Renvoyer… » is sending item `i` of `unsent`.
fn unsent_sending(core: &Core, i: usize) -> bool {
    match &core.snapshot().unsent[i] {
        crate::state::UnsentView::Edition { sending, .. } => *sending,
        other => panic!("{other:?}"),
    }
}

/// While « Renvoyer… » sends an edition (started from the window or the section), it cannot be
/// abandoned: its folder is being read and its journal written. The snapshot says it is going
/// (review M1).
#[test]
fn an_unsent_edition_being_sent_cannot_be_abandoned() {
    let (mut core, _) = core();
    core.on_unsent(
        vec![
            kept_edition(ED1, (FOUND_MS - 60_000) as u64, false),
            kept_edition(ED2, (FOUND_MS - 30_000) as u64, false),
        ],
        FOUND_MS,
    );
    // asked before the send started, confirmed during it: nothing goes to the bin
    core.unsent_abandon("u1");
    let fx = core.unsent_send("u1");
    let op = sent(&mut core, &fx);
    assert!(unsent_sending(&core, 0));
    assert!(!unsent_sending(&core, 1));
    let fx = core.answer_unsent_abandon("u1", true);
    assert!(fx.ops.is_empty(), "{:?}", fx.ops);
    assert_eq!(core.snapshot().unsent.len(), 2);
    // asked during it: no question
    core.unsent_abandon("u1");
    assert_eq!(core.snapshot().ops.question, None);
    // not sent: it can be abandoned again
    send_done(&mut core, op, crate::ops::SendBackEnd::Declined);
    assert!(!unsent_sending(&core, 0));
    core.unsent_abandon("u1");
    assert!(core.snapshot().ops.question.is_some());
}

/// An item that leaves the list elsewhere than in the window (abandoned or sent from the
/// section) leaves the window too: it never comes back on an item that no longer exists
/// (review M2).
#[test]
fn the_unsent_window_skips_the_items_gone_from_the_list() {
    let (mut core, _) = core();
    core.on_unsent(
        vec![
            kept_edition(ED1, (FOUND_MS - 90_000) as u64, false),
            kept_edition(ED2, (FOUND_MS - 60_000) as u64, false),
            kept_edition(ED3, (FOUND_MS - 30_000) as u64, false),
        ],
        FOUND_MS,
    );
    // u2 abandoned from the section while the window shows u1
    core.unsent_abandon("u2");
    core.answer_unsent_abandon("u2", true);
    let s = core.snapshot();
    assert_eq!(s.unsent_current.as_deref(), Some("u1"));
    assert_eq!(
        s.unsent_title.as_deref(),
        Some("Modifications non renvoyées (1 sur 2)")
    );
    core.unsent_later("u1");
    assert_eq!(core.snapshot().unsent_current.as_deref(), Some("u3"));
    // u1, already past, sent from the section: the window still shows u3
    let fx = core.unsent_send("u1");
    let op = sent(&mut core, &fx);
    let to = crate::ops::SendBackEnd::Sent {
        to: www("/etc/nginx/nginx.conf"),
    };
    send_done(&mut core, op, to);
    let s = core.snapshot();
    assert_eq!(s.unsent_current.as_deref(), Some("u3"));
    assert_eq!(
        s.unsent_title.as_deref(),
        Some("Modifications non renvoyées (2 sur 2)")
    );
    // the last one abandoned from the section: the window closes
    core.unsent_abandon("u3");
    core.answer_unsent_abandon("u3", true);
    let s = core.snapshot();
    assert!(!s.unsent_shown && s.unsent_current.is_none());
}

/// The editions come in the order of the change they show, their copy's, even when their
/// folder holds a newer file of its own (review d1).
#[test]
fn the_unsent_editions_are_in_the_order_of_their_copy_s_change() {
    let (mut core, _) = core();
    let mut first = kept_edition(ED1, (FOUND_MS - 90_000) as u64, false);
    first
        .files
        .push(("notes.txt".into(), Some((FOUND_MS - 10_000) as u64)));
    core.on_unsent(
        vec![kept_edition(ED2, (FOUND_MS - 60_000) as u64, false), first],
        FOUND_MS,
    );
    let dirs: Vec<String> = (core.snapshot().unsent.iter())
        .map(|u| match u {
            crate::state::UnsentView::Edition { copy, .. } => copy.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        dirs,
        vec![format!(r"{ED1}\nginx.conf"), format!(r"{ED2}\nginx.conf")]
    );
}

/// A folder whose disk has no recycle bin is deleted for good, and the confirmation says so
/// (review d2).
#[test]
fn abandoning_an_unsent_edition_without_a_bin_deletes_it_for_good() {
    let (mut core, _) = core();
    let mut kept = kept_edition(ED1, (FOUND_MS - 60_000) as u64, false);
    kept.bin = false;
    core.on_unsent(vec![kept], FOUND_MS);
    core.unsent_abandon("u1");
    let Some(crate::ops::view::QuestionView::UnsentAbandon { text, .. }) =
        core.snapshot().ops.question
    else {
        panic!("the confirmation");
    };
    assert_eq!(
        text,
        "La copie modifiée est supprimée définitivement ; sftp://vps-prod/etc/nginx/nginx.conf ne change pas."
    );
    let fx = core.answer_unsent_abandon("u1", true);
    let crate::ops::Work::Delete { sources, seen } = &fx.ops[0].work else {
        panic!("{:?}", fx.ops[0].work);
    };
    assert_eq!(sources[0].path, PathBuf::from(ED1));
    assert!(seen.is_empty());
    assert!(core.snapshot().unsent.is_empty());
}

/// An edition whose connection was deleted, or whose copy is gone from its folder, says so in
/// the snapshot (design-ux, non-renvoyes-etats); neither is sent.
#[test]
fn an_unsent_edition_says_when_its_connection_or_its_copy_is_gone() {
    let (mut core, _) = core();
    let mut gone = kept_edition(ED1, (FOUND_MS - 90_000) as u64, false);
    gone.edition.as_mut().unwrap().connection = crate::remote::ConnectionId::Saved(99);
    let mut missing = kept_edition(ED2, (FOUND_MS - 60_000) as u64, false);
    missing.files.clear();
    core.on_unsent(
        vec![
            gone,
            missing,
            kept_edition(ED3, (FOUND_MS - 30_000) as u64, false),
        ],
        FOUND_MS,
    );
    let states: Vec<(String, bool, bool)> = (core.snapshot().unsent.iter())
        .map(|u| match u {
            crate::state::UnsentView::Edition {
                id,
                connection_gone,
                copy_missing,
                ..
            } => (id.clone(), *connection_gone, *copy_missing),
            other => panic!("{other:?}"),
        })
        .collect();
    let mut states = states;
    states.sort();
    assert_eq!(
        states,
        vec![
            ("u1".to_string(), false, true),
            ("u2".to_string(), true, false),
            ("u3".to_string(), false, false),
        ]
    );
    for id in ["u1", "u2"] {
        assert!(core.unsent_send(id).ops.is_empty(), "{id}");
    }
    assert!(!core.unsent_send("u3").ops.is_empty());
}

/// The other pane on vps-prod's /var/www/css (its session open), the active one back on
/// `D:\Projets` with its cursor on a.txt.
fn local_beside_vps(core: &mut Core) {
    use crate::keymap::Action;
    // (the state starts with one pane: the second one shown, made active)
    core.act(Action::TwoPanes, 10, 1);
    if core.active().0 == 0 {
        core.act(Action::OtherPane, 10, 1);
    }
    assert_eq!(core.active().0, 1, "the right pane");
    let attempt = go(core, www("/var/www/css")).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(core.active().0, 0, "back on the left pane");
    let (p, t) = core.active();
    let up = u32::from(core.tab(p, t).up());
    core.tab_mut(p, t).cursor.row = up + 1; // (a.txt, after berth)
}

/// F5 and F6 toward a pane on a server: the window proposes the folder's address, and
/// that address, sent back as it is, copies or moves there (spec, F5 « la destination écrite en
/// adresse »; it proposed the server's inner path, which it then refused as a name).
#[test]
fn f5_and_f6_toward_a_server_s_pane_propose_its_address_and_copy_there() {
    use crate::keymap::Action;
    use crate::ops::{Mode, OnConflict, Work};
    for (action, want) in [
        (Action::CopyToOther, Mode::Copy),
        (Action::MoveToOther, Mode::Move),
    ] {
        let (mut core, _) = core();
        local_beside_vps(&mut core);
        core.act(action, 10, 1);
        let proposed = core.snapshot().dialog.unwrap().field.unwrap().value;
        assert_eq!(proposed, "sftp://vps-prod/var/www/css/");
        let fx = core.dialog_submit(&proposed, OnConflict::Ask, false, core.dialog_shown());
        assert_eq!(core.snapshot().dialog.and_then(|d| d.refusal), None);
        let Some(Work::Transfer {
            mode,
            sources,
            dest,
            ..
        }) = fx.ops.first().map(|j| j.work.clone())
        else {
            panic!("a copy or a move: {:?}", fx.ops);
        };
        assert_eq!((mode, dest), (want, www("/var/www/css")));
        assert_eq!(sources[0].name, "a.txt");
    }
}

/// A server's inner path, typed or pasted, is read as the address is.
#[test]
fn a_server_s_inner_path_is_a_destination_too() {
    use crate::keymap::Action;
    use crate::ops::{OnConflict, Work};
    let (mut core, _) = core();
    local_beside_vps(&mut core);
    core.act(Action::CopyToOther, 10, 1);
    let inner = format!("{}\\", www("/var/www/css").to_str().unwrap());
    let fx = core.dialog_submit(&inner, OnConflict::Ask, false, core.dialog_shown());
    assert!(
        matches!(&fx.ops[0].work, Work::Transfer { dest, .. } if *dest == www("/var/www/css")),
        "{:?}",
        fx.ops
    );
}

/// A destination on a server no pane has open is refused under the field, the window staying
/// open: a copy needs its session (pilot-lead and design-ux, 2026-12-28).
#[test]
fn a_destination_on_a_server_not_open_says_to_open_it_first() {
    use crate::keymap::Action;
    use crate::ops::OnConflict;
    let (mut core, _) = core();
    let (p, t) = core.active();
    let up = u32::from(core.tab(p, t).up());
    core.tab_mut(p, t).cursor.row = up + 1;
    core.act(Action::CopyToOther, 10, 1);
    let refusal = |core: &mut Core, typed: &str| {
        let fx = core.dialog_submit(typed, OnConflict::Ask, false, core.dialog_shown());
        assert!(fx.ops.is_empty(), "nothing started");
        core.snapshot().dialog.and_then(|d| d.refusal)
    };
    assert_eq!(
        refusal(&mut core, "sftp://vps-prod/var/www/").as_deref(),
        Some("Ouvrez d'abord vps-prod dans un volet pour y copier.")
    );
    assert_eq!(
        refusal(&mut core, "sftp://srv2.exemple.lan/var/www/").as_deref(),
        Some("Ouvrez d'abord sftp://srv2.exemple.lan dans un volet pour y copier.")
    );
    // F6 says its own verb
    core.dialog_cancel(core.dialog_shown());
    core.act(Action::MoveToOther, 10, 1);
    assert_eq!(
        refusal(&mut core, "sftp://vps-prod/").as_deref(),
        Some("Ouvrez d'abord vps-prod dans un volet pour y déplacer.")
    );
}

/// An address several saved connections answer: the one open in a pane takes the copy; none
/// open, the window names them (design-ux, 2026-12-28).
#[test]
fn an_address_of_several_connections_takes_the_one_open() {
    use crate::keymap::Action;
    use crate::ops::{OnConflict, Work};
    let (mut core, _) = core();
    let mut twin = vps();
    twin.name = "vps-preprod".into();
    core.connection_create(twin, None).unwrap();
    // (the address of both: host, port and user)
    let typed = "sftp://deploy@vps-prod.exemple.fr/var/www/";
    let (p, t) = core.active();
    let up = u32::from(core.tab(p, t).up());
    core.tab_mut(p, t).cursor.row = up + 1;
    core.act(Action::CopyToOther, 10, 1);
    let fx = core.dialog_submit(typed, OnConflict::Ask, false, core.dialog_shown());
    assert!(fx.ops.is_empty());
    assert_eq!(
        core.snapshot().dialog.and_then(|d| d.refusal).as_deref(),
        Some(
            "vps-prod et vps-preprod répondent à cette adresse : ouvrez celle que vous voulez \
             dans un volet, puis copiez."
        )
    );
    core.dialog_cancel(core.dialog_shown());
    // vps-prod open beside: it is the one
    local_beside_vps(&mut core);
    core.act(Action::CopyToOther, 10, 1);
    let fx = core.dialog_submit(typed, OnConflict::Ask, false, core.dialog_shown());
    assert!(
        matches!(&fx.ops[0].work, Work::Transfer { dest, .. } if *dest == www("/var/www")),
        "{:?}",
        fx.ops
    );
}

/// F4 on site.css received and saved once, its send answered « Annuler »: the copy has changes
/// vps-prod does not. Its edition's folder.
fn edited_not_sent(core: &mut Core) -> PathBuf {
    let (dir, id) = f4_received(core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let op = sent(core, &fx);
    send_done(core, op, crate::ops::SendBackEnd::Declined);
    dir
}

/// The question at closing, if asked.
fn closing(core: &Core) -> Option<crate::state::CloseUnsent> {
    core.snapshot().close_unsent
}

/// Closing with a copy not sent asks first, in one window (spec l.398, maquette
/// `fermeture-non-renvoyes`): « Garder la copie », as Escape and the cross, closes, the copy kept
/// for the next launch.
#[test]
fn closing_with_a_copy_not_sent_asks_first() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    core.close_unsent_shown();
    let fx = core.act(crate::keymap::Action::Quit, 10, 1);
    assert!(!fx.quit);
    let asked = closing(&core).expect("asked");
    assert!(!asked.sending && !asked.abandon);
    let copy = &asked.copies[0];
    assert_eq!(
        (copy.file.as_str(), copy.server.as_str(), copy.text.as_str()),
        (
            "site.css",
            "vps-prod",
            "site.css modifié n'a pas été renvoyé à vps-prod."
        )
    );
    assert_eq!(copy.to, "sftp://vps-prod/var/www/css/site.css");
    assert_eq!(copy.copy, dir.join("site.css").to_string_lossy());
    assert!(!copy.modified.is_empty());
    assert!(
        !core.act(crate::keymap::Action::Quit, 10, 1).quit,
        "still asked"
    );
    let fx = core.answer_close_unsent(crate::state::CloseChoice::Keep);
    assert!(fx.quit);
    assert!(fx.ops.is_empty(), "nothing deleted, nothing sent");
    assert!(core.editions_open().iter().any(|e| e.dir == dir), "kept");
}

/// « Renvoyer » sends the copies, the window saying so with its buttons off, and Hold closes
/// once the sends are over, a failed one included: its copy comes back at the next launch
/// (owner's decision 1).
#[test]
fn closing_answered_send_sends_then_closes_even_if_a_send_fails() {
    let (mut core, _) = core();
    edited_not_sent(&mut core);
    core.close_unsent_shown();
    core.act(crate::keymap::Action::Quit, 10, 1);
    let fx = core.answer_close_unsent(crate::state::CloseChoice::Send);
    assert!(!fx.quit);
    let op = sent(&mut core, &fx);
    let asked = closing(&core).expect("shown while it sends");
    assert!(asked.sending && asked.copies[0].sending);
    assert!(
        core.snapshot().dialog.is_none(),
        "not « Des copies sont en cours »"
    );
    // answers are off meanwhile
    assert!(
        core.answer_close_unsent(crate::state::CloseChoice::Keep)
            .ops
            .is_empty()
    );
    assert!(closing(&core).is_some());
    let failed = crate::ops::Outcome {
        failed: vec![crate::ops::Failure {
            name: "site.css".into(),
            message: "vps-prod ne répond pas".into(),
            check: None,
        }],
        ..Default::default()
    };
    let fx = core.on_op_done(op, failed);
    assert!(fx.quit);
    assert!(closing(&core).is_none());
}

/// « Renvoyer » at closing, the file changed on the server meanwhile: no « a changé » question
/// over the closing window and nothing replaced; the send ends « non renvoyé », Hold closes and
/// the copy comes back at the next launch (owner's decision 1).
#[test]
fn closing_answered_send_does_not_ask_when_the_server_s_file_changed() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    core.close_unsent_shown();
    core.act(crate::keymap::Action::Quit, 10, 1);
    let fx = core.answer_close_unsent(crate::state::CloseChoice::Send);
    let op = sent(&mut core, &fx);
    let fx = core.on_op_send_back(op, crate::ops::SendBackQuestion::Changed, "site (2).css");
    assert_eq!(fx.op_answers, vec![(op, OpAnswer::SendBack(None))]);
    assert!(core.snapshot().ops.question.is_none());
    let fx = core.on_op_done(op, crate::ops::Outcome::default());
    assert!(fx.quit);
    assert!(core.editions_open().iter().any(|e| e.dir == dir), "kept");
}

/// « Renvoyer » at closing never opens a session, so never asks a password or a key to trust:
/// a send whose session is gone fails « connexion perdue », Hold closes and the copy comes
/// back at the next launch, where « Renvoyer » connects with the person there (design-ux,
/// decision 1 applied to the session's questions).
#[test]
fn closing_answered_send_asks_no_password_nor_key() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    core.close_unsent_shown();
    core.act(crate::keymap::Action::Quit, 10, 1);
    let fx = core.answer_close_unsent(crate::state::CloseChoice::Send);
    assert!(fx.connect.is_empty(), "no session opened: {:?}", fx.connect);
    let op = sent(&mut core, &fx);
    let lost = crate::ops::Outcome {
        failed: vec![crate::ops::Failure {
            name: "site.css".into(),
            message: "connexion perdue".into(),
            check: None,
        }],
        ..Default::default()
    };
    let fx = core.on_op_done(op, lost);
    assert!(fx.connect.is_empty());
    assert!(core.snapshot().ops.question.is_none());
    assert!(fx.quit);
    assert!(core.editions_open().iter().any(|e| e.dir == dir), "kept");
}

/// « Abandonner les changements… » asks for a confirmation; « Annuler » goes back to the
/// question; confirmed, the copies' folders go to the recycle bin and Hold closes once they are
/// there, not through « Des copies sont en cours » (review m1).
#[test]
fn closing_answered_abandon_confirms_then_bins_the_copies() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    core.close_unsent_shown();
    core.act(crate::keymap::Action::Quit, 10, 1);
    let fx = core.answer_close_unsent(crate::state::CloseChoice::Abandon);
    assert!(fx.ops.is_empty());
    assert!(closing(&core).unwrap().abandon);
    core.answer_close_unsent_abandon(false);
    assert!(!closing(&core).unwrap().abandon, "back to the question");
    core.answer_close_unsent(crate::state::CloseChoice::Abandon);
    let fx = core.answer_close_unsent_abandon(true);
    let crate::ops::Work::Recycle { sources } = &fx.ops[0].work else {
        panic!("{:?}", fx.ops[0].work);
    };
    assert_eq!(sources[0].path, dir);
    assert!(!fx.quit, "once binned");
    assert!(core.editions_open().is_empty());
    assert!(
        core.snapshot().dialog.is_none(),
        "{:?}",
        core.snapshot().dialog
    );
    let bin = fx.ops[0].id;
    core.on_op_lanes(bin, crate::ops::queue::Lanes::default());
    assert!(core.on_op_done(bin, crate::ops::Outcome::default()).quit);
}

/// A copy sent as it was saved is not asked about: Hold closes at once.
#[test]
fn closing_with_every_copy_sent_does_not_ask() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let op = sent(&mut core, &fx);
    let to = crate::ops::SendBackEnd::Sent {
        to: www("/var/www/css/site.css"),
    };
    send_done(&mut core, op, to);
    core.close_unsent_shown();
    assert!(core.act(crate::keymap::Action::Quit, 10, 1).quit);
}

/// Until the view says it shows the question at closing (PR 9), Hold closes as before, « Quitter »
/// and Alt F4 alike (the same action): the copy not sent stays, for « Modifications non
/// renvoyées » at the next launch.
#[test]
fn closing_without_the_view_s_question_closes_and_keeps_the_copy() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    let fx = core.act(crate::keymap::Action::Quit, 10, 1);
    assert!(fx.quit);
    assert!(fx.ops.is_empty(), "nothing sent, nothing binned");
    assert!(closing(&core).is_none());
    assert!(!core.closing_asked());
    assert!(core.editions_open().iter().any(|e| e.dir == dir), "kept");
}

/// « Abandonner » answered, then a save in the editor sends the copy: the confirmation does not
/// bin what the send reads (review M2), and a new « Abandonner » is refused while it goes; the
/// copy's `sending` says why.
#[test]
fn closing_abandon_confirmed_after_a_save_does_not_bin_a_copy_being_sent() {
    let (mut core, _) = core();
    let dir = edited_not_sent(&mut core);
    core.close_unsent_shown();
    core.act(crate::keymap::Action::Quit, 10, 1);
    core.answer_close_unsent(crate::state::CloseChoice::Abandon);
    let fx = core.on_edition_saved(&dir);
    sent(&mut core, &fx);
    let fx = core.answer_close_unsent_abandon(true);
    assert!(fx.ops.is_empty(), "{:?}", fx.ops);
    assert!(!fx.quit);
    let asked = closing(&core).unwrap();
    assert!(asked.copies[0].sending && !asked.abandon);
    core.answer_close_unsent(crate::state::CloseChoice::Abandon);
    assert!(!closing(&core).unwrap().abandon);
}

/// The old file a send back put aside joins « Anciens fichiers gardés » (review M1).
#[test]
fn the_old_file_a_send_back_put_aside_is_listed() {
    let (mut core, _) = core();
    let (dir, id) = f4_received(&mut core);
    core.on_op_done(
        id,
        crate::ops::Outcome {
            copy: Some(dir.join("site.css")),
            ..Default::default()
        },
    );
    let fx = core.on_edition_saved(&dir);
    let op = sent(&mut core, &fx);
    core.on_op_done(
        op,
        crate::ops::Outcome {
            send_back: Some(crate::ops::SendBackEnd::Sent {
                to: www("/var/www/css/site.css"),
            }),
            kept_old: vec![www("/var/www/css/.site.css.hold-3f9a0c1e-ancien")],
            ..Default::default()
        },
    );
    let groups = core.snapshot().kept_old;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "vps-prod");
    assert_eq!(groups[0].items[0].name, ".site.css.hold-3f9a0c1e-ancien");
}

/// A connection of a day typed with its user and port: F5 toward its pane proposes its whole
/// address, which reads back to it; the line under « Si un fichier existe » names it by its
/// host; the copy over, its pane is listed again (hold-pc's Windows proof, C1, C2 and r1).
#[test]
fn f5_toward_a_server_of_a_day_proposes_its_whole_address_and_lists_it_after() {
    use crate::keymap::Action;
    use crate::ops::{OnConflict, Outcome, Work};
    let (mut core, _) = core();
    core.act(Action::TwoPanes, 10, 1);
    if core.active().0 == 0 {
        core.act(Action::OtherPane, 10, 1);
    }
    let attempt = type_in(&mut core, "sftp://ops@backup.exemple.fr:2222/srv").connect[0].attempt;
    core.on_remote_open(T1, attempt, Ok(()));
    core.act(Action::OtherPane, 10, 1);
    assert_eq!(core.active().0, 0);
    let (p, t) = core.active();
    let up = u32::from(core.tab(p, t).up());
    core.tab_mut(p, t).cursor.row = up + 1;
    core.act(Action::CopyToOther, 10, 1);
    let dialog = core.snapshot().dialog.expect("the Copy window");
    let field = dialog.field.clone().expect("its field");
    assert_eq!(field.value, "sftp://ops@backup.exemple.fr:2222/srv/");
    assert_eq!(
        core.replaced_is_lost(Some(&field)).as_deref(),
        Some(
            "Sur backup.exemple.fr, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé."
        )
    );
    let fx = core.dialog_submit(&field.value, OnConflict::Ask, false, core.dialog_shown());
    let op = &fx.ops[0];
    let Work::Transfer { dest, .. } = &op.work else {
        panic!("{:?}", op.work)
    };
    // (the folder as the field writes it, `/` at its end, as for a saved connection)
    let at = RemoteLocation::from_path(dest).unwrap();
    assert_eq!((at.connection, at.path.trim_end_matches('/')), (T1, "/srv"));
    // over: the server's pane is listed again
    let fx = core.on_op_done(op.id, Outcome::default());
    let listed: Vec<_> = (fx.list.iter())
        .filter_map(|job| RemoteLocation::from_path(&job.dir))
        .collect();
    assert!(
        listed
            .iter()
            .any(|at| at.connection == T1 && at.path == "/srv"),
        "{:?}",
        fx.list
    );
}

/// A connection of a day is never shown as `t1`: its pane, and the paths written as addresses
/// in the cards and sentences, say its host, with the user and port it was typed with
/// (design-ux, decision 165, spec l.52).
#[test]
fn a_server_of_a_day_is_shown_by_its_host_never_its_number() {
    let (mut core, _) = core();
    let attempt = type_in(&mut core, "sftp://ops@backup.exemple.fr:2222/srv").connect[0].attempt;
    core.on_remote_open(T1, attempt, Ok(()));
    let srv = RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: T1,
        path: "/srv".into(),
    }
    .to_path()
    .unwrap();
    let pane = core.remote_pane(&srv).expect("a server's pane");
    assert_eq!(pane.name, "backup.exemple.fr");
    assert_eq!(pane.crumbs[0].0, "backup.exemple.fr");
    let inner = RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: T1,
        path: "/srv/www".into(),
    }
    .to_path()
    .unwrap();
    let text = format!("3 dossiers → {}", inner.display());
    assert_eq!(
        core.with_addresses(&text),
        "3 dossiers → sftp://ops@backup.exemple.fr:2222/srv/www"
    );
}

// Through a bastion (spec `2026-12-29-hold-bastions-design.md`): the bastion asks first, then
// the server, and each gets its own answers.

const BASTION_PASSWORD: &str = "rebond-Kp4";
const B1_PASSWORD: &str = "Hold/b1/password";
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
fn two_bastions() -> serde_json::Value {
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
fn behind(bastion: Option<&str>, config: &'static str) -> (Core, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        offered: &[RemoteKind::Sftp],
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

fn at_bastion(refusal: Refusal) -> Refusal {
    Refusal::AtBastion {
        name: "Bastion prod".into(),
        address: "bastion.exemple.fr:22".into(),
        refusal: Box::new(refusal),
    }
}

fn needs() -> Refusal {
    Refusal::NeedsSecret { tried: None }
}

fn unknown(host: &str, key: &str) -> Refusal {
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
    // accepted by the bastion, whatever the server says after
    for result in [Ok(()), Err(needs()), Err(refused()), Err(forbids())] {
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
    core.snapshot();
    answer(&mut core, &fx, Ok(()));
    core.snapshot();
    assert_eq!(reads.load(Ordering::Relaxed), 1, "once, as it opens");
}

#[test]
fn cancel_at_the_bastion() {
    let (mut core, store) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/"));
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let fx = submit(&mut core, BASTION_PASSWORD, true);
    let attempt = fx.connect[0].attempt;
    core.on_remote_step(C1, attempt, "Connexion au bastion Bastion prod");
    assert_eq!(core.remote_cancel(C1).disconnect, [C1]);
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
