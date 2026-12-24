//! The command line: lines run, the history, Tab's names, and what the workers say back.
//! Folders and programs are played by hand, as the hub's command worker would answer.

use std::path::PathBuf;

use super::tests::{Feed, dir, file, listed, names, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::settings::{Letters, Settings};

/// `D:\Projets`, listed: `berth`, `hold`, `a.txt`, `Mes notes.md`.
fn projets() -> Core {
    listed(
        r"D:\Projets",
        vec![
            dir("berth"),
            dir("hold"),
            file("a.txt", 3),
            file("Mes notes.md", 1),
        ],
    )
}

/// The one command job `fx` asks for.
fn job(fx: &Effects) -> CommandJob {
    assert_eq!(fx.commands.len(), 1, "{fx:?}");
    fx.commands[0].clone()
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

#[test]
fn cd_looks_for_the_folder_off_the_lock_then_goes_there() {
    let mut core = projets();
    let tab = tab_view(&core).id;
    let fx = core.run_command("cd berth");
    assert!(
        fx.list.is_empty(),
        "nothing listed before the folder is found"
    );
    assert_eq!(
        job(&fx),
        CommandJob {
            tab,
            dir: PathBuf::from(r"D:\Projets"),
            kind: CommandKind::Cd(PathBuf::from(r"D:\Projets\berth")),
        }
    );
    let fx = core.on_command_folder(tab, PathBuf::from(r"D:\Projets\berth"));
    assert_eq!(Feed::of(&fx).job.dir, PathBuf::from(r"D:\Projets\berth"));
    assert_eq!(tab_view(&core).path, r"D:\Projets\berth");
    assert!(tab_view(&core).can_back);
}

#[test]
fn cd_resolves_dot_dot_the_root_and_variables() {
    let mut core = projets();
    let target = |fx: &Effects| match job(fx).kind {
        CommandKind::Cd(p) => p.to_string_lossy().into_owned(),
        other => panic!("{other:?}"),
    };
    assert_eq!(target(&core.run_command("cd ..")), r"D:\");
    assert_eq!(target(&core.run_command(r"cd \")), r"D:\");
    assert_eq!(target(&core.run_command(r"cd E:\photos")), r"E:\photos");
    assert_eq!(
        target(&core.run_command(r"cd \\nas\partage")),
        r"\\nas\partage"
    );
}

#[test]
fn cd_alone_or_to_the_open_folder_does_nothing() {
    let mut core = projets();
    assert!(core.run_command("cd").is_empty());
    assert!(core.run_command("cd .").is_empty());
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    assert_eq!(alert(&core), None);
}

#[test]
fn cd_to_a_missing_folder_says_so() {
    let mut core = projets();
    let tab = tab_view(&core).id;
    let fx = core.run_command("cd nulle-part");
    let CommandKind::Cd(folder) = job(&fx).kind else {
        panic!()
    };
    core.on_folder_missing(tab, &folder);
    assert_eq!(
        alert(&core),
        Some(r"Dossier introuvable : D:\Projets\nulle-part".into())
    );
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    // a cd that names no folder says it at once
    let fx = core.run_command("cd C:relatif");
    assert!(fx.is_empty());
    assert_eq!(alert(&core), Some("Dossier introuvable : C:relatif".into()));
}

#[test]
fn a_drive_letter_goes_to_its_root() {
    let mut core = projets();
    let fx = core.run_command("e:");
    assert_eq!(Feed::of(&fx).job.dir, PathBuf::from(r"E:\"));
    assert!(fx.commands.is_empty());
}

#[test]
fn an_empty_line_opens_the_entry_under_the_cursor() {
    let mut core = projets();
    core.act(Action::Down, 10, 1);
    assert_eq!(under_cursor(&core), "berth");
    let fx = core.run_command("  ");
    assert_eq!(Feed::of(&fx).job.dir, PathBuf::from(r"D:\Projets\berth"));
    assert!(
        core.command_history().is_empty(),
        "an empty line is no command"
    );
}

#[test]
fn a_path_alone_is_its_folder_or_a_program() {
    let mut core = projets();
    let tab = tab_view(&core).id;
    assert_eq!(
        job(&core.run_command(r"hold\src")),
        CommandJob {
            tab,
            dir: PathBuf::from(r"D:\Projets"),
            kind: CommandKind::FolderOrLaunch {
                folder: PathBuf::from(r"D:\Projets\hold\src"),
                program: r"hold\src".into(),
            },
        }
    );
}

#[test]
fn anything_else_is_launched_in_the_open_folder() {
    let mut core = projets();
    let tab = tab_view(&core).id;
    let fx = core.run_command("notepad a.txt");
    assert!(fx.open.is_empty() && fx.list.is_empty());
    assert_eq!(
        job(&fx),
        CommandJob {
            tab,
            dir: PathBuf::from(r"D:\Projets"),
            kind: CommandKind::Launch {
                program: "notepad".into(),
                args: "a.txt".into(),
            },
        }
    );
    assert_eq!(
        job(&core.run_command(r#""C:\Program Files\x.exe" -a"#)).kind,
        CommandKind::Launch {
            program: r"C:\Program Files\x.exe".into(),
            args: "-a".into(),
        }
    );
}

#[test]
fn a_launch_that_fails_says_windows_message() {
    let mut core = projets();
    let tab = tab_view(&core).id;
    core.run_command("introuvable.exe");
    core.on_launch_failed(
        tab,
        "introuvable.exe",
        "Le fichier spécifié est introuvable.",
    );
    assert_eq!(
        alert(&core),
        Some(
            "Impossible de lancer « introuvable.exe » : Le fichier spécifié est introuvable."
                .into()
        )
    );
    // the next action takes it away
    core.act(Action::Down, 10, 1);
    assert_eq!(alert(&core), None);
}

#[test]
fn the_history_keeps_50_commands_without_a_repeat_in_a_row() {
    let mut core = projets();
    for n in 0..55 {
        core.run_command(&format!("echo {n}"));
    }
    core.run_command("echo 54");
    core.run_command("  echo 54 ");
    let history = core.command_history();
    assert_eq!(history.len(), 50);
    assert_eq!(history[0], "echo 54");
    assert_eq!(history[1], "echo 53");
    assert_eq!(history[49], "echo 5");
    // the same command again, not in a row: it comes first, once more
    core.run_command("echo 53");
    assert_eq!(
        core.command_history()[..3],
        ["echo 53", "echo 54", "echo 53"]
    );
    // kept with the settings, and read back
    let settings = core.settings();
    assert_eq!(settings.command_history, core.command_history());
    let again = Core::new(settings, PathBuf::from(r"D:\Projets"), Env::plain());
    assert_eq!(again.command_history()[0], "echo 53");
}

#[test]
fn tab_completes_names_of_the_open_folder_in_the_list_s_order() {
    let core = projets();
    assert_eq!(
        core.complete("notepad "),
        [
            "notepad berth",
            "notepad hold",
            "notepad a.txt",
            r#"notepad "Mes notes.md""#
        ]
    );
    assert_eq!(core.complete("cd H"), ["cd hold"]);
    assert_eq!(core.complete("type mes"), [r#"type "Mes notes.md""#]);
    assert!(core.complete("x zz").is_empty());
}

#[test]
fn the_snapshot_carries_the_prompt_the_settings_and_the_name_under_the_cursor() {
    let mut core = projets();
    let s = core.snapshot();
    assert_eq!(s.prompt, r"D:\Projets>");
    assert_eq!(s.letters, Letters::QuickFilter);
    assert!(s.function_bar);
    assert_eq!(tab_view(&core).cursor_name, None, "`..`");
    core.act(Action::Last, 10, 1);
    assert_eq!(tab_view(&core).cursor_name.as_deref(), Some("Mes notes.md"));
    assert_eq!(names(&core).len(), 5);
    let settings = Settings {
        letters: Letters::QuickJump,
        function_bar: false,
        ..Settings::default()
    };
    let core = Core::new(settings, PathBuf::from(r"D:\"), Env::plain());
    let s = core.snapshot();
    assert_eq!(s.prompt, r"D:\>");
    assert_eq!(s.letters, Letters::QuickJump);
    assert!(!s.function_bar);
}

#[test]
fn the_function_keys_come_from_the_key_table() {
    let core = projets();
    let keys: Vec<(Action, Option<String>, bool)> = core
        .snapshot()
        .function_keys
        .into_iter()
        .map(|k| (k.action, k.key, k.enabled))
        .collect();
    let f = |a, k: &str, on| (a, Some(k.to_string()), on);
    assert_eq!(
        keys,
        [
            f(Action::View, "F3", true),
            f(Action::Edit, "F4", true),
            f(Action::CopyToOther, "F5", true),
            f(Action::MoveToOther, "F6", true),
            f(Action::NewFolder, "F7", true),
            f(Action::Delete, "F8", true),
            f(Action::Quit, "Alt F4", true),
        ]
    );
    // a key changed in the settings shows (the first); an action left without one shows its
    // label alone (Quitter keeps Alt F4, ADR 0004)
    let settings = Settings {
        keymap: serde_json::json!([
            {"action": "quit", "keys": ["Ctrl+Q", "Alt+F4"]},
            {"action": "view", "keys": []},
        ]),
        ..Settings::default()
    };
    let core = Core::new(settings, PathBuf::from(r"D:\"), Env::plain());
    let fk = core.snapshot().function_keys;
    assert_eq!(fk[6].key.as_deref(), Some("Ctrl Q"));
    assert_eq!(fk[0].key, None);
}

#[test]
fn the_line_s_own_actions_do_nothing_in_the_state() {
    let mut core = projets();
    for action in [
        Action::InsertName,
        Action::InsertPath,
        Action::InsertPanePath,
        Action::CommandHistory,
        Action::Complete,
        Action::ClearLine,
        Action::View,
        Action::Delete,
    ] {
        assert!(core.act(action, 10, 1).is_empty(), "{action:?}");
    }
    assert_eq!(tab_view(&core).path, r"D:\Projets");
}
