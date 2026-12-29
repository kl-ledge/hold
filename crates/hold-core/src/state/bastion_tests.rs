//! The bastions of Paramètres › Connexions: their form, « Ajouter », « Appliquer »,
//! « Supprimer », « Tester » and its questions, and the way of a connection's draft. The
//! sessions through one are in [`super::bastion_session_tests`], whose helpers serve here.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use super::bastion_session_tests::{
    B1_PASSWORD, BASTION_PASSWORD, at_bastion, behind, needs, two_bastions, unknown,
};
use super::connection_tests::core_with;
use super::session_tests::{C1, go, www};
use super::*;
use crate::remote::connection::{Field, SftpAuth};
use crate::remote::{BastionId, Connection, MemoryStore, Refusal, RemoteKind, Secret, SecretStore};
use crate::settings::Settings;

const PASSPHRASE: &str = "sésame-Vz7";
const B1_PASSPHRASE: &str = "Hold/b1/passphrase";
const KEY: &str = "ED25519 SHA256:k3J0";

fn b(n: u32) -> BastionId {
    BastionId::parse(&format!("b{n}")).unwrap()
}

/// A state without any connection, its store, and `config` as `~/.ssh/config`.
fn empty(config: &'static str) -> (Core, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        offered: &[RemoteKind::Sftp],
        ssh_config: Arc::new(move || config.to_string()),
        known_key: Arc::new(|host, port| match (host, port) {
            ("203.0.113.20", 2222) => KnownKey::Trusted {
                key: KEY.into(),
                file: r"C:\Users\Alice\.ssh\known_hosts".into(),
            },
            ("illisible.exemple.fr", _) => KnownKey::Unreadable,
            _ => KnownKey::NotMet,
        }),
        ..Env::plain()
    };
    let core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    (core, store)
}

/// « Bastion client », new, signed in to with a key.
fn client() -> Value {
    json!({ "name": "Bastion client", "address": "alice@203.0.113.20", "auth": "key",
        "key": "~/.ssh/id_client", "remember": true })
}

/// `form` with `field` set to `value`.
fn with(mut form: Value, field: &str, value: impl Into<Value>) -> Value {
    form[field] = value.into();
    form
}

/// « Bastion prod » (b1) as its form sends it, with a password.
fn prod() -> Value {
    json!({ "id": "b1", "name": "Bastion prod", "address": "alice@bastion.exemple.fr",
        "auth": "password", "key": "", "remember": true })
}

fn draft(form: &Value) -> BastionDraft {
    bastion_draft(form).unwrap()
}

fn secret(text: &str) -> Option<Secret> {
    Some(Secret::new(text))
}

fn trial(core: &Core) -> BastionTrialView {
    core.snapshot().connections.bastion_trial.expect("a test")
}

fn question(core: &Core) -> RemoteQuestion {
    trial(core).question.expect("a question")
}

fn line(core: &Core) -> String {
    trial(core).trial.line.expect("a line").text()
}

/// The engine's answer to the last attempt of `fx`.
fn answer(core: &mut Core, fx: &Effects, result: Result<(), Refusal>) {
    core.on_bastion_test(fx.test_bastion[0].attempt, result);
}

/// The secret and the key of the job of `fx`.
fn given(fx: &Effects) -> (Option<String>, Option<String>) {
    let job = &fx.test_bastion[0].hop;
    let secret = job.secret.as_ref().map(|s| s.expose().to_string());
    (secret, job.trust.clone())
}

/// `form` tested, its passphrase asked and taken.
fn passphrase_taken(core: &mut Core, form: &Value) {
    let fx = core.bastion_test(draft(form), None);
    answer(core, &fx, Err(at_bastion(needs())));
    let fx = core.bastion_test_answer(question(core).attempt, secret(PASSPHRASE));
    answer(core, &fx, Ok(()));
}

