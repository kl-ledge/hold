//! Lot 6, PR 3: the settings of Général, Volets et onglets and Ligne de commande, as the
//! state applies them; Ctrl , and Ctrl Alt T; the theme the windows wear.

use std::path::PathBuf;

use super::settings::{NotDefault, SettingsSection};
use super::tab::Tab;
use super::tests::{dir, file, listed, tab_view};
use super::*;
use crate::keymap::Action;
use crate::look::{AccentWorn, BerthAccent, BerthLook, BerthTheme, Worn};
use crate::open_request::OpenRequest;
use crate::settings::{
    Accent, NewTabAt, NewTabPath, NewTabSort, NewTabSortBy, Shell, StartupPanes, StartupTabs,
    Terminal, TerminalHost, ThemeChoice, UiScale,
};
use crate::sort::{SortDir, SortKey};

/// Two tabs on `D:\a` and `D:\b`, the first active, both listed.
fn two_tabs() -> Core {
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: ["D:\\a", "D:\\b"]
                    .iter()
                    .map(|p| TabSession {
                        path: (*p).into(),
                        sort: SortSpec {
                            key: SortKey::Size,
                            dir: SortDir::Desc,
                        },
                        view: View::Icons,
                        locked: false,
                        group_by: Default::default(),
                    })
                    .collect(),
                active: 0,
            }],
            ..Session::default()
        },
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    core.start();
    core
}

fn scale(percent: u16) -> UiScale {
    UiScale::new(percent).unwrap()
}

