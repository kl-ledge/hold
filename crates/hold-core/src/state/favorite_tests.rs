//! The favourites: the star, « Ajouter le dossier courant », « Retirer des favoris », a
//! favourite chosen (in its pane, a locked tab giving a new tab, a folder gone giving the
//! alert), and the tree the snapshot carries.

use std::path::PathBuf;

use super::tests::{Feed, dir, tab_view};
use super::*;
use crate::favorites::{self, Favorite};
use crate::keymap::Action;
use crate::listing::ListError;
use crate::settings::Settings;

fn tree() -> Vec<Favorite> {
    vec![
        Favorite::group(
            "Projets",
            vec![
                Favorite::folder("berth", r"D:\Projets\berth"),
                Favorite::folder("hold", r"D:\Projets\hold"),
                Favorite::folder("ledge", r"D:\Projets\ledge"),
            ],
        ),
        Favorite {
            name: "Recette".into(),
            path: Some(r"\\nas\recette".into()),
            items: Some(vec![Favorite::folder("lot 2", r"X:\recette\lot-2")]),
            unfolded: false,
        },
        Favorite::folder("Applis", r"C:\Applis"),
        Favorite::folder("Documents", r"C:\Users\moi\Documents"),
    ]
}

/// A state on `path` with the favourites of [`tree`], listed (one folder, `src`).
fn on(path: &str) -> Core {
    let settings = Settings {
        favorites: favorites::written(&tree()),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(path), Env::plain());
    let fx = core.start();
    Feed::of(&fx).batch(&mut core, vec![dir("src")], true);
    core
}

/// The favourites the settings keep, read back.
fn saved(core: &Core) -> Vec<Favorite> {
    favorites::read(&core.settings().favorites).0
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

#[test]
fn the_star_is_full_on_a_favourite_at_any_level() {
    assert!(tab_view(&on(r"D:\Projets\berth")).favorite);
    assert!(tab_view(&on(r"d:\projets\HOLD")).favorite);
    assert!(tab_view(&on(r"\\nas\recette")).favorite);
    assert!(!tab_view(&on(r"D:\Projets")).favorite);
}

#[test]
fn add_puts_the_current_folder_last_named_by_its_last_segment_and_keeps_it() {
    let mut core = on(r"E:\Sauvegarde\2026-12");
    let tab = tab_view(&core).id;
    core.favorite_add(tab);
    assert!(tab_view(&core).favorite);
    let kept = saved(&core);
    assert_eq!(kept.len(), 5);
    assert_eq!(
        kept[4],
        Favorite::folder("2026-12", r"E:\Sauvegarde\2026-12")
    );
    let snapshot = core.snapshot();
    assert_eq!(snapshot.favorites[4].name, "2026-12");
    // a root is named by its drive
    let mut core = on(r"F:\");
    let tab = tab_view(&core).id;
    core.favorite_add(tab);
    assert_eq!(saved(&core)[4], Favorite::folder("F:", r"F:\"));
}

#[test]
fn remove_takes_the_current_folder_out_of_the_favourites() {
    let mut core = on(r"D:\Projets\hold");
    let tab = tab_view(&core).id;
    core.favorite_remove(tab);
    assert!(!tab_view(&core).favorite);
    let kept = saved(&core);
    let names: Vec<_> = kept[0]
        .items
        .as_ref()
        .unwrap()
        .iter()
        .map(|f| f.name.as_str())
        .collect();
    assert_eq!(names, ["berth", "ledge"]);
    // a row that is also a group stays, as a group
    let mut core = on(r"\\nas\recette");
    let tab = tab_view(&core).id;
    core.favorite_remove(tab);
    let kept = saved(&core);
    assert_eq!(kept[1].path, None);
    assert_eq!(kept[1].items.as_ref().unwrap().len(), 1);
}

#[test]
fn a_favourite_chosen_opens_in_the_menu_s_pane() {
    let mut core = on(r"D:\Projets");
    core.act(Action::TwoPanes, 20, 1);
    assert_eq!(core.snapshot().active_pane, 0);
    let right = core.snapshot().panes[1].tab.id;
    let fx = core.favorite_open(right, r"D:\Projets\hold");
    let s = core.snapshot();
    assert_eq!(s.active_pane, 1, "the menu's pane becomes the active one");
    assert_eq!(s.panes[1].tab.path, r"D:\Projets\hold");
    assert_eq!(s.panes[1].tab.id, right, "in its active tab");
    assert_eq!(s.panes[0].tab.path, r"D:\Projets");
    assert_eq!(Feed::of(&fx).job.dir, PathBuf::from(r"D:\Projets\hold"));
}

#[test]
fn a_favourite_chosen_in_a_locked_tab_opens_in_a_new_tab() {
    let mut core = on(r"D:\Projets");
    let tab = tab_view(&core).id;
    core.tab_lock(tab);
    core.favorite_open(tab, r"C:\Applis");
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_ne!(s.panes[0].tab.id, tab);
    assert_eq!(s.panes[0].tab.path, r"C:\Applis");
}

#[test]
fn a_favourite_gone_gives_the_alert() {
    let mut core = on(r"D:\Projets");
    let tab = tab_view(&core).id;
    let fx = core.favorite_open(tab, r"D:\Projets\ledge");
    Feed::of(&fx).fail(&mut core, ListError::NotFound);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"Ce dossier n'existe plus : D:\Projets\ledge")
    );
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    // a locked tab: the new tab goes, the alert in the tab it came from
    core.tab_lock(tab);
    let fx = core.favorite_open(tab, r"D:\Projets\ledge");
    Feed::of(&fx).fail(&mut core, ListError::NotFound);
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 1);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"Ce dossier n'existe plus : D:\Projets\ledge")
    );
}

