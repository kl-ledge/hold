//! The settings file (lot 6): written over the document read, never rewritten unchanged,
//! read again when it changes outside Hold, never written over when it no longer reads.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use hold_core::keymap::Action;
use hold_core::settings::{self, Letters};
use hold_core::state::{Effects, SettingChange, SettingsFile};

use super::{Rig, rig_on, temp_settings};
use crate::hub::FRAME;
use crate::settings_file::SettingsStart;

/// A file written by hand: its own key, its own order and indentation. At the current
/// version: an older one is written once at launch (`settings_file`'s tests).
const BY_HAND: &str =
    "{\n    \"mine\": { \"kept\": true },\n    \"showHidden\": false,\n    \"version\": 3\n}\n";

/// A rig whose settings file holds `text`, read as at launch.
fn started_from(text: &str) -> (PathBuf, Rig) {
    let path = temp_settings();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let read = settings::read(&bytes).unwrap();
    let start = SettingsStart {
        path: path.clone(),
        read: Some((read.document, bytes)),
        unwritten: false,
    };
    let r = rig_on(read.settings, Some(start), FRAME, None);
    r.ready();
    (path, r)
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn json(path: &Path) -> serde_json::Value {
    serde_json::from_str(&text(path)).unwrap()
}

/// Waits until `ok` holds, for at most 10 s.
#[track_caller]
fn until(ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < end, "not in time");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn file_state(r: &Rig) -> SettingsFile {
    r.hub.intent_wait(|_| Effects::default());
    r.hub.snapshot().settings.file
}

fn disk(r: &Rig) -> &crate::settings_file::SettingsDisk {
    r.hub.inner.saver.as_ref().expect("a settings file")
}

fn cleanup(path: &Path) {
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn an_unchanged_file_is_not_rewritten() {
    let (path, r) = started_from(BY_HAND);
    r.hub.intent(|core| core.act(Action::Down, 10, 1));
    r.hub.intent_wait(|core| core.act(Action::Up, 10, 1));
    r.hub.flush();
    // (and the thread's own round, a second later)
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(text(&path), BY_HAND);
    cleanup(&path);
}

#[test]
fn a_change_keeps_what_was_written_by_hand() {
    let (path, r) = started_from(BY_HAND);
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    r.hub.flush();
    let v = json(&path);
    assert_eq!(v["showHidden"], true);
    assert_eq!(v["mine"]["kept"], true);
    let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
    assert_eq!(keys[..3], ["mine", "showHidden", "version"]);
    cleanup(&path);
}

#[test]
fn a_hand_edit_is_reloaded() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(
        &path,
        r#"{ "version": 2, "letters": "quickJump", "keymap": [{ "action": "tabNew", "keys": ["Ctrl+N"] }] }"#,
    )
    .unwrap();
    // (the thread looks at the file each second)
    let s = r.until(|s| matches!(s.settings.file, SettingsFile::Reloaded { .. }));
    assert_eq!(s.letters, Letters::QuickJump);
    assert!(
        s.keymap
            .iter()
            .any(|b| b.action == Action::TabNew && b.keys == "Ctrl+N")
    );
    cleanup(&path);
}

#[test]
fn agents_turned_off_by_hand_reach_the_app() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(&path, r#"{ "version": 2, "agents": false }"#).unwrap();
    until(|| r.app.agents.load(Ordering::SeqCst) == 1);
    assert!(!r.hub.settings().agents);
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::FunctionBar(false)));
    r.hub.flush();
    assert_eq!(json(&path)["agents"], false, "kept by a save");
    assert_eq!(r.app.agents.load(Ordering::SeqCst), 1);
    cleanup(&path);
}

/// As after a launch that moved an unreadable file aside.
#[test]
fn agents_held_at_launch_come_back_with_a_file_repaired() {
    let path = temp_settings();
    let r = super::rig(Some(path.clone()));
    r.hub.intent_wait(|core| {
        core.hold_agents();
        core.apply_setting(SettingChange::FunctionBar(false))
    });
    r.hub.flush();
    assert_eq!(json(&path)["agents"], true, "the hold is not written");
    // (Hold's own file is no file read)
    assert!(!disk(&r).check_now());
    assert!(!r.hub.agents_may_connect());
    assert_eq!(r.app.agents.load(Ordering::SeqCst), 0);

    // broken again: still held; then repaired, `agents` left as it was
    std::fs::write(&path, "{ broken").unwrap();
    disk(&r).check_now();
    assert!(matches!(file_state(&r), SettingsFile::Broken { .. }));
    assert!(!r.hub.agents_may_connect());
    std::fs::write(&path, r#"{ "version": 2 }"#).unwrap();
    until(|| r.app.agents.load(Ordering::SeqCst) == 1);
    assert!(r.hub.agents_may_connect());
    cleanup(&path);
}

#[test]
fn own_writes_are_not_reloaded() {
    let (path, r) = started_from(BY_HAND);
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::FunctionBar(false)));
    r.hub.flush();
    assert!(!disk(&r).check_now(), "Hold's own write is not read again");
    assert_eq!(file_state(&r), SettingsFile::Ok);
    cleanup(&path);
}

