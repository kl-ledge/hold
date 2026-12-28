//! Entering an archive and browsing it like a folder (lot 4, task 9). The listing is played by
//! hand, and says where it is before its entries, as the listing service does.

use std::path::{Path, PathBuf};

use super::clip_tests::text_of;
use super::tests::{Feed, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::archive::{ArchiveFault, ArchivePlace, Place};
use crate::keymap::Action;
use crate::listing::{Changed, Changes, FolderSize, ListError};
use crate::ops::{OnConflict, Work};
use crate::settings::{PaneSession, Session, TabSession};

pub(super) fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

/// A folder of an archive Hold does not change (what the engine says of a RAR, an ISO…; the tests
/// of the refusals are written with a zip).
pub(super) fn inside(file: &str, inner: &str) -> Place {
    Place::Archive(ArchivePlace {
        file: file.into(),
        inner: inner.into(),
        kind: "zip".into(),
        editable: false,
    })
}

/// A folder of an archive Hold changes (lot 8).
pub(super) fn editable_inside(file: &str, inner: &str) -> Place {
    Place::Archive(ArchivePlace {
        file: file.into(),
        inner: inner.into(),
        kind: "zip".into(),
        editable: true,
    })
}

/// The cursor on the row named `name`.
pub(super) fn on(core: &mut Core, name: &str) {
    let v = tab_view(core);
    let row = names(core).iter().position(|n| n == name).expect("a row");
    core.cursor_to(v.id, v.generation, row as u32);
}

/// `E:\arch`: `..`, `docs`, `a.zip`, `b.docx`, `z.txt`.
pub(super) fn disk() -> Core {
    let mut core = listed(
        r"E:\arch",
        vec![
            file("z.txt", 1),
            file("b.docx", 5),
            dir("docs"),
            file("a.zip", 10),
        ],
    );
    core.set_drives(vec![crate::drive::Drive {
        root: r"E:\".into(),
        letter: 'E',
        label: String::new(),
        kind: crate::drive::DriveKind::Fixed,
        total: 2 << 30,
        free: 1 << 30,
        no_media: false,
        share: None,
    }]);
    core
}

/// Answers the listing `fx` starts as from inside `E:\arch\a.zip`.
pub(super) fn answer(core: &mut Core, fx: &Effects, inner: &str, entries: Vec<Entry>) -> Feed {
    let mut feed = Feed::of(fx);
    core.on_place(
        feed.job.tab,
        feed.job.generation,
        inside(r"E:\arch\a.zip", inner),
    );
    assert!(feed.batch(core, entries, true));
    let _ = core.on_listed(feed.job.tab);
    feed
}

fn root() -> Vec<Entry> {
    vec![dir("photos"), file("lisez.txt", 3), file("prog.exe", 7)]
}

/// Inside `E:\arch\a.zip`, entered with Enter: `..`, `photos`, `lisez.txt`, `prog.exe`.
pub(super) fn entered() -> Core {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    answer(&mut core, &fx, "", root());
    core
}

/// Inside `photos` of that archive: `..`, `été`, `mer.jpg`.
pub(super) fn deeper() -> Core {
    let mut core = entered();
    on(&mut core, "photos");
    let fx = act(&mut core, Action::Open);
    answer(
        &mut core,
        &fx,
        "photos",
        vec![dir("été"), file("mer.jpg", 4)],
    );
    core
}

fn started(fx: &Effects) -> &Path {
    &fx.list.last().expect("a listing").dir
}

fn watched(core: &mut Core) -> (PathBuf, u64, TabId) {
    let w = core.watches().remove(0);
    (w.dir, w.epoch, w.tab)
}

/// `name` of the archive's folder changed: it is `now`.
fn changed(core: &mut Core, name: &str, now: Option<Entry>) -> Effects {
    let (_, epoch, tab) = watched(core);
    core.on_changes(
        tab,
        epoch,
        Changes::Names {
            changed: vec![Changed {
                name: name.into(),
                entry: now,
            }],
            renamed: Vec::new(),
        },
    )
}

#[test]
fn enter_opens_a_zip_and_runs_a_docx() {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    assert!(fx.open.is_empty());
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
    let mut core = disk();
    on(&mut core, "b.docx");
    let fx = act(&mut core, Action::Open);
    assert!(fx.list.is_empty());
    assert_eq!(fx.open[0].name, "b.docx");
    // a double click as Enter
    let mut core = disk();
    let v = tab_view(&core);
    let fx = core.open_row(v.id, v.generation, 2);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
    // a locked tab opens it in a new one
    let mut core = disk();
    act(&mut core, Action::TabLock);
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    answer(&mut core, &fx, "", root());
    assert_eq!(core.snapshot().panes[0].tabs.len(), 2);
    assert_eq!(tab_view(&core).path, r"E:\arch\a.zip");
}

/// An archive in an archive is a file like another: it opens with its program.
#[test]
fn an_archive_in_the_archive_is_a_file() {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    answer(&mut core, &fx, "", vec![file("dedans.zip", 1)]);
    on(&mut core, "dedans.zip");
    assert!(act(&mut core, Action::EnterArchive).is_empty());
    let fx = act(&mut core, Action::Open);
    assert!(fx.list.is_empty());
    assert!(matches!(&fx.ops[0].work, Work::OpenMember { member, .. }
        if member.path == "dedans.zip"));
}

#[test]
fn ctrl_page_down_enters_both_and_folders() {
    let mut core = disk();
    on(&mut core, "docs");
    let fx = act(&mut core, Action::EnterArchive);
    assert_eq!(started(&fx), Path::new(r"E:\arch\docs"));
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::EnterArchive);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
    // a name that says nothing: its content is looked at by a worker
    let mut core = disk();
    on(&mut core, "b.docx");
    let fx = act(&mut core, Action::EnterArchive);
    assert!(fx.list.is_empty() && fx.open.is_empty());
    let job = fx.look[0].clone();
    assert_eq!(job.path, Path::new(r"E:\arch\b.docx"));
    let fx = core.on_looked(job.tab, job.path.clone(), true);
    assert_eq!(started(&fx), Path::new(r"E:\arch\b.docx"));
    // no archive: nothing
    let mut core = disk();
    on(&mut core, "z.txt");
    let job = act(&mut core, Action::EnterArchive).look.remove(0);
    assert!(
        core.on_looked(job.tab, job.path.clone(), false).is_empty(),
        "no archive"
    );
    // the cursor went elsewhere meanwhile: the answer is late
    on(&mut core, "docs");
    assert!(core.on_looked(job.tab, job.path, true).is_empty(), "late");
    // nothing on `..`
    act(&mut core, Action::First);
    assert!(act(&mut core, Action::EnterArchive).is_empty());
}

