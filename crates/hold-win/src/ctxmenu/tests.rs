// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/ctxmenu.rs at 00303a5 (its tests), adapted for Hold.

//! The menu read as data on the menu thread, for files the test makes: no menu is ever
//! opened, and no command of it is run.

use super::*;
use hold_core::ctxmenu::extras_for;
use hold_core::state::View;
use std::time::Duration;

/// A folder of the test's own, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let b = std::env::temp_dir().join(format!("hold-menu-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        Scratch(b)
    }

    fn file(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, "Hold").unwrap();
        p
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `f` on the menu thread with its window and waits for its answer.
fn on_menu_thread<R: Send + 'static>(f: impl FnOnce(HWND) -> R + Send + 'static) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::sta::run_menu(move |owner| {
        let _ = tx.send((f(owner), std::thread::current().name().map(str::to_string)));
    });
    let (r, thread) = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("the menu thread answers");
    assert_eq!(
        thread.as_deref(),
        Some("hold-menu-sta"),
        "built off the window's thread"
    );
    r
}

/// The top level as words: `-` for a separator, `*` after Hold's rows.
fn words(items: &[ShellItem]) -> Vec<String> {
    items
        .iter()
        .map(|i| match () {
            _ if i.separator => "-".to_string(),
            _ if i.id >= EXTRA_BASE => format!("{}*", i.label),
            _ => i.label.clone(),
        })
        .collect()
}

fn verbs(items: &[ShellItem]) -> Vec<String> {
    items.iter().map(|i| i.verb.to_ascii_lowercase()).collect()
}

#[test]
fn menu_builds_for_txt_file_off_ui_thread() {
    let _menus = crate::ops::fileops::lock(&crate::sta::tests::MENU_TESTS);
    let scratch = Scratch::new("txt");
    let file = scratch.file("note.txt");
    let (built, after_release) = on_menu_thread(move |owner| {
        let (session, items) = build(
            owner,
            &ShellTarget::Items(vec![file]),
            false,
            &extras_for(MenuFor::File),
        )
        .unwrap();
        release(session);
        (
            items,
            invoke(owner, session, 1, (0, 0)).map_err(|e| e.to_string()),
        )
    });
    eprintln!("menu of note.txt: {:?}", words(&built));
    let w = words(&built);
    let at = w
        .iter()
        .position(|l| l == "Couper*")
        .expect("Hold's Couper is in");
    assert_eq!(
        w[at..at + 5],
        [
            "Couper*",
            "Copier*",
            "Renommer*",
            "Supprimer*",
            "Copier le chemin*"
        ],
        "Hold's block, in the mockup's order"
    );
    assert_eq!(w[at - 1], "-", "a block of its own");
    assert!(at >= 2, "below the first block of Windows' (Open…): {w:?}");
    let v = verbs(&built);
    for gone in [
        "cut",
        "copy",
        "paste",
        "delete",
        "rename",
        "link",
        "copyaspath",
    ] {
        assert!(
            !v.contains(&gone.to_string()),
            "Windows' {gone} is taken out: {v:?}"
        );
    }
    assert!(
        v.contains(&"open".to_string()),
        "Windows' Open stays: {v:?}"
    );
    assert!(
        v.contains(&"properties".to_string()),
        "Windows' Properties stays: {v:?}"
    );
    assert!(
        w.windows(2).all(|p| !(p[0] == "-" && p[1] == "-")),
        "no doubled separator: {w:?}"
    );
    assert_ne!(w.first().map(String::as_str), Some("-"));
    assert_ne!(w.last().map(String::as_str), Some("-"));
    assert_eq!(
        after_release,
        Err("menu session expired".to_string()),
        "released"
    );
}

#[test]
fn hold_rows_come_back_as_custom_and_the_background_has_its_view_menu() {
    let _menus = crate::ops::fileops::lock(&crate::sta::tests::MENU_TESTS);
    let scratch = Scratch::new("background");
    let dir = scratch.0.clone();
    let (items, chosen) = on_menu_thread(move |owner| {
        let extras = extras_for(MenuFor::Background {
            view: View::Icons,
            paste: hold_core::paste::PasteKind::Nothing,
        });
        let (session, items) = build(owner, &ShellTarget::Background(dir), false, &extras).unwrap();
        let refresh = items
            .iter()
            .find(|i| i.label == "Actualiser")
            .map(|i| i.id)
            .unwrap_or(0);
        // (a row of Hold's runs nothing: it only comes back)
        let chosen = invoke(owner, session, refresh, (0, 0)).map_err(|e| e.to_string());
        (items, chosen)
    });
    eprintln!("background menu: {:?}", words(&items));
    assert_eq!(chosen, Ok(MenuOutcome::Custom(HoldAction::Refresh.id())));
    let shown = &items[0];
    assert_eq!(shown.label, "Affichage", "at the top");
    let kids: Vec<(&str, bool)> = shown
        .children
        .iter()
        .map(|c| (c.label.as_str(), c.checked))
        .collect();
    assert_eq!(
        kids,
        [("Détails", false), ("Icônes", true)],
        "the view in use checked"
    );
    assert_eq!(items[1].label, "Actualiser");
    let paste = items
        .iter()
        .find(|i| i.label == "Coller" && i.id >= EXTRA_BASE)
        .expect("Hold's Coller");
    assert!(!paste.enabled, "greyed without files to paste");
    assert!(
        !verbs(&items).contains(&"paste".to_string()),
        "Windows' Paste is out"
    );
}