#[test]
fn the_test_asks_the_key_then_the_passphrase() {
    let (mut core, store) = empty("");
    assert_eq!(core.snapshot().connections.bastion_trial, None);
    let fx = core.bastion_test(draft(&client()), None);
    let job = &fx.test_bastion[0].hop;
    assert_eq!(job.hop.server(), "ssh://alice@203.0.113.20:22");
    assert_eq!(job.hop.id, None);
    assert_eq!(given(&fx), (None, None));
    let busy = trial(&core);
    assert_eq!(
        (busy.trial.button.as_str(), busy.trial.busy),
        ("Test…", true)
    );
    assert_eq!(busy.question, None);

    let host = "203.0.113.20:22 (203.0.113.20)";
    answer(&mut core, &fx, Err(at_bastion(unknown(host, KEY))));
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::HostNew);
    assert_eq!(q.title, "Première connexion au bastion Bastion client");
    assert_eq!(q.confirm, "Faire confiance et continuer");
    assert_eq!(q.cancel, "Annuler");
    assert_eq!([&q.keys[0].value, &q.keys[1].value], [host, KEY]);
    assert!(
        q.note
            .unwrap()
            .text()
            .starts_with("Faire confiance l'ajoute à")
    );
    assert!(trial(&core).trial.busy, "the test goes on");
    // a secret is no answer to it
    assert!(core.bastion_test_answer(q.attempt, secret("x")).is_empty());
    let fx = core.bastion_test_answer(q.attempt, None);
    assert_eq!(given(&fx), (None, Some(KEY.into())));
    assert_eq!(trial(&core).question, None);

    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.kind, RemoteQuestionKind::Secret);
    assert_eq!(q.title, "Se connecter au bastion Bastion client");
    assert_eq!(q.text.text(), "Phrase de passe de id_client :");
    assert_eq!((q.confirm.as_str(), q.remember), ("Continuer", None));
    assert!(q.field);
    assert_eq!(
        q.note.unwrap().text(),
        "Elle sert à ce test. Hold la retient si vous enregistrez le bastion avec « Retenir » coché."
    );
    // nor is trust one to a secret
    assert!(core.bastion_test_answer(q.attempt, None).is_empty());
    let fx = core.bastion_test_answer(q.attempt, secret("raté"));
    assert_eq!(given(&fx), (Some("raté".into()), None));
    let q = question(&core);
    assert_eq!(
        q.busy.as_deref(),
        Some("Connexion au bastion Bastion client…")
    );
    assert!(core.bastion_test_answer(q.attempt, secret("x")).is_empty());

    // refused: asked again, in coral
    answer(&mut core, &fx, Err(at_bastion(Refusal::SecretRefused)));
    let q = question(&core);
    assert_eq!(
        q.refusal.as_deref(),
        Some("Phrase de passe refusée par le bastion Bastion client.")
    );
    assert_eq!(q.busy, None);
    let fx = core.bastion_test_answer(q.attempt, secret(PASSPHRASE));
    let shown = serde_json::to_string(&core.snapshot()).unwrap();
    let logged = format!("{fx:?} {:?} {shown}", core.sessions);
    assert!(!logged.contains(PASSPHRASE));
    answer(&mut core, &fx, Ok(()));
    let done = trial(&core);
    assert_eq!(done.question, None);
    assert_eq!(line(&core), "Bastion joint, connexion acceptée.");
    assert_eq!(
        (
            done.trial.button.as_str(),
            done.trial.busy,
            done.trial.failed
        ),
        ("Tester", false, false)
    );
    assert!(store.targets().is_empty(), "a test keeps nothing");
}

#[test]
fn a_password_is_asked_in_its_own_words() {
    let (mut core, _) = empty("");
    let fx = core.bastion_test(draft(&with(client(), "auth", "password")), secret("raté"));
    assert_eq!(given(&fx).0.as_deref(), Some("raté"));
    answer(&mut core, &fx, Err(at_bastion(Refusal::SecretRefused)));
    let q = question(&core);
    assert_eq!(q.text.text(), "Mot de passe de alice@203.0.113.20 :");
    assert_eq!(
        q.refusal.as_deref(),
        Some("Mot de passe refusé par le bastion Bastion client.")
    );
    assert_eq!(
        q.note.unwrap().text(),
        "Il sert à ce test. Hold le retient si vous enregistrez le bastion avec « Retenir » coché."
    );
}

/// The form of the SSH agent has no « Retenir »: the password asked is said to be the test's
/// only, and is.
#[test]
fn a_password_asked_after_the_agent_is_not_kept() {
    let (mut core, store) = empty("");
    let form = with(client(), "auth", "agent");
    let fx = core.bastion_test(draft(&form), None);
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.note.unwrap().text(), "Il sert à ce test.");
    let fx = core.bastion_test_answer(q.attempt, secret(BASTION_PASSWORD));
    answer(&mut core, &fx, Ok(()));
    core.bastion_create(draft(&form), None);
    assert!(store.targets().is_empty());
}

