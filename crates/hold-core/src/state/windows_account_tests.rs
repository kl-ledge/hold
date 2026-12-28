//! « Mon compte Windows » (PR 5, A + B + C): the password Windows keeps for the server, the
//! connections of Windows with another account, and « Tester » naming the account.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use super::tests::{Feed, dir, file, tab_view};
use super::*;
use crate::listing::ListError;
use crate::remote::connection::SmbAccount;
use crate::remote::{
    Connection, ConnectionId, ConnectionSettings, MemoryStore, MemoryUses, RemoteKind, Secret,
    SecretStore, ServerUse, WindowsUses,
};
use crate::settings::Settings;

const JDUPONT: &str = r"NAS\jdupont";

struct World {
    core: Core,
    store: Arc<MemoryStore>,
    windows: Arc<MemoryUses>,
}

/// A state on `D:\Projets` (a folder and a file), whose session's account is `PC\moi`.
fn world() -> World {
    let store = Arc::new(MemoryStore::default());
    let windows = Arc::new(MemoryUses::default());
    windows.set_session(Some(r"PC\moi"));
    let env = Env {
        secrets: store.clone(),
        windows: windows.clone(),
        ..Env::plain()
    };
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth"), file("a.txt", 1)], true);
    World {
        core,
        store,
        windows,
    }
}

fn smb(share: &str, account: SmbAccount) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), "photos", RemoteKind::Smb);
    c.settings = ConnectionSettings::Smb {
        share: share.into(),
        account,
        user: String::new(),
        letter: None,
    };
    c
}

fn other_program(user: &str, letter: Option<char>) -> ServerUse {
    ServerUse {
        remote: r"\\nas\photos".into(),
        user: user.into(),
        letter,
        hold: false,
    }
}

