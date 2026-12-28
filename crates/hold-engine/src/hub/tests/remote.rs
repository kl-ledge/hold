//! A remote folder through the hub (sources distantes, PR 2c): the session opens on a thread
//! of its own, then the folder lists through it; refused, the tab stays where it was. The
//! source is the double in memory: no kind is real yet.

use hold_core::remote::{ConnectionId, Refusal as RemoteRefusal, RemoteKind, SessionState};
use serde_json::json;

use super::*;
use crate::remote::MemoryRemote;

/// A hub on `D:\x` with connection `c1` (vps-prod, SFTP offered), whose sessions `remote` opens.
fn rig(remote: Arc<MemoryRemote>) -> (Hub, Receiver<Snapshot>) {
    let (hub, rx, _) = rig_app(remote);
    (hub, rx)
}

/// [`rig`], with its fake app, whose `logs` note the servers closed.
fn rig_app(remote: Arc<MemoryRemote>) -> (Hub, Receiver<Snapshot>, Arc<App>) {
    let (tx, rx) = mpsc::channel();
    let disk = Arc::new(Disk::default());
    let app = Arc::new(App {
        snapshots: Mutex::new(tx),
        published: AtomicUsize::new(0),
        opened: Mutex::new(Vec::new()),
        quit: AtomicBool::new(false),
        installs: AtomicUsize::new(0),
        agents: AtomicUsize::new(0),
        logs: Mutex::new(Vec::new()),
        launched: Mutex::new(Vec::new()),
        edited: Mutex::new(Vec::new()),
    });
    let settings = Settings {
        connections: json!([{ "id": "c1", "name": "vps-prod", "kind": "sftp",
            "host": "vps-prod.exemple.fr", "port": 22, "user": "deploy" }]),
        next_connection_id: json!(2),
        ..Settings::default()
    };
    let env = Env {
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let core = Core::new(settings, PathBuf::from(r"D:\x"), env);
    let hub = Hub::new(
        core,
        disk.clone(),
        app.clone(),
        HubConfig {
            remote: Some(crate::hub::RemoteConfig::new(remote)),
            search: None,
            facts: None,
            finder: None,
            measurer: None,
            settings: None,
            trace: false,
            started: Instant::now(),
            frame: Duration::ZERO,
            icons: None,
            archives: None,
            sizes: disk,
            watch: None,
            ops: None,
            clipboard: None,
            menus: None,
            previews: None,
            kept_sizes: None,
            berth: None,
            tags: None,
            kept_olds: None,
            git: None,
        },
    );
    hub.intent(Core::start);
    (hub, rx, app)
}

#[track_caller]
fn until(rx: &Receiver<Snapshot>, ok: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let s = rx.recv_timeout(left).expect("a snapshot in time");
        if ok(&s) {
            return s;
        }
    }
}

fn source() -> Arc<MemoryRemote> {
    let source = MemoryRemote::new(&["Résolution du nom", "Connexion"]);
    source.folder(
        "/var/www",
        vec![
            Entry::new("index.html", EntryKind::File, 10, 0, 0),
            Entry::new("css", EntryKind::Dir, 0, 0, 0),
        ],
    );
    Arc::new(source)
}

const WWW: &str = "<sftp c1>/var/www";

#[test]
fn a_remote_folder_opens_its_session_then_lists_through_it() {
    let remote = source();
    let (hub, rx) = rig(remote.clone());
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent(move |core| core.navigate(tab, WWW));
    let s = until(&rx, |s| {
        s.panes[0].tab.path == WWW && s.panes[0].tab.listing == ListingState::Ready
    });
    let v = &s.panes[0].tab;
    let page = hub.rows(v.id, v.generation, 0, 10).unwrap();
    let names: Vec<&str> = page.rows.iter().map(|r| r.0.as_ref()).collect();
    // (the extension is a column of its own)
    assert_eq!(names, ["css", "index"]);
    let sessions = &s.connections.sessions;
    assert_eq!(sessions[0].id, ConnectionId::Saved(1));
    assert_eq!(sessions[0].state, SessionState::Open);
    assert_eq!(remote.given(), [None], "one connection, no secret (agent)");
}

#[test]
fn a_refused_connection_leaves_the_tab_where_it_was() {
    let remote = source();
    remote.refuse(Some(RemoteRefusal::Unreachable));
    let (hub, rx) = rig(remote);
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent(move |core| core.navigate(tab, WWW));
    let s = until(&rx, |s| s.panes[0].tab.alert.is_some());
    assert_eq!(s.panes[0].tab.path, r"D:\x");
    assert_eq!(
        s.panes[0].tab.alert.as_ref().unwrap().text(),
        "vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé)."
    );
    assert!(s.connections.sessions.is_empty());
}

