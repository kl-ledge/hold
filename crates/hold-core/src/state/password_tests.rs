//! The « Mot de passe » window (lot 4, task 10): what waits for an archive's password, and goes on.

use std::path::Path;

use super::tests::{Feed, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::archive::{ArchiveFault, ArchivePlace, Password, Place};
use crate::keymap::Action;
use crate::listing::{Changes, ListError};
use crate::ops::view::{DialogKind, DialogView};

const NEEDED: ListError = ListError::Archive(ArchiveFault::PasswordNeeded);
const WRONG: ListError = ListError::Archive(ArchiveFault::PasswordWrong);
const SECRET: &str = "sésame-ouvre-toi";

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn inside(file: &str, inner: &str, kind: &str) -> Place {
    Place::Archive(ArchivePlace {
        file: file.into(),
        inner: inner.into(),
        kind: kind.into(),
        editable: false,
    })
}

fn on(core: &mut Core, name: &str) {
    let v = tab_view(core);
    let row = names(core).iter().position(|n| n == name).expect("a row");
    core.cursor_to(v.id, v.generation, row as u32);
}

/// `E:\arch`: `..`, `docs`, `a.7z`, `b.7z`.
fn disk() -> Core {
    listed(
        r"E:\arch",
        vec![dir("docs"), file("a.7z", 1), file("b.7z", 1)],
    )
}

/// The listing `fx` starts finds itself in `archive`, whose names are encrypted.
fn refused(core: &mut Core, fx: &Effects, archive: &str, error: ListError) {
    let feed = Feed::of(fx);
    core.on_place(feed.job.tab, feed.job.generation, inside(archive, "", ""));
    let fx = feed.fail(core, error);
    assert!(fx.list.is_empty(), "{fx:?}");
}

/// Enter on `a.7z` of `core`, which asks for its password.
fn entering(core: &mut Core) {
    on(core, "a.7z");
    let fx = act(core, Action::Open);
    refused(core, &fx, r"E:\arch\a.7z", NEEDED);
}

fn window(core: &Core) -> DialogView {
    core.snapshot().dialog.expect("a window")
}

fn submit(core: &mut Core, text: &str) -> Vec<PasswordJob> {
    let shown = window(core).shown;
    core.password_submit(shown, Password::new(text)).passwords
}

/// The listing `fx` starts goes well.
fn opens(core: &mut Core, fx: &Effects, archive: &str) {
    let mut feed = Feed::of(fx);
    let place = inside(archive, "", "7z");
    core.on_place(feed.job.tab, feed.job.generation, place);
    assert!(feed.batch(core, vec![file("secret.txt", 1)], true));
}

#[test]
fn asks_when_the_list_needs_it() {
    let mut core = disk();
    entering(&mut core);
    let d = window(&core);
    assert_eq!(d.kind, DialogKind::Password);
    assert!(d.secret, "the field is masked");
    assert_eq!(d.title, "Mot de passe");
    assert_eq!(d.text, "Mot de passe de « a.7z » :");
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Valider", "Annuler")
    );
    let field = d.field.unwrap();
    assert_eq!((field.value.as_str(), field.select), ("", [0, 0]));
    assert_eq!((d.refusal, d.on_conflict), (None, None));
    assert_eq!(tab_view(&core).alert, None);
    // the right one: the listing goes on
    let jobs = submit(&mut core, SECRET);
    assert_eq!(jobs[0].archive, Path::new(r"E:\arch\a.7z"));
    assert_eq!(jobs[0].password.expose(), SECRET);
    assert!(core.snapshot().dialog.is_some(), "until it is known");
    let fx = core.on_password(jobs[0].ask, Ok(()));
    assert_eq!(core.snapshot().dialog, None);
    assert_eq!(fx.list[0].dir, Path::new(r"E:\arch\a.7z"));
    opens(&mut core, &fx, r"E:\arch\a.7z");
    assert_eq!(names(&core), ["..", "secret.txt"]);
    // and the way back is still there
    let fx = act(&mut core, Action::Back);
    assert_eq!(fx.list[0].dir, Path::new(r"E:\arch"));
}