#[test]
fn a_broken_file_is_not_overwritten() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(&path, "{ \"version\": 2, broken").unwrap();
    disk(&r).check_now();
    assert!(matches!(file_state(&r), SettingsFile::Broken { .. }));
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    r.hub.flush();
    std::thread::sleep(Duration::from_millis(1300));
    assert_eq!(text(&path), "{ \"version\": 2, broken");
    // the change holds in memory
    assert!(r.hub.snapshot().show_hidden);
    cleanup(&path);
}

#[test]
fn a_repaired_file_resumes_writing() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(&path, "{ broken").unwrap();
    disk(&r).check_now();
    assert!(matches!(file_state(&r), SettingsFile::Broken { .. }));
    std::fs::write(&path, "{ \"repaired\": 1, \"version\": 2 }").unwrap();
    assert!(disk(&r).check_now());
    assert!(matches!(file_state(&r), SettingsFile::Reloaded { .. }));
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::FunctionBar(false)));
    r.hub.flush();
    let v = json(&path);
    assert_eq!(v["repaired"], 1);
    assert_eq!(v["functionBar"], false);
    cleanup(&path);
}

/// A change waiting while the file does not read is kept, and the thread looks at the file
/// once a second, not in a loop (review of PR 2, point 1).
#[test]
fn a_broken_file_with_a_change_waiting_is_not_read_in_a_loop() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(&path, "{ \"version\": 2, broken").unwrap();
    disk(&r).check_now();
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    std::thread::sleep(Duration::from_millis(300));
    let (reads_before, (waits_before, early_before)) = (disk(&r).reads(), disk(&r).waits());
    let since = Instant::now();
    std::thread::sleep(Duration::from_secs(2));
    let reads = disk(&r).reads() - reads_before;
    let (waits, early) = disk(&r).waits();
    let (waits, early) = (waits - waits_before, early - early_before);
    let said = format!(
        "the settings thread read the file {reads} times in {:?}, after {waits} waits, \
         {early} of them woken early",
        since.elapsed()
    );
    // each look at the file follows a wait (one begun before counted at most): a loop looks
    // without waiting, thousands of times
    assert!(reads <= waits + 1, "{said}");
    // the waits are the time's, a second each, on a loaded machine too; one ends early when
    // a change is offered, or when Windows wakes the thread without one (spurious wakeups
    // are allowed), which a CI run saw: 5 reads in 2.0 s (#48). Never over and over.
    let rounds = since.elapsed().as_millis() / crate::settings_file::CHECK_EVERY.as_millis();
    assert!((waits - early) as u128 <= rounds + 1, "{said}");
    assert!(early as u128 <= rounds + 2, "{said}");
    // repaired: the change made meanwhile is written, the repair kept
    std::fs::write(&path, "{ \"repaired\": 1, \"version\": 2 }").unwrap();
    until(|| json(&path).get("showHidden") == Some(&serde_json::json!(true)));
    assert_eq!(json(&path)["repaired"], 1);
    cleanup(&path);
}

/// A file Hold cannot read now (held by an editor under Windows) is not written over
/// unseen; the change waits and is written once it reads (review of PR 2, point 3).
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_now_is_not_written_over() {
    use std::os::unix::fs::PermissionsExt;
    let (path, r) = started_from(BY_HAND);
    let by_hand = "{ \"mine\": 3, \"version\": 2 }";
    std::fs::write(&path, by_hand).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        // (run as root: every file reads)
        cleanup(&path);
        return;
    }
    // (looked at while it still cannot be read: once readable, the settings thread may read
    // it and then rightly write, before the test looks; a write replaces the file)
    let seen = |path: &std::path::Path| {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(path).unwrap();
        (m.ino(), m.len(), m.mtime_nsec(), m.mtime())
    };
    let before = seen(&path);
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::FunctionBar(false)));
    r.hub.flush();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(seen(&path), before, "not written over unseen");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    until(|| json(&path).get("functionBar") == Some(&serde_json::json!(false)));
    assert_eq!(json(&path)["mine"], 3);
    cleanup(&path);
}