#[test]
fn parent_at_the_root_puts_the_cursor_on_the_archive() {
    let mut core = deeper();
    let fx = act(&mut core, Action::Parent);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
    answer(&mut core, &fx, "", root());
    assert_eq!(under_cursor(&core), "photos");
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::Open);
    assert_eq!(started(&fx), Path::new(r"E:\arch"));
    Feed::of(&fx).batch(&mut core, vec![dir("docs"), file("a.zip", 10)], true);
    assert_eq!(under_cursor(&core), "a.zip");
    let v = tab_view(&core);
    assert_eq!(v.archive, None);
    assert!(v.free.is_some());
    assert!(!v.summary.contains("archive"));
}

#[test]
fn archives_sort_with_files() {
    let core = disk();
    assert_eq!(names(&core), ["..", "docs", "a.zip", "b.docx", "z.txt"]);
}

#[test]
fn history_favorites_session_keep_the_path() {
    let mut core = deeper();
    let v = tab_view(&core);
    assert_eq!(v.path, r"E:\arch\a.zip\photos");
    let crumbs: Vec<&str> = v.crumbs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(crumbs, ["E:", "arch", "a.zip", "photos"]);
    core.favorite_add(v.id);
    assert!(tab_view(&core).favorite);
    let settings = core.settings();
    assert_eq!(settings.session.panes[0].tabs[0].path, v.path);
    // back, then forward
    let fx = act(&mut core, Action::Back);
    answer(&mut core, &fx, "", root());
    let fx = act(&mut core, Action::Forward);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    // the next launch, and the favourite, go there
    let mut core = Core::new(settings, PathBuf::from(r"E:\"), Env::plain());
    let fx = core.start();
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\arch");
    Feed::of(&fx).batch(&mut core, vec![file("a.zip", 10)], true);
    let path = core.snapshot().favorites[0].path.clone().unwrap();
    let fx = core.favorite_open(tab, &path);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    // and `cd`
    let fx = core.on_command_folder(tab, r"E:\arch\a.zip".into());
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
}

#[test]
fn folder_size_from_the_table() {
    let mut core = entered();
    on(&mut core, "photos");
    for action in [Action::Mark, Action::FolderSizes] {
        let mut core = entered();
        on(&mut core, "photos");
        let fx = act(&mut core, action);
        let job = fx.sizes[0].clone();
        assert_eq!(job.path, Path::new(r"E:\arch\a.zip\photos"));
        let revision = core.kept_revision();
        let size = FolderSize {
            bytes: 2048,
            partial: false,
        };
        core.on_size(job.tab, job.epoch, job.walk, size);
        let v = tab_view(&core);
        let row = core.rows(v.id, v.generation, 1, 1).unwrap().rows.remove(0);
        assert_eq!(row.2, "2,0\u{a0}Ko");
        assert_eq!(core.kept_revision(), revision, "never kept on the disk");
        assert!(core.kept_entries().is_empty());
        // the archive changed: walked again in the new table
        let fx = changed(&mut core, "a.zip", Some(file("a.zip", 11)));
        assert_eq!(fx.sizes.len(), 1);
    }
    // a size kept from when this path was a real folder is not the archive's
    let mut kept = crate::sizes_cache::KeptSizes::default();
    kept.keep(
        Path::new(r"E:\arch\a.zip\photos"),
        1,
        false,
        crate::sizes_cache::now_secs(),
    );
    let fx = core.set_kept(kept);
    assert!(fx.sizes.is_empty());
    let v = tab_view(&core);
    let row = core.rows(v.id, v.generation, 1, 1).unwrap().rows.remove(0);
    assert_eq!(row.2, "<DOSSIER>");
}

#[test]
fn vanished_archive_climbs() {
    let mut core = deeper();
    assert_eq!(
        watched(&mut core).0,
        Path::new(r"E:\arch"),
        "the archive's folder"
    );
    // another file of that folder: nothing
    assert!(changed(&mut core, "z.txt", None).is_empty());
    assert_eq!(names(&core), ["..", "été", "mer.jpg"]);
    let fx = changed(&mut core, "a.zip", None);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    let fx = Feed::of(&fx).fail(&mut core, ListError::NotFound);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
    let fx = Feed::of(&fx).fail(&mut core, ListError::NotFound);
    assert_eq!(started(&fx), Path::new(r"E:\arch"));
    Feed::of(&fx).batch(&mut core, vec![file("z.txt", 1)], true);
    let v = tab_view(&core);
    assert_eq!(v.path, r"E:\arch");
    assert_eq!(v.archive, None);
    assert_eq!(
        v.alert.unwrap().text(),
        r"Ce dossier n'existe plus : E:\arch\a.zip\photos"
    );
}

#[test]
fn a_changed_archive_is_listed_again() {
    let mut core = deeper();
    on(&mut core, "mer.jpg");
    act(&mut core, Action::Mark);
    let fx = changed(&mut core, "A.ZIP", Some(file("a.zip", 12)));
    assert_eq!(names(&core), ["..", "été", "mer.jpg"], "shown meanwhile");
    answer(
        &mut core,
        &fx,
        "photos",
        vec![file("mer.jpg", 4), file("port.jpg", 4)],
    );
    assert_eq!(names(&core), ["..", "mer.jpg", "port.jpg"]);
    assert_eq!(under_cursor(&core), "mer.jpg");
    assert_eq!(tab_view(&core).marked, 1);
    // the folder is no longer in it: the first parent that is
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 13)));
    let fx = Feed::of(&fx).fail(&mut core, ListError::NotFound);
    answer(&mut core, &fx, "", vec![file("lisez.txt", 3)]);
    let v = tab_view(&core);
    assert_eq!(v.path, r"E:\arch\a.zip");
    assert!(v.archive.is_some());
}

#[test]
fn a_change_while_the_archive_is_read_is_not_missed() {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    assert_eq!(
        watched(&mut core).0,
        Path::new(r"E:\arch"),
        "from the start: Enter was on a file"
    );
    assert!(changed(&mut core, "a.zip", Some(file("a.zip", 11))).is_empty());
    let mut feed = Feed::of(&fx);
    core.on_place(
        feed.job.tab,
        feed.job.generation,
        inside(r"E:\arch\a.zip", ""),
    );
    feed.batch(&mut core, root(), true);
    let fx = core.on_listed(feed.job.tab);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip"));
}