#[test]
fn asks_however_the_archive_is_entered() {
    // the session, Ctrl L, a locked tab, Ctrl R once the archive has changed
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![TabSession {
                    path: r"E:\arch\a.7z\x".into(),
                    sort: SortSpec::default(),
                    view: View::Details,
                    locked: false,
                    group_by: Default::default(),
                }],
                active: 0,
            }],
            ..Session::default()
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, r"E:\".into(), Env::plain());
    let fx = core.start();
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    assert_eq!(fx.list[0].dir, Path::new(r"E:\arch\a.7z\x"));

    let mut core = disk();
    act(&mut core, Action::TabLock);
    entering(&mut core);
    assert_eq!(core.snapshot().panes[0].tabs.len(), 2);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    opens(&mut core, &fx, r"E:\arch\a.7z");
    on(&mut core, "secret.txt");
    let fx = act(&mut core, Action::Refresh);
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    assert_eq!(names(&core), ["..", "secret.txt"], "the list shown stays");
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    assert_eq!(names(&core), ["..", "secret.txt"]);
    opens(&mut core, &fx, r"E:\arch\a.7z");
    assert_eq!(under_cursor(&core), "secret.txt");
}

#[test]
fn wrong_password_keeps_the_window_open() {
    let mut core = disk();
    entering(&mut core);
    let shown = window(&core).shown;
    let wrong = Some("Mot de passe incorrect.");
    for error in [WRONG, NEEDED] {
        let job = submit(&mut core, "faux").remove(0);
        // Enter again before the answer: nothing more
        assert!(submit(&mut core, "").is_empty());
        assert_eq!(window(&core).refusal, None);
        assert!(core.on_password(job.ask, Err(error)).is_empty());
        let d = window(&core);
        assert_eq!(d.refusal.as_deref(), wrong);
        assert_eq!((d.shown, d.field.unwrap().value), (shown, String::new()));
    }
    // none is not the right one either
    assert!(submit(&mut core, "").is_empty());
    assert_eq!(window(&core).refusal.as_deref(), wrong);
    // then the right one
    let job = submit(&mut core, SECRET).remove(0);
    assert_eq!(core.on_password(job.ask, Ok(())).list.len(), 1);
    assert_eq!(core.snapshot().dialog, None);
    // one kept that turns out wrong: said as the window opens
    let mut core = disk();
    on(&mut core, "a.7z");
    let fx = act(&mut core, Action::Open);
    refused(&mut core, &fx, r"E:\arch\a.7z", WRONG);
    assert_eq!(window(&core).refusal.as_deref(), wrong);
}

#[test]
fn cancel_goes_back() {
    let mut core = disk();
    entering(&mut core);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(core.snapshot().dialog, None);
    let v = tab_view(&core);
    assert_eq!(
        (v.path.as_str(), v.alert, v.archive),
        (r"E:\arch", None, None)
    );
    assert_eq!(under_cursor(&core), "a.7z");
    assert_eq!(names(&core), ["..", "docs", "a.7z", "b.7z"]);
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_some(), "a folder of the disk");
    // a tab opened for it closes
    let mut core = disk();
    act(&mut core, Action::TabLock);
    entering(&mut core);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(core.snapshot().panes[0].tabs.len(), 1);
    assert_eq!(tab_view(&core).alert, None);
    // Ctrl R: the list shown stays
    let mut core = disk();
    entering(&mut core);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    opens(&mut core, &fx, r"E:\arch\a.7z");
    let fx = act(&mut core, Action::Refresh);
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(names(&core), ["..", "secret.txt"]);
    assert_eq!(tab_view(&core).alert, None);
    // nowhere to go back to (`hold.exe "…"`, the session): the archive's folder
    let mut core = Core::new(Settings::default(), r"E:\arch\a.7z".into(), Env::plain());
    let fx = core.start();
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    let fx = core.dialog_cancel(core.dialog_shown());
    assert_eq!(fx.list[0].dir, Path::new(r"E:\arch"));
    Feed::of(&fx).batch(&mut core, vec![dir("docs"), file("a.7z", 1)], true);
    assert_eq!(under_cursor(&core), "a.7z");
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn an_answer_to_a_window_replaced_does_nothing() {
    let mut core = disk();
    entering(&mut core);
    let old = window(&core).shown;
    let late = submit(&mut core, SECRET).remove(0);
    core.dialog_cancel(core.dialog_shown());
    assert!(core.on_password(late.ask, Ok(())).is_empty(), "cancelled");
    on(&mut core, "b.7z");
    let fx = act(&mut core, Action::Open);
    refused(&mut core, &fx, r"E:\arch\b.7z", NEEDED);
    let fx = core.password_submit(old, Password::new(SECRET));
    assert!(fx.passwords.is_empty(), "for a.7z, b.7z is asked for");
    assert!(core.on_password(late.ask, Err(WRONG)).is_empty());
    assert_eq!(window(&core).refusal, None);
    assert_eq!(window(&core).text, "Mot de passe de « b.7z » :");
}