#[test]
fn a_changed_key_is_only_said() {
    let (mut core, _) = empty("");
    let fx = core.bastion_test(draft(&client()), None);
    let changed = Refusal::KeyChanged {
        known: KEY.into(),
        received: "ED25519 SHA256:nouvelle".into(),
    };
    answer(&mut core, &fx, Err(at_bastion(changed)));
    let said = trial(&core);
    assert_eq!(said.question, None);
    assert!(said.trial.failed && !said.trial.busy);
    assert_eq!(
        line(&core),
        "L'empreinte du bastion Bastion client a changé : Hold ne s'est pas connecté."
    );
    let attempt = fx.test_bastion[0].attempt;
    assert!(core.bastion_test_answer(attempt, None).is_empty());
}

#[test]
fn a_test_that_did_not_do_names_the_bastion() {
    let refusal = |r| Refusal::AtBastion {
        name: "Bastion client".into(),
        address: "203.0.113.20:22".into(),
        refusal: Box::new(r),
    };
    let why = || "compte verrouillé".to_string();
    let no_answer = "Le bastion Bastion client (203.0.113.20:22) ne répond pas.";
    for (result, said) in [
        (refusal(Refusal::Unreachable), no_answer),
        // (the engine could not even start)
        (Refusal::Unreachable, no_answer),
        (
            refusal(Refusal::NameNotFound),
            "Nom d'hôte du bastion introuvable : 203.0.113.20.",
        ),
        (
            refusal(Refusal::Refused { why: why() }),
            "Le bastion Bastion client a refusé la connexion : compte verrouillé",
        ),
        (
            refusal(Refusal::KeyNotFound {
                path: "id_client".into(),
            }),
            "Clé du bastion Bastion client introuvable : id_client",
        ),
    ] {
        let (mut core, _) = empty("");
        let fx = core.bastion_test(draft(&client()), None);
        answer(&mut core, &fx, Err(result));
        assert_eq!(line(&core), said);
        assert!(trial(&core).trial.failed);
    }
}

#[test]
fn nothing_is_tried_behind_another_bastion_or_without_an_address() {
    let config = "Host 203.0.113.20\n ProxyJump rebond.exemple.fr\nHost flou\n ProxyJump a:b:c@d\n";
    for (form, said) in [
        (
            client(),
            "~/.ssh/config fait passer Bastion client par plusieurs bastions : Hold n'en suit qu'un.",
        ),
        (
            with(client(), "address", "flou"),
            "Le ProxyJump de Bastion client dans ~/.ssh/config n'est pas lisible.",
        ),
        (with(client(), "address", " "), "Indiquez son adresse."),
    ] {
        let (mut core, _) = empty(config);
        let fx = core.bastion_test(draft(&form), None);
        assert!(fx.test_bastion.is_empty(), "{form}");
        assert_eq!(line(&core), said);
        assert!(trial(&core).trial.failed);
    }
    // without a name yet, the address names it
    let (mut core, _) = empty("");
    let fx = core.bastion_test(draft(&with(client(), "name", " ")), None);
    assert_eq!(fx.test_bastion[0].hop.hop.name, "alice@203.0.113.20");
}

