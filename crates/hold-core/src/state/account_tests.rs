//! « Se connecter à nas »: a server that refuses the Windows account asks for another, and the
//! tab waits for it.

use std::path::PathBuf;

use super::tests::{Feed, dir, listed, names, tab_view};
use super::*;
use crate::archive::Password;
use crate::listing::ListError;
use crate::ops::view::{DialogKind, DialogView};

fn dialog(core: &Core) -> DialogView {
    core.snapshot().dialog.expect("a window")
}

/// A state on `D:\Projets` that asked for `address`, refused.
fn refused(address: &str) -> Core {
    let mut core = listed(r"D:\Projets", vec![dir("berth")]);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, address));
    feed.fail(&mut core, ListError::Account);
    core
}

fn submit(core: &mut Core, user: &str, password: &str) -> Effects {
    let shown = dialog(core).shown;
    core.account_submit(shown, user, Password::new(password), true)
}

#[test]
fn a_refusal_asks_for_an_account() {
    let core = refused(r"\\nas");
    let d = dialog(&core);
    assert_eq!(d.kind, DialogKind::Account);
    assert_eq!(d.title, "Se connecter à nas");
    assert_eq!(
        d.text,
        r"Le serveur refuse l'accès avec votre compte Windows. Indiquez un compte autorisé sur \\nas :"
    );
    let account = d.account.unwrap();
    assert_eq!((account.user.as_str(), account.remember), ("", true));
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Se connecter", "Annuler")
    );
    assert_eq!(tab_view(&core).alert, None);
}

#[test]
fn the_account_goes_to_the_share_asked_and_the_folder_is_read_again() {
    let mut core = refused(r"\\nas\photos\2026");
    let fx = submit(&mut core, r" NAS\moi ", "secret");
    let job = &fx.accounts[0];
    assert_eq!(job.address, PathBuf::from(r"\\nas\photos"));
    assert_eq!(
        (job.server.as_str(), job.user.as_str()),
        ("nas", r"NAS\moi")
    );
    assert!(job.remember);
    assert_eq!(dialog(&core).busy.as_deref(), Some("Connexion à nas…"));
    assert!(
        submit(&mut core, "autre", "x").accounts.is_empty(),
        "one at a time"
    );
    let mut feed = Feed::of(&core.on_account(job.ask, Ok(true)));
    assert_eq!(feed.job.dir, PathBuf::from(r"\\nas\photos\2026"));
    assert!(core.snapshot().dialog.is_none());
    feed.batch(&mut core, vec![dir("noël")], true);
    assert_eq!(names(&core), ["..", "noël"]);
}

#[test]
fn a_wrong_password_leaves_the_window_open() {
    let mut core = refused(r"\\nas");
    let ask = submit(&mut core, "moi", "faux").accounts[0].ask;
    assert!(
        core.on_account(ask, Err(ConnectError::Refused))
            .list
            .is_empty()
    );
    let d = dialog(&core);
    assert_eq!(d.refusal.as_deref(), Some("Identifiants refusés par nas."));
    assert_eq!(d.busy, None);
    assert_eq!(d.account.unwrap().user, "moi");
    let ask = submit(&mut core, "moi", "x").accounts[0].ask;
    core.on_account(ask, Err(ConnectError::OtherAccount));
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some(
            "Windows est déjà connecté à nas avec un autre compte (un lecteur réseau ou un autre programme). Hold ne ferme pas cet accès."
        )
    );
    assert!(submit(&mut core, "  ", "x").accounts.is_empty());
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some("Indiquez un utilisateur.")
    );
}

#[test]
fn an_account_without_access_to_the_share_is_told_apart() {
    let mut core = refused(r"\\nas\compta");
    let ask = submit(&mut core, "moi", "bon").accounts[0].ask;
    let feed = Feed::of(&core.on_account(ask, Ok(true)));
    feed.fail(&mut core, ListError::Account);
    assert_eq!(
        dialog(&core).refusal.as_deref(),
        Some(r"Ce compte n'a pas accès à \\nas\compta.")
    );
    assert_eq!(
        dialog(&core).account.unwrap().user,
        "moi",
        "the last one used"
    );
}

#[test]
fn cancel_leaves_the_tab_where_it_was() {
    let mut core = refused(r"\\nas");
    let shown = dialog(&core).shown;
    core.dialog_cancel(shown);
    assert!(core.snapshot().dialog.is_none());
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\Projets");
    assert_eq!(
        v.alert.map(|a| a.text()).as_deref(),
        Some(r"nas ne donne pas la liste de ses partages : tapez \\nas\partage.")
    );
    // an answer that comes after is nobody's
    assert!(core.on_account(shown, Ok(true)).list.is_empty());
}

#[test]
fn two_tabs_of_a_server_ask_once() {
    let mut core = refused(r"\\nas");
    core.act(crate::keymap::Action::TabNew, 10, 1);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, r"\\NAS\photos"));
    feed.fail(&mut core, ListError::Account);
    let ask = submit(&mut core, "moi", "bon").accounts[0].ask;
    let fx = core.on_account(ask, Ok(true));
    assert_eq!(fx.list.len(), 2, "both are read again");
}

#[test]
fn a_password_windows_did_not_keep_is_said() {
    let mut core = refused(r"\\nas");
    let ask = submit(&mut core, "moi", "bon").accounts[0].ask;
    core.on_account(ask, Ok(false));
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some("Connecté à nas, mais Windows n'a pas retenu le mot de passe.")
    );
}

#[test]
fn the_password_is_never_shown() {
    let mut core = refused(r"\\nas");
    let fx = submit(&mut core, "moi", "tres-secret");
    assert!(!format!("{:?}", fx.accounts[0]).contains("tres-secret"));
    let snapshot = serde_json::to_string(&core.snapshot()).unwrap();
    assert!(!snapshot.contains("tres-secret"));
}