fn tabs(core: &Core) -> Vec<String> {
    core.panes[0]
        .tabs
        .iter()
        .map(|t| t.path().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn every_new_setting_applies_and_undoes() {
    let changes = [
        SettingChange::Theme(ThemeChoice::Dark),
        SettingChange::Accent(Some(Accent::Lavender)),
        SettingChange::StartupTabs(StartupTabs::Home),
        SettingChange::StartupPanes(StartupPanes::Two),
        SettingChange::UiScale(scale(150)),
        SettingChange::NewTabView(View::Icons),
        SettingChange::NewTabSort(NewTabSort {
            by: NewTabSortBy::Modified,
            desc: true,
        }),
        SettingChange::NewTabPath(NewTabPath::Home),
        SettingChange::NewTabAt(NewTabAt::End),
        SettingChange::CommandLine(false),
        SettingChange::Terminal(Some(Terminal {
            host: TerminalHost::Console,
            shell: Shell::Wsl,
            distro: Some("Ubuntu".into()),
        })),
    ];
    for change in changes {
        let mut core = listed(r"D:\x", vec![]);
        let before = core.settings();
        core.apply_setting(change.clone());
        let after = core.settings();
        assert_ne!(after, before, "{change:?} changes the settings");
        let json = serde_json::to_value(&change).unwrap();
        let view = serde_json::to_value(core.snapshot().settings.values).unwrap();
        let written = serde_json::to_value(&after).unwrap();
        assert_eq!(
            view.as_object()
                .unwrap()
                .keys()
                .filter(|k| written.get(*k).is_none())
                .count(),
            1,
            "values mirror settings.json, but for the history's count"
        );
        assert!(json.get("key").is_some() && json.get("value").is_some());
        core.undo_setting();
        assert_eq!(core.settings(), before, "{change:?} undone");
    }
}

#[test]
fn effacer_empties_the_history_and_annuler_gives_it_back() {
    let mut core = listed(r"D:\x", vec![]);
    core.command_history = vec!["dir".into(), "git status".into()];
    assert_eq!(core.snapshot().settings.values.command_history, 2);
    core.apply_setting(SettingChange::CommandHistory(Vec::new()));
    assert!(core.settings().command_history.is_empty());
    core.undo_setting();
    assert_eq!(core.settings().command_history, ["dir", "git status"]);
}

#[test]
fn startup_one_pane_home() {
    let mut settings = Settings::default();
    settings.session.panes = two_tabs().settings().session.panes;
    settings.session.split = true;
    settings.prefs.startup.tabs = StartupTabs::Home;
    settings.prefs.startup.panes = StartupPanes::One;
    settings.prefs.panes.new_tab_view = View::Icons;
    let core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    assert!(!core.split);
    assert_eq!(core.panes.len(), 1);
    assert_eq!(tabs(&core), [r"C:\Users\moi"]);
    assert_eq!(
        core.panes[0].tabs[0].view,
        View::Icons,
        "the view of a new tab"
    );
}

#[test]
fn startup_two_panes_and_the_tabs_of_last_time() {
    let mut settings = two_tabs().settings();
    settings.prefs.startup.panes = StartupPanes::Two;
    let core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    assert!(core.split);
    assert_eq!(tabs(&core), [r"D:\a", r"D:\b"]);
    assert_eq!(core.panes.len(), 2, "the second on the first one's folder");
}

#[test]
fn ctrl_t_on_the_same_folder_copies_the_tab_whatever_the_settings() {
    let mut core = two_tabs();
    core.apply_setting(SettingChange::NewTabView(View::Details));
    core.act(Action::TabNew, 10, 1);
    assert_eq!(tabs(&core), [r"D:\a", r"D:\a", r"D:\b"]);
    let new = &core.panes[0].tabs[1];
    assert_eq!(new.view, View::Icons, "a copy");
    assert_eq!(new.sort.key, SortKey::Size);
    assert_eq!(core.panes[0].active, 1);
}

#[test]
fn new_tab_at_end_on_home() {
    let mut core = two_tabs();
    core.apply_setting(SettingChange::NewTabPath(NewTabPath::Home));
    core.apply_setting(SettingChange::NewTabAt(NewTabAt::End));
    core.apply_setting(SettingChange::NewTabSort(NewTabSort {
        by: NewTabSortBy::Ext,
        desc: false,
    }));
    let fx = core.act(Action::TabNew, 10, 1);
    assert_eq!(tabs(&core), [r"D:\a", r"D:\b", r"C:\Users\moi"]);
    assert_eq!(core.panes[0].active, 2);
    let new = &core.panes[0].tabs[2];
    assert_eq!(new.view, View::Details);
    assert_eq!(new.sort.key, SortKey::Ext);
    assert_eq!(fx.list[0].dir, PathBuf::from(r"C:\Users\moi"));
}

#[test]
fn ctrl_up_opens_with_the_view_and_sort_of_a_new_tab() {
    let mut core = listed(r"D:\x", vec![dir("src"), file("a.txt", 1)]);
    core.apply_setting(SettingChange::NewTabView(View::Icons));
    core.apply_setting(SettingChange::NewTabAt(NewTabAt::End));
    core.act(Action::Down, 10, 1);
    core.act(Action::TabOpenUnderCursor, 10, 1);
    let new = &core.panes[0].tabs[1];
    assert_eq!(new.path(), PathBuf::from(r"D:\x\src"));
    assert_eq!(new.view, View::Icons);
}

/// The new tab a launch of `hold.exe` opened: where it is among the tabs, its view and sort.
/// The tabs of [`two_tabs`] are in Icons by size decreasing, a new tab in Details by
/// extension: what it wears is the new tab's, not copied from the active tab.
fn launched_with(request: impl Fn() -> OpenRequest, at: NewTabAt) -> (Vec<String>, usize, Tab) {
    let mut core = two_tabs();
    core.apply_setting(SettingChange::NewTabView(View::Details));
    core.apply_setting(SettingChange::NewTabSort(NewTabSort {
        by: NewTabSortBy::Ext,
        desc: false,
    }));
    core.apply_setting(SettingChange::NewTabAt(at));
    let fx = core.open_request(request());
    assert_eq!(fx.list[0].dir, PathBuf::from(r"E:\photos"));
    let active = core.panes[0].active;
    (tabs(&core), active, core.panes[0].tabs[active].clone())
}

fn wears_a_new_tabs_look(tab: &Tab) {
    assert_eq!(tab.view, View::Details);
    assert_eq!(tab.sort.key, SortKey::Ext);
    assert_eq!(tab.sort.dir, SortDir::Asc);
}

/// Spec lot 6, l. 119-120: « Position » and the view and sort of a new tab apply to
/// `hold.exe dossier`.
#[test]
fn hold_exe_folder_opens_where_position_says_as_a_new_tab() {
    let folder = || OpenRequest::Folder(r"e:\photos\".into());
    let (tabs, active, tab) = launched_with(folder, NewTabAt::AfterActive);
    assert_eq!(tabs, [r"D:\a", r"E:\photos", r"D:\b"]);
    assert_eq!(active, 1);
    wears_a_new_tabs_look(&tab);
    let (tabs, active, tab) = launched_with(folder, NewTabAt::End);
    assert_eq!(tabs, [r"D:\a", r"D:\b", r"E:\photos"]);
    assert_eq!(active, 2);
    wears_a_new_tabs_look(&tab);
}

/// The same for `hold.exe /select,chemin` (the lead's decision, 2026-12-24: « Position »
/// applies to /select too).
#[test]
fn hold_exe_select_opens_where_position_says_as_a_new_tab() {
    let select = || OpenRequest::Select(r"e:\photos\été.jpg".into());
    let (tabs, active, tab) = launched_with(select, NewTabAt::AfterActive);
    assert_eq!(tabs, [r"D:\a", r"E:\photos", r"D:\b"]);
    assert_eq!(active, 1);
    wears_a_new_tabs_look(&tab);
    let (tabs, active, tab) = launched_with(select, NewTabAt::End);
    assert_eq!(tabs, [r"D:\a", r"D:\b", r"E:\photos"]);
    assert_eq!(active, 2);
    wears_a_new_tabs_look(&tab);
}

/// `Ctrl =`, `Ctrl -` and `Ctrl 0` step « Taille de l'interface » as the setting would,
/// for Annuler too, and do nothing at a bound.
#[test]
fn the_interface_size_keys_step_within_their_bounds() {
    let mut core = two_tabs();
    let at = |core: &Core| core.snapshot().theme.ui_scale.percent();
    core.act(Action::UiScaleDown, 10, 1);
    assert_eq!(at(&core), 100, "100 % is the smallest");
    assert!(core.snapshot().settings.last.is_none(), "no change to undo");
    for want in [125, 150, 175, 200, 200] {
        core.act(Action::UiScaleUp, 10, 1);
        assert_eq!(at(&core), want);
    }
    core.act(Action::UiScaleDown, 10, 1);
    assert_eq!(at(&core), 175);
    core.act(Action::UiScaleReset, 10, 1);
    assert_eq!(at(&core), 100);
    core.undo_setting();
    assert_eq!(at(&core), 175, "Annuler puts the last step back");
    assert_eq!(
        core.settings().prefs.display.ui_scale,
        scale(175),
        "and it is saved"
    );
}

/// The Settings window's `Ctrl =` (`ui_scale_step`) steps from the state's own value: two
/// quick steps give two, and Annuler goes back one.
#[test]
fn the_settings_windows_size_steps_add_up_and_undo_one_at_a_time() {
    let mut core = two_tabs();
    let at = |core: &Core| core.snapshot().theme.ui_scale.percent();
    core.ui_scale_step(UiScaleStep::Up);
    core.ui_scale_step(UiScaleStep::Up);
    assert_eq!(at(&core), 150, "two steps, no snapshot between them");
    assert_eq!(core.settings().prefs.display.ui_scale, scale(150), "saved");
    let last = core.snapshot().settings.last.unwrap();
    assert_eq!(last.change, SettingChange::UiScale(scale(150)));
    assert!(last.undoable);
    core.undo_setting();
    assert_eq!(
        at(&core),
        125,
        "Annuler puts back the value before the last step"
    );
    assert!(core.snapshot().settings.last.unwrap().undone);
    core.ui_scale_step(UiScaleStep::Down);
    assert_eq!(at(&core), 100);
    core.undo_setting();
    assert_eq!(at(&core), 125);
    core.ui_scale_step(UiScaleStep::Up);
    core.ui_scale_step(UiScaleStep::Up);
    core.ui_scale_step(UiScaleStep::Reset);
    assert_eq!(at(&core), 100);
    core.undo_setting();
    assert_eq!(
        at(&core),
        175,
        "Annuler puts back the value before the reset"
    );
}

/// At a bound, or at 100 % for `Ctrl 0`, a step changes nothing and leaves Annuler as it was.
#[test]
fn a_settings_window_size_step_at_a_bound_changes_nothing() {
    let mut core = two_tabs();
    let at = |core: &Core| core.snapshot().theme.ui_scale.percent();
    core.ui_scale_step(UiScaleStep::Down);
    core.ui_scale_step(UiScaleStep::Reset);
    assert_eq!(at(&core), 100);
    assert!(core.snapshot().settings.last.is_none(), "no change to undo");
    core.apply_setting(SettingChange::UiScale(scale(200)));
    let last = core.snapshot().settings.last;
    core.ui_scale_step(UiScaleStep::Up);
    assert_eq!(at(&core), 200, "200 % is the biggest");
    assert_eq!(core.snapshot().settings.last, last, "the last change stays");
    core.undo_setting();
    assert_eq!(at(&core), 100, "Annuler still undoes the change before");
}

#[test]
fn a_size_step_is_written_up_down_or_reset() {
    for (json, step) in [
        ("\"up\"", UiScaleStep::Up),
        ("\"down\"", UiScaleStep::Down),
        ("\"reset\"", UiScaleStep::Reset),
    ] {
        assert_eq!(serde_json::from_str::<UiScaleStep>(json).unwrap(), step);
    }
}

#[test]
fn ctrl_comma_opens_the_settings_window() {
    let mut core = listed(r"D:\x", vec![]);
    let fx = core.act(Action::Settings, 10, 1);
    assert!(fx.open_settings);
    core.settings_window_open(true);
    assert!(core.snapshot().settings.open);
    core.settings_window_open(false);
    assert!(!core.snapshot().settings.open);
}

#[test]
fn ctrl_alt_t_opens_the_terminal_in_the_pane_s_folder() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Terminal(Some(Terminal {
        host: TerminalHost::Console,
        shell: Shell::Cmd,
        distro: None,
    })));
    let fx = core.act(Action::OpenTerminal, 10, 1);
    let job = fx.terminal.unwrap();
    assert_eq!(job.dir, PathBuf::from(r"D:\x"));
    assert_eq!(job.terminal.shell, Shell::Cmd);
    assert_eq!(job.tab, core.panes[0].tabs[0].id);
    assert!(!job.fell_back, "not found yet: as chosen");
}

/// Windows Terminal and PowerShell 7 chosen in Ligne de commande.
fn choose_windows_terminal(core: &mut Core) {
    core.apply_setting(SettingChange::Terminal(Some(Terminal {
        host: TerminalHost::Wt,
        shell: Shell::Pwsh,
        distro: None,
    })));
}

#[test]
fn none_chosen_opens_the_default_there_without_alert() {
    let mut core = listed(r"D:\x", vec![]);
    core.set_terminals(crate::terminal::Installed {
        wt: false,
        pwsh: true,
        distros: vec![],
    });
    let job = core.act(Action::OpenTerminal, 10, 1).terminal.unwrap();
    assert_eq!(
        (job.terminal.host, job.terminal.shell, job.fell_back),
        (TerminalHost::Console, Shell::Pwsh, false)
    );
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn ctrl_alt_t_opens_the_default_there_when_the_choice_is_not() {
    let mut core = listed(r"D:\x", vec![]);
    choose_windows_terminal(&mut core);
    core.set_terminals(crate::terminal::Installed {
        wt: false,
        pwsh: true,
        distros: vec![],
    });
    assert!(core.snapshot().settings.terminals.is_some());
    let job = core.act(Action::OpenTerminal, 10, 1).terminal.unwrap();
    assert_eq!(job.terminal.host, TerminalHost::Console);
    assert_eq!(job.terminal.shell, Shell::Pwsh);
    assert!(job.fell_back);
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Terminal Windows est introuvable : PowerShell 7 s'ouvre dans la console Windows. \
         Paramètres › Ligne de commande pour choisir."
    );
    // once a session
    core.act(Action::Down, 10, 1);
    let again = core.act(Action::OpenTerminal, 10, 1).terminal.unwrap();
    assert!(again.fell_back);
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn the_shell_alone_gone_is_named() {
    let mut core = listed(r"D:\x", vec![]);
    choose_windows_terminal(&mut core);
    core.set_terminals(crate::terminal::Installed {
        wt: true,
        pwsh: false,
        distros: vec![],
    });
    core.act(Action::OpenTerminal, 10, 1);
    // (design-ux, spec 44ce2e9: waits for the owner's word with the one below)
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "PowerShell 7 est introuvable : Windows PowerShell s'ouvre dans Terminal Windows. \
         Paramètres › Ligne de commande pour choisir."
    );
}

#[test]
fn the_host_and_the_shell_both_gone_are_both_named() {
    let mut core = listed(r"D:\x", vec![]);
    choose_windows_terminal(&mut core);
    core.set_terminals(crate::terminal::Installed::default());
    core.act(Action::OpenTerminal, 10, 1);
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "Terminal Windows et PowerShell 7 sont introuvables : Windows PowerShell s'ouvre dans \
         la console Windows. Paramètres › Ligne de commande pour choisir."
    );
}