#[test]
fn an_archive_that_cannot_be_read_any_more_says_why() {
    let mut core = disk();
    entering(&mut core);
    let job = submit(&mut core, SECRET).remove(0);
    core.on_password(job.ask, Err(ListError::Archive(ArchiveFault::Damaged)));
    assert_eq!(core.snapshot().dialog, None);
    let v = tab_view(&core);
    assert_eq!(v.path, r"E:\arch");
    assert_eq!(
        v.alert.unwrap().text(),
        "Cette archive est abîmée ou incomplète."
    );
}

#[test]
fn one_password_answers_every_tab_that_waits_for_the_archive() {
    let mut core = disk();
    act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.id;
    entering(&mut core);
    let fx = core.navigate(right, r"E:\arch\a.7z\x");
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    let dirs: Vec<&Path> = fx.list.iter().map(|l| l.dir.as_path()).collect();
    assert_eq!(dirs, [r"E:\arch\a.7z", r"E:\arch\a.7z\x"].map(Path::new));
    assert_eq!(core.snapshot().dialog, None);
}

#[test]
fn the_window_waits_for_its_tab_and_for_the_other_windows() {
    // a window open: the password's comes after it
    let mut core = disk();
    act(&mut core, Action::TwoPanes);
    let (left, right) = {
        let s = core.snapshot();
        (s.panes[0].tab.id, s.panes[1].tab.id)
    };
    let fx = core.navigate(right, r"E:\arch\a.7z");
    core.tab_select(left);
    act(&mut core, Action::NewFolder);
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    assert_eq!(window(&core).kind, DialogKind::NewFolder);
    core.dialog_cancel(core.dialog_shown());
    assert_eq!(window(&core).kind, DialogKind::Password);
    // its pane hidden, or its tab behind another: no window
    act(&mut core, Action::TwoPanes);
    assert_eq!(core.snapshot().dialog, None);
    let mut core = disk();
    act(&mut core, Action::TabNew);
    let behind = tab_view(&core).id;
    entering(&mut core);
    act(&mut core, Action::TabNext);
    assert_eq!(core.snapshot().dialog, None);
    core.tab_select(behind);
    assert_eq!(window(&core).kind, DialogKind::Password);
    // gone with its tab
    core.tab_close(behind);
    assert_eq!(core.snapshot().dialog, None);
}

/// A window never opens on its own: the watch's reading says it in the alert line.
#[test]
fn the_watch_never_asks() {
    let mut core = disk();
    entering(&mut core);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.on_password(job.ask, Ok(()));
    opens(&mut core, &fx, r"E:\arch\a.7z");
    let w = core.watches().remove(0);
    let fx = core.on_changes(w.tab, w.epoch, Changes::Rescan);
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    assert_eq!(core.snapshot().dialog, None);
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Cette archive est protégée par un mot de passe."
    );
    assert_eq!(names(&core), ["..", "secret.txt"]);
    let fx = act(&mut core, Action::Refresh);
    refused(&mut core, &fx, r"E:\arch\a.7z", NEEDED);
    assert_eq!(window(&core).kind, DialogKind::Password);
}

