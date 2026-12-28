//! The S3 component in the state (maquette `sources-distantes/composant-s3`, validated by the
//! owner on 2026-12-27): missing, the snapshot says so with its texts, an S3 connection does not
//! open and « Tester » says it short, nothing started; silent, it is said after a try only.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::tests::{Feed, dir, tab_view};
use super::*;
use crate::remote::component::{ComponentState, S3_SILENT};
use crate::remote::{Components, Connection, ConnectionId, Refusal, RemoteKind, RemoteLocation};
use crate::settings::Settings;

/// Whether hold-s3.exe is there, as the test says.
#[derive(Default)]
struct Beside(AtomicBool);

impl Components for Beside {
    fn installed(&self, kind: RemoteKind) -> bool {
        kind != RemoteKind::S3 || self.0.load(Ordering::Relaxed)
    }
}

const C1: ConnectionId = ConnectionId::Saved(1);

/// A state on `D:\Projets` with the S3 connection `c1` (aws-perso); hold-s3.exe `installed`.
fn world(installed: bool) -> (Core, Arc<Beside>) {
    let beside = Arc::new(Beside(AtomicBool::new(installed)));
    let env = Env {
        components: beside.clone(),
        offered: &[RemoteKind::S3],
        ..Env::plain()
    };
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    let draft = Connection::new(ConnectionId::Saved(0), "aws-perso", RemoteKind::S3);
    let (id, _) = core.connection_create(draft, None).unwrap();
    assert_eq!(id, C1);
    (core, beside)
}

fn bucket() -> String {
    RemoteLocation {
        kind: RemoteKind::S3,
        connection: C1,
        path: "/photos".into(),
    }
    .to_path()
    .unwrap()
    .to_str()
    .unwrap()
    .to_string()
}

fn open(core: &mut Core) -> Effects {
    let tab = tab_view(core).id;
    core.navigate(tab, &bucket())
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

fn trial(core: &Core) -> (String, bool) {
    let t = core.snapshot().connections.trial.expect("a test");
    (t.line.expect("an answer").text(), t.failed)
}

#[test]
fn the_snapshot_says_whether_the_component_is_there() {
    let (mut core, beside) = world(false);
    let s3 = core.snapshot().connections.s3;
    // (v0.9.12: always installed, so a missing file is a fault: said as a silent component,
    // the card offered, no line under the address)
    assert_eq!(s3.state, ComponentState::Mute);
    assert_eq!((s3.card.as_deref(), s3.line.as_deref()), (None, None));
    assert_eq!(s3.short.as_deref(), Some(S3_SILENT));
    // installed meanwhile: read again when the cards show
    beside.0.store(true, Ordering::Relaxed);
    core.connection_kinds_shown();
    let s3 = core.snapshot().connections.s3;
    assert_eq!(s3.state, ComponentState::Present);
    assert_eq!((s3.card, s3.line, s3.short), (None, None, None));
}

#[test]
fn without_the_component_an_s3_connection_does_not_open() {
    let (mut core, _) = world(false);
    let fx = open(&mut core);
    assert!(fx.connect.is_empty(), "nothing started");
    assert_eq!(tab_view(&core).path, r"D:\Projets", "the tab stays");
    assert_eq!(alert(&core).as_deref(), Some(S3_SILENT));
    assert!(core.snapshot().connections.sessions.is_empty());
}

#[test]
fn the_component_is_read_again_before_an_s3_connection_opens() {
    let (mut core, beside) = world(true);
    beside.0.store(false, Ordering::Relaxed);
    assert!(open(&mut core).connect.is_empty());
    assert_eq!(core.snapshot().connections.s3.state, ComponentState::Mute);
    beside.0.store(true, Ordering::Relaxed);
    assert_eq!(open(&mut core).connect.len(), 1);
}

#[test]
fn tester_without_the_component_says_it_short_at_once() {
    let (mut core, _) = world(false);
    let draft = core.connection(C1).unwrap().clone();
    let fx = core.connection_test(draft, None);
    assert!(fx.test.is_empty(), "nothing started");
    assert_eq!(trial(&core), (S3_SILENT.to_string(), true));
}

#[test]
fn a_silent_component_is_said_after_a_try_only() {
    let (mut core, _) = world(true);
    assert_eq!(
        core.snapshot().connections.s3.state,
        ComponentState::Present
    );
    let attempt = open(&mut core).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::ComponentSilent));
    assert_eq!(alert(&core).as_deref(), Some(S3_SILENT));
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    let s3 = core.snapshot().connections.s3;
    assert_eq!(s3.state, ComponentState::Mute);
    assert_eq!((s3.card, s3.line), (None, None), "the form stays as it is");
    assert_eq!(s3.short.as_deref(), Some(S3_SILENT));
    // « Tester » tries again, and says the same
    let draft = core.connection(C1).unwrap().clone();
    let attempt = core.connection_test(draft.clone(), None).test[0].attempt;
    core.on_connection_test(
        attempt,
        Err::<Tried, _>(TrialFailure::Refused(Refusal::ComponentSilent)),
    );
    assert_eq!(trial(&core), (S3_SILENT.to_string(), true));
    // it answers again: the state forgets it
    let attempt = core.connection_test(draft, None).test[0].attempt;
    core.on_connection_test(attempt, Ok(Duration::from_millis(400)));
    assert_eq!(
        core.snapshot().connections.s3.state,
        ComponentState::Present
    );
}