#[test]
fn slow_extension_deferred() {
    let _menus = crate::ops::fileops::lock(&crate::sta::tests::MENU_TESTS);
    let scratch = Scratch::new("defer");
    let file = scratch.file("note.txt");
    let (items, filled) = on_menu_thread(move |owner| {
        let (session, items) = build_deferring(
            owner,
            &ShellTarget::Items(vec![file]),
            &extras_for(MenuFor::File),
        )
        .unwrap();
        let filled = fill_deferred(session).unwrap();
        release(session);
        (items, filled)
    });
    let deferred: Vec<(&str, u8)> = items
        .iter()
        .filter_map(|i| i.deferred.map(|k| (i.label.as_str(), k)))
        .collect();
    eprintln!("left for later: {deferred:?}");
    assert!(deferred.len() <= MAX_DEFERRED);
    assert!(
        items
            .iter()
            .filter(|i| i.deferred.is_some())
            .all(|i| i.children.is_empty()),
        "left unfilled"
    );
    assert_eq!(filled.len(), deferred.len(), "each one filled after");
    assert!(
        filled.iter().all(|(_, rows)| !rows.is_empty()),
        "with rows: {filled:?}"
    );
    // Hold's rows are in a deferring build too
    assert!(words(&items).contains(&"Copier le chemin*".to_string()));
}

#[test]
fn the_shells_new_folder_is_ours_only_in_a_folders_own_menu() {
    let none: [PathBuf; 0] = [];
    assert!(new_folder_is_ours("NewFolder", &none, true));
    assert!(new_folder_is_ours("newfolder", &none, true));
    assert!(
        !new_folder_is_ours("NewFolder", &none, false),
        "a menu without Hold's rows: the shell's stays"
    );
    assert!(
        !new_folder_is_ours("NewFolder", &[PathBuf::from("C:/a")], true),
        "an item's menu has no New"
    );
    assert!(!new_folder_is_ours("NewLink", &none, true));
}

fn leaf(id: u32, verb: &str, enabled: bool) -> ShellItem {
    ShellItem {
        id,
        label: format!("row{id}"),
        hint: None,
        mnemonic: None,
        verb: verb.into(),
        enabled,
        checked: false,
        separator: false,
        children: Vec::new(),
        deferred: None,
    }
}

#[test]
fn query_flags_uses_async_verb_state_only_on_win11() {
    let win10 = query_flags(false, false, false);
    assert_eq!(win10 & CMF_ASYNCVERBSTATE, 0);
    assert_ne!(win10 & CMF_EXPLORE, 0);
    let win11 = query_flags(true, true, true);
    assert_ne!(win11 & CMF_ASYNCVERBSTATE, 0);
    assert_ne!(win11 & CMF_CANRENAME, 0);
    assert_ne!(win11 & CMF_EXTENDEDVERBS, 0);
}

#[test]
fn state_wait_only_for_unexplained_grey_rows() {
    assert!(!needs_state_wait(&[
        leaf(1, "paste", false),
        leaf(2, "open", true)
    ]));
    assert!(needs_state_wait(&[leaf(3, "", false)]));
    assert!(
        !needs_state_wait(&[leaf(EXTRA_BASE + 3, "", false)]),
        "Hold's greyed rows are no wait"
    );
    let mut items = vec![leaf(3, "", false)];
    apply_states(&mut items, &[leaf(3, "", true)]);
    assert!(items[0].enabled);
}

#[test]
fn rows_left_out_leave_no_doubled_separator() {
    // (an empty "Send to" is left out of the data: its two separators met, on CI's runner)
    let sep = || ShellItem {
        separator: true,
        ..leaf(0, "", false)
    };
    let mut items = vec![
        sep(),
        leaf(1, "open", true),
        sep(),
        sep(),
        leaf(2, "properties", true),
        sep(),
    ];
    trim_separators(&mut items);
    let shape: Vec<bool> = items.iter().map(|i| i.separator).collect();
    assert_eq!(shape, [false, true, false]);
}

#[test]
fn labels() {
    assert_eq!(
        parse_label("&Open\tCtrl+O"),
        ("Open".to_string(), Some("Ctrl+O".to_string()), Some('o'))
    );
    assert_eq!(
        parse_label("Save && Close"),
        ("Save & Close".to_string(), None, None)
    );
    assert_eq!(
        parse_label("Trailing&"),
        ("Trailing".to_string(), None, None)
    );
}

/// An archive's menu: the shell is not asked, and only Hold's rows are in it.
#[test]
fn a_menu_of_hold_s_rows_alone() {
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetMenuItemID};
    let ids = on_menu_thread(|_| {
        let menu = own_menu(&extras_for(MenuFor::Inside(1))).unwrap();
        // SAFETY: the live menu made just above, destroyed once.
        unsafe {
            let ids: Vec<u32> = (0..GetMenuItemCount(Some(menu)))
                .map(|i| GetMenuItemID(menu, i))
                .collect();
            let _ = DestroyMenu(menu);
            ids
        }
    });
    let row = |a: HoldAction| EXTRA_BASE + a.id();
    assert_eq!(
        ids,
        [
            row(HoldAction::Open),
            row(HoldAction::View),
            // (a separator)
            0,
            row(HoldAction::CopyToOther),
            row(HoldAction::CopyPath),
        ]
    );
}
