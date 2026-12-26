//! A text or a picture pasted as a file (lot 8, « Coller une image ou un texte (Ctrl V) »): what
//! Ctrl V asks, the operation started from what the clipboard held, the refusals, the rename in
//! place once the file is listed, and Ctrl Z. The engine is played by hand.

use std::path::PathBuf;
use std::sync::Arc;

use super::archive_tests::act;
use super::ops_tests::sample;
use super::tests::{Feed, file, tab_view, under_cursor};
use super::*;
use crate::format::FixedOffset;
use crate::keymap::Action;
use crate::listing::{Changed, Changes};
use crate::ops::Step;
use crate::ops::{Done, Outcome, Work};
use crate::paste::{Clipped, Pasted};

/// 2026-12-25 11:40:30 UTC.
const CHRISTMAS: i64 = 1_798_198_830_000;
const TEXT_NAME: &str = "Texte collé 2026-12-25 11-40.txt";

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn text(s: &str) -> Clipped {
    Clipped::Content(Pasted::Text(s.to_string()))
}

fn png() -> Pasted {
    Pasted::Png(Arc::from(&b"\x89PNG\r\n\x1a\n"[..]))
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

/// Ctrl V in the active tab, the clipboard holding no files: the text `clipped` read at
/// [`CHRISTMAS`]. The operation started, if one did.
fn paste(core: &mut Core, clipped: Clipped) -> Option<OpJob> {
    let tab = tab_view(core).id;
    let fx = act(core, Action::ClipPaste);
    assert_eq!(fx.clip, [ClipJob::Paste { tab }], "the clipboard is read");
    let fx = core.on_clipped(tab, clipped, CHRISTMAS);
    assert!(fx.ops.len() <= 1, "{fx:?}");
    fx.ops.into_iter().next()
}

/// The watch of tab `tab` brings the entry `name`.
fn brought(core: &mut Core, tab: TabId, name: &str) {
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    core.on_changes(
        w.tab,
        w.epoch,
        Changes::Names {
            changed: vec![Changed {
                name: name.into(),
                entry: Some(file(name, 7)),
            }],
            renamed: Vec::new(),
        },
    );
}

fn created(core: &mut Core, job: &OpJob, path: &str) {
    core.on_op_done(
        job.id,
        Outcome {
            done: vec![Done::Created { path: p(path) }],
            ..Outcome::default()
        },
    );
}

#[test]
fn a_text_without_files_is_written_as_a_txt_named_for_the_local_time() {
    let mut core = sample();
    let job = paste(&mut core, text("bonjour\r\n")).expect("an operation");
    assert_eq!(
        job.work,
        Work::Paste {
            path: p(&format!(r"D:\x\{TEXT_NAME}")),
            content: Pasted::Text("bonjour\r\n".into()),
        }
    );
    assert!(job.short, "a creation: at once, outside the queue");
    assert_eq!(
        crate::ops::messages::title(&job.work),
        format!("Coller « {TEXT_NAME} »")
    );
    assert_eq!(alert(&core), None);
}

#[test]
fn a_picture_is_written_as_a_png_and_the_name_follows_the_time_zone() {
    let mut core = sample();
    core.env.tz = Arc::new(FixedOffset(3600));
    let job = paste(&mut core, Clipped::Content(png())).expect("an operation");
    assert_eq!(
        job.work,
        Work::Paste {
            path: p(r"D:\x\Image collée 2026-12-25 12-40.png"),
            content: png(),
        }
    );
}

#[test]
fn an_empty_clipboard_or_one_hold_cannot_write_says_so() {
    let mut core = sample();
    assert!(paste(&mut core, Clipped::Empty).is_none());
    assert_eq!(alert(&core).as_deref(), Some("Le presse-papiers est vide."));
    assert!(paste(&mut core, Clipped::Unknown).is_none());
    assert_eq!(
        alert(&core).as_deref(),
        Some("Le presse-papiers ne contient ni fichiers, ni texte, ni image.")
    );
    // a text of spaces only is no text
    act(&mut core, Action::First);
    assert!(paste(&mut core, text(" \r\n ")).is_none());
    assert_eq!(
        alert(&core).as_deref(),
        Some("Le presse-papiers ne contient ni fichiers, ni texte, ni image.")
    );
    assert!(!core.has_ops());
}

#[test]
fn the_rename_opens_on_the_pasted_file_when_the_watch_brings_it_in_that_tab_only() {
    let mut core = sample();
    // the right pane shows the same folder
    let fx = act(&mut core, Action::TwoPanes);
    let right = core.snapshot().panes[1].tab.clone();
    if right.path == r"D:\x" {
        Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1)], true);
    } else {
        Feed::of(&fx).batch(&mut core, vec![], true);
        let fx = core.navigate(right.id, r"D:\x");
        Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1)], true);
    }
    let right = right.id;
    let left = core.snapshot().panes[0].tab.id;
    if tab_view(&core).id != left {
        act(&mut core, Action::OtherPane);
    }
    assert_eq!(tab_view(&core).id, left, "the left pane is active");
    assert_eq!(core.snapshot().panes[1].tab.path, r"D:\x");
    let job = paste(&mut core, text("bonjour")).unwrap();
    created(&mut core, &job, &format!(r"D:\x\{TEXT_NAME}"));
    assert_eq!(tab_view(&core).rename, None, "not listed yet");
    brought(&mut core, left, TEXT_NAME);
    let rename = tab_view(&core).rename.expect("the rename field opens");
    assert_eq!(rename.value, TEXT_NAME);
    // the part before the extension selected
    let stem = TEXT_NAME.trim_end_matches(".txt").encode_utf16().count() as u32;
    assert_eq!(rename.select, [0, stem]);
    assert_eq!(under_cursor(&core), TEXT_NAME);
    // the other pane's list gets it, without a field
    brought(&mut core, right, TEXT_NAME);
    assert_eq!(core.snapshot().panes[1].tab.rename, None);
    // Enter keeps the name: the file stays, nothing else starts
    let fx = core.rename_commit(left, TEXT_NAME, false);
    assert!(fx.ops.is_empty());
    assert_eq!(tab_view(&core).rename, None);
}