#[test]
fn the_settings_window_opened_finds_the_terminals_again() {
    let mut core = listed(r"D:\x", vec![]);
    assert!(core.settings_window_open(true).find_terminals);
    assert!(!core.settings_window_open(false).find_terminals);
}

#[test]
fn the_settings_window_s_place_is_kept() {
    let mut core = listed(r"D:\x", vec![]);
    let place = WindowPlace {
        x: 320,
        y: 140,
        width: 1280,
        height: 800,
        maximized: false,
    };
    core.set_settings_window(place);
    assert_eq!(core.settings().settings_window, Some(place));
    let again = Core::new(core.settings(), PathBuf::from(r"C:\"), Env::plain());
    assert_eq!(again.settings().settings_window, Some(place));
}

#[test]
fn the_theme_follows_berth_and_hold_s_own_choice() {
    let mut core = listed(r"D:\x", vec![]);
    assert_eq!(core.snapshot().theme.theme, Worn::Auto);
    assert_eq!(core.snapshot().settings.berth, None);
    core.set_look(
        Some(BerthLook {
            theme: BerthTheme::Dark,
            accent: BerthAccent::Windows,
            custom: None,
        }),
        Some(("#005a9e".into(), "#99ebff".into())),
    );
    let s = core.snapshot();
    assert_eq!(s.theme.theme, Worn::Dark);
    assert!(matches!(
        s.theme.accent,
        AccentWorn::Berth { windows: true, .. }
    ));
    assert_eq!(s.settings.berth, Some(BerthAccent::Windows));
    core.apply_setting(SettingChange::Theme(ThemeChoice::Light));
    core.apply_setting(SettingChange::UiScale(scale(125)));
    let s = core.snapshot();
    assert_eq!(s.theme.theme, Worn::Light);
    assert_eq!(
        s.theme.accent,
        AccentWorn::Hold {
            name: Accent::Coral
        }
    );
    assert_eq!(s.theme.ui_scale, scale(125));
}

#[test]
fn a_file_read_again_applies_the_new_settings_it_changed() {
    let mut core = listed(r"D:\x", vec![]);
    let before = core.settings();
    core.apply_setting(SettingChange::UiScale(scale(150)));
    let mut read = before.clone();
    read.prefs.theme = ThemeChoice::Dark;
    core.reload_settings(Some(before), read, Vec::new());
    assert_eq!(core.prefs.theme, ThemeChoice::Dark, "the file's");
    assert_eq!(
        core.prefs.display.ui_scale,
        scale(150),
        "the window's, kept"
    );
    assert!(core.snapshot().settings.last.unwrap().undoable);
}

#[test]
fn a_typo_in_a_new_setting_is_a_note_not_a_lost_file() {
    let bytes = br#"{ "version": 2, "theme": "sepia", "panes": { "newTabAt": "first", "newTabPath": "home" } }"#;
    let read = crate::settings::read(bytes).unwrap();
    assert_eq!(read.settings.prefs.theme, ThemeChoice::Berth);
    assert_eq!(read.settings.prefs.panes.new_tab_at, NewTabAt::AfterActive);
    assert_eq!(
        read.settings.prefs.panes.new_tab_path,
        NewTabPath::Home,
        "kept"
    );
    assert!(
        read.notes.iter().any(|n| n.starts_with("theme:")),
        "{:?}",
        read.notes
    );
    assert!(read.notes.iter().any(|n| n.starts_with("panes.newTabAt:")));
}

/// A value the Settings window shows as the default does not count as changed (m1 of the
/// PR 3 review), as Rétablir's list does (`facts.ts`): « Comme Windows » without Berth,
/// Corail when Berth is not followed, the terminal shown by default.
#[test]
fn a_value_shown_as_the_default_is_not_counted_changed() {
    use crate::settings::{Shell, Terminal, TerminalHost};
    use crate::terminal::Installed;
    let mut core = listed(r"D:\x", vec![]);
    let counts = |core: &mut Core| {
        let s = core.snapshot().settings.not_default;
        (s.general, s.command_line)
    };
    // no Berth: « Comme Windows » and Corail are what the defaults show
    core.apply_setting(SettingChange::Theme(ThemeChoice::System));
    core.apply_setting(SettingChange::Accent(Some(Accent::Coral)));
    assert_eq!(counts(&mut core), (0, 0));
    // the terminals unknown: the console and Windows PowerShell, as the view
    let terminal = |host, shell| Terminal {
        host,
        shell,
        distro: None,
    };
    core.apply_setting(SettingChange::Terminal(Some(terminal(
        TerminalHost::Console,
        Shell::Powershell,
    ))));
    assert_eq!(counts(&mut core), (0, 0));
    core.set_terminals(Installed {
        wt: true,
        pwsh: true,
        ..Installed::default()
    });
    assert_eq!(
        counts(&mut core),
        (0, 1),
        "the default is Terminal and pwsh now"
    );
    core.apply_setting(SettingChange::Terminal(Some(terminal(
        TerminalHost::Wt,
        Shell::Pwsh,
    ))));
    assert_eq!(counts(&mut core), (0, 0));
    // Berth there: « Comme Windows » is a choice; under « Comme Berth », Corail is too
    core.set_look(
        Some(BerthLook {
            theme: BerthTheme::Dark,
            accent: BerthAccent::Sage,
            custom: None,
        }),
        None,
    );
    assert_eq!(counts(&mut core), (1, 0), "Comme Windows, Berth there");
    core.apply_setting(SettingChange::Theme(ThemeChoice::Berth));
    assert_eq!(counts(&mut core), (1, 0), "Corail, Berth followed");
    core.apply_setting(SettingChange::Accent(None));
    assert_eq!(counts(&mut core), (0, 0));
}

#[test]
fn a_section_reset_is_one_change_annuler_undoes() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Theme(ThemeChoice::Dark));
    core.apply_setting(SettingChange::Accent(Some(Accent::Sage)));
    core.apply_setting(SettingChange::NewTabAt(NewTabAt::End));
    let s = core.snapshot().settings;
    assert_eq!(
        (
            s.not_default.general,
            s.not_default.panes,
            s.not_default.display
        ),
        (2, 1, 0)
    );
    core.apply_setting(SettingChange::Reset(SettingsSection::General));
    assert_eq!(core.prefs.theme, ThemeChoice::Berth);
    assert_eq!(core.prefs.accent, None);
    assert_eq!(
        core.prefs.panes.new_tab_at,
        NewTabAt::End,
        "another section's kept"
    );
    let s = core.snapshot().settings;
    assert_eq!(s.not_default.general, 0);
    let last = s.last.unwrap();
    assert_eq!(
        serde_json::to_value(&last.change).unwrap(),
        serde_json::json!({ "key": "reset", "value": "general" })
    );
    core.undo_setting();
    assert_eq!(core.prefs.theme, ThemeChoice::Dark);
    assert_eq!(core.prefs.accent, Some(Accent::Sage));
    assert_eq!(core.snapshot().settings.not_default.general, 2);
}