#[test]
fn a_secret_typed_in_the_test_is_kept_only_on_save() {
    let (mut core, store) = empty("");
    passphrase_taken(&mut core, &client());
    assert!(store.targets().is_empty());
    let (added, _) = core.bastion_create(draft(&client()), None);
    assert_eq!((added.id, added.refusals.len()), (Some(b(1)), 0));
    assert_eq!(store.targets(), [B1_PASSPHRASE]);
    let kept = store.get(B1_PASSPHRASE, "ssh://alice@203.0.113.20:22");
    assert_eq!(kept.unwrap(), secret(PASSPHRASE));

    // unticked; another address, user, port, key or sign-in since the test
    for (field, value) in [
        ("remember", json!(false)),
        ("address", json!("alice@203.0.113.21")),
        ("address", json!("bob@203.0.113.20")),
        ("address", json!("alice@203.0.113.20:2222")),
        ("key", json!("~/.ssh/id_autre")),
        ("auth", json!("password")),
    ] {
        let (mut core, store) = empty("");
        passphrase_taken(&mut core, &client());
        let (added, _) = core.bastion_create(draft(&with(client(), field, value)), None);
        assert!(added.id.is_some());
        assert!(store.targets().is_empty(), "{field}");
    }
    // another name is the same bastion
    let (mut core, store) = empty("");
    passphrase_taken(&mut core, &client());
    core.bastion_create(draft(&with(client(), "name", "Rebond")), None);
    assert_eq!(store.targets(), [B1_PASSPHRASE]);
    // « Annuler »
    let (mut core, store) = empty("");
    passphrase_taken(&mut core, &client());
    core.bastion_test_clear();
    core.bastion_create(draft(&client()), None);
    assert!(store.targets().is_empty());
    // the window closed
    let (mut core, store) = empty("");
    core.settings_window_open(true);
    passphrase_taken(&mut core, &client());
    core.settings_window_open(false);
    assert_eq!(core.snapshot().connections.bastion_trial, None);
    core.bastion_create(draft(&client()), None);
    assert!(store.targets().is_empty());
    // typed and refused, or not answered yet, or the bastion then silent
    for end in [
        Some(Refusal::SecretRefused),
        None,
        Some(Refusal::Unreachable),
    ] {
        let (mut core, store) = empty("");
        let fx = core.bastion_test(draft(&client()), None);
        answer(&mut core, &fx, Err(at_bastion(needs())));
        let fx = core.bastion_test_answer(question(&core).attempt, secret(PASSPHRASE));
        if let Some(end) = end {
            answer(&mut core, &fx, Err(at_bastion(end)));
        }
        core.bastion_create(draft(&client()), None);
        assert!(store.targets().is_empty());
    }
}

#[test]
fn the_secret_the_test_took_replaces_the_one_of_the_form() {
    let form = with(client(), "auth", "password");
    let kept = |typed: &str| {
        let (mut core, store) = empty("");
        let fx = core.bastion_test(draft(&form), secret("raté"));
        answer(&mut core, &fx, Err(at_bastion(Refusal::SecretRefused)));
        let fx = core.bastion_test_answer(question(&core).attempt, secret(BASTION_PASSWORD));
        answer(&mut core, &fx, Ok(()));
        core.bastion_create(draft(&form), secret(typed));
        store
            .get(B1_PASSWORD, "ssh://alice@203.0.113.20:22")
            .unwrap()
    };
    assert_eq!(kept("raté"), secret(BASTION_PASSWORD));
    // typed in the form since the test: the person's last word
    assert_eq!(kept("nouveau"), secret("nouveau"));
}

#[test]
fn clear_or_a_newer_test_drops_a_late_answer() {
    let (mut core, _) = empty("");
    let old = core.bastion_test(draft(&client()), None);
    core.bastion_test_clear();
    answer(&mut core, &old, Err(at_bastion(needs())));
    assert_eq!(core.snapshot().connections.bastion_trial, None);

    let new = core.bastion_test(draft(&client()), None);
    answer(&mut core, &old, Ok(()));
    assert!(trial(&core).trial.busy);
    answer(&mut core, &new, Err(at_bastion(needs())));
    let q = question(&core);
    // a question of before, given up by the new test
    let newer = core.bastion_test(draft(&client()), None);
    assert_eq!(trial(&core).question, None);
    assert!(core.bastion_test_answer(q.attempt, secret("x")).is_empty());
    answer(&mut core, &newer, Ok(()));
    // answered: a second answer changes nothing
    answer(&mut core, &newer, Err(at_bastion(needs())));
    assert_eq!(trial(&core).question, None);
}

#[test]
fn the_test_of_a_saved_bastion_has_the_secret_kept_for_it_only() {
    let (mut core, store) = behind(None, "");
    let server = "ssh://alice@bastion.exemple.fr:22";
    store
        .put(B1_PASSWORD, server, &Secret::new(BASTION_PASSWORD))
        .unwrap();
    let kept = Some(BASTION_PASSWORD.to_string());
    let mut tried = |form: Value| given(&core.bastion_test(draft(&form), None)).0;
    assert_eq!(tried(prod()), kept);
    assert_eq!(tried(with(prod(), "name", "Autre")), kept);
    assert_eq!(
        tried(with(prod(), "address", "bob@bastion.exemple.fr")),
        None
    );
    assert_eq!(tried(with(prod(), "auth", "agent")), None);
    // a new one takes nobody's
    assert_eq!(tried(with(prod(), "id", Value::Null)), None);
    assert_eq!(store.targets(), [B1_PASSWORD], "nothing is erased");
}