#[test]
fn a_part_of_the_set_is_the_archive() {
    use crate::archive::same_archive;
    for (archive, changed) in [
        ("a.zip", "A.zip"),
        ("a.7z.001", "a.7z.002"),
        ("a.part1.rar", "a.PART12.rar"),
        ("a.rar", "a.r00"),
        ("a.r01", "a.rar"),
    ] {
        assert!(same_archive(archive, changed), "{archive} {changed}");
    }
    for (archive, changed) in [
        ("a.zip", "a.rar"),
        ("a.zip", "a.zip.part"),
        ("a.7z.001", "b.7z.002"),
        ("a.part1.rar", "a.rar"),
        ("a.zip", "a.r00"),
    ] {
        assert!(!same_archive(archive, changed), "{archive} {changed}");
    }
}

#[test]
fn summary_says_inside() {
    let mut core = entered();
    let v = tab_view(&core);
    assert_eq!(
        v.summary,
        "1 dossier · 2 fichiers, 10\u{a0}o · dans l'archive"
    );
    assert_eq!(v.archive.as_deref(), Some("archive zip, lecture seule"));
    assert_eq!(v.free, None);
    let fx = core.quick_filter(v.id, "li");
    super::tests::run_sorts(&mut core, &fx);
    assert!(
        tab_view(&core)
            .summary
            .ends_with("filtre « li » · dans l'archive")
    );
    let v = tab_view(&disk());
    assert_eq!(v.archive, None);
    assert!(v.free.is_some());
}

#[test]
fn icons_by_type_only() {
    let mut core = deeper();
    for view in [Action::ViewDetails, Action::ViewIcons] {
        act(&mut core, view);
        let v = tab_view(&core);
        let page = core.rows(v.id, v.generation, 0, 10).unwrap();
        assert!(page.paths.is_empty(), "no path for the shell");
        for row in &page.rows {
            assert!(row.5.as_deref().unwrap().starts_with("t:"), "{row:?}");
        }
    }
    let mut core = entered();
    let v = tab_view(&core);
    let page = core.rows(v.id, v.generation, 0, 10).unwrap();
    assert!(page.paths.is_empty());
    assert_eq!(page.rows[3].5.as_deref(), Some("t:exe:16"));
    // the quick view's too
    on(&mut core, "prog.exe");
    act(&mut core, Action::QuickView);
    assert_eq!(core.preview_icon(), None);
    let icon = core.snapshot().preview.unwrap().icon;
    assert!(icon.starts_with("t:exe:"), "{icon}");
}

#[test]
fn an_archive_not_read_leaves_the_tab_where_it_was() {
    for (fault, text) in [
        (
            ArchiveFault::Unsupported,
            "Cette archive n'est pas prise en charge.",
        ),
        (
            ArchiveFault::Damaged,
            "Cette archive est abîmée ou incomplète.",
        ),
    ] {
        let mut core = disk();
        on(&mut core, "a.zip");
        let fx = act(&mut core, Action::Open);
        Feed::of(&fx).fail(&mut core, ListError::Archive(fault));
        let v = tab_view(&core);
        assert_eq!(v.path, r"E:\arch");
        assert_eq!(under_cursor(&core), "a.zip");
        assert_eq!(v.alert.unwrap().text(), text);
        assert_eq!(v.archive, None);
        assert!(v.free.is_some());
        assert_eq!(watched(&mut core).0, Path::new(r"E:\arch"));
        assert!(!core.in_archives());
        act(&mut core, Action::NewFolder);
        assert!(core.snapshot().dialog.is_some(), "a folder of the disk");
    }
}

#[test]
fn a_session_tab_in_an_archive_that_is_gone_climbs_quietly() {
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![TabSession {
                    path: r"E:\arch\a.zip\photos".into(),
                    sort: SortSpec::default(),
                    view: View::Details,
                    locked: false,
                    group_by: Default::default(),
                }],
                active: 0,
            }],
            active_pane: 0,
            split: false,
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"E:\"), Env::plain());
    let mut fx = core.start();
    for _ in 0..2 {
        fx = Feed::of(&fx).fail(&mut core, ListError::NotFound);
    }
    assert_eq!(started(&fx), Path::new(r"E:\arch"));
    Feed::of(&fx).batch(&mut core, vec![file("z.txt", 1)], true);
    let v = tab_view(&core);
    assert_eq!((v.path.as_str(), v.alert), (r"E:\arch", None));
}

#[test]
fn a_real_folder_named_like_an_archive_is_a_folder() {
    let mut core = disk();
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\arch\x.zip");
    let mut feed = Feed::of(&fx);
    core.on_place(tab, feed.job.generation, Place::Disk);
    feed.batch(&mut core, vec![file("a.txt", 1)], true);
    let v = tab_view(&core);
    assert_eq!(v.archive, None);
    assert_eq!(watched(&mut core).0, Path::new(r"E:\arch\x.zip"));
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_some());
}

#[test]
fn a_late_place_is_dropped() {
    let mut core = disk();
    on(&mut core, "a.zip");
    let late = Feed::of(&act(&mut core, Action::Open)).job;
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\arch\docs");
    assert!(!core.on_place(tab, late.generation, inside(r"E:\arch\a.zip", "")));
    Feed::of(&fx).batch(&mut core, Vec::new(), true);
    assert_eq!(tab_view(&core).archive, None);
}

#[test]
fn the_kind_stays_while_the_archive_is_read_again() {
    let mut core = deeper();
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 12)));
    let Place::Archive(mut unread) = inside(r"E:\arch\a.zip", "photos") else {
        unreachable!()
    };
    unread.kind.clear();
    let tab = tab_view(&core).id;
    core.on_place(tab, fx.list[0].generation, Place::Archive(unread));
    assert!(tab_view(&core).archive.is_some());
}

#[test]
fn a_new_tab_and_the_other_pane_are_in_the_archive_too() {
    let mut core = deeper();
    act(&mut core, Action::TabNew);
    assert!(tab_view(&core).archive.is_some());
    assert_eq!(watched(&mut core).0, Path::new(r"E:\arch"));
    let fx = act(&mut core, Action::TwoPanes);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    assert!(core.snapshot().panes[1].tab.archive.is_some());
}

#[test]
fn tables_are_kept_while_a_tab_is_inside() {
    let mut core = entered();
    assert!(core.in_archives());
    act(&mut core, Action::TabNew);
    let fx = act(&mut core, Action::Parent);
    Feed::of(&fx).batch(&mut core, Vec::new(), true);
    assert!(core.in_archives(), "the tab behind");
    act(&mut core, Action::TabCloseOthers);
    assert!(!core.in_archives());
}

const READ_ONLY: &str = "Cette archive est en lecture seule.";

