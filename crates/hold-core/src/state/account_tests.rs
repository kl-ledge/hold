//! « Se connecter à nas »: a server that refuses the Windows account asks for another, and the
//! tab waits for it.

use std::path::PathBuf;

use super::tests::{Feed, dir, listed, names, tab_view};
use super::*;
use crate::archive::Password;
use crate::listing::ListError;
use crate::ops::view::{AccountConflict, DialogKind, DialogView};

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

/// Another program holds the other account (spec, « Un partage SMB sans connexion »): Hold
/// leaves it open and reads with it.
#[test]
fn another_program_s_account_is_used_as_it_is() {
    let mut core = refused(r"\\nas\photos");
    let ask = submit(&mut core, r"NAS\moi", "x").accounts[0].ask;
    let drive = Some("Z:".to_string());
    let conflict = AccountConflict::Other { drive };
    assert!(
        core.on_account(ask, Err(ConnectError::Conflict(conflict.clone())))
            .list
            .is_empty()
    );
    let d = dialog(&core);
    assert_eq!(
        d.text,
        "Windows est déjà connecté à nas avec un autre compte (lecteur Z: ou un autre programme). Hold ne ferme pas cet accès."
    );
    assert_eq!(
        (d.button.as_str(), d.cancel.as_str()),
        ("Ouvrir avec le compte déjà connecté", "Annuler")
    );
    assert_eq!((d.busy, d.refusal), (None, None));
    assert_eq!(d.account.unwrap().conflict, Some(conflict));
    // without a drive named
    let ask = submit(&mut core, r"NAS\moi", "x").accounts[0].ask;
    let none = AccountConflict::Other { drive: None };
    core.on_account(ask, Err(ConnectError::Conflict(none)));
    assert!(
        dialog(&core)
            .text
            .contains("(un lecteur réseau ou un autre programme)")
    );
    // a window replaced since: nothing
    let shown = dialog(&core).shown;
    assert!(
        core.account_conflict_accept(shown + 1, Password::new(""))
            .list
            .is_empty()
    );
    let fx = core.account_conflict_accept(shown, Password::new(""));
    assert!(fx.accounts.is_empty(), "nothing goes to Windows");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"\\nas\photos"));
    assert!(core.snapshot().dialog.is_none());
}

/// Hold holds the other account: its other tabs on that server go back to a local folder,
/// then the account typed is tried again (Hold's access closes first).
#[test]
fn hold_s_own_account_is_closed_and_the_account_tried_again() {
    // a tab on \\NAS\films, then another, refused on \\nas\photos
    let mut core = listed(r"D:\Projets", vec![dir("berth")]);
    let other = tab_view(&core).id;
    let mut feed = Feed::of(&core.navigate(other, r"\\NAS\films"));
    feed.batch(&mut core, vec![dir("2026")], true);
    core.act(crate::keymap::Action::TabNew, 10, 1);
    let tab = tab_view(&core).id;
    Feed::of(&core.navigate(tab, r"\\nas\photos")).fail(&mut core, ListError::Account);
    let ask = submit(&mut core, r"NAS\moi", "x").accounts[0].ask;
    let user = r"NAS\ancien".to_string();
    core.on_account(
        ask,
        Err(ConnectError::Conflict(AccountConflict::Hold { user })),
    );
    let d = dialog(&core);
    assert_eq!(d.text, r"Hold est déjà connecté à nas avec NAS\ancien.");
    assert_eq!(d.button, "Fermer cet accès et réessayer");
    let fx = core.account_conflict_accept(d.shown, Password::new("bon"));
    let job = &fx.accounts[0];
    assert_eq!(
        (job.server.as_str(), job.user.as_str()),
        ("nas", r"NAS\moi")
    );
    assert_eq!(job.password.expose(), "bon");
    assert_eq!(
        fx.list.len(),
        1,
        "the other tab goes back, the waiting one waits"
    );
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Projets"));
    let d = dialog(&core);
    assert_eq!(d.busy.as_deref(), Some("Connexion à nas…"));
    assert_eq!(d.account.unwrap().conflict, None);
}