#[test]
fn used_is_not_deleted() {
    let (mut core, store) = behind(Some("b1"), "");
    let server = "ssh://alice@bastion.exemple.fr:22";
    let keep = || {
        for target in [B1_PASSWORD, B1_PASSPHRASE] {
            store.put(target, server, &Secret::new("x")).unwrap();
        }
    };
    keep();
    let view = core.snapshot().connections;
    assert_eq!(view.bastions[0].used_by, [C1]);
    assert_eq!(
        core.bastion_delete_question(b(1)),
        Some(BastionDelete::Used {
            names: vec!["srv-interne".into()]
        })
    );
    assert!(core.bastion_delete(b(1)).is_empty());
    assert_eq!(core.snapshot().connections, view);
    assert_eq!(store.targets().len(), 2);

    // a session open through it, then its connection goes elsewhere: free
    let fx = go(&mut core, www("/var/www"));
    core.on_remote_open(C1, fx.connect[0].attempt, Ok(()));
    let mut direct = core.connection(C1).unwrap().clone();
    direct.bastion = None;
    core.connection_apply(C1, direct).unwrap();
    assert_eq!(
        core.bastion_delete_question(b(1)),
        Some(BastionDelete::Confirm {
            text: "Aucune connexion ne passe par lui. Son mot de passe et sa phrase de passe \
                   retenus sont effacés."
                .into()
        })
    );
    let fx = core.bastion_delete(b(1));
    assert!(fx.disconnect.is_empty());
    assert!(store.targets().is_empty());
    assert_eq!(
        core.session_state(C1),
        Some(&crate::remote::SessionState::Open)
    );
    let left = core.snapshot().connections.bastions;
    assert_eq!(left.iter().map(|b| b.id).collect::<Vec<_>>(), [b(2)]);
    assert_eq!(core.bastion_delete_question(b(1)), None);
    assert!(core.bastion_delete(b(1)).is_empty());
    assert_eq!(
        core.bastion_delete_question(b(2)),
        Some(BastionDelete::Confirm {
            text: "Aucune connexion ne passe par lui.".into()
        })
    );
    // Windows refuses: said, and the bastion goes all the same
    store.fail_with(Some("Accès refusé (5)"));
    core.bastion_delete(b(2));
    assert!(core.snapshot().connections.bastions.is_empty());
    let alert = super::tests::tab_view(&core).alert.unwrap().text();
    assert!(alert.contains("n'ont pas pu être effacés"), "{alert}");
}

#[test]
fn applying_another_address_forgets_the_secret() {
    let apply = |form: Value, typed: Option<Secret>| {
        let (mut core, store) = behind(None, "");
        let mut keyed = prod();
        keyed["auth"] = "key".into();
        keyed["key"] = "~/.ssh/id_bastion".into();
        core.bastion_apply(b(1), draft(&keyed), secret(PASSPHRASE));
        assert_eq!(store.targets(), [B1_PASSPHRASE]);
        let mut to = keyed;
        for (k, v) in form.as_object().unwrap() {
            to[k] = v.clone();
        }
        let (answer, _) = core.bastion_apply(b(1), draft(&to), typed);
        assert_eq!(answer.line.as_deref(), Some("Appliqué."));
        store
    };
    for change in [
        json!({ "address": "alice@autre.exemple.fr" }),
        json!({ "address": "bob@bastion.exemple.fr" }),
        json!({ "address": "alice@bastion.exemple.fr:2222" }),
        json!({ "key": "~/.ssh/id_autre" }),
        json!({ "auth": "password" }),
        json!({ "remember": false }),
    ] {
        assert!(apply(change.clone(), None).targets().is_empty(), "{change}");
    }
    assert_eq!(
        apply(json!({ "name": "Rebond" }), None).targets(),
        [B1_PASSPHRASE]
    );
    // the new one typed takes its place
    let moved = apply(
        json!({ "address": "bob@bastion.exemple.fr" }),
        secret("neuve"),
    );
    let kept = moved.get(B1_PASSPHRASE, "ssh://bob@bastion.exemple.fr:22");
    assert_eq!(kept.unwrap(), secret("neuve"));
}