#[test]
fn a_reset_s_annuler_goes_when_the_file_changes_one_of_its_settings() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Theme(ThemeChoice::Dark));
    let before = core.settings();
    core.apply_setting(SettingChange::Reset(SettingsSection::General));
    let mut read = core.settings();
    read.prefs.theme = ThemeChoice::Light;
    core.reload_settings(Some(before), read, Vec::new());
    assert!(!core.snapshot().settings.last.unwrap().undoable);
    core.undo_setting();
    assert_eq!(core.prefs.theme, ThemeChoice::Light, "the hand edit kept");
}

#[test]
fn every_section_resets_to_settings_defaults() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::ShowHidden(true));
    core.apply_setting(SettingChange::UiScale(scale(125)));
    core.apply_setting(SettingChange::FunctionBar(false));
    core.apply_setting(SettingChange::Letters(crate::settings::Letters::QuickJump));
    core.apply_setting(SettingChange::CommandLine(false));
    choose_windows_terminal(&mut core);
    for section in [
        SettingsSection::General,
        SettingsSection::Display,
        SettingsSection::Panes,
        SettingsSection::CommandLine,
    ] {
        core.apply_setting(SettingChange::Reset(section));
    }
    let d = Settings::default();
    let now = core.settings();
    assert_eq!(now.prefs, d.prefs);
    assert_eq!(
        (now.show_hidden, now.function_bar, now.letters),
        (d.show_hidden, d.function_bar, d.letters)
    );
    assert_eq!(core.snapshot().settings.not_default, NotDefault::default());
    // a reset with nothing to reset is one too: Annuler puts nothing back
    core.apply_setting(SettingChange::Reset(SettingsSection::Panes));
    core.undo_setting();
    assert_eq!(core.settings(), now);
}