/// « Connexion à nas… » in the pane: each step of the listing on the way to the server, the
/// account window, then nothing once the folder opens.
#[test]
fn the_pane_says_each_step_on_the_way_to_a_server() {
    use crate::archive::Place;
    use crate::listing::{STEP_ACCOUNT, STEP_PROBE};
    use crate::snapshot::ConnectingView;
    let mut core = listed(r"D:\Projets", vec![dir("berth")]);
    let tab = tab_view(&core).id;
    let feed = Feed::of(&core.navigate(tab, r"\\nas\photos\2026"));
    let generation = feed.job.generation;
    assert_eq!(tab_view(&core).connecting, None, "before the first step");
    assert!(!core.on_step(tab, generation + 1, STEP_PROBE), "late");
    assert!(core.on_step(tab, generation, STEP_PROBE));
    let connecting = |step: &str| ConnectingView {
        title: "Connexion à nas…".into(),
        target: r"\\nas\photos".into(),
        step: Some(step.into()),
        connection: None,
    };
    assert_eq!(tab_view(&core).connecting, Some(connecting(STEP_PROBE)));
    // the account window: Windows asks
    feed.fail(&mut core, ListError::Account);
    assert_eq!(tab_view(&core).connecting, Some(connecting(STEP_ACCOUNT)));
    let ask = submit(&mut core, r"NAS\moi", "bon").accounts[0].ask;
    let mut feed = Feed::of(&core.on_account(ask, Ok(true)));
    assert_eq!(tab_view(&core).connecting, None, "read again: no step yet");
    core.on_step(tab, feed.job.generation, STEP_PROBE);
    assert!(tab_view(&core).connecting.is_some());
    // the folder opens
    core.on_place(tab, feed.job.generation, Place::Disk);
    assert_eq!(tab_view(&core).connecting, None);
    feed.batch(&mut core, vec![dir("noël")], true);
    assert_eq!(tab_view(&core).connecting, None);
}

/// A copy into a share never opened, that refuses the session's account, asks for another
/// account, then starts again (spec, « Un partage SMB sans connexion »); Annuler drops it.
#[test]
fn a_copy_into_a_share_never_opened_asks_for_the_account() {
    use super::ops_tests::{copy_to, sample};
    use crate::ops::Outcome;
    let refused = |core: &mut Core| {
        // (on c.txt, not `..`)
        core.act(crate::keymap::Action::Last, 10, 1);
        let job = copy_to(core, r"\\nas\photos\2026");
        let outcome = Outcome {
            account: Some(PathBuf::from(r"\\nas\photos")),
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        };
        core.on_op_done(job.id, outcome);
    };
    let mut core = sample();
    refused(&mut core);
    let d = dialog(&core);
    assert_eq!(d.kind, DialogKind::Account);
    assert_eq!(d.title, "Se connecter à nas");
    assert_eq!(
        tab_view(&core).connecting,
        None,
        "the tab itself waits for nothing"
    );
    let ask = submit(&mut core, r"NAS\moi", "bon").accounts[0].ask;
    assert_eq!(
        (core.on_account(ask, Ok(true)).ops.len()),
        1,
        "the copy starts again"
    );
    assert!(core.snapshot().dialog.is_none());
    // Annuler: the copy does not start, without a word
    let mut core = sample();
    refused(&mut core);
    let fx = core.dialog_cancel(dialog(&core).shown);
    assert!(fx.ops.is_empty());
    assert!(core.snapshot().dialog.is_none());
    assert_eq!(tab_view(&core).alert, None);
}

/// The share refusing again once an account was taken is the copy's own failure, on its card:
/// the window does not come back for ever (review-qa, PR 3, finding 1).
#[test]
fn a_share_refusing_again_after_the_account_fails_the_copy_once() {
    use super::ops_tests::{copy_to, sample};
    use crate::ops::Outcome;
    let refusal = || Outcome {
        account: Some(PathBuf::from(r"\\nas\photos")),
        fatal: Some("Accès refusé.".into()),
        ..Outcome::default()
    };
    let mut core = sample();
    core.act(crate::keymap::Action::Last, 10, 1);
    let job = copy_to(&mut core, r"\\nas\photos\2026");
    core.on_op_done(job.id, refusal());
    let ask = submit(&mut core, r"NAS\moi", "bon").accounts[0].ask;
    let again = core.on_account(ask, Ok(true)).ops[0].id;
    let fx = core.on_op_done(again, refusal());
    assert!(core.snapshot().dialog.is_none(), "no window again");
    assert!(fx.ops.is_empty() && fx.accounts.is_empty());
    let card = &core.snapshot().ops.cards[0];
    assert_eq!(card.state, crate::ops::view::CardState::Errors, "{card:?}");
}

/// A cut pasted into a share never opened empties the clipboard once it is done, under the id
/// it started again with (review-qa, PR 3, finding 2).
#[test]
fn a_cut_held_for_the_account_still_empties_the_clipboard() {
    use crate::ops::{Done, Outcome};
    use crate::state::ClipJob;
    let mut core = listed(r"\\nas\photos\in", vec![]);
    let tab = tab_view(&core).id;
    let first = core.on_paste(tab, vec![(PathBuf::from(r"E:\photos\un.jpg"), false)], true);
    let first = first.ops[0].id;
    core.on_op_done(
        first,
        Outcome {
            account: Some(PathBuf::from(r"\\nas\photos")),
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        },
    );
    let ask = submit(&mut core, r"NAS\moi", "bon").accounts[0].ask;
    let again = core.on_account(ask, Ok(true)).ops[0].id;
    let done = core.on_op_done(
        again,
        Outcome {
            done: vec![Done::Moved {
                from: PathBuf::from(r"E:\photos\un.jpg"),
                to: PathBuf::from(r"\\nas\photos\in\un.jpg"),
            }],
            ..Outcome::default()
        },
    );
    assert_eq!(done.clip, [ClipJob::Clear]);
}