#[test]
fn a_session_open_through_the_bastion_keeps_its_old_settings() {
    let (mut core, _) = behind(Some("b1"), "");
    let fx = go(&mut core, www("/var/www"));
    core.on_remote_open(C1, fx.connect[0].attempt, Ok(()));
    let line = |core: &mut Core, form: Value| {
        let (answer, _) = core.bastion_apply(b(1), draft(&form), None);
        answer.line.unwrap()
    };
    let renamed = with(prod(), "name", "Rebond");
    assert_eq!(line(&mut core, renamed.clone()), "Appliqué.");
    assert_eq!(
        line(&mut core, with(renamed, "address", "autre.exemple.fr")),
        "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion."
    );
    // reconnecting, the old way under the new name
    let fx = core.remote_reconnect(C1);
    let hop = &fx.connect[0].hop.as_ref().unwrap().hop;
    assert_eq!(
        (hop.name.as_str(), hop.host.as_str()),
        ("Rebond", "bastion.exemple.fr")
    );
}

#[test]
fn the_refusals_are_under_their_fields() {
    let (mut core, store) = behind(None, "");
    let bad = json!({ "name": "bastion CLIENT", "address": "alice:mdp@x" });
    let fields = |a: &BastionAnswer| a.refusals.iter().map(|e| e.field).collect::<Vec<_>>();
    let all = [Field::Name, Field::Address];
    let (created, _) = core.bastion_create(draft(&bad), secret("x"));
    assert_eq!(fields(&created), all);
    assert_eq!(created.refusals[0].text, "Un bastion porte déjà ce nom.");
    let (applied, _) = core.bastion_apply(b(1), draft(&bad), secret("x"));
    assert_eq!(fields(&applied), all);
    assert_eq!((created.id, applied.line), (None, None));
    // « Clé » without a path: the usual keys, as for a connection
    let keyless = with(client(), "key", "");
    assert_eq!(
        core.bastion_test(draft(&keyless), None).test_bastion.len(),
        1
    );
    let keyless = with(with(prod(), "auth", "key"), "key", "");
    let (applied, _) = core.bastion_apply(b(1), draft(&keyless), None);
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    core.bastion_apply(b(1), draft(&prod()), None);
    // (a port, in the one field of the address)
    let port = draft(&with(prod(), "address", "bastion.exemple.fr:0"));
    let (applied, _) = core.bastion_apply(b(1), port, None);
    assert_eq!(fields(&applied), [Field::Address]);
    let empty = draft(&json!({}));
    let (created, _) = core.bastion_create(empty, None);
    let texts: Vec<_> = created.refusals.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["Donnez-lui un nom.", "Indiquez son adresse."]);
    assert!(store.targets().is_empty());
    assert_eq!(core.settings().bastions, core_written(&two_bastions()));
    let (gone, _) = core.bastion_apply(b(9), draft(&prod()), None);
    assert!(gone.gone);
    assert!(bastion_draft(&json!("b1")).is_none());
}

/// « Clé » without a path is tested as « Agent SSH »: a password asked is one, for the test only.
#[test]
fn a_key_without_a_path_is_tested_as_the_agent() {
    let (mut core, store) = empty("");
    let keyless = with(client(), "key", "");
    let fx = core.bastion_test(draft(&keyless), None);
    answer(&mut core, &fx, Err(at_bastion(needs())));
    let q = question(&core);
    assert_eq!(q.text.text(), "Mot de passe de alice@203.0.113.20 :");
    assert_eq!(q.note.unwrap().text(), "Il sert à ce test.");
    let fx = core.bastion_test_answer(q.attempt, secret(PASSPHRASE));
    answer(&mut core, &fx, Ok(()));
    let (created, _) = core.bastion_create(draft(&keyless), None);
    assert!(created.refusals.is_empty());
    assert!(store.targets().is_empty());
}

/// `bastions` as Hold writes them.
fn core_written(bastions: &Value) -> Value {
    let list = bastions.as_array().unwrap();
    let read = list.iter().filter_map(crate::remote::Bastion::read);
    read.map(|b| b.write()).collect()
}

