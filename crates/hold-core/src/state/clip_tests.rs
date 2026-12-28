//! The clipboard, the right-click menu and the properties in the state (lot 3, task 8): what
//! the keys and the menu's rows ask the engine, and what a paste starts. The engine is played
//! by hand.

use std::path::PathBuf;

use super::ops_tests::sample;
use super::tests::{tab_view, under_cursor};
use super::*;
use crate::ctxmenu::{HoldAction, MenuFor};
use crate::keymap::Action;
use crate::ops::view::DialogKind;
use crate::ops::{Done, Mode, OnConflict, Outcome, Work};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

/// `sample()`'s rows: `..`, docs, a.txt, b.txt, c.txt. The cursor on `name`.
fn cursor_on(core: &mut Core, name: &str) {
    act(core, Action::First);
    for _ in 0..10 {
        if under_cursor(core) == name {
            return;
        }
        act(core, Action::Down);
    }
    panic!("no row {name}");
}

fn mark(core: &mut Core, name: &str) {
    cursor_on(core, name);
    act(core, Action::MarkNoSize);
}

/// The row of `name` in `sample()`.
fn row(name: &str) -> u32 {
    ["..", "docs", "a.txt", "b.txt", "c.txt"]
        .iter()
        .position(|n| *n == name)
        .unwrap() as u32
}

fn right_click(core: &mut Core, at: MenuAt) -> Effects {
    let v = tab_view(core);
    core.context_menu(v.id, v.generation, at, Some((100, 200)))
}

fn menu_of(fx: &Effects) -> &MenuJob {
    assert_eq!(fx.menus.len(), 1, "one menu");
    &fx.menus[0]
}

/// The text put on the clipboard.
pub(super) fn text_of(fx: &Effects) -> &str {
    match &fx.clip[..] {
        [ClipJob::Text { text, .. }] => text,
        other => panic!("{other:?}"),
    }
}

/// The clipboard's answer to the text `fx` puts on it.
fn answered(core: &mut Core, fx: &Effects, ok: bool) {
    match &fx.clip[..] {
        [ClipJob::Text { from, .. }] => core.on_copied(from, ok),
        other => panic!("{other:?}"),
    }
}

// ---- the clipboard ----------------------------------------------------------------------

#[test]
fn ctrl_c_x_puts_selection_with_effect() {
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "c.txt");
    let fx = act(&mut core, Action::ClipCopy);
    assert_eq!(
        fx.clip,
        [ClipJob::Files {
            paths: vec![p(r"D:\x\a.txt"), p(r"D:\x\c.txt")],
            cut: false
        }]
    );
    assert_eq!(tab_view(&core).marked, 2, "the marks stay");
    let fx = act(&mut core, Action::ClipCut);
    assert_eq!(
        fx.clip,
        [ClipJob::Files {
            paths: vec![p(r"D:\x\a.txt"), p(r"D:\x\c.txt")],
            cut: true
        }]
    );
    // the cursor's entry without marks; nothing on `..`
    act(&mut core, Action::UnmarkAll);
    cursor_on(&mut core, "docs");
    let fx = act(&mut core, Action::ClipCopy);
    assert_eq!(
        fx.clip,
        [ClipJob::Files {
            paths: vec![p(r"D:\x\docs")],
            cut: false
        }]
    );
    act(&mut core, Action::First);
    assert!(act(&mut core, Action::ClipCut).clip.is_empty());
}