/// A state with a copy to `\\nas\films` under way, a tab on it, and the account window of
/// `\\nas\photos` in conflict with Hold's own access: the copy, and the tab on `\\NAS\films`.
fn conflict_while_copying() -> (Core, crate::ops::OpId, TabId) {
    use super::ops_tests::copy_to;
    let mut core = listed(
        r"D:\Projets",
        vec![dir("berth"), super::tests::file("a.txt", 1)],
    );
    core.act(crate::keymap::Action::Last, 10, 1);
    let copy = copy_to(&mut core, r"\\nas\films\").id;
    let other = tab_view(&core).id;
    let mut feed = Feed::of(&core.navigate(other, r"\\NAS\films"));
    feed.batch(&mut core, vec![dir("2026")], true);
    core.act(crate::keymap::Action::TabNew, 10, 1);
    let tab = tab_view(&core).id;
    Feed::of(&core.navigate(tab, r"\\nas\photos")).fail(&mut core, ListError::Account);
    let ask = submit(&mut core, r"NAS\moi", "x").accounts[0].ask;
    let user = r"NAS\ancien".to_string();
    core.on_account(
        ask,
        Err(ConnectError::Conflict(AccountConflict::Hold { user })),
    );
    (core, copy, other)
}

/// « Fermer cet accès et réessayer » while a copy with that server runs: nothing closes nor
/// moves until it is over, then Hold's access closes and the account is tried again (spec
/// l.133; design-ux and review-qa, PR 3, finding 3).
#[test]
fn hold_s_access_closes_once_its_copies_are_over() {
    let (mut core, copy, _) = conflict_while_copying();
    let d = dialog(&core);
    let fx = core.account_conflict_accept(d.shown, Password::new("bon"));
    assert!(fx.accounts.is_empty() && fx.list.is_empty());
    let d = dialog(&core);
    assert_eq!(d.refusal, None);
    assert_eq!(
        d.busy.as_deref(),
        Some("Fermeture de l'accès à nas après la copie en cours…")
    );
    // a second press, or an account typed meanwhile: nothing
    let again = core.account_conflict_accept(d.shown, Password::new("autre"));
    assert!(again.accounts.is_empty());
    let typed = core.account_submit(d.shown, "x", Password::new("y"), true);
    assert!(typed.accounts.is_empty());
    // the copy over (a failure counts too): the other tab goes back, the account is tried again
    let failed = crate::ops::Outcome {
        fatal: Some("Accès refusé.".into()),
        ..crate::ops::Outcome::default()
    };
    let fx = core.on_op_done(copy, failed);
    let job = &fx.accounts[0];
    assert_eq!(
        (job.user.as_str(), job.password.expose()),
        (r"NAS\moi", "bon")
    );
    assert_eq!(fx.list.len(), 1, "the other tab goes back");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Projets"));
    assert_eq!(dialog(&core).busy.as_deref(), Some("Connexion à nas…"));
}

/// An agent's copy taken out of the queue while Hold's access waits to close is over too: the
/// access closes when it was the last (review-qa, PR 3, M1).
#[test]
fn an_agent_s_copy_taken_out_of_the_queue_lets_the_access_close() {
    let (mut core, copy, _) = conflict_while_copying();
    let agent = core.agent_joined("claude-code");
    let work = super::agent_ops_tests::copy("b.txt", r"\\nas\films\");
    let (theirs, _) = core.agent_start(agent, work, true);
    let d = dialog(&core);
    core.account_conflict_accept(d.shown, Password::new("bon"));
    assert_eq!(
        dialog(&core).busy.as_deref(),
        Some("Fermeture de l'accès à nas après les 2 copies en cours…")
    );
    let fx = core.on_op_done(copy, crate::ops::Outcome::default());
    assert!(fx.accounts.is_empty());
    let fx = core.agent_cancel(Some(agent), theirs).expect("its own");
    assert_eq!(fx.accounts.len(), 1);
    assert_eq!(dialog(&core).busy.as_deref(), Some("Connexion à nas…"));
}

/// A copy of that server started while Hold's access waits to close makes it wait longer, and
/// is not cut: the access closes once it is over too (review-qa, PR 3, L1).
#[test]
fn a_copy_started_while_waiting_to_close_is_waited_for() {
    let (mut core, first, films) = conflict_while_copying();
    let d = dialog(&core);
    core.account_conflict_accept(d.shown, Password::new("bon"));
    // a paste into \\NAS\films, by the engine's answer to the clipboard (keys go to the window)
    let pasted = core.on_paste(films, vec![(PathBuf::from(r"E:\un.jpg"), false)], false);
    let second = pasted.ops[0].id;
    let fx = core.on_op_done(first, crate::ops::Outcome::default());
    assert!(
        fx.accounts.is_empty() && fx.op_control.is_empty(),
        "nothing cut"
    );
    assert_eq!(
        dialog(&core).busy.as_deref(),
        Some("Fermeture de l'accès à nas après la copie en cours…")
    );
    let fx = core.on_op_done(second, crate::ops::Outcome::default());
    assert_eq!(fx.accounts.len(), 1);
}

/// « Annuler » while Hold's access waits to close: nothing closes once the copies are over.
#[test]
fn a_close_waiting_for_copies_can_be_cancelled() {
    let (mut core, copy, _) = conflict_while_copying();
    let shown = dialog(&core).shown;
    core.account_conflict_accept(shown, Password::new("bon"));
    core.dialog_cancel(shown);
    assert!(core.snapshot().dialog.is_none());
    let fx = core.on_op_done(copy, crate::ops::Outcome::default());
    assert!(fx.accounts.is_empty() && fx.list.is_empty());
}

/// The copy started again after an account Windows did not keep the password of says so, as a
/// folder opened would (review-qa, PR 3, finding 5).
#[test]
fn a_copy_started_again_says_the_password_was_not_kept() {
    use super::ops_tests::{copy_to, sample};
    use crate::ops::Outcome;
    let mut core = sample();
    core.act(crate::keymap::Action::Last, 10, 1);
    let job = copy_to(&mut core, r"\\nas\photos\2026");
    core.on_op_done(
        job.id,
        Outcome {
            account: Some(PathBuf::from(r"\\nas\photos")),
            fatal: Some("Accès refusé.".into()),
            ..Outcome::default()
        },
    );
    let ask = submit(&mut core, r"NAS\moi", "bon").accounts[0].ask;
    core.on_account(ask, Ok(false));
    let alert = tab_view(&core).alert.expect("an alert").text();
    assert_eq!(
        alert,
        "Connecté à nas, mais Windows n'a pas retenu le mot de passe."
    );
}

/// A saved SMB connection with `letter`, on `share`, with « Un autre compte ».
fn smb_with_letter(
    core: &mut Core,
    share: &str,
    letter: Option<char>,
) -> crate::remote::ConnectionId {
    use crate::remote::connection::SmbAccount;
    use crate::remote::{Connection, ConnectionId, ConnectionSettings, RemoteKind};
    let name = share.trim_start_matches('\\').replace('\\', "-");
    let mut c = Connection::new(ConnectionId::Saved(0), &name, RemoteKind::Smb);
    c.settings = ConnectionSettings::Smb {
        share: share.into(),
        account: SmbAccount::Other,
        user: r"NAS\moi".into(),
        letter,
    };
    core.connection_create(c, None).unwrap().0
}

/// The drive letter of an SMB connection, for the session only (decision 28): given once the
/// account typed for its share connects, or asked of the engine when the connection opens (PR 4); a
/// letter Windows does not give is said, and the share opens by its address.
#[test]
fn an_smb_connection_s_letter_goes_with_its_share() {
    let mut core = refused(r"\\nas\photos\2026");
    let with = smb_with_letter(&mut core, r"\\NAS\photos", Some('z'));
    let job = core.connection_letter(with).expect("a letter");
    assert_eq!(
        (job.share.clone(), job.letter),
        (PathBuf::from(r"\\NAS\photos"), 'Z')
    );
    let without = smb_with_letter(&mut core, r"\\nas\films", None);
    assert_eq!(core.connection_letter(without), None);
    let server = smb_with_letter(&mut core, r"\\nas", Some('Y'));
    assert_eq!(
        core.connection_letter(server),
        None,
        "a server alone has no letter"
    );
    // the account typed for \\nas\photos: its letter once connected, never with the account
    let fx = submit(&mut core, r"NAS\moi", "bon");
    assert!(fx.letters.is_empty());
    let fx = core.on_account(fx.accounts[0].ask, Ok(true));
    assert_eq!(fx.letters, std::slice::from_ref(&job));
    // refused (ERROR_ALREADY_ASSIGNED): the alert line, the share open all the same
    let fx = core.on_letter(&job, Err(85));
    assert!(fx.letters.is_empty());
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            r"La lettre Z: n'a pas pu être donnée à \\NAS\photos : Windows a répondu erreur 85 (85). Le partage est ouvert sans lettre."
        )
    );
}