fn hold_s(user: &str) -> ServerUse {
    ServerUse {
        remote: r"\\nas\IPC$".into(),
        user: user.into(),
        letter: None,
        hold: true,
    }
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

/// A: the box names the account Windows keeps for the share's server, only for « Mon compte
/// Windows », and never the session's own.
#[test]
fn the_box_names_the_account_windows_keeps_for_the_server() {
    let w = world();
    let draft = smb(r"\\NAS\photos", SmbAccount::Windows);
    assert_eq!(w.core.connection_server_kept(&draft), None, "none kept");
    w.store
        .keep_server("nas", JDUPONT, &Secret::new("x"))
        .unwrap();
    assert_eq!(
        w.core.connection_server_kept(&draft).as_deref(),
        Some(JDUPONT)
    );
    assert_eq!(
        w.core
            .connection_server_kept(&smb(r"\\nas", SmbAccount::Windows))
            .as_deref(),
        Some(JDUPONT),
        "the server alone"
    );
    assert_eq!(
        w.core
            .connection_server_kept(&smb(r"\\nas\photos", SmbAccount::Other)),
        None,
        "another account"
    );
    assert_eq!(
        w.core
            .connection_server_kept(&smb(r"\\dev\x", SmbAccount::Windows)),
        None,
        "another server"
    );
    w.windows.set_session(Some(r"nas\JDUPONT"));
    assert_eq!(w.core.connection_server_kept(&draft), None, "the session's");
    w.windows.set_session(Some(r"PC\moi"));
    w.store.fail_with(Some("Accès refusé (5)."));
    assert_eq!(
        w.core.connection_server_kept(&draft),
        None,
        "Windows silent"
    );
}

/// A: ticked, Windows forgets the password; without an access of Hold to that server, nothing
/// closes and no tab moves.
#[test]
fn forgetting_the_password_without_an_access_of_hold_closes_nothing() {
    let mut w = world();
    w.windows.add("nas", other_program(JDUPONT, Some('Z')));
    let fx = w.core.connection_forget_server("nas");
    assert_eq!(w.store.servers_forgotten(), ["nas"]);
    assert!(fx.close_servers.is_empty() && fx.list.is_empty());
    assert_eq!(alert(&w.core), None);
}

/// A: Hold's access to that server closes, as for « Fermer cet accès et réessayer »: the tabs
/// on it go back to a local folder.
#[test]
fn forgetting_the_password_closes_hold_s_access() {
    let mut w = world();
    let tab = tab_view(&w.core).id;
    let mut feed = Feed::of(&w.core.navigate(tab, r"\\NAS\films"));
    feed.batch(&mut w.core, vec![dir("2026")], true);
    w.windows.add("nas", hold_s(JDUPONT));
    let fx = w.core.connection_forget_server("NAS");
    assert_eq!(fx.close_servers, ["nas"]);
    assert_eq!(fx.list.len(), 1, "the tab goes back");
    assert_eq!(fx.list[0].dir, PathBuf::from(r"D:\Projets"));
}

/// A: Hold's access closes even when Windows does not list it (a connection without a drive
/// letter, `\\nas\IPC$`): whether Hold has one comes from Hold's own list.
#[test]
fn hold_s_access_windows_does_not_list_closes_too() {
    let mut w = world();
    let tab = tab_view(&w.core).id;
    let mut feed = Feed::of(&w.core.navigate(tab, r"\\nas\films"));
    feed.batch(&mut w.core, vec![dir("2026")], true);
    w.windows.hold_opened("NAS");
    assert!(w.windows.uses_of("nas").is_empty(), "Windows lists nothing");
    let fx = w.core.connection_forget_server("nas");
    assert_eq!(fx.close_servers, ["nas"]);
    assert_eq!(fx.list.len(), 1, "the tab goes back");
}

/// A: while a copy of that server runs, Hold's access closes once it is over (spec l.133).
#[test]
fn hold_s_access_closes_after_that_server_s_copies() {
    let mut w = world();
    w.core.act(crate::keymap::Action::Last, 10, 1);
    let copy = super::ops_tests::copy_to(&mut w.core, r"\\nas\films\").id;
    w.windows.add("nas", hold_s(JDUPONT));
    let fx = w.core.connection_forget_server("nas");
    assert_eq!(w.store.servers_forgotten(), ["nas"], "forgotten at once");
    assert!(fx.close_servers.is_empty(), "the copy first");
    let failed = crate::ops::Outcome {
        fatal: Some("Accès refusé.".into()),
        ..crate::ops::Outcome::default()
    };
    let fx = w.core.on_op_done(copy, failed);
    assert_eq!(fx.close_servers, ["nas"]);
    let fx = w.core.on_op_done(copy, crate::ops::Outcome::default());
    assert!(fx.close_servers.is_empty(), "once");
}

/// A: Windows refusing says so on the alert line; nothing closes.
#[test]
fn a_password_windows_does_not_forget_is_said() {
    let mut w = world();
    w.windows.add("nas", hold_s(JDUPONT));
    w.store.fail_with(Some("Accès refusé (5)"));
    let fx = w.core.connection_forget_server("nas");
    assert!(fx.close_servers.is_empty());
    assert_eq!(
        alert(&w.core).as_deref(),
        Some(
            "Le mot de passe de nas retenu par Windows n'a pas pu être effacé : Windows a répondu Accès refusé (5). Il reste dans le Gestionnaire d'identification de Windows."
        )
    );
}

/// B: the line after « Créer » or « Appliquer » while Windows stays connected with another
/// account than the session's, by a drive or another program; Hold's own accesses never count.
#[test]
fn the_line_says_windows_stays_connected_with_another_account() {
    let mut w = world();
    let (id, _) = w
        .core
        .connection_create(smb(r"\\nas\photos", SmbAccount::Windows), None)
        .unwrap();
    assert_eq!(w.core.connection_windows_line(id, false), None);
    w.windows.add("nas", hold_s(JDUPONT));
    assert_eq!(w.core.connection_windows_line(id, false), None, "Hold's");
    w.windows.add("nas", other_program(r"pc\MOI", Some('Y')));
    assert_eq!(
        w.core.connection_windows_line(id, false),
        None,
        "the session's"
    );
    w.windows.add("NAS", other_program(JDUPONT, None));
    assert_eq!(
        line(&w.core, id, true).as_deref(),
        Some(
            r"Créé. Windows reste connecté à nas avec NAS\jdupont par un autre programme : Hold utilisera ce compte tant que cet accès est ouvert."
        )
    );
    w.windows.add("nas", other_program(JDUPONT, Some('z')));
    assert_eq!(
        line(&w.core, id, false).as_deref(),
        Some(
            r"Appliqué. Windows reste connecté à nas avec NAS\jdupont par le lecteur Z: : Hold utilisera ce compte tant que cet accès est ouvert."
        ),
        "the drive first"
    );
    let mono: Vec<_> = (w
        .core
        .connection_windows_line(id, false)
        .unwrap()
        .into_iter())
    .filter(|s| s.mono)
    .map(|s| s.text)
    .collect();
    assert_eq!(mono, ["nas", r"NAS\jdupont", "Z:"], "in Geist Mono");
    w.windows.set_session(None);
    assert_eq!(
        w.core.connection_windows_line(id, false),
        None,
        "the session's account unknown"
    );
}

fn line(core: &Core, id: ConnectionId, created: bool) -> Option<String> {
    (core.connection_windows_line(id, created)).map(|spans| crate::messages::joined(&spans))
}

#[test]
fn the_line_is_for_mon_compte_windows_only() {
    let mut w = world();
    w.windows.add("nas", other_program(JDUPONT, Some('Z')));
    let (other, _) = w
        .core
        .connection_create(smb(r"\\nas\photos", SmbAccount::Other), None)
        .unwrap();
    assert_eq!(w.core.connection_windows_line(other, false), None);
    assert_eq!(
        w.core
            .connection_windows_line(ConnectionId::Saved(99), false),
        None
    );
}

fn trial_line(core: &Core) -> (String, bool) {
    let t = core.snapshot().connections.trial.expect("a test");
    (t.line.expect("an answer").text(), t.failed)
}

/// C: « Tester » an SMB share names the account Windows used when it is not the session's,
/// with the items of the share.
#[test]
fn a_test_of_a_share_names_another_account() {
    let mut w = world();
    let draft = smb(r"\\nas\photos", SmbAccount::Windows);
    let attempt = w.core.connection_test(draft.clone(), None).test[0].attempt;
    w.core.on_connection_test(
        attempt,
        Ok(Tried {
            took: Duration::from_millis(400),
            account: Some(JDUPONT.into()),
            count: Some(2312),
        }),
    );
    assert_eq!(
        trial_line(&w.core),
        (
            "Connexion réussie avec NAS\\jdupont : 2\u{a0}312 éléments dans \\\\nas\\photos."
                .to_string(),
            false
        )
    );
    let attempt = w.core.connection_test(draft.clone(), None).test[0].attempt;
    w.core.on_connection_test(
        attempt,
        Ok(Tried {
            took: Duration::from_millis(400),
            account: Some(JDUPONT.into()),
            count: Some(1),
        }),
    );
    assert!(trial_line(&w.core).0.contains(" : 1 élément dans "));
    // the session's account, or none said: as for the other kinds
    for account in [Some(r"pc\Moi"), None] {
        let attempt = w.core.connection_test(draft.clone(), None).test[0].attempt;
        w.core.on_connection_test(
            attempt,
            Ok(Tried {
                took: Duration::from_millis(400),
                account: account.map(String::from),
                count: Some(2312),
            }),
        );
        assert_eq!(
            trial_line(&w.core),
            ("Connexion réussie en 0,4 s.".to_string(), false)
        );
    }
    // a share that refuses: the listing's error, in coral
    let attempt = w.core.connection_test(draft, None).test[0].attempt;
    w.core.on_connection_test(
        attempt,
        Err::<Tried, _>(TrialFailure::List(ListError::NotFound)),
    );
    // named by the share typed, not by an smb:// address made of the connection's name (review-qa M2)
    assert_eq!(
        trial_line(&w.core),
        (
            "Ce dossier n'existe plus : \\\\nas\\photos".to_string(),
            true
        )
    );
}

/// The form (PR 5, A + B): the box ticked at « Créer » forgets the server's password once the
/// connection is saved, unticked at « Appliquer » forgets nothing; the line Windows gives takes
/// the place of the form's own, which stays otherwise.
#[test]
fn the_form_forgets_when_ticked_and_says_the_windows_line() {
    let mut w = world();
    w.store
        .keep_server("nas", JDUPONT, &Secret::new("x"))
        .unwrap();
    let (created, _) =
        w.core
            .connection_create_form(smb(r"\\nas\photos", SmbAccount::Windows), None, true);
    let id = created.id.unwrap();
    assert_eq!(w.store.servers_forgotten(), ["nas"]);
    assert_eq!(created.line, None);
    assert_eq!(created.spans, None, "no connection of Windows: no line");
    w.windows.add("nas", other_program(JDUPONT, Some('Z')));
    let draft = w.core.connection(id).unwrap().clone();
    let (applied, _) = w.core.connection_apply_form(id, draft.clone(), None, false);
    assert_eq!(
        w.store.servers_forgotten().len(),
        1,
        "unticked: nothing more"
    );
    assert!(
        (applied.spans.as_deref())
            .map(crate::messages::joined)
            .is_some_and(|l| l.starts_with("Appliqué. Windows reste connecté à nas")),
        "{applied:?}"
    );
    assert!(
        applied.line.is_some(),
        "the form's own line stays under the pieces"
    );
    // ticked for « Un autre compte »: nothing forgotten
    let mut other = smb(r"\\nas\docs", SmbAccount::Other);
    other.name = "docs".into();
    w.core.connection_create_form(other, None, true);
    assert_eq!(w.store.servers_forgotten().len(), 1);
}

fn trial_spans(core: &Core) -> Vec<(String, bool)> {
    let t = core.snapshot().connections.trial.expect("a test");
    let spans = t.spans.expect("pieces");
    assert_eq!(crate::messages::joined(&spans), t.line.unwrap().text());
    spans.into_iter().map(|s| (s.text, s.mono)).collect()
}

/// C: the account and the share of « Tester »'s line are in Geist Mono (design-ux, 14:57Z).
#[test]
fn a_test_s_account_and_share_are_in_pieces() {
    let mut w = world();
    let draft = smb(r"\\nas\photos", SmbAccount::Windows);
    let attempt = w.core.connection_test(draft, None).test[0].attempt;
    w.core.on_connection_test(
        attempt,
        Ok(Tried {
            took: Duration::from_millis(400),
            account: Some(JDUPONT.into()),
            count: Some(3),
        }),
    );
    let mono: Vec<_> = (trial_spans(&w.core).into_iter())
        .filter(|(_, m)| *m)
        .map(|(t, _)| t)
        .collect();
    assert_eq!(mono, [JDUPONT, r"\\nas\photos"]);
}

/// C with « Un autre compte »: the account typed is tried (decision 167); Windows connected to
/// the server with another account says so with the words of « Se connecter à nas », the
/// server and the drive in Geist Mono; the user or the password refused is the refusal of the
/// other kinds; no password typed is asked for.
#[test]
fn a_test_with_another_account_says_why_windows_did_not_connect() {
    let mut w = world();
    let mut draft = smb(r"\\NAS\photos", SmbAccount::Other);
    if let ConnectionSettings::Smb { user, .. } = &mut draft.settings {
        *user = JDUPONT.into();
    }
    let fail = |w: &mut World, error: TrialFailure| {
        let attempt = w.core.connection_test(draft.clone(), None).test[0].attempt;
        w.core.on_connection_test(attempt, Err::<Tried, _>(error));
        let t = w.core.snapshot().connections.trial.unwrap();
        assert!(t.failed);
        t
    };
    let conflict = crate::ops::view::AccountConflict::Other {
        drive: Some("Z:".into()),
    };
    fail(
        &mut w,
        TrialFailure::Connect(ConnectError::Conflict(conflict)),
    );
    assert_eq!(
        trial_spans(&w.core),
        [
            ("Windows est déjà connecté à ".to_string(), false),
            ("NAS".to_string(), true),
            (" avec un autre compte (lecteur ".to_string(), false),
            ("Z:".to_string(), true),
            (
                " ou un autre programme). Hold ne ferme pas cet accès.".to_string(),
                false
            ),
        ]
    );
    let t = fail(&mut w, TrialFailure::Connect(ConnectError::Refused));
    assert_eq!(t.line.unwrap().text(), "Mot de passe refusé par photos.");
    assert_eq!(t.spans, None);
    let t = fail(
        &mut w,
        TrialFailure::Refused(crate::remote::Refusal::NeedsSecret { tried: None }),
    );
    assert_eq!(
        t.line.unwrap().text(),
        "Mot de passe demandé par photos : indiquez-le ci-dessus pour tester."
    );
}

/// Decision 167 (review-qa M1): « Tester » with « Un autre compte » never touches the tabs'
/// connection. Hold connected to the server with another account: refused at once, nothing
/// tried; with the account typed: listed through it (`held`); with none: tried, the engine
/// closing its own connection after.
#[test]
fn a_test_with_another_account_never_touches_the_tabs_connection() {
    let mut w = world();
    let mut draft = smb(r"\\nas\photos", SmbAccount::Other);
    if let ConnectionSettings::Smb { user, .. } = &mut draft.settings {
        *user = r"NAS\bob".into();
    }
    let typed = || Some(Secret::new("secret"));
    // no connection of Hold's to nas: tried, connecting
    let fx = w.core.connection_test(draft.clone(), typed());
    assert_eq!(fx.test.len(), 1);
    assert!(!fx.test[0].held);
    // Hold's, as NAS\alice: refused, no job, in coral
    w.windows.add(
        "nas",
        crate::remote::ServerUse {
            remote: r"\\nas\photos".into(),
            user: r"NAS\alice".into(),
            letter: Some('Z'),
            hold: true,
        },
    );
    let fx = w.core.connection_test(draft.clone(), typed());
    assert!(fx.test.is_empty());
    // the words of spec l.133, alone (design-ux)
    assert_eq!(
        trial_line(&w.core),
        (
            "Hold est déjà connecté à nas avec NAS\\alice.".to_string(),
            true
        )
    );
    // Hold's, as NAS\bob (any case): listed through it, not connected again
    w.windows.close("nas", true);
    w.windows.add(
        "nas",
        crate::remote::ServerUse {
            remote: r"\\nas\IPC$".into(),
            user: r"nas\BOB".into(),
            letter: None,
            hold: true,
        },
    );
    let fx = w.core.connection_test(draft.clone(), typed());
    assert_eq!(fx.test.len(), 1);
    assert!(fx.test[0].held);
    // Hold's, whose account is not known: refused all the same
    w.windows.close("nas", true);
    w.windows.hold_opened("nas");
    let fx = w.core.connection_test(draft.clone(), typed());
    assert!(fx.test.is_empty());
    assert_eq!(
        trial_line(&w.core),
        ("Hold est déjà connecté à nas.".to_string(), true)
    );
    // « Mon compte Windows » connects nothing: never refused for this
    let mine = smb(r"\\nas\photos", SmbAccount::Windows);
    assert_eq!(w.core.connection_test(mine, None).test.len(), 1);
}

/// m-l and m-b (design-ux, qitem-20261227234325-9188e86d): Windows keeping a password for the
/// account of an « Un autre compte » share shows dots in the form, and « Tester » without a
/// password typed lets Windows use it; for another account, or none kept, it is asked for.
#[test]
fn a_password_windows_keeps_shows_dots_and_is_used_by_tester() {
    let mut w = world();
    let mut draft = smb(r"\\nas\photos", SmbAccount::Other);
    if let ConnectionSettings::Smb { user, .. } = &mut draft.settings {
        *user = r"NAS\jdupont".into();
    }
    let (id, _) = w.core.connection_create(draft.clone(), None).unwrap();
    let keeps = |core: &Core| {
        core.connection_form(id)
            .unwrap()
            .get("windowsKeeps")
            .cloned()
    };
    // none kept: no dots, the test asks (no job without a secret is `stored`)
    assert_eq!(keeps(&w.core), None);
    assert!(!w.core.connection_test(draft.clone(), None).test[0].stored);
    // kept for nas as nas\JDUPONT (any case): dots, and the test lets Windows use it
    w.store
        .keep_server("nas", r"nas\JDUPONT", &Secret::new("x"))
        .unwrap();
    assert_eq!(keeps(&w.core), Some(serde_json::Value::Bool(true)));
    assert!(w.core.connection_test(draft.clone(), None).test[0].stored);
    // a password typed is the one tried
    let fx = w
        .core
        .connection_test(draft.clone(), Some(Secret::new("tapé")));
    assert!(!fx.test[0].stored);
    // kept for another account of nas: neither
    w.store
        .keep_server("nas", r"NAS\autre", &Secret::new("x"))
        .unwrap();
    assert_eq!(keeps(&w.core), None);
    assert!(!w.core.connection_test(draft, None).test[0].stored);
}