#[test]
fn the_rename_opens_at_once_when_the_file_is_listed_already_and_escape_keeps_it() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    let job = paste(&mut core, Clipped::Content(png())).unwrap();
    let name = "Image collée 2026-12-25 11-40 (2).png";
    // (the watch was quicker than the operation's end; the engine took a free name)
    brought(&mut core, tab, name);
    assert_eq!(tab_view(&core).rename, None);
    created(&mut core, &job, &format!(r"D:\x\{name}"));
    assert_eq!(tab_view(&core).rename.expect("the field").value, name);
    core.rename_cancel(tab);
    assert!(!core.has_ops(), "Escape leaves the file as it is");
    assert_eq!(tab_view(&core).rename, None);
    // the field does not open again on another change of the watch
    brought(&mut core, tab, "z.txt");
    assert_eq!(tab_view(&core).rename, None);
}

#[test]
fn another_folder_shown_meanwhile_opens_no_rename() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    let job = paste(&mut core, text("bonjour")).unwrap();
    Feed::of(&core.navigate(tab, r"D:\y")).batch(&mut core, vec![file("y.txt", 1)], true);
    created(&mut core, &job, &format!(r"D:\x\{TEXT_NAME}"));
    brought(&mut core, tab, TEXT_NAME);
    assert_eq!(tab_view(&core).rename, None);
}

#[test]
fn away_and_back_opens_no_late_rename() {
    // (review-qa2's case: the operation ended before the watch brought the file, then the tab
    // went elsewhere and came back; a later change of the watch must not open the field)
    let mut core = sample();
    let tab = tab_view(&core).id;
    let job = paste(&mut core, text("bonjour")).unwrap();
    created(&mut core, &job, &format!(r"D:\x\{TEXT_NAME}"));
    Feed::of(&core.navigate(tab, r"D:\y")).batch(&mut core, vec![file("y.txt", 1)], true);
    Feed::of(&core.navigate(tab, r"D:\x")).batch(
        &mut core,
        vec![file("a.txt", 1), file(TEXT_NAME, 7)],
        true,
    );
    act(&mut core, Action::First);
    brought(&mut core, tab, "z.txt");
    assert_eq!(tab_view(&core).rename, None);
}

#[test]
fn the_rename_opens_when_the_watch_s_rescan_brings_the_file() {
    // (review-qa2's remark: the watch overflowed right after the paste, so the file comes by
    // the listing again, not by a change)
    let mut core = sample();
    let tab = tab_view(&core).id;
    let job = paste(&mut core, text("bonjour")).unwrap();
    created(&mut core, &job, &format!(r"D:\x\{TEXT_NAME}"));
    assert_eq!(tab_view(&core).rename, None, "not listed yet");
    let w = core.watches().into_iter().find(|w| w.tab == tab).unwrap();
    let fx = core.on_changes(w.tab, w.epoch, Changes::Rescan);
    Feed::of(&fx).batch(&mut core, vec![file("a.txt", 1), file(TEXT_NAME, 7)], true);
    let rename = tab_view(&core).rename.expect("the rename field opens");
    assert_eq!(rename.value, TEXT_NAME);
    assert_eq!(under_cursor(&core), TEXT_NAME);
}

