//! A remote folder through the hub (sources distantes, PR 2c): the session opens on a thread
//! of its own, then the folder lists through it; refused, the tab stays where it was. The
//! source is the double in memory: no kind is real yet.

use hold_core::remote::{ConnectionId, Refusal as RemoteRefusal, RemoteKind, Secret, SessionState};
use serde_json::json;

use super::*;
use crate::remote::{Access, HopAccess, MemoryRemote, RemoteSource};

/// A hub on `D:\x` with connection `c1` (vps-prod, SFTP offered), whose sessions `remote` opens.
fn rig(remote: Arc<MemoryRemote>) -> (Hub, Receiver<Snapshot>) {
    let (hub, rx, _) = rig_app(remote);
    (hub, rx)
}

/// [`rig`], with its fake app, whose `logs` note the servers closed.
fn rig_app(remote: Arc<MemoryRemote>) -> (Hub, Receiver<Snapshot>, Arc<App>) {
    rig_with(crate::hub::RemoteConfig::new(remote))
}

/// [`rig_app`] with the remote sources of `config`.
fn rig_with(config: crate::hub::RemoteConfig) -> (Hub, Receiver<Snapshot>, Arc<App>) {
    rig_env(config, Env::plain())
}

/// [`rig_with`] in `env`.
fn rig_env(config: crate::hub::RemoteConfig, env: Env) -> (Hub, Receiver<Snapshot>, Arc<App>) {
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
        ..env
    };
    let core = Core::new(settings, PathBuf::from(r"D:\x"), env);
    let hub = Hub::new(
        core,
        disk.clone(),
        app.clone(),
        HubConfig {
            remote: Some(config),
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

/// Acceptance 3.11: a session cut is said lost by the state as it is, and open again when it
/// answers again, without Ctrl Maj F: its health is told as it changes.
#[test]
fn a_session_cut_is_said_lost_then_open_again_as_it_answers() {
    let remote = source();
    let (hub, rx) = rig(remote.clone());
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent(move |core| core.navigate(tab, WWW));
    let state = |s: &Snapshot| s.connections.sessions.first().map(|v| v.state.clone());
    until(&rx, |s| state(s) == Some(SessionState::Open));
    remote.set_health(hold_core::remote::Health::Lost { tries: 1 });
    until(&rx, |s| {
        matches!(state(s), Some(SessionState::Lost { tries: 1 }))
    });
    remote.set_health(hold_core::remote::Health::Open);
    until(&rx, |s| state(s) == Some(SessionState::Open));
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

/// A1: a copy to vps-prod cut off left `step` in a journal of `name`'s folder; the session opens
/// again (navigating to it): what it left is settled before the folder lists.
fn reopened_after(
    name: &str,
    step: crate::remote_journal::Step,
    put: &[(&str, &[u8])],
) -> (Arc<MemoryRemote>, PathBuf) {
    let remote = source();
    remote.set_checks(true);
    for (path, bytes) in put {
        remote.put(path, bytes);
    }
    let journals =
        std::env::temp_dir().join(format!("hold-hub-journals-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&journals);
    std::fs::create_dir_all(&journals).unwrap();
    crate::remote_journal::Journal::new(Some(&journals), "abcd1234")
        .note(step)
        .unwrap();
    let mut config = crate::hub::RemoteConfig::new(remote.clone());
    config.journals = Some(journals.clone());
    let (hub, rx, _) = rig_with(config);
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent(move |core| core.navigate(tab, WWW));
    until(&rx, |s| {
        s.panes[0].tab.path == WWW && s.panes[0].tab.listing == ListingState::Ready
    });
    (remote, journals)
}

fn cut_step(
    stage: crate::remote_journal::Stage,
    hash: Option<[u8; 32]>,
) -> crate::remote_journal::Step {
    crate::remote_journal::Step {
        connection: ConnectionId::Saved(1),
        folder: "/var/www".into(),
        name: "a.txt".into(),
        temp: "/var/www/.a.txt.hold-abcd1234-1".into(),
        aside: Some("/var/www/.a.txt.hold-abcd1234-ancien".into()),
        hash,
        stage,
        old_etag: None,
    }
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).into()
}

#[test]
fn an_old_file_put_aside_by_a_cut_is_back_under_its_name_when_its_server_opens_again() {
    use crate::remote_journal::Stage;
    let (remote, journals) = reopened_after(
        "aside",
        cut_step(Stage::Aside, Some(sha(b"new"))),
        &[
            ("/var/www/.a.txt.hold-abcd1234-ancien", b"old"),
            ("/var/www/.a.txt.hold-abcd1234-1", b"new"),
        ],
    );
    assert_eq!(remote.file("/var/www/a.txt").as_deref(), Some(&b"old"[..]));
    assert!(
        remote
            .file("/var/www/.a.txt.hold-abcd1234-ancien")
            .is_none()
    );
    // (the temporary copy is not deleted by itself)
    assert_eq!(
        remote.file("/var/www/.a.txt.hold-abcd1234-1").as_deref(),
        Some(&b"new"[..])
    );
    assert_eq!(std::fs::read_dir(&journals).unwrap().count(), 0, "settled");
}

#[test]
fn a_temporary_copy_cut_while_sending_stays_and_nothing_is_published() {
    use crate::remote_journal::Stage;
    let mut step = cut_step(Stage::Sending, None);
    step.aside = None;
    let (remote, journals) = reopened_after(
        "sending",
        step,
        &[("/var/www/.a.txt.hold-abcd1234-1", b"ne")],
    );
    assert!(remote.file("/var/www/a.txt").is_none());
    assert_eq!(
        remote.file("/var/www/.a.txt.hold-abcd1234-1").as_deref(),
        Some(&b"ne"[..])
    );
    assert_eq!(std::fs::read_dir(&journals).unwrap().count(), 0, "settled");
}

#[test]
fn what_hold_cannot_tell_after_a_cut_is_left_as_it_is() {
    use crate::remote_journal::Stage;
    // (published or not: the file there is neither the new one nor gone)
    let (remote, _) = reopened_after(
        "unknown",
        cut_step(Stage::Publishing, Some(sha(b"new"))),
        &[
            ("/var/www/a.txt", b"someone else's"),
            ("/var/www/.a.txt.hold-abcd1234-ancien", b"old"),
            ("/var/www/.a.txt.hold-abcd1234-1", b"new"),
        ],
    );
    assert_eq!(
        remote.file("/var/www/a.txt").as_deref(),
        Some(&b"someone else's"[..])
    );
    assert_eq!(
        remote
            .file("/var/www/.a.txt.hold-abcd1234-ancien")
            .as_deref(),
        Some(&b"old"[..])
    );
    assert_eq!(
        remote.file("/var/www/.a.txt.hold-abcd1234-1").as_deref(),
        Some(&b"new"[..])
    );
}

/// What [`Way`] was opened with: the server's secret and key, then the bastion's address,
/// secret and key.
type Passed = (Option<String>, Option<String>, Option<[Option<String>; 3]>);

/// A source that notes all it was given, and refuses with its next answer.
#[derive(Default)]
struct Way {
    passed: Mutex<Vec<Passed>>,
    answers: Mutex<Vec<RemoteRefusal>>,
}

impl Way {
    fn refuse(
        &self,
        secret: Option<&Secret>,
        trust: Option<&str>,
        hop: Option<HopAccess<'_>>,
    ) -> RemoteRefusal {
        let own = |s: Option<&Secret>| s.map(|s| s.expose().to_string());
        let key = |k: Option<&str>| k.map(str::to_string);
        let hop = hop.map(|h| [Some(h.hop.server()), own(h.secret), key(h.trust)]);
        self.passed
            .lock()
            .unwrap()
            .push((own(secret), key(trust), hop));
        let mut answers = self.answers.lock().unwrap();
        match answers.is_empty() {
            true => RemoteRefusal::Unreachable,
            false => answers.remove(0),
        }
    }
}

impl RemoteSource for Way {
    fn connect(
        &self,
        access: &Access<'_>,
        _on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn crate::remote::Session>, RemoteRefusal> {
        Err(self.refuse(access.secret, access.trust, access.hop))
    }

    fn reach(
        &self,
        hop: &HopAccess<'_>,
        _on_step: &mut dyn FnMut(&str),
    ) -> Result<(), RemoteRefusal> {
        Err(self.refuse(None, None, Some(*hop)))
    }
}

/// « Tester » a bastion: its secret, then the key trusted, reach the source on their own, and the
/// answers come back to the form.
#[test]
fn the_test_of_a_bastion_goes_to_the_source_and_back() {
    let way = Arc::new(Way::default());
    *way.answers.lock().unwrap() = vec![RemoteRefusal::AtBastion {
        name: "Bastion client".into(),
        address: "203.0.113.20:22".into(),
        refusal: Box::new(RemoteRefusal::UnknownHost {
            host: "203.0.113.20:22".into(),
            key: "ED25519 SHA256:k3J0".into(),
            known_hosts: String::new(),
        }),
    }];
    let (hub, rx, _) = rig_with(crate::hub::RemoteConfig::new(way.clone()));
    let form = json!({ "name": "Bastion client", "address": "alice@203.0.113.20",
        "auth": "password" });
    hub.intent(move |core| {
        let draft = hold_core::state::bastion_draft(&form).unwrap();
        core.bastion_test(draft, Some(Secret::new("rebond")))
    });
    let asked = |s: &Snapshot| {
        let trial = s.connections.bastion_trial.as_ref()?;
        trial.question.as_ref().map(|q| q.attempt)
    };
    let attempt = asked(&until(&rx, |s| asked(s).is_some())).unwrap();
    hub.intent(move |core| core.bastion_test_answer(attempt, None));
    let done = until(&rx, |s| {
        (s.connections.bastion_trial.as_ref()).is_some_and(|t| t.trial.failed)
    });
    let line = done.connections.bastion_trial.unwrap().trial.line.unwrap();
    assert_eq!(
        line.text(),
        "Le bastion Bastion client (203.0.113.20:22) ne répond pas."
    );
    let hop = |key: Option<&str>| {
        let server = Some("ssh://alice@203.0.113.20:22".to_string());
        let own = |s: &str| s.to_string();
        (
            None,
            None,
            Some([server, Some(own("rebond")), key.map(own)]),
        )
    };
    assert_eq!(
        *way.passed.lock().unwrap(),
        [hop(None), hop(Some("ED25519 SHA256:k3J0"))]
    );
}

/// The form of a bastion reads `known_hosts` once the state's lock is released: a slow disk holds
/// nothing else.
#[test]
fn the_key_of_a_bastion_is_read_off_the_lock() {
    let (reading, started) = mpsc::channel();
    let (go_on, wait) = mpsc::channel::<()>();
    let ends = Mutex::new((reading, wait));
    let env = Env {
        known_key: Arc::new(move |_, _| {
            let ends = ends.lock().unwrap();
            ends.0.send(()).unwrap();
            // (held by the lock, the snapshot never comes, and this ends without its word)
            match ends.1.recv_timeout(Duration::from_secs(5)) {
                Ok(()) => hold_core::state::KnownKey::NotMet,
                Err(_) => hold_core::state::KnownKey::Unreadable,
            }
        }),
        ..Env::plain()
    };
    let (hub, _rx, _) = rig_env(crate::hub::RemoteConfig::new(source()), env);
    let form = json!({ "name": "Bastion client", "address": "alice@203.0.113.20" });
    let draft = hold_core::state::bastion_draft(&form).unwrap();
    let id = hub.bastion_create(draft, None).unwrap().id.unwrap();
    std::thread::scope(|s| {
        let read = s.spawn(|| hub.bastion_form(id).unwrap());
        started.recv().unwrap();
        hub.snapshot();
        let _ = go_on.send(());
        assert_eq!(
            read.join().unwrap()["hostKey"]["help"],
            "Vous la vérifierez à la première ouverture."
        );
    });
}

/// The hop of the state's job, with its secret and its key, reaches the source, for a session
/// as for « Tester ».
#[test]
fn the_bastion_its_secret_and_its_key_reach_the_source() {
    let asks = |refusal: RemoteRefusal| RemoteRefusal::AtBastion {
        name: "Bastion prod".into(),
        address: "bastion.exemple.fr:22".into(),
        refusal: Box::new(refusal),
    };
    let way = Arc::new(Way::default());
    *way.answers.lock().unwrap() = vec![
        asks(RemoteRefusal::NeedsSecret { tried: None }),
        asks(RemoteRefusal::UnknownHost {
            host: "bastion.exemple.fr:22".into(),
            key: "ED25519 SHA256:k3J0".into(),
            known_hosts: String::new(),
        }),
    ];
    let (hub, rx, _) = rig_with(crate::hub::RemoteConfig::new(way.clone()));
    let bastions = json!([{ "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr",
        "user": "alice", "auth": "password" }]);
    let s = until(&rx, |s| s.panes[0].tab.listing == ListingState::Ready);
    let tab = s.panes[0].tab.id;
    hub.intent_wait(move |core| {
        let before = core.settings();
        let mut read = before.clone();
        read.bastions = bastions;
        read.connections[0]["bastion"] = json!("b1");
        core.reload_settings(Some(before), read, Vec::new())
    });
    let id = ConnectionId::Saved(1);
    hub.intent(move |core| core.navigate(tab, WWW));
    let asked = |s: &Snapshot, title: &str| {
        let session = s.connections.sessions.first();
        let q = session.and_then(|v| v.question.clone());
        q.filter(|q| q.title == title && q.busy.is_none())
            .map(|q| q.attempt)
    };
    let title = "Se connecter au bastion Bastion prod";
    let attempt = asked(&until(&rx, |s| asked(s, title).is_some()), title).unwrap();
    hub.intent(move |core| core.remote_submit(id, attempt, Secret::new("rebond"), false));
    let title = "Première connexion au bastion Bastion prod";
    let attempt = asked(&until(&rx, |s| asked(s, title).is_some()), title).unwrap();
    hub.intent(move |core| core.remote_trust(id, attempt));
    until(&rx, |s| s.connections.sessions.is_empty());
    let hop = |secret: Option<&str>, key: Option<&str>| {
        let own = |s: Option<&str>| s.map(str::to_string);
        let server = Some("ssh://alice@bastion.exemple.fr:22".to_string());
        (None, None, Some([server, own(secret), own(key)]))
    };
    assert_eq!(
        *way.passed.lock().unwrap(),
        [
            hop(None, None),
            hop(Some("rebond"), None),
            hop(Some("rebond"), Some("ED25519 SHA256:k3J0")),
        ]
    );
    hub.intent(move |core| {
        let form = core.connection(id).unwrap().clone();
        core.connection_test(form, None)
    });
    until(&rx, |s| {
        s.connections.trial.as_ref().is_some_and(|t| t.failed)
    });
    assert_eq!(way.passed.lock().unwrap()[3], hop(None, None));
}