#[test]
fn annuler_says_the_value_put_back_without_its_button() {
    let mut core = listed(r"D:\x", vec![]);
    core.apply_setting(SettingChange::Theme(ThemeChoice::Dark));
    core.apply_setting(SettingChange::Theme(ThemeChoice::Light));
    let seq = core.snapshot().settings.last.unwrap().seq;
    core.undo_setting();
    let last = core.snapshot().settings.last.unwrap();
    assert_eq!(last.change, SettingChange::Theme(ThemeChoice::Dark));
    assert_eq!(
        (last.seq, last.undoable, last.undone),
        (seq + 1, false, true)
    );
    // a reset undone says the section
    core.apply_setting(SettingChange::Reset(SettingsSection::General));
    core.undo_setting();
    let last = core.snapshot().settings.last.unwrap();
    assert_eq!(last.change, SettingChange::Reset(SettingsSection::General));
    assert!(last.undone);
    // a second Annuler changes nothing
    core.undo_setting();
    assert_eq!(core.snapshot().settings.last.unwrap(), last);
}

#[test]
fn the_defaults_are_sent_as_the_values_are() {
    let mut core = listed(r"D:\x", vec![]);
    // no remote kind offered: the Connexions section is not added to the sidebar's defaults
    core.env.offered = &[];
    let s = core.snapshot().settings;
    assert_eq!(s.defaults.prefs, Settings::default().prefs);
    assert_eq!(
        serde_json::to_value(&s.defaults).unwrap(),
        serde_json::to_value(&s.values).unwrap(),
        "a new state is at its defaults"
    );
}