#[test]
fn the_form_gives_the_address_the_secrets_kept_and_the_key() {
    let config = "Host client\n HostName 203.0.113.20\n Port 2222\n";
    let (mut core, _) = empty(config);
    let form = with(client(), "address", "alice@client");
    core.bastion_create(draft(&form), secret(PASSPHRASE));
    let read = |core: &Core| core.bastion_form(b(1)).map(BastionForm::read);
    assert_eq!(
        read(&core),
        Some(json!({
            "id": "b1", "name": "Bastion client", "address": "alice@client", "auth": "key",
            "key": "~/.ssh/id_client", "remember": true,
            "keeps": { "password": false, "passphrase": true },
            "hostKey": {
                "key": KEY,
                "help": r"Lue dans C:\Users\Alice\.ssh\known_hosts.",
            },
        }))
    );
    core.bastion_apply(
        b(1),
        draft(&with(form, "address", "autre.exemple.fr:2200")),
        None,
    );
    let form = read(&core).unwrap();
    assert_eq!(form["address"], "autre.exemple.fr:2200");
    assert_eq!(form["keeps"]["passphrase"], false);
    assert_eq!(
        form["hostKey"],
        json!({ "key": null, "help": "Vous la vérifierez à la première ouverture." })
    );
    let unreadable = with(client(), "address", "illisible.exemple.fr");
    core.bastion_apply(b(1), draft(&unreadable), None);
    assert_eq!(
        read(&core).unwrap()["hostKey"],
        json!({ "key": null, "help": "Le fichier known_hosts n'est pas lisible." })
    );
    assert!(core.bastion_form(b(2)).is_none());
}

#[test]
fn windows_refusing_a_secret_is_said_and_does_not_block() {
    let (mut core, store) = behind(None, "");
    store.fail_with(Some("Accès refusé (5)"));
    let form = with(client(), "name", "Rebond");
    let (added, _) = core.bastion_create(draft(&form), secret(PASSPHRASE));
    assert!(added.id.is_some());
    let alert = super::tests::tab_view(&core).alert.unwrap().text();
    assert_eq!(
        alert,
        "La phrase de passe n'a pas pu être retenue : Windows a répondu Accès refusé (5)."
    );
    let (applied, _) = core.bastion_apply(b(1), draft(&with(prod(), "remember", false)), None);
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    let alert = super::tests::tab_view(&core).alert.unwrap().text();
    assert!(alert.contains("n'ont pas pu être effacés"), "{alert}");
}

#[test]
fn the_program_that_reaches_a_draft() {
    let config = "Host labo b-*\n ProxyCommand \"C:\\Program Files\\connect.exe\" -H p:3128 %h %p %r\n\
        Host tube\n ProxyCommand nc %h %p | tee x\n\
        Host loin\n ProxyJump rebond.exemple.fr\n";
    let (core, _) = behind(None, config);
    let by = |program: &str| RouteView {
        program: Some(program.to_string()),
        ..RouteView::default()
    };
    let route = |host: &str, bastion: Option<&str>| {
        let form = json!({ "kind": "sftp", "name": "", "host": host, "bastion": bastion });
        core.connection_route(&connection_draft(&form).unwrap())
    };
    assert_eq!(route("labo", None), by("connect.exe"));
    assert_eq!(
        route("labo", Some("b2")),
        RouteView::default(),
        "the bastion chosen wins"
    );
    assert_eq!(route("", None), RouteView::default());
    let line = |said: RouteView| said.line.unwrap();
    assert_eq!(
        line(route("tube", None)),
        "Le ProxyCommand de tube dans ~/.ssh/config n'est pas lisible."
    );

    let bastion = |name: &str, address: &str| {
        core.bastion_route(&bastion_draft(&json!({ "name": name, "address": address })).unwrap())
    };
    assert_eq!(bastion("", "b-prod"), by("connect.exe"));
    assert_eq!(
        bastion("", "alice@ailleurs.exemple.fr"),
        RouteView::default()
    );
    assert_eq!(bastion("", "deux mots"), RouteView::default());
    assert_eq!(
        line(bastion("Bastion prod", "tube")),
        "Le ProxyCommand de Bastion prod dans ~/.ssh/config n'est pas lisible."
    );
    assert_eq!(
        line(bastion("Bastion prod", "loin")),
        "~/.ssh/config fait passer Bastion prod par plusieurs bastions : Hold n'en suit qu'un."
    );
}

