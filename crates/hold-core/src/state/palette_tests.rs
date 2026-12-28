//! La palette de commandes: what it lists, its keys, why an action cannot run here, and the last
//! ones run.

use super::tests::{dir, file, listed};
use super::*;

use crate::keymap::{Action, KeyResolve};

fn act(core: &mut Core, action: Action) -> Effects {
    core.act(action, 10, 1)
}

fn opened() -> Core {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    act(&mut core, Action::CommandPalette);
    core
}

fn view(core: &Core) -> PaletteView {
    core.snapshot().palette.expect("the palette is open")
}

fn line(core: &Core, action: Action) -> PaletteLine {
    let view = view(core);
    let mut lines = view.lines.into_iter().filter(|l| l.action == action);
    let line = lines.next().expect("the action is listed");
    assert_eq!(lines.next(), None, "once");
    line
}

#[test]
fn ctrl_k_opens_and_closes_it() {
    let mut core = opened();
    act(&mut core, Action::CommandPalette);
    assert_eq!(core.snapshot().palette, None);
    // nothing chosen: nothing kept
    act(&mut core, Action::CommandPalette);
    core.palette_close(None);
    assert_eq!(core.snapshot().palette, None);
    assert!(core.settings().palette_recent.is_empty());
    // any other action closes it too
    act(&mut core, Action::CommandPalette);
    act(&mut core, Action::Down);
    assert_eq!(core.snapshot().palette, None);
}

#[test]
fn it_does_not_open_over_a_window_that_waits() {
    let mut core = listed(r"D:\x", vec![file("b.txt", 10)]);
    act(&mut core, Action::NewFolder);
    act(&mut core, Action::CommandPalette);
    assert_eq!(core.snapshot().palette, None);
}

#[test]
fn it_lists_what_hold_does_two_names_for_a_line_of_two_keys() {
    let core = opened();
    let lines = view(&core).lines;
    assert!(
        lines.iter().all(
            |l| l.action.is_coded() && !l.label.contains(" / ") || l.action == Action::TwoPanes
        )
    );
    for gone in [
        Action::CommandPalette,
        Action::Help,
        Action::TabGo(1),
        Action::QuickJump('A'),
    ] {
        assert!(!lines.iter().any(|l| l.action == gone), "{gone:?}");
    }
    let page = line(&core, Action::PageDown);
    assert_eq!(
        (
            page.label.as_str(),
            page.category.as_str(),
            page.keys.as_str()
        ),
        ("Page suivante", "Navigation", "PgSuiv")
    );
    assert_eq!(line(&core, Action::ZoomOut).label, "Zoom arrière");
    assert_eq!(line(&core, Action::Mark).keys, "Espace");
    assert_eq!(
        line(&core, Action::FindDuplicates).keys,
        "",
        "no key by default"
    );
}

#[test]
fn it_shows_the_key_of_the_moment() {
    let mut core = listed(r"D:\x", vec![file("b.txt", 10)]);
    let keys = Some("Ctrl+Alt+Shift+F2".to_string());
    core.keymap_set(Action::FindDuplicates, 0, keys, KeyResolve::Take);
    act(&mut core, Action::CommandPalette);
    assert_eq!(line(&core, Action::FindDuplicates).keys, "Ctrl Alt Maj F2");
}