#[test]
fn a_secret_asked_goes_to_the_server_then_the_folder_lists() {
    let remote = source();
    remote.answer(vec![RemoteRefusal::NeedsSecret { tried: None }]);
    let (hub, rx) = rig(remote.clone());
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent(move |core| core.navigate(tab, WWW));
    let s = until(&rx, |s| {
        s.connections
            .sessions
            .first()
            .is_some_and(|x| x.question.is_some())
    });
    let attempt = s.connections.sessions[0].question.as_ref().unwrap().attempt;
    hub.intent(move |core| {
        let secret = hold_core::remote::Secret::new("tape-Xq7");
        core.remote_submit(ConnectionId::Saved(1), attempt, secret, false)
    });
    let s = until(&rx, |s| {
        s.panes[0].tab.path == WWW && s.panes[0].tab.listing == ListingState::Ready
    });
    assert_eq!(s.connections.sessions[0].question, None);
    assert_eq!(remote.given(), [None, Some("tape-Xq7".to_string())]);
}

#[test]
fn a_test_lists_the_start_folder_and_says_so_without_a_session() {
    let remote = source();
    let (hub, rx) = rig(remote.clone());
    until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    hub.intent(|core| {
        let mut form = core.connection(ConnectionId::Saved(1)).unwrap().clone();
        form.start = "/var/www".into();
        core.connection_test(form, None)
    });
    let s = until(&rx, |s| {
        s.connections.trial.as_ref().is_some_and(|t| !t.busy)
    });
    let t = s.connections.trial.unwrap();
    assert!(!t.failed, "{t:?}");
    assert!(t.line.unwrap().text().starts_with("Connexion réussie en "));
    assert!(s.connections.sessions.is_empty(), "no session for the tabs");
    // a start folder that is not there
    hub.intent(|core| {
        let mut form = core.connection(ConnectionId::Saved(1)).unwrap().clone();
        form.start = "/srv".into();
        core.connection_test(form, None)
    });
    let s = until(&rx, |s| {
        s.connections
            .trial
            .as_ref()
            .is_some_and(|t| !t.busy && t.failed)
    });
    assert_eq!(
        s.connections.trial.unwrap().line.unwrap().text(),
        "Ce dossier n'existe plus : sftp://vps-prod/srv"
    );
}

/// « Tester » an SMB share with « Un autre compte » connects Windows with the account typed
/// first (PR 5, decision 167): a wrong password is refused before any listing; the right one
/// goes on to the listing; none typed is asked for.
#[test]
fn a_test_of_a_share_with_another_account_tries_the_account_typed() {
    use hold_core::remote::connection::SmbAccount;
    use hold_core::remote::{Connection, ConnectionSettings, Secret};
    let (hub, rx, app) = rig_app(source());
    until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let closed = || -> Vec<String> {
        let logs = app.logs.lock().unwrap();
        logs.iter()
            .filter_map(|l| l.strip_prefix("close_server ").map(String::from))
            .collect()
    };
    let mut form = Connection::new(ConnectionId::Saved(0), "photos", RemoteKind::Smb);
    form.settings = ConnectionSettings::Smb {
        share: r"\\nas\photos".into(),
        account: SmbAccount::Other,
        user: r"NAS\jdupont".into(),
        letter: None,
    };
    let answer = |typed: Option<&'static str>| {
        let form = form.clone();
        hub.intent(move |core| core.connection_test(form, typed.map(Secret::new)));
        let s = until(&rx, |s| {
            s.connections.trial.as_ref().is_some_and(|t| !t.busy)
        });
        let t = s.connections.trial.unwrap();
        hub.intent(|core| {
            core.connection_test_clear();
            Effects::default()
        });
        until(&rx, |s| s.connections.trial.is_none());
        (t.line.unwrap().text(), t.failed)
    };
    assert_eq!(
        answer(Some("faux")),
        ("Mot de passe refusé par photos.".to_string(), true)
    );
    // refused: nothing opened, nothing to close
    assert!(closed().is_empty());
    let (line, failed) = answer(Some("bon"));
    assert!(failed && !line.contains("refusé"), "listed after: {line}");
    // the connection the test opened is closed once listed (decision 167, review-qa M1)
    assert_eq!(closed(), vec!["nas".to_string()]);
    assert_eq!(
        answer(None),
        (
            "Mot de passe demandé par photos : indiquez-le ci-dessus pour tester.".to_string(),
            true
        )
    );
}