#[test]
fn ctrl_v_copies_or_moves_into_active_folder() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = act(&mut core, Action::ClipPaste);
    assert_eq!(
        fx.clip,
        [ClipJob::Paste { tab: id }],
        "the clipboard is read"
    );
    assert!(fx.ops.is_empty());
    // what the engine read: two files of another folder, copied
    let fx = core.on_paste(
        id,
        vec![
            (p(r"E:\photos\un.jpg"), false),
            (p(r"E:\photos\album"), true),
        ],
        false,
    );
    assert_eq!(fx.ops.len(), 1);
    let Work::Transfer {
        mode,
        sources,
        dest,
        on_conflict,
        ..
    } = &fx.ops[0].work
    else {
        panic!("a copy: {:?}", fx.ops[0].work);
    };
    assert_eq!(*mode, Mode::Copy);
    assert_eq!(*dest, p(r"D:\x"));
    assert_eq!(
        *on_conflict,
        OnConflict::Ask,
        "« Si un fichier existe » asks"
    );
    let names: Vec<&str> = sources.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["un.jpg", "album"]);
    assert!(sources[1].is_dir);
    assert!(core.snapshot().dialog.is_none(), "no window");
    // cut: a move
    let fx = core.on_paste(id, vec![(p(r"E:\photos\deux.jpg"), false)], true);
    assert!(matches!(
        fx.ops[0].work,
        Work::Transfer {
            mode: Mode::Move,
            ..
        }
    ));
    // nothing on the clipboard: nothing
    assert!(core.on_paste(id, Vec::new(), false).ops.is_empty());
}

#[test]
fn paste_in_source_folder_duplicates() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_paste(
        id,
        vec![(p(r"D:\x\a.txt"), false), (p(r"E:\b.txt"), false)],
        false,
    );
    let works: Vec<&Work> = fx.ops.iter().map(|j| &j.work).collect();
    assert_eq!(works.len(), 2);
    assert!(
        matches!(works[0], Work::Duplicate { sources, name: None } if sources[0].name == "a.txt"),
        "{works:?}"
    );
    assert!(matches!(works[1], Work::Transfer { sources, .. } if sources[0].name == "b.txt"));
    // a cut into its own folder moves nothing
    assert!(
        core.on_paste(id, vec![(p(r"D:\X\A.TXT"), false)], true)
            .ops
            .is_empty()
    );
    // a folder into itself: refused with the alert
    let fx = core.on_paste(id, vec![(p(r"D:\x"), true)], false);
    assert!(fx.ops.is_empty());
    let alert = tab_view(&core).alert.expect("an alert").text();
    assert_eq!(alert, "Impossible de copier « x » dans lui-même.");
}

#[test]
fn paste_after_cut_clears_clipboard() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let fx = core.on_paste(id, vec![(p(r"E:\photos\un.jpg"), false)], true);
    let op = fx.ops[0].id;
    let done = core.on_op_done(
        op,
        Outcome {
            done: vec![Done::Moved {
                from: p(r"E:\photos\un.jpg"),
                to: p(r"D:\x\un.jpg"),
            }],
            ..Outcome::default()
        },
    );
    assert_eq!(done.clip, [ClipJob::Clear], "emptied, as Explorer does");
    // a copy pasted leaves the clipboard as it is; a cut that failed too
    let fx = core.on_paste(id, vec![(p(r"E:\photos\deux.jpg"), false)], false);
    assert!(
        core.on_op_done(fx.ops[0].id, Outcome::default())
            .clip
            .is_empty()
    );
    let fx = core.on_paste(id, vec![(p(r"E:\photos\trois.jpg"), false)], true);
    let failed = Outcome {
        fatal: Some("Accès refusé.".into()),
        ..Outcome::default()
    };
    assert!(core.on_op_done(fx.ops[0].id, failed).clip.is_empty());
}

#[test]
fn ctrl_shift_c_paths_one_per_line_parent_is_folder() {
    let mut core = sample();
    mark(&mut core, "docs");
    mark(&mut core, "b.txt");
    let fx = act(&mut core, Action::CopyPath);
    assert_eq!(text_of(&fx), "D:\\x\\docs\nD:\\x\\b.txt");
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::CopyPath);
    assert_eq!(text_of(&fx), r"D:\x", "on `..`: the folder");
}