#[test]
fn what_can_do_nothing_here_says_why() {
    let core = opened();
    for (action, off) in [
        (Action::DiskUsage, ""),
        (
            Action::FindDuplicates,
            "Ouvrez d’abord l’utilisation du disque",
        ),
        (Action::Queue, "La fenêtre de copie n’est pas ouverte"),
        (Action::PauseAll, "Aucune copie en cours"),
        (Action::CancelCurrent, "Aucune copie en cours"),
        (Action::Complete, "La ligne de commande n’a pas le clavier"),
        (Action::CommandLine, ""),
        (Action::TabReopen, "Aucun onglet fermé"),
        (Action::TabClose, "Un seul onglet"),
        (Action::TabCloseOthers, "Un seul onglet"),
        (Action::Undo, "Rien à annuler"),
        (Action::Redo, "Rien à rétablir"),
        (Action::Disconnect, "Ce volet n’est pas une connexion"),
        (Action::Left, "Vue Icônes seulement"),
        (Action::SearchEverywhere, ""),
        (Action::QuickFilter, ""),
        (Action::SearchDown, "La recherche n’est pas ouverte"),
        (Action::SearchStop, "La recherche n’est pas ouverte"),
        (Action::ZoomIn, "Aucun aperçu ouvert"),
        (Action::MediaPlay, "Aucun aperçu ouvert"),
        (Action::Compress, ""),
    ] {
        assert_eq!(line(&core, action).off, off, "{action:?}");
    }
}

#[test]
fn a_reason_goes_with_what_it_waits_for() {
    let mut core = listed(r"D:\x", vec![dir("a"), file("b.txt", 10)]);
    act(&mut core, Action::ViewIcons);
    act(&mut core, Action::TabNew);
    act(&mut core, Action::TabClose);
    act(&mut core, Action::DiskUsage);
    act(&mut core, Action::CommandPalette);
    for action in [
        Action::Left,
        Action::TabReopen,
        Action::FindDuplicates,
        Action::DiskUsage,
    ] {
        assert_eq!(line(&core, action).off, "", "{action:?}");
    }
    // the quick view: its scroll, not the viewer's keys
    act(&mut core, Action::QuickView);
    act(&mut core, Action::CommandPalette);
    assert_eq!(line(&core, Action::ScrollPageDown).off, "");
    assert_eq!(line(&core, Action::FocusPreview).off, "");
    assert_eq!(
        line(&core, Action::ZoomIn).off,
        "La visionneuse n’est pas ouverte"
    );
    assert_eq!(
        line(&core, Action::MediaPlay).off,
        "Ni vidéo ni son dans l’aperçu"
    );
    // a locked tab stays
    act(&mut core, Action::TabNew);
    act(&mut core, Action::TabLock);
    act(&mut core, Action::CommandPalette);
    assert_eq!(line(&core, Action::TabClose).off, "L’onglet est verrouillé");
}

#[test]
fn no_measure_on_a_server_s_shares() {
    let mut core = listed(r"\\nas", vec![dir("partage")]);
    act(&mut core, Action::CommandPalette);
    assert_eq!(line(&core, Action::DiskUsage).off, "Pas de mesure ici.");
}

#[test]
fn the_last_five_run_come_first_and_are_kept() {
    let mut core = opened();
    assert!(view(&core).recent.is_empty());
    for action in [
        Action::Refresh,
        Action::MultiRename,
        Action::SwapPanes,
        Action::ToggleHidden,
        Action::CopyPath,
        Action::MarkAll,
        Action::MultiRename,
    ] {
        core.palette_close(Some(action));
        act(&mut core, Action::CommandPalette);
    }
    let names = |core: &Core| -> Vec<Action> {
        let v = view(core);
        v.recent
            .iter()
            .map(|&i| v.lines[i as usize].action)
            .collect()
    };
    let last = [
        Action::MultiRename,
        Action::MarkAll,
        Action::CopyPath,
        Action::ToggleHidden,
        Action::SwapPanes,
    ];
    assert_eq!(names(&core), last);
    let mut settings = core.settings();
    assert_eq!(settings.palette_recent[..2], ["multiRename", "markAll"]);
    // read again, what it does not know (another version's) or would not list left out
    settings.palette_recent.insert(0, "zzz".into());
    settings.palette_recent.insert(1, "commandPalette".into());
    let mut again = Core::new(settings, r"C:\Users\moi".into(), Env::plain());
    act(&mut again, Action::CommandPalette);
    assert_eq!(names(&again), last);
}

#[test]
fn closed_already_it_keeps_nothing() {
    let mut core = opened();
    core.palette_close(None);
    core.palette_close(Some(Action::Refresh));
    assert!(core.settings().palette_recent.is_empty());
}
