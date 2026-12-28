//! The toolbar's shortcuts: what a button does here or why not, what a program is launched with,
//! and the window that adds one. The engine is played by hand.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::archive_tests::inside;
use super::tests::{Feed, dir, file, listed, tab_view};
use super::*;
use crate::ctxmenu::HoldAction;
use crate::keymap::Action;
use crate::shortcuts::{Give, Program, Shortcut, ShortcutEdit};

const EDITOR: &str = r"C:\Outils\editeur.exe";

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn bar(core: &Core) -> ShortcutsView {
    core.snapshot().shortcuts
}

fn program(name: &str, give: &str) -> Value {
    json!({ "name": name, "program": EDITOR, "give": give })
}

/// `D:\x` with `a` and `b.txt`, the cursor on `..`, and these shortcuts.
fn with(shortcuts: Value) -> Core {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    let read = Settings {
        shortcuts,
        ..core.settings()
    };
    core.reload_settings(None, read, Vec::new());
    core
}

/// The program and its arguments, and the folder it starts in.
fn launched(fx: &Effects) -> (String, String, PathBuf) {
    let [job] = &fx.commands[..] else {
        panic!("{fx:?}")
    };
    let CommandKind::Launch { program, args } = &job.kind else {
        panic!("{job:?}")
    };
    (program.clone(), args.clone(), job.dir.clone())
}

fn run(core: &mut Core, at: usize) -> Effects {
    let rev = bar(core).rev;
    core.shortcut_run(rev, at)
}