#[test]
fn ctrl_alt_c_names() {
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "c.txt");
    let fx = act(&mut core, Action::CopyNames);
    assert_eq!(text_of(&fx), "a.txt\nc.txt");
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::CopyNames);
    assert_eq!(text_of(&fx), "x", "on `..`: the folder's name");
}

#[test]
fn a_copied_text_lights_up_where_it_was_taken_once_the_clipboard_has_it() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let copied = |core: &Core| core.snapshot().copied.map(|c| (c.seq, c.tab, c.what));
    cursor_on(&mut core, "b.txt");
    let fx = act(&mut core, Action::CopyPath);
    assert_eq!(copied(&core), None, "not before the clipboard has it");
    answered(&mut core, &fx, true);
    let of_b = CopiedWhat::Row { row: row("b.txt") };
    assert_eq!(copied(&core), Some((1, id, of_b)));
    // the same again: another number, to light up again
    let fx = act(&mut core, Action::CopyNames);
    answered(&mut core, &fx, true);
    assert_eq!(copied(&core), Some((2, id, of_b)));
    // on `..`: the folder
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::CopyPath);
    answered(&mut core, &fx, true);
    assert_eq!(copied(&core), Some((3, id, CopiedWhat::Folder)));
    // the marks; an unmarked row's menu, that row alone
    mark(&mut core, "a.txt");
    mark(&mut core, "docs");
    let fx = act(&mut core, Action::CopyPath);
    answered(&mut core, &fx, true);
    assert_eq!(copied(&core), Some((4, id, CopiedWhat::Marked)));
    let fx = choose(&mut core, MenuAt::Row(row("c.txt")), HoldAction::CopyPath);
    answered(&mut core, &fx, true);
    let of_c = CopiedWhat::Row { row: row("c.txt") };
    assert_eq!(copied(&core), Some((5, id, of_c)));
}

#[test]
fn a_text_the_clipboard_refuses_is_said_and_nothing_lights_up() {
    let mut core = sample();
    let said = |core: &Core| tab_view(core).alert.map(|a| a.text());
    cursor_on(&mut core, "b.txt");
    let fx = act(&mut core, Action::CopyPath);
    answered(&mut core, &fx, false);
    assert_eq!(core.snapshot().copied, None);
    assert_eq!(said(&core).unwrap(), "Le chemin n'a pas pu être copié.");
    mark(&mut core, "a.txt");
    mark(&mut core, "c.txt");
    let fx = act(&mut core, Action::CopyNames);
    assert_eq!(said(&core), None, "until the next action");
    answered(&mut core, &fx, false);
    assert_eq!(said(&core).unwrap(), "Les noms n'ont pas pu être copiés.");
}

#[test]
fn a_copy_answered_once_the_tab_shows_another_folder_lights_nothing_up() {
    let mut core = sample();
    cursor_on(&mut core, "b.txt");
    let fx = act(&mut core, Action::CopyPath);
    act(&mut core, Action::Parent);
    answered(&mut core, &fx, true);
    assert_eq!(core.snapshot().copied, None);
    answered(&mut core, &fx, false);
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn alt_enter_opens_the_properties_of_the_selection() {
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "b.txt");
    let fx = act(&mut core, Action::Properties);
    assert_eq!(
        fx.properties,
        [PropertiesJob {
            target: MenuTarget::Items(vec![p(r"D:\x\a.txt"), p(r"D:\x\b.txt")])
        }]
    );
    act(&mut core, Action::UnmarkAll);
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::Properties);
    assert_eq!(
        fx.properties,
        [PropertiesJob {
            target: MenuTarget::One(p(r"D:\x"))
        }]
    );
}

// ---- the right-click menu ---------------------------------------------------------------