#[test]
fn quick_view_never_asks() {
    let mut core = disk();
    act(&mut core, Action::QuickView);
    // on the archive itself, whatever its reading says
    on(&mut core, "a.7z");
    let token = core.snapshot().preview.unwrap().token;
    let line = Some("Protégé par un mot de passe.".to_string());
    core.on_preview(token, Content::Info { line }, Vec::new());
    assert_eq!(core.snapshot().dialog, None);
    // and on its members
    let fx = act(&mut core, Action::Open);
    opens(&mut core, &fx, r"E:\arch\a.7z");
    let fx = act(&mut core, Action::Down);
    let token = fx.preview.unwrap().expect("a reading").token;
    let line = Some("Protégé par un mot de passe.".to_string());
    core.on_preview_locked(token, false);
    core.on_preview(token, Content::Info { line }, Vec::new());
    assert_eq!(core.snapshot().preview.unwrap().name, "secret.txt");
    assert_eq!(core.snapshot().dialog, None);
}

#[test]
fn password_is_nowhere_in_snapshot_or_debug() {
    let mut core = disk();
    entering(&mut core);
    let mut seen = Vec::new();
    let mut look = |core: &Core, fx: &Effects| {
        seen.push(format!("{core:?}"));
        seen.push(format!("{:?}", core.snapshot()));
        seen.push(serde_json::to_string(&core.snapshot()).unwrap());
        seen.push(serde_json::to_string(&core.settings()).unwrap());
        seen.push(format!("{fx:?}"));
    };
    let shown = window(&core).shown;
    let fx = core.password_submit(shown, Password::new(SECRET));
    look(&core, &fx);
    let ask = fx.passwords[0].ask;
    let fx = core.on_password(ask, Err(WRONG));
    look(&core, &fx);
    let fx = core.password_submit(shown, Password::new(SECRET));
    look(&core, &fx);
    let fx = core.on_password(ask, Ok(()));
    look(&core, &fx);
    assert!(core.command_history().is_empty());
    for text in &seen {
        assert!(!text.contains(SECRET), "{text}");
    }
    assert_eq!(format!("{:?}", Password::new(SECRET)), "***");
}

#[test]
fn the_window_says_that_it_tries_until_the_answer() {
    let mut core = disk();
    entering(&mut core);
    assert_eq!(window(&core).busy, None);
    let job = submit(&mut core, "faux").remove(0);
    assert_eq!(window(&core).busy.as_deref(), Some("Vérification…"));
    core.on_password(job.ask, Err(WRONG));
    assert_eq!(window(&core).busy, None);
    // a try given up elsewhere says nothing of the password
    let job = submit(&mut core, "faux").remove(0);
    core.on_password(job.ask, Err(ListError::Cancelled));
    let d = window(&core);
    assert_eq!((d.busy, d.refusal), (None, None));
}

#[test]
fn cancelling_stops_the_try() {
    let mut core = disk();
    entering(&mut core);
    assert!(
        core.dialog_cancel(core.dialog_shown())
            .password_stops
            .is_empty(),
        "nothing was tried"
    );
    entering(&mut core);
    let job = submit(&mut core, SECRET).remove(0);
    let fx = core.dialog_cancel(core.dialog_shown());
    assert_eq!(fx.password_stops, [job.ask]);
}

#[test]
fn an_escape_for_a_window_before_leaves_the_password_s() {
    let mut core = disk();
    act(&mut core, Action::NewFolder);
    let old = core.dialog_shown();
    core.dialog_cancel(old);
    entering(&mut core);
    assert!(core.dialog_cancel(old).is_empty());
    assert_eq!(window(&core).kind, DialogKind::Password);
}

