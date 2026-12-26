//! A server typed alone (`\\nas`) and Windows' own `\\wsl.localhost`: a root whose folders are
//! the shares, or the Linux distributions, which nothing is written among.

use std::path::PathBuf;

use super::tests::{Feed, dir, names, tab_view, under_cursor};
use super::*;
use crate::keymap::Action;
use crate::listing::ListError;
use crate::settings::Settings;

/// A state on `server`, its shares listed.
fn on(server: &str, shares: &[&str]) -> Core {
    let mut core = Core::new(
        Settings::default(),
        PathBuf::from(r"D:\Projets"),
        Env::plain(),
    );
    let _ = core.start();
    let tab = tab_view(&core).id;
    let mut feed = Feed::of(&core.navigate(tab, server));
    assert_eq!(feed.job.dir, PathBuf::from(server));
    feed.batch(&mut core, shares.iter().map(|s| dir(s)).collect(), true);
    core
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

#[test]
fn a_server_lists_its_shares_as_a_root() {
    let core = on(r"\\nas", &["photos", "travail"]);
    let v = tab_view(&core);
    assert_eq!(v.path, r"\\nas");
    assert_eq!(v.drive, r"\\nas");
    assert_eq!(names(&core), ["photos", "travail"], "no `..`");
    assert!(!v.can_parent);
    assert_eq!(v.summary, "2 partages sur nas");
    assert_eq!(
        on(r"\\nas", &["x"]).snapshot().panes[0].tab.summary,
        "1 partage sur nas"
    );
}

#[test]
fn wsl_lists_its_distributions() {
    for server in [r"\\wsl.localhost", r"\\wsl$"] {
        let v = tab_view(&on(server, &["Ubuntu", "Debian"]));
        assert_eq!(v.summary, "2 distributions Linux");
    }
}

#[test]
fn the_size_column_says_what_they_are() {
    let size = |core: &Core| {
        let v = tab_view(core);
        core.rows(v.id, v.generation, 0, 1).unwrap().rows[0]
            .2
            .clone()
    };
    assert_eq!(size(&on(r"\\nas", &["photos"])), "<PARTAGE>");
    assert_eq!(size(&on(r"\\wsl.localhost", &["Ubuntu"])), "<LINUX>");
}

#[test]
fn enter_opens_a_share_and_up_comes_back_on_it() {
    let mut core = on(r"\\nas", &["photos", "travail"]);
    core.act(Action::Down, 10, 1);
    let mut feed = Feed::of(&core.act(Action::Open, 10, 1));
    assert_eq!(feed.job.dir, PathBuf::from(r"\\nas\travail"));
    feed.batch(&mut core, vec![dir("a")], true);
    assert!(tab_view(&core).can_parent, "the arrow goes to the server");
    let mut feed = Feed::of(&core.act(Action::Parent, 10, 1));
    assert_eq!(feed.job.dir, PathBuf::from(r"\\nas"));
    feed.batch(&mut core, vec![dir("photos"), dir("travail")], true);
    assert_eq!(under_cursor(&core), "travail");
    // the server is a root: nothing above
    assert!(core.act(Action::Parent, 10, 1).list.is_empty());
}

#[test]
fn nothing_is_written_among_the_shares() {
    for action in [
        Action::CopyToOther,
        Action::MoveToOther,
        Action::NewFolder,
        Action::NewFile,
        Action::Delete,
        Action::DeletePermanent,
        Action::Duplicate,
        Action::RenameInPlace,
        Action::Compress,
        Action::ClipCopy,
        Action::ClipCut,
        Action::ClipPaste,
    ] {
        let mut core = on(r"\\nas", &["photos"]);
        let fx = core.act(action, 10, 1);
        assert!(fx.clip.is_empty(), "{action:?}");
        assert!(core.snapshot().dialog.is_none(), "{action:?}");
        assert!(tab_view(&core).rename.is_none(), "{action:?}");
        assert_eq!(
            alert(&core).as_deref(),
            Some(
                "Un partage ne se crée ni ne se supprime depuis Hold : ouvrez-le pour en gérer le contenu."
            ),
            "{action:?}"
        );
    }
    let mut core = on(r"\\wsl.localhost", &["Ubuntu"]);
    core.act(Action::Delete, 10, 1);
    assert_eq!(
        alert(&core).as_deref(),
        Some(
            "Une distribution Linux ne se crée ni ne se supprime depuis Hold : ouvrez-la pour en gérer le contenu."
        )
    );
}

#[test]
fn no_menu_of_windows_opens_among_the_shares() {
    let mut core = on(r"\\nas", &["photos"]);
    assert!(core.act(Action::ContextMenu, 10, 1).menus.is_empty());
    assert!(core.act(Action::Properties, 10, 1).properties.is_empty());
}

#[test]
fn a_server_that_keeps_its_list_says_what_to_type() {
    let mut core = on(r"\\nas", &["photos"]);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, r"\\coffre"));
    feed.fail(&mut core, ListError::AccessDenied);
    assert_eq!(
        alert(&core).as_deref(),
        Some(r"coffre ne donne pas la liste de ses partages : tapez \\coffre\partage.")
    );
    let feed = Feed::of(&core.navigate(tab, r"\\eteint"));
    feed.fail(&mut core, ListError::ServerSilent);
    assert_eq!(alert(&core).as_deref(), Some(r"\\eteint ne répond pas."));
}

/// Decision 72: no measure on a server (its shares, or the Linux distributions), with the
/// measure's own words.
#[test]
fn no_measure_among_the_shares_nor_the_distributions() {
    for (server, folder) in [(r"\\nas", "photos"), (r"\\wsl.localhost", "Ubuntu")] {
        let mut core = on(server, &[folder]);
        let fx = core.disk_usage_toggle();
        assert!(fx.disk_usage.is_none(), "{server}");
        assert!(core.snapshot().disk_usage.is_none());
        assert_eq!(alert(&core).as_deref(), Some(NO_DISK_USAGE), "{server}");
    }
}