#[test]
fn right_click_unmarked_row_menu_for_it_alone_marks_kept() {
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "b.txt");
    act(&mut core, Action::First);
    let fx = right_click(&mut core, MenuAt::Row(row("c.txt")));
    let menu = menu_of(&fx);
    assert_eq!(menu.target, MenuTarget::Items(vec![p(r"D:\x\c.txt")]));
    assert_eq!(menu.menu_for, MenuFor::File);
    assert_eq!(menu.at, Some((100, 200)));
    assert_eq!(under_cursor(&core), "c.txt", "the cursor goes there");
    assert_eq!(tab_view(&core).marked, 2, "the marks stay");
    // a folder: its own menu, with « Ajouter aux favoris »
    let fx = right_click(&mut core, MenuAt::Row(row("docs")));
    assert_eq!(menu_of(&fx).menu_for, MenuFor::Folder { favorite: false });
}

#[test]
fn right_click_marked_row_menu_for_shown_marks() {
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "docs");
    act(&mut core, Action::Last);
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    let menu = menu_of(&fx);
    assert_eq!(
        menu.target,
        MenuTarget::Items(vec![p(r"D:\x\docs"), p(r"D:\x\a.txt")])
    );
    assert_eq!(menu.menu_for, MenuFor::Many(2));
    assert_eq!(under_cursor(&core), "c.txt", "the cursor stays");
    // the menu key: the selection
    let fx = act(&mut core, Action::ContextMenu);
    let menu = menu_of(&fx);
    assert_eq!(menu.menu_for, MenuFor::Many(2));
    assert_eq!(menu.at, None, "at the mouse when the view gives no place");
    let v = tab_view(&core);
    let fx = core.context_menu(v.id, v.generation, MenuAt::Selection, Some((5, 6)));
    assert_eq!(menu_of(&fx).menu_for, MenuFor::Many(2));
}

#[test]
fn two_files_marked_get_the_comparison_in_their_menu() {
    let mut core = sample();
    let compares = |fx: &Effects| {
        let rows = &menu_of(fx).more;
        rows.first().and_then(|r| r.hold_action()) == Some(HoldAction::CompareFiles)
    };
    mark(&mut core, "a.txt");
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    assert!(!compares(&fx), "one file");
    mark(&mut core, "b.txt");
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    assert!(compares(&fx));
    let menu = menu_of(&fx).menu;
    let job = core
        .on_menu(menu, MenuChoice::Hold(HoldAction::CompareFiles))
        .compare_files
        .expect("the files to read");
    assert_eq!((job.left, job.right), (p(r"D:\x\a.txt"), p(r"D:\x\b.txt")));
    // a folder among them
    let mut core = sample();
    mark(&mut core, "a.txt");
    mark(&mut core, "docs");
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    assert!(!compares(&fx), "a file and a folder");
}

#[test]
fn background_menu_and_parent_row_nothing() {
    let mut core = sample();
    let fx = right_click(&mut core, MenuAt::Row(row("..")));
    assert!(fx.menus.is_empty(), "nothing on `..`");
    let fx = right_click(&mut core, MenuAt::Background);
    let menu = menu_of(&fx);
    assert_eq!(menu.target, MenuTarget::Background(p(r"D:\x")));
    assert_eq!(
        menu.menu_for,
        MenuFor::Background {
            view: View::Details,
            paste: crate::paste::PasteKind::Nothing
        }
    );
    // the menu key on `..` without marks: the folder's menu
    act(&mut core, Action::First);
    let fx = act(&mut core, Action::ContextMenu);
    assert_eq!(menu_of(&fx).target, MenuTarget::Background(p(r"D:\x")));
    // a list drawn before another listing: nothing
    let v = tab_view(&core);
    assert!(
        core.context_menu(v.id, v.generation + 100, MenuAt::Background, None)
            .menus
            .is_empty()
    );
}

/// Opens the menu of `at` and chooses `action` in it.
fn choose(core: &mut Core, at: MenuAt, action: HoldAction) -> Effects {
    let fx = right_click(core, at);
    let menu = menu_of(&fx).menu;
    core.on_menu(menu, MenuChoice::Hold(action))
}