pub(super) fn said(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

/// Inside, on an entry; and while the archive is read, however it was entered.
fn both_inside() -> [Core; 2] {
    let mut reading = disk();
    let tab = tab_view(&reading).id;
    reading.navigate(tab, r"E:\arch\a.zip");
    let mut listed = entered();
    on(&mut listed, "lisez.txt");
    [listed, reading]
}

/// Nothing was asked of the workers, and no window or field opened.
pub(super) fn did_nothing(core: &Core, fx: &Effects, what: &str) {
    assert!(fx.is_empty(), "{what} {fx:?}");
    let s = core.snapshot();
    assert_eq!(s.dialog, None, "{what}");
    assert_eq!(s.panes[0].tab.rename, None, "{what}");
    assert!(!core.has_ops(), "{what}");
}

/// Every action the spec refuses in an archive says so, and does nothing.
#[test]
fn every_refused_action_says_so() {
    let refused = [
        Action::Edit,
        Action::NewFile,
        Action::Duplicate,
        Action::MoveToOther,
        Action::RenameInPlace,
        Action::NewFolder,
        Action::Delete,
        Action::DeletePermanent,
        Action::ClipCut,
    ];
    for mut core in both_inside() {
        let tab = tab_view(&core).id;
        for action in refused {
            let fx = act(&mut core, action);
            did_nothing(&core, &fx, &format!("{action:?}"));
            assert_eq!(said(&core).as_deref(), Some(READ_ONLY), "{action:?}");
            // any other action takes it away
            act(&mut core, Action::First);
            assert_eq!(said(&core), None);
        }
        let fx = core.run_command("md neuf");
        did_nothing(&core, &fx, "md");
        assert_eq!(said(&core).as_deref(), Some(READ_ONLY), "md");
        act(&mut core, Action::First);
        // Ctrl V asked on the disk, its files read once inside
        let paste = vec![(PathBuf::from(r"E:\arch\z.txt"), false)];
        let fx = core.on_paste(tab, paste, false);
        did_nothing(&core, &fx, "paste");
        assert_eq!(said(&core).as_deref(), Some(READ_ONLY), "paste");
        // Ctrl V inside reads the clipboard first (lot 8): its files are refused as above, a text
        // or a picture is « Pas de collage ici. »
        act(&mut core, Action::First);
        let fx = act(&mut core, Action::ClipPaste);
        assert_eq!(fx.clip, [crate::state::ClipJob::Paste { tab }]);
        // (only the clipboard is read: nothing written, no operation, before the refusal)
        assert!(fx.ops.is_empty() && !core.has_ops(), "{fx:?}");
        let text = crate::paste::Pasted::Text("bonjour".into());
        let fx = core.on_clipped(tab, crate::paste::Clipped::Content(text), 0);
        did_nothing(&core, &fx, "paste a text");
        assert_eq!(said(&core).as_deref(), Some("Pas de collage ici."));
    }
    // from the viewer too, which shows the alert
    let mut core = entered();
    on(&mut core, "lisez.txt");
    act(&mut core, Action::View);
    let fx = act(&mut core, Action::Edit);
    assert!(fx.edit.is_empty() && core.snapshot().viewer.is_some());
    assert_eq!(said(&core).as_deref(), Some(READ_ONLY));
}

#[test]
fn copy_to_clipboard_is_refused_with_its_text() {
    for mut core in both_inside() {
        let fx = act(&mut core, Action::ClipCopy);
        did_nothing(&core, &fx, "Ctrl C");
        assert_eq!(
            said(&core).as_deref(),
            Some("Pour sortir ces fichiers de l'archive, copiez-les vers l'autre volet.")
        );
    }
    // the path and the names are only texts
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let fx = act(&mut core, Action::CopyPath);
    assert_eq!(text_of(&fx), r"E:\arch\a.zip\lisez.txt");
    assert_eq!(act(&mut core, Action::CopyNames).clip.len(), 1);
    assert_eq!(said(&core), None);
}

#[test]
fn alt_enter_does_nothing_inside() {
    for mut core in both_inside() {
        let fx = act(&mut core, Action::Properties);
        did_nothing(&core, &fx, "Alt Enter");
        assert_eq!(said(&core), None);
    }
}

// ---- the menu ---------------------------------------------------------------------------

/// The words of a menu's rows.
fn rows_of(job: &MenuJob) -> Vec<String> {
    crate::ctxmenu::extras_for(job.menu_for)
        .into_iter()
        .map(|r| r.label)
        .collect()
}

#[test]
fn menu_in_an_archive_has_only_holds_rows() {
    let one = [
        "Ouvrir",
        "Voir",
        "Copier vers l'autre volet",
        "Copier le chemin",
    ];
    let mut core = entered();
    let v = tab_view(&core);
    let ask = |core: &mut Core, at| {
        let g = tab_view(core).generation;
        core.context_menu(v.id, g, at, None).menus.remove(0)
    };
    for (at, rows) in [
        (MenuAt::Row(1), &one[..]),
        (MenuAt::Row(2), &one),
        (MenuAt::Selection, &one),
        (MenuAt::Background, &["Copier le chemin"]),
    ] {
        let job = ask(&mut core, at);
        assert_eq!(job.target, MenuTarget::Own, "nothing for the shell");
        assert_eq!(rows_of(&job), rows, "{at:?}");
    }
    let job = act(&mut core, Action::ContextMenu).menus.remove(0);
    assert_eq!(job.target, MenuTarget::Own);
    act(&mut core, Action::MarkAll);
    let job = ask(&mut core, MenuAt::Row(1));
    assert_eq!(job.target, MenuTarget::Own);
    assert_eq!(
        rows_of(&job),
        [
            "3 éléments",
            "Copier vers l'autre volet",
            "Copier les chemins"
        ]
    );
    // while the archive is read
    let [_, mut reading] = both_inside();
    let job = act(&mut reading, Action::ContextMenu).menus.remove(0);
    assert_eq!(job.target, MenuTarget::Own);
}

#[test]
fn the_menu_s_rows_act_on_its_entry() {
    use crate::ctxmenu::HoldAction;
    // row 1: photos, row 2: lisez.txt
    let choose = |row: u32, action: HoldAction| {
        let mut core = entered();
        let v = tab_view(&core);
        let fx = core.context_menu(v.id, v.generation, MenuAt::Row(row), None);
        act(&mut core, Action::First);
        let fx = core.on_menu(fx.menus[0].menu, MenuChoice::Hold(action));
        (core, fx)
    };
    let (_, fx) = choose(1, HoldAction::Open);
    assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
    let (core, _) = choose(2, HoldAction::View);
    assert_eq!(core.snapshot().viewer.unwrap().preview.name, "lisez.txt");
    let (_, fx) = choose(2, HoldAction::CopyPath);
    assert_eq!(text_of(&fx), r"E:\arch\a.zip\lisez.txt");
    let (core, _) = choose(2, HoldAction::CopyToOther);
    let text = core.snapshot().dialog.unwrap().text;
    assert_eq!(text, "Copier « lisez.txt » vers :");
    let (_, fx) = choose(2, HoldAction::Open);
    assert!(
        matches!(&fx.ops[0].work, Work::OpenMember { member, .. } if member.path == "lisez.txt")
    );
}

#[test]
fn a_menu_answered_from_elsewhere_does_nothing() {
    use crate::ctxmenu::HoldAction;
    // opened inside, the tab back on the disk
    let mut core = entered();
    let v = tab_view(&core);
    let menu = core
        .context_menu(v.id, v.generation, MenuAt::Row(2), None)
        .menus[0]
        .menu;
    let fx = act(&mut core, Action::Parent);
    Feed::of(&fx).batch(&mut core, vec![file("lisez.txt", 1)], true);
    let fx = core.on_menu(menu, MenuChoice::Hold(HoldAction::Open));
    assert!(fx.is_empty(), "{fx:?}");
    // opened on the disk, answered inside
    for (choice, text) in [
        (MenuChoice::Hold(HoldAction::Delete), Some(READ_ONLY)),
        (MenuChoice::NewFolder, Some(READ_ONLY)),
        (MenuChoice::Done, None),
    ] {
        let mut core = disk();
        let v = tab_view(&core);
        let menu = core
            .context_menu(v.id, v.generation, MenuAt::Row(2), None)
            .menus[0]
            .menu;
        let fx = act(&mut core, Action::Open);
        answer(&mut core, &fx, "", root());
        let fx = core.on_menu(menu, choice);
        did_nothing(&core, &fx, &format!("{choice:?}"));
        assert_eq!(said(&core).as_deref(), text);
    }
}

// ---- towards an archive -----------------------------------------------------------------

/// Two panes, the right one hidden: it was never listed.
pub(super) fn hidden_pane(left: &str, right: &str) -> Core {
    let pane = |path: &str| PaneSession {
        tabs: vec![TabSession {
            path: path.into(),
            sort: SortSpec::default(),
            view: View::Details,
            locked: false,
            group_by: Default::default(),
        }],
        active: 0,
    };
    let settings = Settings {
        session: Session {
            panes: vec![pane(left), pane(right)],
            active_pane: 0,
            split: false,
        },
        ..Settings::default()
    };
    Core::new(settings, PathBuf::from(r"E:\"), Env::plain())
}

/// Submits the window open with `text`: the destination, and whether it can only be a folder.
fn destination(core: &mut Core, text: &str) -> (PathBuf, bool) {
    let fx = submit(core, text);
    match &fx.dest_checks[0].work {
        Work::Transfer { dest, folder, .. } => (dest.clone(), *folder),
        other => panic!("{other:?}"),
    }
}

pub(super) fn submit(core: &mut Core, text: &str) -> Effects {
    let shown = core.dialog_shown();
    core.dialog_submit(text, OnConflict::Ask, false, shown)
}

/// Two panes: `E:\arch` on the left, active, and `E:\arch\a.zip\photos` on the right.
fn archive_in_the_other_pane() -> Core {
    let mut core = disk();
    act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.id;
    let fx = core.navigate(right, r"E:\arch\a.zip\photos");
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    let left = core.snapshot().panes[0].tab.id;
    core.tab_select(left);
    assert_eq!(core.snapshot().active_pane, 0);
    core
}

#[test]
fn destination_is_the_archive_folder() {
    for action in [Action::CopyToOther, Action::MoveToOther] {
        let mut core = archive_in_the_other_pane();
        on(&mut core, "z.txt");
        act(&mut core, action);
        let field = core.snapshot().dialog.unwrap().field.unwrap();
        assert_eq!(field.value, r"E:\arch\");
        assert_eq!(field.select, [0, 8]);
        // hidden, it is still known to be one
        core.dialog_cancel(core.dialog_shown());
        act(&mut core, Action::TwoPanes);
        on(&mut core, "z.txt");
        act(&mut core, action);
        let field = core.snapshot().dialog.unwrap().field.unwrap();
        assert_eq!(field.value, r"E:\arch\");
    }
}

#[test]
fn typed_archive_destination_is_refused() {
    for action in [Action::CopyToOther, Action::MoveToOther] {
        let mut core = disk();
        act(&mut core, Action::MarkAll);
        act(&mut core, action);
        let fx = submit(&mut core, r"E:\autre\b.zip");
        assert!(fx.ops.is_empty(), "looked at first");
        let job = &fx.dest_checks[0];
        assert!(core.snapshot().dialog.is_some(), "open meanwhile");
        assert_eq!(tab_view(&core).marked, 4);
        let fx = core.on_dest_check(job.check, through(r"E:\autre\b.zip"));
        assert!(fx.is_empty());
        let d = core.snapshot().dialog.unwrap();
        assert_eq!(d.refusal.as_deref(), Some(READ_ONLY));
        assert_eq!(tab_view(&core).marked, 4, "the marks stay");
        assert!(!core.has_ops());
        // another one typed, which will do
        let fx = submit(&mut core, r"E:\autre");
        assert_eq!(core.snapshot().dialog.unwrap().refusal, None);
        let fx = core.on_dest_check(fx.dest_checks[0].check, None);
        assert_eq!(fx.ops.len(), 1);
        assert_eq!(core.snapshot().dialog, None);
        assert_eq!(tab_view(&core).marked, 0);
    }
}

/// The answer to a destination that is, or goes through, the archive `file`.
pub(super) fn through(file: &str) -> Option<DestRefused> {
    Some(DestRefused {
        text: READ_ONLY.into(),
        archive: Some(file.into()),
    })
}

/// A session's hidden tab, never listed: the window proposes a path the state cannot know to be
/// in an archive. The look at it finds out, and the archive's folder is proposed instead.
#[test]
fn a_proposed_destination_in_an_archive_becomes_its_folder() {
    for action in [Action::CopyToOther, Action::MoveToOther] {
        let mut core = hidden_pane(r"D:\x", r"E:\arch\a.zip\photos");
        let mut feed = Feed::of(&core.start());
        feed.batch(&mut core, vec![file("un.txt", 1)], true);
        act(&mut core, Action::MarkAll);
        act(&mut core, action);
        let before = core.snapshot().dialog.unwrap();
        let proposed = before.field.unwrap().value;
        assert_eq!(proposed, r"E:\arch\a.zip\photos\");
        let fx = submit(&mut core, &proposed);
        let fx = core.on_dest_check(fx.dest_checks[0].check, through(r"E:\arch\a.zip"));
        assert!(fx.is_empty(), "nothing is copied: {fx:?}");
        let d = core.snapshot().dialog.unwrap();
        let field = d.field.unwrap();
        assert_eq!((field.value.as_str(), field.select), (r"E:\arch\", [0, 8]));
        assert_eq!(d.refusal.as_deref(), Some(READ_ONLY), "it says why");
        assert_eq!(d.busy, None);
        assert_eq!(tab_view(&core).marked, 1);
        // a press on the window as it was does nothing
        let late = core.dialog_submit(&proposed, OnConflict::Ask, false, before.shown);
        assert!(late.is_empty());
        // pressed again, seen
        let fx = submit(&mut core, &field.value);
        let fx = core.on_dest_check(fx.dest_checks[0].check, None);
        assert!(
            matches!(&fx.ops[0].work, Work::Transfer { dest, folder: true, .. }
                if dest == Path::new(r"E:\arch"))
        );
    }
    // typed: refused. So is one proposed that the sources themselves forbid
    for (typed, file) in [
        (r"E:\autre\b.zip\", r"E:\autre\b.zip"),
        (r"E:\arch\a.zip\photos\", r"D:\x.zip"),
    ] {
        let mut core = hidden_pane(r"D:\x", r"E:\arch\a.zip\photos");
        let mut feed = Feed::of(&core.start());
        feed.batch(&mut core, vec![super::tests::file("un.txt", 1)], true);
        act(&mut core, Action::Down);
        act(&mut core, Action::CopyToOther);
        let fx = submit(&mut core, typed);
        core.on_dest_check(fx.dest_checks[0].check, through(file));
        let d = core.snapshot().dialog.unwrap();
        assert_eq!(d.refusal.as_deref(), Some(READ_ONLY));
        assert_eq!(d.field.unwrap().value, r"E:\arch\a.zip\photos\");
    }
}

#[test]
fn the_window_says_that_it_looks_and_the_same_press_counts_once() {
    let busy = |core: &Core| core.snapshot().dialog.and_then(|d| d.busy);
    let mut core = disk();
    on(&mut core, "z.txt");
    act(&mut core, Action::CopyToOther);
    assert_eq!(busy(&core), None);
    let first = submit(&mut core, r"E:\un").dest_checks.remove(0);
    assert_eq!(busy(&core).as_deref(), Some("Vérification…"));
    assert!(submit(&mut core, r"E:\un").is_empty(), "asked already");
    // another choice, or the queue, is another press
    let shown = core.dialog_shown();
    let fx = core.dialog_submit(r"E:\un", OnConflict::Skip, false, shown);
    assert_eq!(fx.dest_checks.len(), 1);
    let fx = core.dialog_submit(r"E:\un", OnConflict::Skip, true, shown);
    assert_eq!(fx.dest_checks.len(), 1);
    assert!(core.on_dest_check(first.check, None).is_empty());
    core.on_dest_check(fx.dest_checks[0].check, through(r"E:\un"));
    assert_eq!(busy(&core), None);
    // refused, it can be asked again
    assert_eq!(submit(&mut core, r"E:\un").dest_checks.len(), 1);
}

#[test]
fn an_escape_for_a_window_replaced_is_dropped() {
    let mut core = disk();
    act(&mut core, Action::NewFolder);
    let old = core.dialog_shown();
    core.dialog_cancel(old);
    act(&mut core, Action::NewFile);
    core.dialog_cancel(old);
    assert!(core.snapshot().dialog.is_some(), "it was for the other one");
    core.dialog_cancel(core.dialog_shown());
    // the same window that says something else since is still the one meant
    on(&mut core, "z.txt");
    let fx = act(&mut core, Action::Delete);
    let seen = core.dialog_shown();
    core.on_bin_check(fx.bin_checks[0].check, fx.bin_checks[0].paths.clone());
    assert_ne!(core.dialog_shown(), seen);
    core.dialog_cancel(seen);
    assert_eq!(core.snapshot().dialog, None);
}

#[test]
fn a_late_look_at_a_destination_starts_nothing() {
    let mut core = disk();
    on(&mut core, "z.txt");
    act(&mut core, Action::CopyToOther);
    let first = submit(&mut core, r"E:\un").dest_checks.remove(0);
    let second = submit(&mut core, r"E:\deux").dest_checks.remove(0);
    assert!(core.on_dest_check(first.check, None).is_empty());
    let started = core.on_dest_check(second.check, None).ops;
    assert!(
        matches!(&started[0].work, Work::Transfer { dest, .. } if *dest == second_dest()),
        "{started:?}"
    );
    assert!(core.on_dest_check(second.check, None).is_empty(), "once");
    // closed meanwhile, another one open
    act(&mut core, Action::CopyToOther);
    let gone = submit(&mut core, r"E:\un").dest_checks.remove(0);
    core.dialog_cancel(core.dialog_shown());
    act(&mut core, Action::CopyToOther);
    assert!(core.on_dest_check(gone.check, None).is_empty());
    assert!(core.snapshot().dialog.is_some());
}

/// What is typed, or chosen, while the destination is looked at: the look is dropped, and nothing
/// starts until the next Enter.
#[test]
fn an_edit_drops_the_look_at_the_destination() {
    let mut core = disk();
    on(&mut core, "z.txt");
    act(&mut core, Action::CopyToOther);
    let look = submit(&mut core, r"E:\un").dest_checks.remove(0);
    let shown = core.dialog_shown();
    core.dialog_edited(shown + 1);
    assert!(core.snapshot().dialog.unwrap().busy.is_some(), "another's");
    core.dialog_edited(shown);
    let d = core.snapshot().dialog.unwrap();
    assert_eq!((d.busy, d.refusal), (None, None));
    assert!(core.on_dest_check(look.check, None).is_empty(), "too late");
    assert!(core.on_dest_check(look.check, through(r"E:\un")).is_empty());
    let d = core.snapshot().dialog.expect("still open");
    assert_eq!(d.refusal, None, "of a text no longer there");
    // the same text again is asked again
    let look = submit(&mut core, r"E:\un").dest_checks.remove(0);
    assert_eq!(core.on_dest_check(look.check, None).ops.len(), 1);
}

fn second_dest() -> PathBuf {
    r"E:\deux".into()
}

#[test]
fn a_folder_shown_is_not_looked_at() {
    let mut core = disk();
    act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.id;
    let mut feed = Feed::of(&core.navigate(right, r"D:\y\z"));
    core.on_place(right, feed.job.generation, Place::Disk);
    feed.batch(&mut core, Vec::new(), true);
    let left = core.snapshot().panes[0].tab.id;
    core.tab_select(left);
    for typed in [r"D:\y\z\", r"D:\y"] {
        on(&mut core, "z.txt");
        act(&mut core, Action::CopyToOther);
        let fx = submit(&mut core, typed);
        assert_eq!((fx.ops.len(), fx.dest_checks.len()), (1, 0), "{typed}");
    }
}

/// The state cannot tell a hidden pane's archive from a folder: the operation's worker does,
/// told that the destination can only be a folder.
#[test]
fn the_other_pane_and_a_final_separator_mean_a_folder() {
    let zip = PathBuf::from(r"E:\arch\a.zip");
    for several in [false, true] {
        for action in [Action::CopyToOther, Action::MoveToOther] {
            for (typed, folder) in [
                // (as the window opens, then its `\` taken off)
                (r"E:\arch\a.zip\", true),
                (r"E:\arch\a.zip", true),
                (r"E:\arch\b.txt\", true),
                ("E:/arch/b.txt/", true),
                (r"E:\arch\b.txt", false),
            ] {
                let mut core = hidden_pane(r"D:\x", r"E:\arch\a.zip");
                let mut feed = Feed::of(&core.start());
                feed.batch(
                    &mut core,
                    vec![file("un.txt", 1), file("deux.txt", 1)],
                    true,
                );
                act(&mut core, Action::Down);
                if several {
                    act(&mut core, Action::MarkAll);
                }
                act(&mut core, action);
                let field = core.snapshot().dialog.unwrap().field.unwrap();
                assert_eq!(field.value, r"E:\arch\a.zip\");
                let (dest, is_folder) = destination(&mut core, typed);
                assert_eq!(is_folder, folder, "{typed}");
                assert_eq!(dest == zip, typed.contains("a.zip"));
            }
        }
    }
    // Ctrl V goes into the folder shown
    let mut core = disk();
    let tab = tab_view(&core).id;
    let fx = core.on_paste(tab, vec![(PathBuf::from(r"D:\x\un.txt"), false)], false);
    assert!(matches!(
        fx.ops[0].work,
        Work::Transfer { folder: true, .. }
    ));
}

#[test]
fn a_hidden_tab_s_old_place_refuses_nothing() {
    let mut core = deeper();
    act(&mut core, Action::TwoPanes);
    act(&mut core, Action::TwoPanes);
    assert_eq!(core.snapshot().panes.len(), 1);
    // (the right one is still told to be in a.zip, a real folder since)
    core.panes[1].tabs[0].place = inside(r"E:\arch\a.zip", "photos");
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\arch");
    Feed::of(&fx).batch(&mut core, vec![dir("a.zip")], true);
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    let feed = Feed::of(&fx);
    assert_eq!(tab_view(&core).archive, None, "not said before the listing");
    core.on_place(tab, feed.job.generation, Place::Disk);
    let mut feed = feed;
    feed.batch(&mut core, vec![file("un.txt", 1)], true);
    on(&mut core, "un.txt");
    act(&mut core, Action::DeletePermanent);
    let shown = core.dialog_shown();
    let fx = core.dialog_submit("", OnConflict::Ask, false, shown);
    assert_eq!(fx.ops.len(), 1);
}

#[test]
fn a_folder_told_to_be_on_the_disk_stays_so_while_it_is_read_again() {
    let mut core = disk();
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"E:\arch\x.zip");
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_none(), "it may be an archive");
    core.on_place(tab, fx.list[0].generation, Place::Disk);
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_some(), "told");
    core.dialog_cancel(core.dialog_shown());
    // read again before anything came
    let fx = act(&mut core, Action::Refresh);
    assert_eq!(started(&fx), Path::new(r"E:\arch\x.zip"));
    act(&mut core, Action::NewFolder);
    assert!(core.snapshot().dialog.is_some());
}

/// `changed`, and the reading it asks fails with `error`.
fn change_then_fail(core: &mut Core, error: ListError) -> Effects {
    let fx = changed(core, "a.zip", Some(file("a.zip", 12)));
    Feed::of(&fx).fail(core, error)
}

const DAMAGED: ListError = ListError::Archive(ArchiveFault::Damaged);

#[test]
fn a_good_reading_takes_back_what_the_watch_s_failed_one_said() {
    let mut core = deeper();
    assert!(change_then_fail(&mut core, DAMAGED).list.is_empty());
    assert!(tab_view(&core).alert.is_some());
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 13)));
    assert!(tab_view(&core).alert.is_some(), "until it is read");
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    assert_eq!(tab_view(&core).alert, None);
    // an alert of something else stays
    let mut core = deeper();
    core.on_open_failed(
        tab_view(&core).id,
        "x",
        &crate::messages::OpenFailure::NoAssociation,
    );
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 13)));
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    assert!(tab_view(&core).alert.is_some());
}

#[test]
fn a_change_during_a_reading_that_fails_reads_again_without_a_word() {
    for error in [DAMAGED, ListError::NotFound] {
        let mut core = deeper();
        let fx = changed(&mut core, "a.zip", Some(file("a.zip", 12)));
        assert!(changed(&mut core, "a.zip", Some(file("a.zip", 13))).is_empty());
        let fx = Feed::of(&fx).fail(&mut core, error);
        assert_eq!(started(&fx), Path::new(r"E:\arch\a.zip\photos"));
        assert_eq!(tab_view(&core).alert, None);
        assert_eq!(names(&core), ["..", "été", "mer.jpg"]);
        answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
        assert_eq!(names(&core), ["..", "mer.jpg"]);
        assert_eq!(tab_view(&core).alert, None);
    }
}

#[test]
fn a_change_during_the_first_reading_that_fails_reads_the_folder_again() {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    assert!(changed(&mut core, "a.zip", Some(file("a.zip", 11))).is_empty());
    let fx = Feed::of(&fx).fail(&mut core, DAMAGED);
    // back in its folder, whose list is of before the change
    assert_eq!(started(&fx), Path::new(r"E:\arch"));
    assert!(tab_view(&core).alert.is_some(), "Enter's own");
    Feed::of(&fx).batch(&mut core, vec![file("a.zip", 11)], true);
    assert!(tab_view(&core).alert.is_some(), "about the archive still");
    // another folder's changes are not this one's
    let mut core = disk();
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"D:\y");
    let (_, epoch, _) = watched(&mut core);
    core.on_changes(tab, epoch, Changes::Rescan);
    let fx = Feed::of(&fx).fail(&mut core, ListError::NotReady);
    assert!(fx.list.is_empty());
}

#[test]
fn an_archive_found_by_its_content_closes_the_rename_field() {
    let mut core = disk();
    on(&mut core, "b.docx");
    let job = act(&mut core, Action::EnterArchive).look.remove(0);
    act(&mut core, Action::RenameInPlace);
    core.on_open_failed(job.tab, "x", &crate::messages::OpenFailure::NoAssociation);
    core.on_looked(job.tab, job.path, true);
    let v = tab_view(&core);
    assert_eq!((v.rename, v.alert), (None, None));
}

#[test]
fn a_redo_refused_can_be_asked_again() {
    use crate::ops::{Done, Outcome};
    let mut core = disk();
    on(&mut core, "z.txt");
    act(&mut core, Action::CopyToOther);
    let shown = core.dialog_shown();
    let fx = core.dialog_submit(r"E:\copies\", OnConflict::Ask, false, shown);
    let job = core
        .on_dest_check(fx.dest_checks[0].check, None)
        .ops
        .remove(0);
    let made = Outcome {
        done: vec![Done::Copied {
            from: r"E:\arch\z.txt".into(),
            to: r"E:\copies\z.txt".into(),
            made: None,
        }],
        ..Outcome::default()
    };
    core.on_op_done(job.id, made.clone());
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    core.on_op_done(undo.id, made.clone());
    let redo = act(&mut core, Action::Redo).ops.remove(0);
    let refused = Outcome {
        fatal: Some(crate::messages::ARCHIVE_READ_ONLY.into()),
        ..Outcome::default()
    };
    core.on_op_done(redo.id, refused);
    assert!(core.snapshot().ops.can_redo);
    let again = act(&mut core, Action::Redo).ops.remove(0);
    assert_eq!(again.work, redo.work);
    // each of its items refused, by its name: the same
    let none = Outcome {
        failed: vec![crate::ops::Failure {
            name: "z.txt".into(),
            message: "introuvable".into(),
            check: None,
        }],
        ..Outcome::default()
    };
    core.on_op_done(again.id, none);
    assert!(core.snapshot().ops.can_redo);
    let again = act(&mut core, Action::Redo).ops.remove(0);
    assert_eq!(again.work, redo.work);
    core.on_op_done(again.id, made);
    assert!(!core.snapshot().ops.can_redo);
    assert!(core.snapshot().ops.can_undo);
}

#[test]
fn programs_start_in_the_archive_folder() {
    let mut core = deeper();
    let fx = core.run_command("notepad");
    assert_eq!(fx.commands[0].dir, Path::new(r"E:\arch"));
    // `cd` is from the folder shown
    let fx = core.run_command("cd été");
    assert_eq!(
        fx.commands[0].kind,
        CommandKind::Cd(r"E:\arch\a.zip\photos\été".into())
    );
}

#[test]
fn under_a_folder_told_to_be_on_the_disk_only_the_new_names_count() {
    let mut core = disk();
    let tab = tab_view(&core).id;
    let new_folder = |core: &mut Core| {
        act(core, Action::NewFolder);
        let opened = core.snapshot().dialog.is_some();
        core.dialog_cancel(core.dialog_shown());
        opened
    };
    let mut feed = Feed::of(&core.navigate(tab, r"E:\arch\x.zip"));
    core.on_place(tab, feed.job.generation, Place::Disk);
    feed.batch(&mut core, vec![dir("sous"), dir("y.zip")], true);
    core.navigate(tab, r"E:\arch\x.zip\sous");
    assert!(new_folder(&mut core), "x.zip is a folder of the disk");
    core.navigate(tab, r"E:\arch\x.zip\sous\y.zip");
    assert!(!new_folder(&mut core), "y.zip may be an archive");
    core.navigate(tab, r"E:\arch\x.zip");
    assert!(new_folder(&mut core), "above, or it again");
    // told to be an archive is not told to be on the disk
    let mut core = disk();
    on(&mut core, "a.zip");
    let feed = Feed::of(&act(&mut core, Action::Open));
    core.on_place(tab, feed.job.generation, inside(r"E:\arch\a.zip", ""));
    feed.fail(&mut core, DAMAGED);
    core.navigate(tab, r"E:\arch\a.zip");
    assert!(!new_folder(&mut core), "read again");
}

#[test]
fn a_failed_reading_is_silent_only_if_it_is_read_again() {
    // the names that changed meanwhile are not enough: the folder is read again
    let mut core = disk();
    let (_, epoch, tab) = watched(&mut core);
    let fx = core.on_changes(tab, epoch, Changes::Rescan);
    assert!(changed(&mut core, "neuf.txt", Some(file("neuf.txt", 1))).is_empty());
    let fx = Feed::of(&fx).fail(&mut core, ListError::AccessDenied);
    assert_eq!(tab_view(&core).alert, None);
    assert_eq!(fx.list.len(), 1);
    // a change of another folder than the one the tab goes back to reads nothing again
    let mut core = deeper();
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 12)));
    core.on_place(tab, fx.list[0].generation, Place::Disk);
    assert_eq!(
        watched(&mut core).0,
        Path::new(r"E:\arch\a.zip\photos"),
        "a real folder now"
    );
    changed(&mut core, "neuf.txt", None);
    let fx = Feed::of(&fx).fail(&mut core, ListError::AccessDenied);
    assert!(fx.list.is_empty());
    assert!(tab_view(&core).alert.is_some());
}

#[test]
fn a_good_reading_takes_back_what_ctrl_r_said_of_the_same_folder() {
    let mut core = deeper();
    let fx = act(&mut core, Action::Refresh);
    Feed::of(&fx).fail(&mut core, DAMAGED);
    assert!(tab_view(&core).alert.is_some());
    let fx = changed(&mut core, "a.zip", Some(file("a.zip", 13)));
    answer(&mut core, &fx, "photos", vec![file("mer.jpg", 4)]);
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn an_undo_refused_can_be_asked_again() {
    use crate::ops::{Done, Outcome};
    let mut core = disk();
    let job = core.run_command("md neuf").ops.remove(0);
    let made = Outcome {
        done: vec![Done::Created {
            path: r"E:\arch\neuf".into(),
        }],
        ..Outcome::default()
    };
    core.on_op_done(job.id, made);
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    let refused = Outcome {
        fatal: Some(crate::messages::ARCHIVE_READ_ONLY.into()),
        ..Outcome::default()
    };
    core.on_op_done(undo.id, refused);
    assert!(core.snapshot().ops.can_undo);
    assert!(!core.snapshot().ops.can_redo);
    let again = act(&mut core, Action::Undo).ops.remove(0);
    assert_eq!(again.work, undo.work);
}

/// Lot 8 (decision 254): no « Étiquette » nor « Regrouper par » in an archive, whose paths are no
/// files of the disk; the key of « Étiquette » opens nothing there.
#[test]
fn no_tag_rows_in_an_archive_and_the_tag_key_does_nothing() {
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let v = tab_view(&core);
    for at in [MenuAt::Row(2), MenuAt::Selection, MenuAt::Background] {
        let job = core
            .context_menu(v.id, v.generation, at, None)
            .menus
            .remove(0);
        assert!(job.more.is_empty(), "{at:?}: {:?}", job.more);
    }
    let fx = act(&mut core, Action::Tag);
    assert!(fx.menus.is_empty(), "{:?}", fx.menus);
}