#[test]
fn the_snapshot_carries_the_tree_with_letters_tips_drives_and_checks() {
    let mut core = on(r"D:\Projets\berth");
    core.act(Action::TwoPanes, 20, 1);
    let right = core.snapshot().panes[1].tab.id;
    core.favorite_open(right, r"C:\Applis");
    let favs = core.snapshot().favorites;
    let names: Vec<_> = favs.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Projets", "Recette", "Applis", "Documents"]);
    // a and r kept for « Ajouter » and « Retirer »
    let letters: Vec<_> = favs.iter().map(|f| f.accel).collect();
    assert_eq!(letters, [Some(0), Some(1), Some(3), Some(0)]);
    let projets = &favs[0];
    assert_eq!(projets.tip, "Projets : 3 favoris");
    assert_eq!(projets.path, None);
    assert_eq!(projets.drive, None);
    let items = projets.items.as_ref().unwrap();
    // a submenu keeps no letter
    let letters: Vec<_> = items.iter().map(|f| f.accel).collect();
    assert_eq!(letters, [Some(0), Some(0), Some(0)]);
    assert_eq!(items[0].tip, r"D:\Projets\berth");
    assert_eq!(items[0].path.as_deref(), Some(r"D:\Projets\berth"));
    assert_eq!(items[0].drive.as_deref(), Some("D:"));
    assert_eq!(items[0].panes, [0], "the left pane's folder");
    assert!(items[0].items.is_none());
    assert_eq!(favs[2].panes, [1], "the right pane's folder");
    assert!(favs[3].panes.is_empty());
    // a row both folder and group: its path for a tip, its submenu, no drive letter for a share
    let recette = &favs[1];
    assert_eq!(recette.tip, r"\\nas\recette");
    assert_eq!(recette.drive, None);
    assert_eq!(recette.items.as_ref().unwrap()[0].name, "lot 2");
    // one favourite in a group
    assert_eq!(
        crate::messages::favorites_tip("Recette", 1),
        "Recette : 1 favori"
    );
}

#[test]
fn ctrl_d_leaves_the_state_alone() {
    let mut core = on(r"D:\Projets");
    let before = core.snapshot();
    let fx = core.act(Action::Favorites, 20, 1);
    assert!(fx.is_empty());
    assert_eq!(core.snapshot(), before);
}