#[test]
fn hold_rows_do_hold_actions() {
    let mut core = sample();
    let id = tab_view(&core).id;
    let one = || MenuAt::Row(row("b.txt"));
    let fx = choose(&mut core, one(), HoldAction::Copy);
    assert_eq!(
        fx.clip,
        [ClipJob::Files {
            paths: vec![p(r"D:\x\b.txt")],
            cut: false
        }]
    );
    let fx = choose(&mut core, one(), HoldAction::Cut);
    assert!(matches!(&fx.clip[..], [ClipJob::Files { cut: true, .. }]));
    let fx = choose(&mut core, one(), HoldAction::CopyPath);
    assert_eq!(text_of(&fx), r"D:\x\b.txt");
    let fx = choose(&mut core, MenuAt::Background, HoldAction::Paste);
    assert_eq!(fx.clip, [ClipJob::Paste { tab: id }]);
    // Supprimer: the window, for the menu's entries
    let fx = choose(&mut core, one(), HoldAction::Delete);
    assert_eq!(fx.bin_checks.len(), 1);
    let d = core.snapshot().dialog.expect("the Delete window");
    assert_eq!(d.kind, DialogKind::Recycle);
    assert!(
        d.title.contains("b.txt") || d.text.contains("b.txt"),
        "{} / {}",
        d.title,
        d.text
    );
    core.dialog_cancel(core.dialog_shown());
    // Renommer: in the list, on the menu's entry
    choose(&mut core, one(), HoldAction::Rename);
    assert_eq!(
        tab_view(&core).rename.expect("the rename field").row,
        row("b.txt")
    );
    act(&mut core, Action::Down);
    // a folder's rows
    let docs = || MenuAt::Row(row("docs"));
    let fx = choose(&mut core, docs(), HoldAction::OpenInNewTab);
    assert_eq!(fx.list.last().map(|j| j.dir.clone()), Some(p(r"D:\x\docs")));
    assert_eq!(tab_view(&core).path, r"D:\x\docs", "in a new tab, active");
    act(&mut core, Action::TabClose);
    let fx = choose(&mut core, docs(), HoldAction::OpenInOtherPane);
    let s = core.snapshot();
    assert_eq!(s.panes.len(), 2, "the right pane shows");
    assert_eq!(s.panes[1].tab.path, r"D:\x\docs");
    assert_eq!(s.active_pane, 0, "the active pane stays");
    assert!(!fx.list.is_empty());
    choose(&mut core, docs(), HoldAction::AddFavorite);
    let fx = right_click(&mut core, docs());
    assert_eq!(menu_of(&fx).menu_for, MenuFor::Folder { favorite: true });
    choose(&mut core, docs(), HoldAction::RemoveFavorite);
    let fx = right_click(&mut core, docs());
    assert_eq!(menu_of(&fx).menu_for, MenuFor::Folder { favorite: false });
    // the background's rows
    choose(&mut core, MenuAt::Background, HoldAction::ViewIcons);
    assert_eq!(tab_view(&core).view, View::Icons);
    choose(&mut core, MenuAt::Background, HoldAction::ViewDetails);
    assert_eq!(tab_view(&core).view, View::Details);
    let fx = choose(&mut core, MenuAt::Background, HoldAction::Refresh);
    assert_eq!(fx.list.last().map(|j| j.dir.clone()), Some(p(r"D:\x")));
}

#[test]
fn a_late_or_closed_menu_does_nothing() {
    let mut core = sample();
    let first = menu_of(&right_click(&mut core, MenuAt::Row(row("a.txt")))).menu;
    let second = menu_of(&right_click(&mut core, MenuAt::Row(row("b.txt")))).menu;
    assert!(
        core.on_menu(first, MenuChoice::Hold(HoldAction::Copy))
            .clip
            .is_empty(),
        "another menu since"
    );
    assert!(core.on_menu(second, MenuChoice::Done).is_empty());
    assert!(
        core.on_menu(second, MenuChoice::Hold(HoldAction::Copy))
            .clip
            .is_empty(),
        "answered once"
    );
}