fn edit(core: &mut Core, edit: ShortcutEdit) -> Effects {
    let rev = bar(core).rev;
    core.shortcut_edit(rev, edit)
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

#[test]
fn the_bar_is_shown_empty_at_first_and_hidden_by_its_setting() {
    let mut core = listed(r"D:\x", vec![]);
    assert!(bar(&core).shown && bar(&core).items.is_empty() && !bar(&core).names);
    core.apply_setting(SettingChange::ShortcutBar(false));
    core.shortcut_names(true);
    let s = core.settings();
    assert!(!s.shortcut_bar && s.shortcut_names);
    assert!(!bar(&core).shown);
    core.undo_setting();
    assert!(bar(&core).shown);
}

#[test]
fn a_button_says_what_it_does_or_why_not() {
    let mut core = with(json!([
        { "function": "tabReopen" },
        { "separator": true },
        program("Seul", "none"),
        program("Dossier", "folder"),
        program("Éléments", "marked"),
        program("Deux", "both"),
        { "name": "Nu", "program": "editeur.exe" },
    ]));
    let said = |core: &Core| -> Vec<(String, String)> {
        let items = bar(core).items.into_iter();
        items.map(|i| (i.name, i.off)).collect()
    };
    let off = |name: &str, off: &str| (name.to_string(), off.to_string());
    assert_eq!(
        said(&core),
        [
            off("Rouvrir l’onglet fermé", "Aucun onglet fermé"),
            off("", ""),
            off("Seul", ""),
            off("Dossier", ""),
            off("Éléments", "Aucun élément sous le curseur"),
            off("Deux", "Il faut deux volets"),
            off("Nu", "Il faut le chemin complet du programme"),
        ]
    );
    act(&mut core, Action::Down);
    act(&mut core, Action::TwoPanes);
    assert!(said(&core)[2..6].iter().all(|(_, off)| off.is_empty()));
    assert_eq!(bar(&core).items[4].does, "Ouvre l’élément sous le curseur");
    act(&mut core, Action::MarkAll);
    assert_eq!(bar(&core).items[4].does, "Ouvre les 2 éléments marqués");
}

#[test]
fn a_program_is_launched_with_what_is_shown() {
    let mut core = with(json!([
        program("Seul", "none"),
        program("Dossier", "folder"),
        program("Éléments", "marked"),
        { "name": "Ligne", "program": EDITOR, "give": "own", "line": "-n {curseur}" },
    ]));
    let (file, args, at) = launched(&run(&mut core, 0));
    assert_eq!((file.as_str(), args.as_str()), (EDITOR, ""));
    assert_eq!(at, PathBuf::from(r"C:\Outils"), "alone: its own folder");
    let (_, args, at) = launched(&run(&mut core, 1));
    assert_eq!((args.as_str(), at), (r#""D:\x""#, PathBuf::from(r"D:\x")));
    act(&mut core, Action::MarkAll);
    let (_, args, _) = launched(&run(&mut core, 2));
    assert_eq!(args, r#""D:\x\a" "D:\x\b.txt""#);
    act(&mut core, Action::Last);
    let (_, args, _) = launched(&run(&mut core, 3));
    assert_eq!(args, r#"-n "D:\x\b.txt""#);
    assert!(core.command_history().is_empty());
    // a list that changed since the button was drawn
    let old = bar(&core).rev;
    edit(&mut core, ShortcutEdit::Remove { at: 0 });
    assert!(core.shortcut_run(old, 0).is_empty());
}

#[test]
fn a_program_that_cannot_run_says_so_and_nothing_starts() {
    let mut core = with(json!([program("Éléments", "marked")]));
    let fx = run(&mut core, 0);
    assert!(fx.commands.is_empty());
    assert_eq!(
        alert(&core).as_deref(),
        Some("Éléments : Aucun élément sous le curseur")
    );
}

#[test]
fn in_an_archive_or_on_a_server_only_a_program_alone_runs() {
    let list = json!([program("Seul", "none"), program("Dossier", "folder")]);
    let mut core = with(list.clone());
    let tab = tab_view(&core).id;
    let fx = core.navigate(tab, r"D:\x\a.zip");
    let generation = Feed::of(&fx).job.generation;
    core.on_place(tab, generation, inside(r"D:\x\a.zip", ""));
    let offs = |core: &Core| {
        bar(core)
            .items
            .into_iter()
            .map(|i| i.off)
            .collect::<Vec<_>>()
    };
    assert_eq!(offs(&core), ["", "Pas dans une archive"]);
    assert!(run(&mut core, 1).commands.is_empty());
    assert_eq!(launched(&run(&mut core, 0)).2, PathBuf::from(r"C:\Outils"));
    let mut core = with(list);
    let tab = tab_view(&core).id;
    core.navigate(tab, r"\\nas");
    assert_eq!(offs(&core), ["", "Pas sur un serveur"]);
}

#[test]
fn a_program_gone_is_marked_and_its_click_asks() {
    let mut core = listed(r"D:\x", vec![]);
    let fx = {
        let read = Settings {
            shortcuts: json!([program("Éditeur", "none")]),
            ..core.settings()
        };
        core.reload_settings(None, read, Vec::new())
    };
    let job = fx.shortcut_check.expect("its file is looked for");
    assert_eq!(job.files, [PathBuf::from(EDITOR)]);
    core.on_shortcut_check(job.check + 1, vec![(EDITOR.into(), None)]);
    assert!(!bar(&core).items[0].missing, "another check's answer");
    core.on_shortcut_check(job.check, vec![(EDITOR.into(), None)]);
    let item = &bar(&core).items[0];
    assert!(item.missing);
    assert_eq!(item.off, "Programme introuvable");
    let fx = run(&mut core, 0);
    assert!(fx.commands.is_empty());
    assert!(matches!(
        bar(&core).window,
        Some(ShortcutWindow::Missing { at: 0, .. })
    ));
    // looked for again meanwhile: it is back, nothing is asked any more
    let job = fx.shortcut_check.expect("looked for again");
    core.on_shortcut_check(job.check, vec![(EDITOR.into(), Some((12, 34)))]);
    let view = bar(&core);
    assert_eq!(view.window, None);
    let key = view.items[0].icon.clone().expect("its icon");
    assert_eq!(core.shortcut_icons(), [(key, PathBuf::from(EDITOR))]);
}

#[test]
fn the_window_adds_changes_and_closes() {
    let mut core = with(json!([{ "function": "undo" }]));
    let rev = bar(&core).rev;
    core.shortcut_form(rev, None, Some(0), Some(r"E:\Outils\HxD.exe".into()));
    let Some(ShortcutWindow::Form {
        program: Some(p),
        before: Some(0),
        functions,
        ..
    }) = bar(&core).window
    else {
        panic!("{:?}", bar(&core).window)
    };
    assert_eq!((p.name.as_str(), p.give), ("HxD", Give::Marked));
    let there: Vec<_> = functions.iter().filter(|f| f.there).collect();
    assert_eq!(there.len(), 1);
    // the panes' keys are not theirs meanwhile
    act(&mut core, Action::MarkAll);
    assert_eq!(tab_view(&core).marked, 0);
    let add = |program| ShortcutEdit::Add {
        shortcut: Shortcut::Program(program),
        before: Some(0),
    };
    // not a program: the window stays
    let bad = Program {
        program: r"E:\a.txt".into(),
        ..p.clone()
    };
    assert!(edit(&mut core, add(bad)).is_empty());
    assert!(bar(&core).window.is_some());
    let fx = edit(&mut core, add(p.clone()));
    assert!(fx.shortcut_check.is_some());
    assert_eq!(bar(&core).window, None);
    let names: Vec<_> = bar(&core).items.into_iter().map(|i| i.name).collect();
    assert_eq!(names, ["HxD", "Annuler"]);
    // « Modifier… », saved without a change, closes too
    let rev = bar(&core).rev;
    core.shortcut_form(rev, Some(0), None, None);
    edit(&mut core, ShortcutEdit::Set { at: 0, program: p });
    assert_eq!(bar(&core).window, None);
    // what the bar can never run is not offered
    let rev = bar(&core).rev;
    core.shortcut_form(rev, None, None, None);
    let Some(ShortcutWindow::Form { functions, .. }) = bar(&core).window else {
        panic!()
    };
    assert!(functions.iter().all(|f| f.action != Action::Complete));
    core.shortcut_close();
    // a function has nothing to change
    let rev = bar(&core).rev;
    core.shortcut_form(rev, Some(1), None, None);
    assert_eq!(bar(&core).window, None);
}

#[test]
fn a_list_written_wrong_is_kept_and_said() {
    let wrong = json!({ "function": "undo" });
    let mut core = with(wrong.clone());
    edit(
        &mut core,
        ShortcutEdit::Add {
            shortcut: Shortcut::Separator { separator: true },
            before: None,
        },
    );
    assert_eq!(core.settings().shortcuts, wrong);
    assert!(alert(&core).is_some_and(|a| a.contains("n’est pas une liste")));
}

#[test]
fn the_window_shows_the_command_as_it_would_run() {
    let mut core = with(json!([]));
    let p = |program: &str, give| Program {
        name: "x".into(),
        program: program.into(),
        give,
        line: String::new(),
    };
    let shown = core.shortcut_preview(&p(EDITOR, Give::Folder));
    assert_eq!(shown.command, r#""C:\Outils\editeur.exe" "D:\x""#);
    assert!(shown.valid && shown.off.is_empty());
    let waits = core.shortcut_preview(&p(EDITOR, Give::Both));
    assert_eq!(
        (waits.valid, waits.off.as_str()),
        (true, "Il faut deux volets")
    );
    assert!(!core.shortcut_preview(&p("editeur", Give::None)).valid);
    act(&mut core, Action::MarkAll);
    assert!(
        core.shortcut_preview(&p(EDITOR, Give::Marked))
            .command
            .contains("b.txt")
    );
}

#[test]
fn a_right_click_on_a_program_offers_to_add_it() {
    let mut core = listed(r"D:\x", vec![file("a.txt", 1), file("HxD.exe", 1)]);
    let rows = |core: &mut Core, row| {
        let view = tab_view(core);
        let fx = core.context_menu(view.id, view.generation, MenuAt::Row(row), None);
        let job = fx.menus.into_iter().next().expect("a menu");
        let has = (job.more.iter()).any(|r| r.hold_action() == Some(HoldAction::AddShortcut));
        (job.menu, has)
    };
    assert!(!rows(&mut core, 1).1, "a text");
    let (menu, has) = rows(&mut core, 2);
    assert!(has);
    core.on_menu(menu, MenuChoice::Hold(HoldAction::AddShortcut));
    let Some(ShortcutWindow::Form { program, .. }) = bar(&core).window else {
        panic!()
    };
    assert_eq!(program.unwrap().program, r"D:\x\HxD.exe");
}

#[test]
fn the_palette_finds_the_programs() {
    let mut core = with(json!([{ "function": "undo" }, program("Éditeur", "folder")]));
    act(&mut core, Action::CommandPalette);
    let programs = core.snapshot().palette.unwrap().programs;
    assert_eq!(programs.len(), 1);
    assert_eq!((programs[0].name.as_str(), programs[0].at), ("Éditeur", 1));
    launched(&run(&mut core, 1));
    assert_eq!(core.snapshot().palette, None);
}
