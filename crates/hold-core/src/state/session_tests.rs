//! The remote sessions in the state (sources distantes, PR 2c): a tab sent to a remote folder
//! waits for its connection to open, then lists it; refused, it goes back with the alert of the
//! spec; the session's states are in the snapshot, never a secret.

use std::path::PathBuf;
use std::sync::Arc;

use super::tests::{Feed, dir, file, tab_view};
use super::*;
use crate::remote::connection::SftpAuth;
use crate::remote::session::LOST_TRIES;
use crate::remote::{
    Connection, ConnectionId, ConnectionSettings, Health, MemoryStore, Refusal, RemoteKind,
    RemoteLocation, Secret, SecretSlot, SessionState,
};
use crate::settings::Settings;

const PASSWORD: &str = "hunter2-Zq9";
const C1: ConnectionId = ConnectionId::Saved(1);

fn vps() -> Connection {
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
    assert_eq!(s.button, None, "Hold tries again on its own");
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
    core.env.offered = crate::remote::OFFERED_KINDS;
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