#[test]
fn a_component_found_missing_by_the_engine_is_said_silent() {
    let (mut core, _) = world(true);
    let attempt = open(&mut core).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::ComponentMissing));
    assert_eq!(alert(&core).as_deref(), Some(S3_SILENT));
    assert_eq!(core.snapshot().connections.s3.state, ComponentState::Mute);
}

#[test]
fn tester_on_an_account_without_a_bucket_says_how_many_are_visible() {
    use crate::remote::ConnectionSettings;
    use crate::state::Tried;
    let (mut core, _) = world(true);
    // (C1 has no bucket: all the account's)
    let draft = core.connection(C1).unwrap().clone();
    let tried = |count| Tried {
        took: Duration::from_millis(400),
        account: None,
        count: Some(count),
    };
    let attempt = core.connection_test(draft.clone(), None).test[0].attempt;
    core.on_connection_test(attempt, Ok::<_, TrialFailure>(tried(3)));
    assert_eq!(
        trial(&core),
        ("Connexion réussie : 3 buckets visibles.".to_string(), false)
    );
    let attempt = core.connection_test(draft, None).test[0].attempt;
    core.on_connection_test(attempt, Ok::<_, TrialFailure>(tried(1)));
    assert_eq!(
        trial(&core),
        ("Connexion réussie : 1 bucket visible.".to_string(), false)
    );
    // with a bucket, the time it took, as for the other kinds
    let mut draft = core.connection(C1).unwrap().clone();
    let ConnectionSettings::S3 { bucket, .. } = &mut draft.settings else {
        panic!("an S3 connection")
    };
    *bucket = "photos".into();
    let attempt = core.connection_test(draft, None).test[0].attempt;
    core.on_connection_test(attempt, Ok::<_, TrialFailure>(tried(12)));
    assert_eq!(
        trial(&core),
        ("Connexion réussie en 0,4 s.".to_string(), false)
    );
}

/// In a bucket, every folder is an S3 prefix, flagged for its dotted folder (maquette
/// `sources-distantes`, scène s3); a file is not, nor `..`, nor a bucket in the list of a
/// connection without one.
#[test]
fn an_s3_prefix_is_flagged_and_a_bucket_is_not() {
    use super::tests::file;
    use crate::rows::PREFIX;
    let (mut core, _) = world(true);
    let attempt = open(&mut core).connect[0].attempt;
    let fx = core.on_remote_open(C1, attempt, Ok(()));
    Feed::of(&fx).batch(
        &mut core,
        vec![dir("Réveillon"), file("IMG_4102.jpg", 4)],
        true,
    );
    let v = tab_view(&core);
    let rows = core.rows(v.id, v.generation, 0, 10).unwrap().rows;
    let flags = |name: &str| (rows.iter().find(|r| r.0.starts_with(name))).map(|r| r.6 & PREFIX);
    assert_eq!(flags("Réveillon"), Some(PREFIX));
    assert_eq!(flags("IMG_4102"), Some(0));
    assert_ne!(flags(".."), Some(PREFIX));
    // the connection's top: its buckets are no prefixes
    let top = RemoteLocation {
        kind: RemoteKind::S3,
        connection: C1,
        path: "/".into(),
    };
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, top.to_path().unwrap().to_str().unwrap());
    Feed::of(&fx).batch(&mut core, vec![dir("photos")], true);
    let v = tab_view(&core);
    let rows = core.rows(v.id, v.generation, 0, 10).unwrap().rows;
    let photos = rows.iter().find(|r| r.0 == "photos").expect("the bucket");
    assert_eq!(photos.6 & PREFIX, 0);
}