#[test]
fn windows_new_folder_goes_through_f7() {
    let mut core = sample();
    let fx = right_click(&mut core, MenuAt::Background);
    let menu = menu_of(&fx).menu;
    let fx = core.on_menu(menu, MenuChoice::NewFolder);
    assert!(fx.ops.is_empty(), "nothing made yet");
    let d = core.snapshot().dialog.expect("F7's window");
    assert_eq!(d.kind, DialogKind::NewFolder);
    assert_eq!(d.field.expect("its field").value, "Nouveau dossier");
}

#[test]
fn grouped_the_copied_row_is_the_drawn_row() {
    // review-qa, PR 31 m1: the light lands on the row the view draws, group headers counted
    let mut core = sample();
    let tab = tab_view(&core).id;
    core.group_by(tab, crate::groups::GroupBy::Type);
    cursor_on(&mut core, "b.txt");
    let drawn = tab_view(&core).cursor;
    let fx = act(&mut core, Action::CopyPath);
    answered(&mut core, &fx, true);
    let what = core.snapshot().copied.map(|c| c.what);
    assert_eq!(what, Some(CopiedWhat::Row { row: drawn }));
}

// ---- lot 8: « Étiquette » and « Regrouper par » (decisions 254 and 256) -----------------

/// The labels of `rows`, a separator as `-`, a tick as `✓`.
fn labels(rows: &[crate::ctxmenu::ExtraItem]) -> Vec<String> {
    rows.iter()
        .map(|r| match (r.separator, r.checked) {
            (true, _) => "-".to_string(),
            (false, true) => format!("✓{}", r.label),
            (false, false) => r.label.clone(),
        })
        .collect()
}

#[test]
fn a_file_s_menu_has_etiquette_before_proprietes_and_its_colours_tick_and_untick() {
    use crate::ctxmenu::{Anchor, Place};
    use crate::tags::TagColor;
    let mut core = sample();
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    let more = &menu_of(&fx).more;
    assert_eq!(labels(more), ["Étiquette", "-"]);
    let before = Place::Before(Anchor::Verb("properties".to_string()));
    assert!(more.iter().all(|r| r.place == before), "{more:?}");
    let colours = [
        "Rouge",
        "Orange",
        "Jaune",
        "Vert",
        "Bleu",
        "Violet",
        "-",
        "Sans étiquette",
    ];
    assert_eq!(labels(&more[0].children), colours);
    assert_eq!(more[0].children[0].swatch, Some(TagColor::Red));
    assert_eq!(more[0].children[7].swatch, None);
    // a colour chosen: the file has it, and the menu ticks it next time
    choose(
        &mut core,
        MenuAt::Row(row("a.txt")),
        HoldAction::Tag(TagColor::Blue),
    );
    assert_eq!(core.tags.tags_of(&p(r"D:\x\a.txt")), [TagColor::Blue]);
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    assert_eq!(labels(&menu_of(&fx).more[0].children)[4], "✓Bleu");
    // « Sans étiquette »: none left
    choose(&mut core, MenuAt::Row(row("a.txt")), HoldAction::TagClear);
    assert!(core.tags.tags_of(&p(r"D:\x\a.txt")).is_empty());
}

#[test]
fn several_entries_tick_only_the_colours_all_of_them_have() {
    use crate::tags::TagColor;
    let mut core = sample();
    choose(
        &mut core,
        MenuAt::Row(row("a.txt")),
        HoldAction::Tag(TagColor::Red),
    );
    choose(
        &mut core,
        MenuAt::Row(row("b.txt")),
        HoldAction::Tag(TagColor::Red),
    );
    choose(
        &mut core,
        MenuAt::Row(row("b.txt")),
        HoldAction::Tag(TagColor::Green),
    );
    mark(&mut core, "a.txt");
    mark(&mut core, "b.txt");
    let fx = right_click(&mut core, MenuAt::Selection);
    // (« Comparer les deux fichiers » is above, on two files)
    let ticks = labels(&menu_of(&fx).more[1].children);
    assert_eq!(&ticks[..4], ["✓Rouge", "Orange", "Jaune", "Vert"]);
}

