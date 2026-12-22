//! Entering an archive and browsing it like a folder (lot 4, task 9). The listing is played by
//! hand, and says where it is before its entries, as the listing service does.

use std::path::{Path, PathBuf};

use super::tests::{Feed, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::archive::{ArchiveFault, ArchivePlace, Place};
use crate::keymap::Action;
use crate::listing::{Changed, Changes, FolderSize, ListError};
use crate::ops::OnConflict;
use crate::settings::{PaneSession, Session, TabSession};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn inside(file: &str, inner: &str) -> Place {
    Place::Archive(ArchivePlace {
        file: file.into(),
        inner: inner.into(),
        kind: "zip".into(),
    })
}

/// The cursor on the row named `name`.
fn on(core: &mut Core, name: &str) {
    let v = tab_view(core);
    let row = names(core).iter().position(|n| n == name).expect("a row");
    core.cursor_to(v.id, v.generation, row as u32);
}

/// `E:\arch`: `..`, `docs`, `a.zip`, `b.docx`, `z.txt`.
fn disk() -> Core {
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
    }]);
    core
}

/// Answers the listing `fx` starts as from inside `E:\arch\a.zip`.
fn answer(core: &mut Core, fx: &Effects, inner: &str, entries: Vec<Entry>) -> Feed {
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
fn entered() -> Core {
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    answer(&mut core, &fx, "", root());
    core
}

/// Inside `photos` of that archive: `..`, `été`, `mer.jpg`.
fn deeper() -> Core {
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

#[test]
fn a_file_of_the_archive_does_nothing_yet() {
    let mut core = entered();
    for name in ["lisez.txt", "prog.exe"] {
        on(&mut core, name);
        for action in [Action::Open, Action::Edit, Action::EnterArchive] {
            assert!(act(&mut core, action).is_empty(), "{name} {action:?}");
        }
    }
    // nor does an archive in the archive
    let mut core = disk();
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    answer(&mut core, &fx, "", vec![file("dedans.zip", 1)]);
    on(&mut core, "dedans.zip");
    for action in [Action::Open, Action::EnterArchive] {
        assert!(act(&mut core, action).is_empty(), "{action:?}");
    }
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
fn the_views_show_the_details_only() {
    let mut core = disk();
    on(&mut core, "z.txt");
    assert!(act(&mut core, Action::QuickView).preview.is_some());
    on(&mut core, "a.zip");
    let fx = act(&mut core, Action::Open);
    let feed = answer(&mut core, &fx, "", root());
    let fx = core.on_listed(feed.job.tab);
    assert!(!matches!(fx.preview, Some(Some(_))));
    on(&mut core, "lisez.txt");
    let view = core.snapshot().preview.unwrap();
    assert_eq!(view.name, "lisez.txt");
    assert_eq!(view.folder, r"E:\arch\a.zip");
    assert_eq!(view.content, Content::Info { line: None });
    assert_eq!(view.facts[0][0], "Type");
    assert!(act(&mut core, Action::View).preview.is_none());
    let viewer = core.snapshot().viewer.unwrap();
    assert_eq!(viewer.preview.name, "lisez.txt");
    let fx = core.viewer_step(1);
    assert!(fx.is_empty());
    assert_eq!(
        core.snapshot().viewer.unwrap().preview.name,
        "prog.exe",
        "the neighbours too"
    );
    assert!(core.viewer_open_file().is_empty());
}

#[test]
fn an_archive_not_read_leaves_the_tab_where_it_was() {
    for (fault, text) in [
        (
            ArchiveFault::PasswordNeeded,
            "Cette archive est protégée par un mot de passe.",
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

/// What would write, or hand Windows a path inside the archive, does nothing at all.
#[test]
fn nothing_inside_an_archive_reaches_the_operations() {
    let writes = [
        Action::Edit,
        Action::NewFile,
        Action::CopyToOther,
        Action::Duplicate,
        Action::MoveToOther,
        Action::RenameInPlace,
        Action::NewFolder,
        Action::Delete,
        Action::DeletePermanent,
        Action::ClipCopy,
        Action::ClipCut,
        Action::ClipPaste,
        Action::Properties,
        Action::ContextMenu,
    ];
    // (while the archive is read too, however it was entered)
    let mut reading = disk();
    let tab = tab_view(&reading).id;
    reading.navigate(tab, r"E:\arch\a.zip");
    for mut core in [entered(), reading] {
        let tab = tab_view(&core).id;
        act(&mut core, Action::Down);
        act(&mut core, Action::Down);
        for action in writes {
            let fx = act(&mut core, action);
            assert!(fx.is_empty(), "{action:?} {fx:?}");
            let s = core.snapshot();
            assert_eq!(s.dialog, None, "{action:?}");
            assert_eq!(s.panes[0].tab.rename, None, "{action:?}");
        }
        assert!(core.run_command("md neuf").is_empty());
        let paste = vec![(PathBuf::from(r"E:\arch\z.txt"), false)];
        assert!(core.on_paste(tab, paste, false).is_empty());
        let g = tab_view(&core).generation;
        for at in [MenuAt::Background, MenuAt::Selection, MenuAt::Row(2)] {
            assert!(core.context_menu(tab, g, at, None).is_empty());
        }
        assert!(!core.has_ops());
    }
    // the path and the names are only texts
    let mut core = entered();
    on(&mut core, "lisez.txt");
    let fx = act(&mut core, Action::CopyPath);
    assert_eq!(
        fx.clip,
        [ClipJob::Text(r"E:\arch\a.zip\lisez.txt".to_string())]
    );
    assert_eq!(act(&mut core, Action::CopyNames).clip.len(), 1);
}

#[test]
fn a_copy_into_an_archive_does_not_start() {
    let mut core = entered();
    act(&mut core, Action::TabNew);
    let fx = act(&mut core, Action::Parent);
    Feed::of(&fx).batch(&mut core, vec![file("a.zip", 10), file("z.txt", 1)], true);
    on(&mut core, "z.txt");
    for dest in [r"E:\arch\a.zip\", r"E:\arch\a.zip\photos\"] {
        act(&mut core, Action::CopyToOther);
        let shown = core.dialog_shown();
        let fx = core.dialog_submit(dest, OnConflict::Ask, false, shown);
        assert!(fx.is_empty());
        assert!(core.snapshot().dialog.is_some(), "the window stays");
    }
    assert!(!core.has_ops());
    // the archive itself is a file like another
    on(&mut core, "a.zip");
    act(&mut core, Action::CopyToOther);
    let shown = core.dialog_shown();
    let fx = core.dialog_submit(r"D:\copies\", OnConflict::Ask, false, shown);
    assert_eq!(fx.ops.len(), 1);
}

#[test]
fn a_program_starts_in_the_archive_s_folder() {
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