/// An edit made by hand just before Hold writes (or quits) is read, not written over.
#[test]
fn a_hand_edit_is_never_written_over() {
    let (path, r) = started_from(BY_HAND);
    std::fs::write(
        &path,
        "{ \"mine\": 2, \"version\": 2, \"letters\": \"quickJump\" }",
    )
    .unwrap();
    // a change made in the window before Hold has looked at the file
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::FunctionBar(false)));
    r.hub.flush();
    assert_eq!(json(&path)["mine"], 2);
    assert_eq!(json(&path)["letters"], "quickJump");
    // the file read again is in the state, with the window's change of another key; Hold
    // writes both (plan, point 3)
    until(|| r.hub.snapshot().letters == Letters::QuickJump);
    assert!(!r.hub.snapshot().function_bar, "the window's change stays");
    until(|| json(&path).get("functionBar") == Some(&serde_json::json!(false)));
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::Editor(Some("ed.exe".into()))));
    r.hub.flush();
    let v = json(&path);
    assert_eq!(v["mine"], 2);
    assert_eq!(v["letters"], "quickJump");
    assert_eq!(v["editor"], "ed.exe");
    assert_eq!(v["functionBar"], false);
    cleanup(&path);
}

#[test]
fn a_removed_file_is_written_again_at_the_next_change() {
    let (path, r) = started_from(BY_HAND);
    std::fs::remove_file(&path).unwrap();
    assert!(!disk(&r).check_now());
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    r.hub.flush();
    assert_eq!(json(&path)["showHidden"], true);
    cleanup(&path);
}

#[test]
fn the_keys_are_exported_and_imported_off_the_window_s_thread() {
    use hold_core::keymap::{KeyResolve, KeyTry};
    use hold_core::state::{KeyDone, KeymapPreview};
    let (path, r) = started_from(BY_HAND);
    assert!(matches!(
        r.hub.keymap_try(Action::Favorites, 0, "Alt+ArrowDown"),
        KeyTry::Taken { .. }
    ));
    r.hub.intent_wait(|core| {
        core.keymap_set(
            Action::Favorites,
            0,
            Some("Ctrl+Shift+D".into()),
            KeyResolve::Take,
        )
    });
    let file = path.with_file_name("hold-raccourcis.json");
    let to = file.clone();
    r.hub.intent_wait(move |core| core.keymap_export(to));
    let said = |r: &Rig| {
        r.hub.intent_wait(|_| Effects::default());
        r.hub.snapshot().settings.last.map(|l| l.change)
    };
    until(|| {
        matches!(
            said(&r),
            Some(SettingChange::Key(KeyDone::Exported { changes: 1, .. }))
        )
    });
    let written: serde_json::Value = json(&file);
    assert_eq!(written["format"], "hold-keymap");
    assert_eq!(written["keymap"][0]["keys"][0], "Ctrl+Shift+D");
    // back to the defaults, then the file imported
    r.hub.intent_wait(|core| core.keymap_reset(None));
    r.hub.intent_wait(|core| core.settings_window_open(true));
    let from = file.clone();
    r.hub.intent_wait(move |core| core.keymap_preview(from));
    until(|| {
        r.hub.intent_wait(|_| Effects::default());
        matches!(
            r.hub.snapshot().settings.keys.and_then(|k| k.preview),
            Some(KeymapPreview::Ready { new: 1, .. })
        )
    });
    let from = file.clone();
    r.hub.intent_wait(move |core| core.keymap_import(from));
    until(|| {
        matches!(
            said(&r),
            Some(SettingChange::Key(KeyDone::Imported { changes: 1, new: 1 }))
        )
    });
    // a file that is not there: Windows' reason, nothing changed
    let gone = path.with_file_name("nowhere.json");
    r.hub.intent_wait(move |core| core.keymap_preview(gone));
    until(|| {
        r.hub.intent_wait(|_| Effects::default());
        matches!(
            r.hub.snapshot().settings.keys.and_then(|k| k.preview),
            Some(KeymapPreview::Unreadable { .. })
        )
    });
    r.hub.flush();
    assert_eq!(json(&path)["keymap"][0]["action"], "favorites");
    let _ = std::fs::remove_file(&file);
    cleanup(&path);
}

/// « Les réglages ne peuvent pas être enregistrés »: saves that keep failing (a folder holds
/// the temporary file's name) reach the snapshot after about 5 s, the file's own state
/// unchanged; the first save that works takes it away.
#[test]
fn saves_that_keep_failing_reach_the_snapshot_and_go_when_one_works() {
    let (path, r) = started_from(BY_HAND);
    let tmp = path.with_file_name("settings.json.tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    until(|| {
        r.hub.intent_wait(|_| Effects::default());
        r.hub.snapshot().settings.not_saved.is_some()
    });
    let s = r.hub.snapshot().settings;
    assert_eq!(s.file, SettingsFile::Ok);
    assert_eq!(s.not_saved.unwrap().path, path.display().to_string());
    std::fs::remove_dir(&tmp).unwrap();
    until(|| {
        r.hub.intent_wait(|_| Effects::default());
        r.hub.snapshot().settings.not_saved.is_none()
    });
    assert_eq!(json(&path)["showHidden"], true);
    cleanup(&path);
}