#[test]
fn the_background_s_menu_has_regrouper_par_with_the_tab_s_choice_ticked() {
    use crate::groups::GroupBy;
    let mut core = sample();
    let fx = right_click(&mut core, MenuAt::Background);
    let more = &menu_of(&fx).more;
    assert_eq!(labels(more), ["Regrouper par", "-"]);
    assert_eq!(
        labels(&more[0].children),
        [
            "✓Rien",
            "Type",
            "Date de modification",
            "Taille",
            "Étiquette",
            "État Git"
        ]
    );
    choose(
        &mut core,
        MenuAt::Background,
        HoldAction::GroupBy(GroupBy::Type),
    );
    assert_eq!(tab_view(&core).group_by, GroupBy::Type);
    let fx = right_click(&mut core, MenuAt::Background);
    assert_eq!(labels(&menu_of(&fx).more[0].children)[1], "✓Type");
}

#[test]
fn the_actions_etiquette_and_regrouper_par_open_their_rows_alone() {
    use crate::groups::GroupBy;
    let mut core = sample();
    cursor_on(&mut core, "a.txt");
    let fx = act(&mut core, Action::Tag);
    let menu = menu_of(&fx);
    assert_eq!(
        (&menu.target, menu.menu_for, menu.at),
        (&MenuTarget::Own, MenuFor::Alone, None)
    );
    assert_eq!(labels(&menu.more).len(), 8);
    assert!(crate::ctxmenu::extras_for(MenuFor::Alone).is_empty());
    let menu = menu.menu;
    core.on_menu(
        menu,
        MenuChoice::Hold(HoldAction::Tag(crate::tags::TagColor::Purple)),
    );
    assert_eq!(
        core.tags.tags_of(&p(r"D:\x\a.txt")),
        [crate::tags::TagColor::Purple]
    );
    let fx = act(&mut core, Action::GroupBy);
    let menu = menu_of(&fx);
    assert_eq!(menu.menu_for, MenuFor::Alone);
    assert_eq!(labels(&menu.more)[0], "✓Rien");
    let menu = menu.menu;
    core.on_menu(menu, MenuChoice::Hold(HoldAction::GroupBy(GroupBy::Size)));
    assert_eq!(tab_view(&core).group_by, GroupBy::Size);
}

#[test]
fn a_colour_s_dot_is_a_disc_in_a_clear_square() {
    use crate::ctxmenu::{SWATCH_SIZE, swatch_pixels};
    use crate::tags::TagColor;
    let px = swatch_pixels(TagColor::Red);
    assert_eq!(px.len(), SWATCH_SIZE * SWATCH_SIZE);
    // BGRA, the middle opaque, the corners clear
    assert_eq!(px[8 * SWATCH_SIZE + 8], [0x3a, 0x4a, 0xd6, 255]);
    assert_eq!(px[0], [0, 0, 0, 0]);
    assert_eq!(px[SWATCH_SIZE * SWATCH_SIZE - 1], [0, 0, 0, 0]);
}

#[test]
fn a_tag_name_with_an_ampersand_or_a_tab_reads_as_typed_in_windows_menu() {
    use crate::tags::TagColor;
    let mut core = sample();
    core.tag_rename(TagColor::Red, "R&D");
    core.tag_rename(TagColor::Blue, "À\trelire");
    let fx = right_click(&mut core, MenuAt::Row(row("a.txt")));
    let names = labels(&menu_of(&fx).more[0].children);
    // (Windows draws « && » as one « & »; a tab would start the row's shortcut text)
    assert_eq!(names[0], "R&&D");
    assert_eq!(names[4], "Àrelire");
}