#[test]
fn the_route_of_a_draft() {
    let config = "Host labo\n ProxyJump bob@rebond.exemple.fr:2222\n\
        Host chaine\n ProxyJump a.exemple.fr,b.exemple.fr\n\
        Host flou\n ProxyJump a:b:c@d\n\
        Host bastion.exemple.fr\n ProxyJump rebond.exemple.fr\n";
    let (core, _) = behind(None, config);
    let named = |name: &str, host: &str, bastion: Option<&str>| {
        let form = json!({ "kind": "sftp", "name": name, "host": host, "bastion": bastion });
        core.connection_route(&connection_draft(&form).unwrap())
    };
    let route = |host: &str, bastion: Option<&str>| named("", host, bastion);
    let none = RouteView::default;
    assert_eq!(route("srv.exemple.lan", None), none());
    assert_eq!(route("labo", Some("b2")), none(), "the one chosen wins");
    let jump = Some("bob@rebond.exemple.fr:2222".to_string());
    assert_eq!(route("labo", None), RouteView { jump, ..none() });
    // refused: in the words of a connection that did not open, its name else its host
    let refused = |line: &str| RouteView {
        line: Some(line.to_string()),
        ..none()
    };
    assert_eq!(
        named("srv-interne", "labo", Some("b7")),
        refused(
            "Le bastion de srv-interne n'existe plus : choisissez-en un autre dans la connexion."
        )
    );
    assert_eq!(
        route("chaine", None),
        refused("~/.ssh/config fait passer chaine par plusieurs bastions : Hold n'en suit qu'un.")
    );
    assert_eq!(
        route("srv.exemple.lan", Some("b1")),
        refused(
            "~/.ssh/config fait passer srv.exemple.lan par plusieurs bastions : Hold n'en suit qu'un."
        )
    );
    let unread = route("flou", None);
    assert_eq!(
        unread,
        refused("Le ProxyJump de flou dans ~/.ssh/config n'est pas lisible.")
    );
    assert_eq!(
        json!(unread),
        json!({ "jump": null, "program": null, "line": unread.line }),
        "as the view reads it"
    );
    // a kind that goes through none
    let smb = connection_draft(&json!({ "kind": "smb", "share": r"\\labo\x", "bastion": "b7" }));
    assert_eq!(core.connection_route(&smb.unwrap()), none());
}

#[test]
fn the_snapshot_lists_the_bastions_and_who_goes_through() {
    let (mut core, _) = behind(Some("b2"), "Host *\n ProxyJump rebond.exemple.fr\n");
    let mut other = |name: &str, bastion: Option<&str>| {
        let mut c: Connection = core.connection(C1).unwrap().clone();
        c.name = name.into();
        c.bastion = bastion.map(str::to_string);
        core.connection_create(c, None).unwrap().0
    };
    other("perdu", Some("b7"));
    other("direct", None);
    let second = other("srv-rapports", Some("b2"));
    let view = core.snapshot().connections;
    let bastions: Vec<_> = (view.bastions.iter())
        .map(|b| (b.name.as_str(), b.address.as_str(), b.used_by.clone()))
        .collect();
    assert_eq!(
        bastions,
        [
            ("Bastion prod", "alice@bastion.exemple.fr", vec![]),
            (
                "Bastion client",
                "alice@client.exemple.fr",
                vec![C1, second]
            ),
        ]
    );
    let via: Vec<_> = view.list.iter().map(|c| c.via.as_deref()).collect();
    assert_eq!(
        via,
        [
            Some("Bastion client"),
            Some("Bastion introuvable"),
            None,
            Some("Bastion client")
        ]
    );
}

#[test]
fn the_fold_is_kept_and_is_no_last_change() {
    let (mut core, _) = empty("");
    assert!(!core.snapshot().connections.bastions_folded);
    let fold = serde_json::from_value(json!({ "key": "bastionsFolded", "value": true }));
    core.apply_setting(fold.unwrap());
    assert!(core.snapshot().connections.bastions_folded);
    assert_eq!(core.settings_view().last, None);
    let written = core.settings();
    assert!(written.bastions_folded);
    let again = Core::new(written, PathBuf::from(r"D:\Projets"), Env::plain());
    assert!(again.snapshot().connections.bastions_folded);
}

#[test]
fn a_bastion_made_from_its_address_alone_gets_a_free_and_allowed_name() {
    let (mut core, _) = core_with(Settings::default());
    for (address, name) in [
        ("alice@192.0.2.8", "192.0.2.8"),
        ("bob@192.0.2.8", "192.0.2.8 (2)"),
        ("alice@[2001:db8::1]:2222", "2001-db8--1"),
    ] {
        let answer = core.bastion_create_from(address);
        assert!(answer.refusals.is_empty(), "{address}");
        let made = core.snapshot().connections.bastions.pop().unwrap();
        assert_eq!((made.name.as_str(), made.auth), (name, SftpAuth::Agent));
        assert_eq!(answer.id, Some(made.id));
    }
    let refused = core.bastion_create_from("alice@");
    assert!(refused.id.is_none() && !refused.refusals.is_empty());
}