#[test]
fn ctrl_z_sends_the_pasted_file_to_the_bin_in_one_step() {
    let mut core = sample();
    let job = paste(&mut core, text("bonjour")).unwrap();
    let made = format!(r"D:\x\{TEXT_NAME}");
    created(&mut core, &job, &made);
    let tab = tab_view(&core).id;
    core.rename_cancel(tab);
    let undo = act(&mut core, Action::Undo).ops.remove(0);
    match &undo.work {
        Work::Steps(steps) => {
            assert!(
                matches!(steps.as_slice(), [Step::Recycle(at, _)] if *at == p(&made)),
                "{steps:?}"
            );
        }
        other => panic!("{other:?}"),
    }
    // no deletion for good anywhere
    assert!(!matches!(undo.work, Work::Delete { .. }));
}

#[test]
fn a_refusal_of_windows_is_said_with_the_file_s_name() {
    let mut core = sample();
    let job = paste(&mut core, text("bonjour")).unwrap();
    core.on_op_done(
        job.id,
        Outcome {
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        },
    );
    assert_eq!(
        alert(&core),
        Some(format!(
            "Impossible de créer « {TEXT_NAME} » : Accès refusé."
        ))
    );
    assert_eq!(tab_view(&core).rename, None);
}

#[test]
fn files_on_the_clipboard_still_go_the_lot_3_way() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    let fx = core.on_paste(tab, vec![(p(r"E:\photos\un.jpg"), false)], false);
    assert!(matches!(fx.ops[0].work, Work::Transfer { .. }));
}

#[test]
fn the_menu_s_paste_row_reads_the_clipboard_too() {
    let mut core = sample();
    let v = tab_view(&core);
    let fx = core.context_menu(v.id, v.generation, MenuAt::Background, None);
    let menu = fx.menus[0].menu;
    let fx = core.on_menu(menu, MenuChoice::Hold(crate::ctxmenu::HoldAction::Paste));
    assert_eq!(fx.clip, [ClipJob::Paste { tab: v.id }]);
    let fx = core.on_clipped(v.id, text("x"), CHRISTMAS);
    assert!(matches!(fx.ops[0].work, Work::Paste { .. }));
}

#[test]
fn a_text_dropped_from_a_browser_is_written_as_ctrl_v_writes_it() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    let fx = core.on_dropped_content(tab, None, Pasted::Text("bonjour".into()), CHRISTMAS);
    let job = fx.ops.first().expect("an operation");
    assert_eq!(
        job.work,
        Work::Paste {
            path: p(&format!(r"D:\x\{TEXT_NAME}")),
            content: Pasted::Text("bonjour".into()),
        }
    );
    assert!(job.short);
}

#[test]
fn a_picture_dropped_on_a_folder_is_written_in_that_folder() {
    let mut core = sample();
    let tab = tab_view(&core).id;
    let fx = core.on_dropped_content(tab, Some(p(r"E:\Images")), png(), CHRISTMAS);
    let job = fx.ops.first().expect("an operation");
    assert_eq!(
        job.work,
        Work::Paste {
            path: p(r"E:\Images\Image collée 2026-12-25 11-40.png"),
            content: png(),
        }
    );
}

#[test]
fn a_content_drag_says_paste_into_the_folder_or_why_it_is_refused() {
    use crate::dnd::{DropEffect, DropRefusal};
    let core = sample();
    let id = tab_view(&core).id;
    let will = |into: Option<PathBuf>| DropHint::Will {
        effect: DropEffect::Copy,
        label: format!("Coller dans {}", if into.is_some() { "docs" } else { "x" }),
    };
    assert_eq!(core.content_hint(id, None), will(None));
    let docs = Some(p(r"D:\x\docs"));
    assert_eq!(core.content_hint(id, docs.clone()), will(docs));
    assert!(matches!(
        core.content_hint(id, Some(p(r"\\nas"))),
        DropHint::Refused {
            refusal: DropRefusal::Shares,
            text: Some(_),
        }
    ));
    assert!(matches!(
        core.content_hint(crate::listing::TabId(9999), None),
        DropHint::Refused {
            refusal: DropRefusal::Nothing,
            ..
        }
    ));
}

#[test]
fn content_dropped_where_files_are_refused_writes_nothing() {
    use crate::dnd::DropRefusal;
    // a server's shares
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_dropped_content(id, Some(p(r"\\nas")), png(), CHRISTMAS);
    assert!(fx.ops.is_empty());
    // inside an archive, on the tab or on a folder of its list
    let mut core = super::archive_tests::entered();
    let id = tab_view(&core).id;
    let here = PathBuf::from(tab_view(&core).path);
    for into in [None, Some(here.join("photos"))] {
        let fx = core.on_dropped_content(id, into.clone(), png(), CHRISTMAS);
        assert!(fx.ops.is_empty(), "{into:?}");
        assert!(matches!(
            core.content_hint(id, into),
            DropHint::Refused {
                refusal: DropRefusal::ReadOnlyArchive,
                ..
            }
        ));
    }
    assert_eq!(alert(&core), None, "no alert: the picture said it");
}