#[test]
fn the_window_waits_for_the_questions() {
    let mut core = disk();
    on(&mut core, "docs");
    let id = super::ops_tests::running_copy(&mut core, r"D:\copies", 1);
    core.on_op_room(id, 2, 1, "D:");
    entering(&mut core);
    assert_eq!(core.snapshot().dialog, None, "the question first");
    let fx = core.password_submit(core.dialog_shown(), Password::new(SECRET));
    assert!(fx.passwords.is_empty());
    core.answer_room(id, Some(RoomChoice::Anyway));
    assert_eq!(window(&core).kind, DialogKind::Password);
}

/// The listing of `fx` fails with `error`, in `a.7z`.
fn unread(core: &mut Core, fx: &Effects, inner: &str, error: ListError) -> Effects {
    let feed = Feed::of(fx);
    let place = inside(r"E:\arch\a.7z", inner, "");
    core.on_place(feed.job.tab, feed.job.generation, place);
    feed.fail(core, error)
}

/// `fx` lists the folder of `a.7z`: the tab is there, the cursor on the archive.
fn left(core: &mut Core, fx: &Effects) {
    let mut feed = Feed::of(fx);
    assert_eq!(feed.job.dir, Path::new(r"E:\arch"));
    core.on_place(feed.job.tab, feed.job.generation, Place::Disk);
    feed.batch(core, vec![dir("docs"), file("a.7z", 1)], true);
    assert_eq!(tab_view(core).path, r"E:\arch");
    assert_eq!(under_cursor(core), "a.7z");
}

const BAD: [ListError; 2] = [
    ListError::Archive(ArchiveFault::Damaged),
    ListError::Archive(ArchiveFault::Unsupported),
];

/// A tab of the session, deep in an archive that can no longer be read: nowhere to go back to.
#[test]
fn a_tab_deep_in_a_damaged_archive_goes_to_its_folder() {
    for error in BAD {
        let (mut core, feed) = super::tests::at(r"E:\arch\a.7z\x\y");
        let place = inside(r"E:\arch\a.7z", "x/y", "");
        core.on_place(feed.job.tab, feed.job.generation, place);
        let fx = feed.fail(&mut core, error);
        assert!(tab_view(&core).alert.is_some(), "{error:?}");
        left(&mut core, &fx);
        assert!(tab_view(&core).alert.is_some(), "it still says why");
    }
}

/// The list shown was good, the archive no longer is: its folders above cannot be listed either.
#[test]
fn backspace_leaves_an_archive_damaged_since() {
    for error in BAD {
        let mut core = deep();
        let fx = act(&mut core, Action::Parent);
        let fx = unread(&mut core, &fx, "x", error);
        left(&mut core, &fx);
        assert!(tab_view(&core).alert.is_some());
    }
    // protected since: asked, and « Annuler » leaves it too, without a word
    let mut core = deep();
    let fx = act(&mut core, Action::Parent);
    assert!(unread(&mut core, &fx, "x", NEEDED).list.is_empty());
    let fx = core.dialog_cancel(core.dialog_shown());
    left(&mut core, &fx);
    assert_eq!(tab_view(&core).alert, None);
}

/// Elsewhere than up, or read again where it is, the list shown is still good to go back to.
#[test]
fn a_good_list_of_a_damaged_archive_stays() {
    for action in [Action::Open, Action::Refresh] {
        let mut core = deep();
        on(&mut core, "z");
        let fx = act(&mut core, action);
        let inner = if action == Action::Open {
            "x/y/z"
        } else {
            "x/y"
        };
        let fx = unread(&mut core, &fx, inner, BAD[0]);
        assert!(fx.list.is_empty(), "{fx:?}");
        assert_eq!(tab_view(&core).path, r"E:\arch\a.7z\x\y");
        assert!(tab_view(&core).alert.is_some());
    }
}

/// In `x\y` of `a.7z`, listed: `..`, `z`.
fn deep() -> Core {
    let (mut core, mut feed) = super::tests::at(r"E:\arch\a.7z\x\y");
    let place = inside(r"E:\arch\a.7z", "x/y", "7z");
    core.on_place(feed.job.tab, feed.job.generation, place);
    feed.batch(&mut core, vec![dir("z")], true);
    core
}