/// Goes to `dir` in the first tab and waits for its listing.
fn go(r: &Rig, dir: &'static str) {
    let tab = r.hub.snapshot().panes[0].tab.id;
    r.hub.intent(move |core| core.navigate(tab, dir));
    r.until(|s| {
        s.panes[0].tab.path == dir
            && s.panes[0].tab.listing == hold_core::snapshot::ListingState::Ready
    });
}

fn recents(path: &Path) -> Vec<String> {
    serde_json::from_value(json(path)["recentFolders"].clone()).unwrap_or_default()
}

#[test]
fn navigating_writes_the_file_once_in_2_s_at_most() {
    let (path, r) = started_from(BY_HAND);
    go(&r, r"D:\x\sous");
    // (written at once, it would be there already)
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(text(&path), BY_HAND, "the navigation waits");
    go(&r, r"D:\x");
    go(&r, r"D:\x\sous");
    until(|| recents(&path).first().map(String::as_str) == Some(r"D:\x\sous"));
    assert_eq!(recents(&path), [r"D:\x\sous", r"D:\x"]);
    cleanup(&path);
}

/// Navigations that never stop do not put the write off: the first is written about 2 s after
/// it, while the next ones go on.
#[test]
fn navigating_on_and_on_is_written_2_s_after_the_first() {
    let (path, r) = started_from(BY_HAND);
    let start = Instant::now();
    let mut written = None;
    for dir in [r"D:\x\sous", r"D:\x"].into_iter().cycle() {
        if start.elapsed() > Duration::from_secs(4) {
            break;
        }
        go(&r, dir);
        if written.is_none() && text(&path) != BY_HAND {
            written = Some(start.elapsed());
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let written = written.expect("written while navigating");
    assert!(written < Duration::from_secs(3), "{written:?}");
    cleanup(&path);
}

#[test]
fn a_setting_changed_after_a_navigation_is_written_at_once() {
    let (path, r) = started_from(BY_HAND);
    go(&r, r"D:\x\sous");
    let t = Instant::now();
    r.hub
        .intent_wait(|core| core.apply_setting(SettingChange::ShowHidden(true)));
    until(|| json(&path)["showHidden"] == true);
    assert!(
        t.elapsed() < Duration::from_millis(1500),
        "{:?}",
        t.elapsed()
    );
    assert_eq!(recents(&path)[0], r"D:\x\sous", "the navigation with it");
    cleanup(&path);
}

#[test]
fn quitting_writes_a_navigation_waiting() {
    let (path, r) = started_from(BY_HAND);
    go(&r, r"D:\x\sous");
    r.hub.flush();
    assert_eq!(recents(&path)[0], r"D:\x\sous");
    cleanup(&path);
}

#[test]
fn a_connection_created_is_in_the_file_when_create_answers() {
    let (path, r) = started_from(BY_HAND);
    let form = serde_json::json!({ "name": "nas", "kind": "smb", "share": r"\\nas\photos",
        "account": "windows", "user": "", "letter": null, "remember": true });
    let draft = hold_core::state::connection_draft(&form).unwrap();
    let answer = r.hub.connection_create(draft, None, false).unwrap();
    let id = answer.id.expect("created");
    // written by the call itself, not by the settings thread's next round
    let written = json(&path);
    let book = written["connections"]
        .as_array()
        .expect("the connections written");
    assert_eq!(book[0]["id"], serde_json::json!(id.to_string()));
    assert_eq!(book[0]["share"], serde_json::json!(r"\\nas\photos"));
    assert_eq!(written["mine"], serde_json::json!({ "kept": true }));
    // a refusal writes nothing more
    let again = hold_core::state::connection_draft(&form).unwrap();
    let refused = r.hub.connection_create(again, None, false).unwrap();
    assert!(refused.id.is_none());
    assert_eq!(json(&path)["connections"].as_array().unwrap().len(), 1);
    cleanup(&path);
}

#[test]
fn the_toolbar_s_programs_are_looked_for_off_the_state_s_lock() {
    let (path, r) = started_from(
        r#"{ "version": 3, "shortcuts": [{ "name": "Dessin", "program": "C:\\absent\\dessin.exe", "give": "none" }] }"#,
    );
    until(|| (r.hub.snapshot().shortcuts.items.iter()).any(|i| i.missing));
    // a file's size and last write, for its icon; a folder is no program
    let (size, at) = crate::hub::program_facts(&path).expect("a file");
    assert_eq!(size, text(&path).len() as u64);
    assert!(at > 1_700_000_000_000);
    assert_eq!(crate::hub::program_facts(path.parent().unwrap()), None);
    cleanup(&path);
}
