//! Alt F7's lists (lot 5, spec Partie 2): « Dans »'s choices, « Rechercher »'s past names.

use std::path::PathBuf;

use super::archive_tests::{act, entered};
use super::tests::{Feed, dir, file, listed, names, tab_view};
use super::*;
use crate::drive::{Drive, DriveKind};
use crate::keymap::Action;
use crate::search::{Advanced, ContentRule, Places};

fn drive(letter: char, label: &str, kind: DriveKind, no_media: bool) -> Drive {
    Drive {
        root: format!(r"{letter}:\").into(),
        letter,
        label: label.into(),
        kind,
        total: 0,
        free: 0,
        no_media,
        share: None,
    }
}

/// `D:\Projets` with folders and files, on the drives `C:` (Système), `D:` (no label), an empty
/// card reader `E:`, a USB stick `F:` and WSL.
fn home() -> Core {
    let mut core = listed(
        r"D:\Projets",
        vec![
            dir("2024"),
            dir("client"),
            file("a.txt", 1),
            file("b.txt", 2),
        ],
    );
    core.set_drives(vec![
        drive('C', "Système", DriveKind::Fixed, false),
        drive('D', "", DriveKind::Fixed, false),
        drive('E', "", DriveKind::Removable, true),
        drive('F', "", DriveKind::Removable, false),
        Drive::wsl(),
    ]);
    core
}

/// The cursor on the row named `name`.
fn on(core: &mut Core, name: &str) {
    let v = tab_view(core);
    let row = names(core).iter().position(|n| n == name).expect("a row");
    core.cursor_to(v.id, v.generation, row as u32);
}

fn mark(core: &mut Core, name: &str) {
    on(core, name);
    act(core, Action::MarkNoSize);
}

/// « Dans »'s list of the window Alt F7 opens: kind, text, label.
fn choices(core: &mut Core) -> Vec<(PlaceKind, String, Option<String>)> {
    act(core, Action::AdvancedSearch);
    let window = core.snapshot().advanced.expect("the window");
    core.advanced_cancel();
    window
        .places
        .into_iter()
        .map(|c| (c.kind, c.text, c.note))
        .collect()
}

fn choice(kind: PlaceKind, text: &str, note: Option<&str>) -> (PlaceKind, String, Option<String>) {
    (kind, text.to_string(), note.map(str::to_string))
}

/// The four lines every case of `home()` starts with.
fn indexed_and_drives() -> Vec<(PlaceKind, String, Option<String>)> {
    vec![
        choice(PlaceKind::Indexed, "Tous les lecteurs indexés", None),
        choice(PlaceKind::Drive, r"C:\", Some("Système")),
        choice(PlaceKind::Drive, r"D:\", Some("Disque local")),
        choice(PlaceKind::Drive, r"F:\", Some("Lecteur USB")),
    ]
}

/// Two panes shown, the keyboard in the right one, on `right` listed with `entries`.
fn right_on(core: &mut Core, right: &str, entries: Vec<Entry>) {
    act(core, Action::TwoPanes);
    if core.snapshot().active_pane == 0 {
        act(core, Action::OtherPane);
    }
    let id = tab_view(core).id;
    let fx = core.navigate(id, right);
    let job = fx
        .list
        .iter()
        .find(|j| j.tab == id)
        .expect("a listing")
        .clone();
    Feed::new(job).batch(core, entries, true);
}

#[test]
fn one_pane_lists_the_indexed_drives_the_ready_drives_and_the_folder_under_the_cursor() {
    let mut core = home();
    on(&mut core, "2024");
    let mut want = indexed_and_drives();
    want.push(choice(
        PlaceKind::Selection,
        r"D:\Projets\2024",
        Some("Sélection"),
    ));
    assert_eq!(choices(&mut core), want);
}

#[test]
fn a_file_under_the_cursor_or_the_parent_row_is_no_selection() {
    let mut core = home();
    on(&mut core, "a.txt");
    assert_eq!(choices(&mut core), indexed_and_drives());
    on(&mut core, "..");
    assert_eq!(choices(&mut core), indexed_and_drives());
}

#[test]
fn the_marked_folders_are_the_selection_their_files_left_out() {
    let mut core = home();
    mark(&mut core, "2024");
    mark(&mut core, "a.txt");
    mark(&mut core, "client");
    let mut want = indexed_and_drives();
    want.push(choice(
        PlaceKind::Selection,
        r"D:\Projets\2024 ; D:\Projets\client",
        Some("Sélection"),
    ));
    // (the cursor, on a file now, does not count: the marks do)
    assert_eq!(choices(&mut core), want);
}

#[test]
fn files_marked_alone_make_no_selection_even_on_a_folder() {
    let mut core = home();
    mark(&mut core, "a.txt");
    on(&mut core, "2024");
    assert_eq!(choices(&mut core), indexed_and_drives());
}

#[test]
fn two_panes_list_the_other_pane_s_folder_before_the_selection() {
    let mut core = home();
    right_on(&mut core, r"E:\x", vec![dir("y"), file("z.txt", 1)]);
    on(&mut core, "y");
    let mut want = indexed_and_drives();
    want.push(choice(
        PlaceKind::OtherPane,
        r"D:\Projets",
        Some("Autre volet"),
    ));
    want.push(choice(PlaceKind::Selection, r"E:\x\y", Some("Sélection")));
    assert_eq!(choices(&mut core), want);
    // one pane shown again: no other pane
    act(&mut core, Action::TwoPanes);
    let kinds: Vec<PlaceKind> = choices(&mut core).into_iter().map(|c| c.0).collect();
    assert!(!kinds.contains(&PlaceKind::OtherPane), "{kinds:?}");
}

#[test]
fn the_other_pane_s_results_give_the_folder_before_the_search() {
    let mut core = home();
    act(&mut core, Action::AdvancedSearch);
    let fx = core.advanced_start(Advanced::named(
        "*.pdf",
        Places::Folders(vec![PathBuf::from(r"D:\Projets")]),
    ));
    assert_eq!(fx.find.len(), 1, "the search started");
    right_on(&mut core, r"E:\x", vec![file("z.txt", 1)]);
    let other: Vec<_> = choices(&mut core)
        .into_iter()
        .filter(|c| c.0 == PlaceKind::OtherPane)
        .collect();
    assert_eq!(
        other,
        [choice(
            PlaceKind::OtherPane,
            r"D:\Projets",
            Some("Autre volet")
        )]
    );
}

#[test]
fn the_other_pane_in_an_archive_gives_the_archive_s_folder() {
    let mut core = entered();
    right_on(&mut core, r"D:\Projets", vec![dir("2024")]);
    let other: Vec<_> = choices(&mut core)
        .into_iter()
        .filter(|c| c.0 == PlaceKind::OtherPane)
        .collect();
    assert_eq!(
        other,
        [choice(
            PlaceKind::OtherPane,
            r"E:\arch",
            Some("Autre volet")
        )]
    );
}

#[test]
fn inside_an_archive_or_in_results_there_is_no_selection() {
    let mut core = entered();
    on(&mut core, "photos");
    let kinds: Vec<PlaceKind> = choices(&mut core).into_iter().map(|c| c.0).collect();
    assert!(!kinds.contains(&PlaceKind::Selection), "{kinds:?}");

    let mut core = home();
    act(&mut core, Action::AdvancedSearch);
    let fx = core.advanced_start(Advanced::named(
        "",
        Places::Folders(vec![PathBuf::from(r"D:\Projets")]),
    ));
    let tab = tab_view(&core).id;
    core.on_found(
        tab,
        fx.find[0].run,
        vec![(
            PathBuf::from(r"D:\Projets\2024"),
            Entry::new("2024", crate::entry::EntryKind::Dir, 0, 0, 0),
        )],
    );
    assert!(tab_view(&core).results.is_some());
    let kinds: Vec<PlaceKind> = choices(&mut core).into_iter().map(|c| c.0).collect();
    assert!(!kinds.contains(&PlaceKind::Selection), "{kinds:?}");
}

#[test]
fn the_list_follows_drives_coming_ready_while_the_window_is_open() {
    let mut core = home();
    act(&mut core, Action::AdvancedSearch);
    core.set_drives(vec![drive('E', "CLE", DriveKind::Removable, false)]);
    let drives: Vec<String> = core
        .snapshot()
        .advanced
        .unwrap()
        .places
        .into_iter()
        .filter(|c| c.kind == PlaceKind::Drive)
        .map(|c| c.text)
        .collect();
    assert_eq!(drives, [r"E:\"]);
}

#[test]
fn place_choices_serialize_in_camel_case() {
    let c = PlaceChoice {
        kind: PlaceKind::OtherPane,
        text: r"D:\Projets".into(),
        note: Some("Autre volet".into()),
    };
    assert_eq!(
        serde_json::to_value(&c).unwrap(),
        serde_json::json!({"kind": "otherPane", "text": "D:\\Projets", "note": "Autre volet"})
    );
}

// ---- « Rechercher »'s list ------------------------------------------------------------------

/// Alt F7, then « Rechercher » with the name `text` in `D:\Projets`.
fn search(core: &mut Core, text: &str) -> Effects {
    act(core, Action::AdvancedSearch);
    core.advanced_start(Advanced::named(
        text,
        Places::Folders(vec![PathBuf::from(r"D:\Projets")]),
    ))
}

fn names_listed(core: &mut Core) -> Vec<String> {
    act(core, Action::AdvancedSearch);
    let names = core.snapshot().advanced.expect("the window").names;
    core.advanced_cancel();
    names
}

#[test]
fn a_name_searched_for_joins_the_list_first() {
    let mut core = home();
    assert!(names_listed(&mut core).is_empty());
    assert_eq!(search(&mut core, "*.pdf").find.len(), 1);
    search(&mut core, "  facture  ");
    assert_eq!(names_listed(&mut core), ["facture", "*.pdf"]);
}

#[test]
fn a_search_refused_keeps_no_name() {
    let mut core = home();
    act(&mut core, Action::AdvancedSearch);
    // « Dans » empty
    let fx = core.advanced_start(Advanced::named("refus", Places::Folders(Vec::new())));
    assert!(fx.find.is_empty());
    // a regular expression refused
    let mut bad = Advanced::named("refus", Places::Folders(vec![PathBuf::from(r"D:\")]));
    bad.content = Some(ContentRule {
        text: "(".into(),
        case: false,
        whole_words: false,
        regex: true,
    });
    let fx = core.advanced_start(bad);
    assert!(fx.find.is_empty());
    let window = core.snapshot().advanced.expect("the window stays");
    assert!(window.names.is_empty(), "{:?}", window.names);
}

#[test]
fn a_name_in_another_case_replaces_the_older_one() {
    let mut core = home();
    search(&mut core, "Facture");
    search(&mut core, "devis");
    search(&mut core, "FACTURE");
    assert_eq!(names_listed(&mut core), ["FACTURE", "devis"]);
}

#[test]
fn an_empty_name_is_not_kept() {
    let mut core = home();
    search(&mut core, "a");
    assert_eq!(
        search(&mut core, "   ").find.len(),
        1,
        "all files are searched"
    );
    search(&mut core, "");
    assert_eq!(names_listed(&mut core), ["a"]);
}

#[test]
fn the_list_keeps_twenty_names_and_the_session_keeps_them() {
    let mut core = home();
    for i in 0..25 {
        search(&mut core, &format!("n{i}"));
    }
    let listed = names_listed(&mut core);
    assert_eq!(listed.len(), 20);
    assert_eq!(listed[0], "n24");
    assert_eq!(listed[19], "n5");
    let settings = core.settings();
    assert_eq!(settings.advanced_names, listed);
    let mut again = Core::new(settings, PathBuf::from(r"D:\Projets"), Env::plain());
    assert_eq!(names_listed(&mut again), listed);
}

#[test]
fn effacer_s_folder_is_the_active_pane_s_before_the_search_in_results() {
    let mut core = home();
    act(&mut core, Action::AdvancedSearch);
    let window = core.snapshot().advanced.expect("the window");
    assert_eq!(window.home, PathBuf::from(r"D:\Projets"));
    // a search elsewhere, from D:\Projets: Alt F7 in its results tab
    let fx = core.advanced_start(Advanced::named(
        "",
        Places::Folders(vec![PathBuf::from(r"E:\Archives")]),
    ));
    let tab = tab_view(&core).id;
    core.on_found(
        tab,
        fx.find[0].run,
        vec![(
            PathBuf::from(r"E:\Archives\x.txt"),
            Entry::new("x.txt", crate::entry::EntryKind::File, 1, 0, 0),
        )],
    );
    assert!(tab_view(&core).results.is_some());
    act(&mut core, Action::AdvancedSearch);
    let window = core.snapshot().advanced.expect("the window");
    assert!(window.filled);
    // never `<résultats N>`, nor the folder searched
    assert_eq!(window.home, PathBuf::from(r"D:\Projets"));
}
