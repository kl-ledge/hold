//! The saved connections in the state (sources distantes, PR 2b): the book read with the
//! settings and written with them, the intents, the secrets kept in the store of `Env` and
//! never in the settings or the snapshot.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::tests::tab_view;
use super::*;
use crate::remote::connection::{SftpAuth, SmbAccount};
use crate::remote::{
    BookError, Connection, ConnectionId, ConnectionSettings, MemoryStore, RemoteKind, Secret,
    SecretSlot, SecretStore,
};
use crate::settings::Settings;

const PASSWORD: &str = "hunter2-Zq9";

fn sftp(name: &str, host: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), name, RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: host.into(),
        port: 22,
        user: "deploy".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    c
}

/// A state on `settings`, with a store in memory the test can look into.
pub(super) fn core_with(settings: Settings) -> (Core, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        ..Env::plain()
    };
    let core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    (core, store)
}

fn alert(core: &Core) -> Option<String> {
    tab_view(core).alert.map(|a| a.text())
}

/// The settings and the snapshot as JSON, where no secret may be.
fn written(core: &Core) -> String {
    let settings = serde_json::to_string(&core.settings()).unwrap();
    let snapshot = serde_json::to_string(&core.snapshot()).unwrap();
    format!("{settings}\n{snapshot}")
}

fn password() -> Option<(SecretSlot, Secret)> {
    Some((SecretSlot::Password, Secret::new(PASSWORD)))
}

#[test]
fn the_book_is_read_with_the_settings_and_written_with_them() {
    let settings = Settings {
        connections: json!([{ "id": "c3", "name": "vps-prod", "kind": "sftp",
            "host": "vps", "port": 22, "user": "deploy", "group": "TRAVAIL" },
            { "id": "c9", "kind": "future-kind", "name": "kept" }]),
        connection_groups: json!(["TRAVAIL", "vide"]),
        next_connection_id: json!(10),
        ..Settings::default()
    };
    let (mut core, _) = core_with(settings);
    let view = core.snapshot().connections;
    assert_eq!(view.groups, ["TRAVAIL", "vide"]);
    assert_eq!(view.list.len(), 1);
    assert_eq!(view.list[0].id, ConnectionId::Saved(3));
    assert_eq!(view.list[0].name, "vps-prod");
    assert_eq!(view.list[0].group.as_deref(), Some("TRAVAIL"));
    let (id, _) = core.connection_create(sftp("nas", "nas"), None).unwrap();
    assert_eq!(id, ConnectionId::Saved(10), "never an id given before");
    let out = core.settings();
    let names: Vec<&str> = (out.connections.as_array().unwrap().iter())
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["vps-prod", "nas", "kept"],
        "an unread entry is kept"
    );
    assert_eq!(out.next_connection_id, json!(11));
}

#[test]
fn each_connection_has_its_address_line_never_a_secret() {
    let settings = Settings {
        connections: json!([
            { "id": "c1", "name": "vps-prod", "kind": "sftp", "host": "vps-prod.exemple.fr",
              "port": 2222, "user": "deploy", "auth": "password" },
            { "id": "c2", "name": "aws-perso", "kind": "s3", "region": "eu-west-3",
              "bucket": "photos-famille", "access": "keys", "accessKeyId": "AKIA1" },
            { "id": "c3", "name": "ovh-perso", "kind": "ftp",
              "host": "ftp.cluster021.web.exemple.fr", "user": "moiperso" },
            { "id": "c4", "name": "photos (nas)", "kind": "smb", "share": r"\\nas\photos",
              "account": "other", "user": r"NAS\jdupont" },
            { "id": "c5", "name": "nas", "kind": "smb", "share": r"\\nas" },
            { "id": "c6", "name": "tous", "kind": "s3" },
        ]),
        ..Settings::default()
    };
    let (mut core, _) = core_with(settings);
    let (id, _) = core
        .connection_create(sftp("x", "x.exemple.fr"), password())
        .unwrap();
    let lines: Vec<(String, String)> = (core.snapshot().connections.list.into_iter())
        .map(|c| (c.name, c.address))
        .collect();
    let line = |name: &str| {
        (lines.iter())
            .find(|(n, _)| n == name)
            .map(|(_, a)| a.as_str())
    };
    assert_eq!(line("vps-prod"), Some("deploy@vps-prod.exemple.fr"));
    assert_eq!(line("aws-perso"), Some("photos-famille · eu-west-3"));
    assert_eq!(
        line("ovh-perso"),
        Some("moiperso@ftp.cluster021.web.exemple.fr")
    );
    assert_eq!(line("photos (nas)"), Some(r"\\nas\photos · NAS\jdupont"));
    assert_eq!(
        line("nas"),
        Some(r"\\nas"),
        "the Windows account: the share alone"
    );
    assert_eq!(
        line("tous"),
        Some("Amazon S3"),
        "no bucket nor region: the service"
    );
    assert_eq!(line("x"), Some("deploy@x.exemple.fr"));
    assert_eq!(
        core.connection(id).map(|c| c.address_line()).as_deref(),
        Some("deploy@x.exemple.fr")
    );
    assert!(!written(&core).contains(PASSWORD));
}

#[test]
fn the_snapshot_says_the_kinds_offered_and_whether_parametres_has_connections() {
    let (core, _) = core_with(Settings::default());
    let snapshot = core.snapshot();
    assert_eq!(snapshot.offered_kinds, crate::remote::OFFERED_KINDS);
    assert!(
        snapshot.connections_settings,
        "Paramètres › Connexions is there"
    );
    let json = serde_json::to_value(&snapshot).unwrap();
    assert!(json.get("offeredKinds").is_some());
    assert_eq!(json["connectionsSettings"], json!(true));
    let env = Env {
        offered: &[RemoteKind::Smb],
        ..Env::plain()
    };
    let core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    assert_eq!(core.snapshot().offered_kinds, [RemoteKind::Smb]);
}

#[test]
fn no_book_writes_no_key() {
    let (core, _) = core_with(Settings::default());
    let out = serde_json::to_value(core.settings()).unwrap();
    for key in ["connections", "connectionGroups", "nextConnectionId"] {
        assert!(out.get(key).is_none(), "{key}");
    }
    assert_eq!(core.snapshot().connections, ConnectionsView::default());
}

#[test]
fn a_secret_kept_goes_to_the_store_never_to_the_settings_or_the_snapshot() {
    let (mut core, store) = core_with(Settings::default());
    let (id, _) = core
        .connection_create(sftp("vps-prod", "vps"), password())
        .unwrap();
    assert_eq!(store.targets(), [format!("Hold/{id}/password")]);
    assert!(alert(&core).is_none());
    assert!(!written(&core).contains(PASSWORD));
    // a copy does not take the secret
    let copy = core.connection_duplicate(id).unwrap();
    assert_eq!(store.targets().len(), 1);
    assert_eq!(core.connection(copy).unwrap().name, "vps-prod (2)");
}

#[test]
fn windows_refusing_the_secret_does_not_block_the_connection() {
    let (mut core, store) = core_with(Settings::default());
    store.fail_with(Some("Accès refusé (5)"));
    let (id, _) = core
        .connection_create(sftp("vps-prod", "vps"), password())
        .unwrap();
    assert!(core.connection(id).is_some(), "created all the same");
    assert_eq!(
        alert(&core).as_deref(),
        Some("Le mot de passe n'a pas pu être retenu : Windows a répondu Accès refusé (5).")
    );
    assert!(!written(&core).contains(PASSWORD));
}

#[test]
fn delete_asks_with_the_secret_then_forgets_it() {
    let (mut core, store) = core_with(Settings::default());
    let (id, _) = core
        .connection_create(sftp("vps-prod", "vps"), password())
        .unwrap();
    assert_eq!(
        core.connection_delete_question(id).as_deref(),
        Some("Supprimer vps-prod ? Son mot de passe retenu est effacé.")
    );
    core.connection_delete(id, false).unwrap();
    assert!(core.connection(id).is_none());
    assert!(store.targets().is_empty());
    assert_eq!(
        core.connection_delete(id, false).unwrap_err(),
        BookError::Unknown
    );
    assert_eq!(core.connection_delete_question(id), None);
    let (again, _) = core.connection_create(sftp("b", "vps"), None).unwrap();
    assert_ne!(again, id, "its id is never given again");
}

fn smb(name: &str, share: &str, account: SmbAccount) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), name, RemoteKind::Smb);
    c.settings = ConnectionSettings::Smb {
        share: share.into(),
        account,
        user: r"NAS\jdupont".into(),
        letter: None,
    };
    c
}

/// « Oublier aussi… »: the SMB server's password is Windows' own (decision 17), forgotten
/// only when the box is ticked.
#[test]
fn deleting_an_smb_connection_forgets_the_server_s_password_only_when_asked() {
    let (mut core, store) = core_with(Settings::default());
    let (kept, _) = core
        .connection_create(smb("photos", r"\\nas\photos", SmbAccount::Other), None)
        .unwrap();
    let (gone, _) = core
        .connection_create(smb("films", r"\\nas\films", SmbAccount::Other), None)
        .unwrap();
    let (windows, _) = core
        .connection_create(smb("dev", r"\\dev", SmbAccount::Windows), None)
        .unwrap();
    let (vps, _) = core.connection_create(sftp("vps", "vps"), None).unwrap();
    // no box while another connection to nas still uses its password
    assert_eq!(core.connection_delete_forget(kept), None);
    core.connection_delete(kept, true).unwrap();
    assert!(store.servers_forgotten().is_empty(), "still used by films");
    assert_eq!(
        core.connection_delete_forget(gone).as_deref(),
        Some("Oublier aussi le mot de passe de nas retenu par Windows")
    );
    // no box: the session's account, or a secret of Hold's own
    assert_eq!(core.connection_delete_forget(windows), None);
    assert_eq!(core.connection_delete_forget(vps), None);
    core.connection_delete(windows, true).unwrap();
    assert!(store.servers_forgotten().is_empty());
    core.connection_delete(gone, true).unwrap();
    assert_eq!(store.servers_forgotten(), ["nas"]);
}

/// A password typed in the form with « Retenir » (« Créer », « Appliquer »): for SMB with « Un
/// autre compte », Windows' own for the server and the user (decision 17), never a `Hold/<id>`
/// target; for the others, the connection's target.
#[test]
fn a_password_typed_in_the_form_goes_where_its_kind_keeps_it() {
    let (mut core, store) = core_with(Settings::default());
    let (other, _) = core
        .connection_create(smb("photos", r"\\nas\photos", SmbAccount::Other), None)
        .unwrap();
    let (windows, _) = core
        .connection_create(smb("dev", r"\\dev\x", SmbAccount::Windows), None)
        .unwrap();
    let (vps, _) = core.connection_create(sftp("vps", "vps"), None).unwrap();
    core.connection_remember(other, Secret::new(""));
    assert!(
        store.servers_kept().is_empty(),
        "nothing typed: nothing kept"
    );
    core.connection_remember(other, Secret::new(PASSWORD));
    core.connection_remember(windows, Secret::new(PASSWORD));
    assert_eq!(
        store.servers_kept(),
        [("nas".to_string(), r"NAS\jdupont".to_string())]
    );
    assert!(store.targets().is_empty(), "no Hold/<id> for SMB");
    core.connection_remember(vps, Secret::new(PASSWORD));
    assert_eq!(store.targets(), [format!("Hold/{vps}/password")]);
    assert!(!written(&core).contains(PASSWORD));
    // Windows refusing: the alert line, nothing else
    store.fail_with(Some("Accès refusé (5)"));
    core.connection_remember(other, Secret::new(PASSWORD));
    assert_eq!(
        alert(&core).as_deref(),
        Some(
            "Le mot de passe de nas n'a pas pu être retenu par Windows : Windows a répondu Accès refusé (5)."
        )
    );
}

#[test]
fn a_server_password_windows_did_not_forget_gives_the_alert_and_the_connection_goes() {
    let (mut core, store) = core_with(Settings::default());
    let (id, _) = core
        .connection_create(smb("photos", r"\\nas\photos", SmbAccount::Other), None)
        .unwrap();
    store.fail_with(Some("Accès refusé (5)"));
    core.connection_delete(id, true).unwrap();
    assert!(core.connection(id).is_none());
    // (the double, failing, also fails for the slots of Hold's own, which Windows says are not
    // found: not an error there)
    let said = alert(&core).unwrap();
    assert!(
        said.ends_with("Le mot de passe de nas retenu par Windows n'a pas pu être effacé : Windows a répondu Accès refusé (5). Il reste dans le Gestionnaire d'identification de Windows."),
        "{said}"
    );
}

#[test]
fn a_secret_windows_did_not_forget_gives_the_alert_and_the_connection_goes() {
    let (mut core, store) = core_with(Settings::default());
    let (id, _) = core
        .connection_create(sftp("vps-prod", "vps"), password())
        .unwrap();
    store.fail_with(Some("Accès refusé (5)"));
    core.connection_delete(id, false).unwrap();
    assert!(core.connection(id).is_none());
    // (the double, failing, fails for every slot, kept or not: Windows says « not found »
    // for one not kept, which is not an error)
    let said = alert(&core).unwrap();
    assert!(
        said.contains("pas pu être effacés : Windows a répondu Accès refusé (5)."),
        "{said}"
    );
    assert!(
        said.ends_with("Gestionnaire d'identification de Windows."),
        "{said}"
    );
}

#[test]
fn apply_changes_the_name_everywhere_and_says_so() {
    let (mut core, _) = core_with(Settings::default());
    let (id, _) = core.connection_create(sftp("vps", "vps"), None).unwrap();
    let mut draft = core.connection(id).unwrap().clone();
    draft.name = "vps-prod".into();
    assert_eq!(core.connection_apply(id, draft).unwrap(), "Appliqué.");
    assert_eq!(core.snapshot().connections.list[0].name, "vps-prod");
    let mut taken = sftp("autre", "h");
    taken.name = "VPS-PROD".into();
    let Err(BookError::Fields(e)) = core.connection_create(taken, None) else {
        panic!("refused")
    };
    assert_eq!(e[0].text, "Ce nom est déjà pris.");
}

#[test]
fn groups_and_order_follow_the_intents() {
    let (mut core, _) = core_with(Settings::default());
    let (a, _) = core.connection_create(sftp("a", "h"), None).unwrap();
    let (b, _) = core.connection_create(sftp("b", "h"), None).unwrap();
    assert!(core.connection_move(b, -1));
    let names = |core: &Core| -> Vec<String> {
        let list = core.snapshot().connections.list;
        list.into_iter().map(|c| c.name).collect()
    };
    assert_eq!(names(&core), ["b", "a"]);
    assert_eq!(core.connection_folder_create(None), "Nouveau dossier");
    assert_eq!(core.connection_folder_create(None), "Nouveau dossier (2)");
    core.connection_folder_remove("Nouveau dossier (2)");
    assert!(core.connection_place(b, Some("TRAVAIL"), 0));
    assert_eq!(names(&core), ["a", "b"], "those without a group first");
    let renamed = core.connection_folder_rename("TRAVAIL", "CLIENTS");
    assert_eq!(renamed, Ok("CLIENTS".into()));
    assert_eq!(
        core.connection(b).unwrap().group.as_deref(),
        Some("CLIENTS")
    );
    assert_eq!(
        core.connection_folder_rename("CLIENTS", " "),
        Err("Indiquez un nom.".into())
    );
    assert_eq!(
        core.connection_folder_create(Some("CLIENTS")),
        "CLIENTS/Nouveau dossier"
    );
    assert_eq!(
        core.connection_folder_move("CLIENTS", Some("Nouveau dossier")),
        Some("Nouveau dossier/CLIENTS".into())
    );
    assert_eq!(
        core.connection(b).unwrap().group.as_deref(),
        Some("Nouveau dossier/CLIENTS")
    );
    assert_eq!(
        core.connection_folder_move("Nouveau dossier", Some("Nouveau dossier/CLIENTS")),
        None,
        "not inside itself"
    );
    core.connection_folder_remove("Nouveau dossier/CLIENTS");
    core.connection_folder_remove("Nouveau dossier");
    assert_eq!(core.connection(b).unwrap().group, None);
    assert_eq!(core.connection(a).unwrap().group, None);
}

#[test]
fn the_file_changed_outside_gives_its_connections() {
    let (mut core, _) = core_with(Settings::default());
    let before = core.settings();
    let read = Settings {
        connections: json!([{ "id": "c1", "name": "nas", "kind": "sftp",
            "host": "nas", "port": 22, "user": "u" }]),
        next_connection_id: json!(2),
        ..before.clone()
    };
    core.reload_settings(Some(before), read, Vec::new());
    assert_eq!(core.snapshot().connections.list[0].name, "nas");
}

#[test]
fn the_bastions_are_read_kept_and_read_again_from_the_file() {
    let one = |name: &str| json!([{ "id": "b1", "name": name, "host": "bastion.exemple.fr" }]);
    let (mut core, _) = core_with(Settings {
        bastions: one("Bastion prod"),
        next_bastion_id: json!(4),
        bastions_folded: true,
        ..Settings::default()
    });
    let before = core.settings();
    assert_eq!(before.bastions[0]["name"], "Bastion prod");
    assert_eq!(before.next_bastion_id, json!(4));
    assert!(before.bastions_folded);
    // edited by hand
    let read = Settings {
        bastions: one("Bastion dev"),
        bastions_folded: false,
        ..before.clone()
    };
    core.reload_settings(Some(before), read, Vec::new());
    let after = core.settings();
    assert_eq!(after.bastions[0]["name"], "Bastion dev");
    assert!(!after.bastions_folded);
}

#[test]
fn the_delete_question_asks_the_store_without_removing_a_secret_of_another_server() {
    let (mut core, store) = core_with(Settings::default());
    let (id, _) = core
        .connection_create(sftp("vps-prod", "vps"), password())
        .unwrap();
    // its host changed: the secret was kept for the old server
    core.connection_apply(id, sftp("vps-prod", "vps2")).unwrap();
    assert_eq!(
        core.connection_delete_question(id).as_deref(),
        Some("Supprimer vps-prod ?"),
        "the secret of another server is not named"
    );
    assert_eq!(
        store.targets(),
        [format!("Hold/{id}/password")],
        "asking removed nothing"
    );
    // a store that does not answer names none
    core.connection_apply(id, sftp("vps-prod", "vps")).unwrap();
    store.fail_with(Some("Accès refusé (5)"));
    assert!(
        !(core.connection_delete_question(id).unwrap()).contains("mot de passe"),
        "none named"
    );
}

#[test]
fn the_form_reads_a_connection_as_written_and_creates_or_applies_it() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "nas", "kind": "sftp", "host": "nas", "port": 22,
        "user": "deploy", "auth": "password", "remember": true });
    let draft = connection_draft(&form).unwrap();
    let (answer, _) = core.connection_create_form(draft, Some(Secret::new(PASSWORD)), false);
    let id = answer.id.unwrap();
    assert_eq!(store.targets(), [format!("Hold/{id}/password")]);
    let written = core.connection_form(id).unwrap();
    assert_eq!(written["id"], json!(id.to_string()));
    assert_eq!(written["host"], json!("nas"));
    assert!(!written.to_string().contains(PASSWORD));
    // the same name again: the refusal under « Nom »
    let (taken, _) = core.connection_create_form(connection_draft(&form).unwrap(), None, false);
    assert_eq!(taken.id, None);
    assert_eq!(
        serde_json::to_value(&taken.refusals).unwrap(),
        json!([{ "field": "name", "text": "Ce nom est déjà pris." }])
    );
    // « Appliquer »
    let mut changed = written.clone();
    changed["name"] = json!("nas-maison");
    let applied = core
        .connection_apply_form(id, connection_draft(&changed).unwrap(), None, false)
        .0;
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    assert_eq!(core.connection(id).unwrap().name, "nas-maison");
    // « Retenir » unticked: nothing kept
    let mut other = form.clone();
    other["name"] = json!("autre");
    other["remember"] = json!(false);
    let (answer, _) = core.connection_create_form(
        connection_draft(&other).unwrap(),
        Some(Secret::new("x")),
        false,
    );
    assert!(answer.id.is_some());
    assert_eq!(store.targets().len(), 1);
    // a connection gone meanwhile
    core.connection_delete(id, false).unwrap();
    assert!(
        core.connection_apply_form(id, connection_draft(&changed).unwrap(), None, false)
            .0
            .gone
    );
    assert_eq!(core.connection_form(id), None);
    // not a connection
    assert_eq!(connection_draft(&json!({ "name": "x" })), None);
}

/// « Créer » and « Appliquer » with « Retenir » and a password: SMB « Un autre compte » keeps it
/// as Windows' own for the server (decision 17), never under `Hold/<id>`; « Mon compte Windows »
/// keeps nothing and erases nothing (spec 143).
#[test]
fn the_form_keeps_an_smb_password_as_the_server_s() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "photos (nas)", "kind": "smb", "share": r"\\nas\photos",
        "account": "other", "user": r"NAS\jdupont", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    assert_eq!(
        store.servers_kept(),
        [("nas".to_string(), r"NAS\jdupont".to_string())]
    );
    assert!(store.targets().is_empty(), "no Hold/<id> for SMB");
    // « Appliquer » with another password: kept again for the server
    let written = core.connection_form(id).unwrap();
    let (applied, _) = core.connection_apply_form(
        id,
        connection_draft(&written).unwrap(),
        Some(Secret::new("autre")),
        false,
    );
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    assert_eq!(store.servers_kept().len(), 2);
    // « Mon compte Windows » applied without a password: nothing kept, nothing forgotten
    let mut windows = written.clone();
    windows["account"] = json!("windows");
    core.connection_apply_form(id, connection_draft(&windows).unwrap(), None, false);
    assert_eq!(store.servers_kept().len(), 2);
    assert!(store.servers_forgotten().is_empty());
    assert!(!written.to_string().contains(PASSWORD));
}

#[test]
fn the_drives_window_opens_parametres_on_connexions_until_it_went_there() {
    let (mut core, _) = core_with(Settings::default());
    let fx = core.settings_go_connections(ConnectionsGo::New);
    assert!(fx.open_settings);
    let go = core.snapshot().settings.go.unwrap();
    assert_eq!(go.to, ConnectionsGo::New);
    let json = serde_json::to_value(core.snapshot().settings.go).unwrap();
    assert_eq!(json, json!({ "seq": go.seq, "to": { "kind": "new" } }));
    // F4 replaces it; the window saying it went to the older one changes nothing
    core.settings_go_connections(ConnectionsGo::Connection {
        id: ConnectionId::Saved(3),
    });
    core.settings_went(go.seq);
    let f4 = core.snapshot().settings.go.unwrap();
    assert_eq!(
        serde_json::to_value(f4.to).unwrap(),
        json!({ "kind": "connection", "id": "c3" })
    );
    core.settings_went(f4.seq);
    assert_eq!(core.snapshot().settings.go, None);
    // the window closed forgets it
    core.settings_go_connections(ConnectionsGo::List);
    core.settings_window_open(false);
    assert_eq!(core.snapshot().settings.go, None);
}

/// The SFTP form says which secrets are kept for the connection (`keeps`), read without the
/// secret (m1 of PR 9, rule of design-ux, qitem-20261228075252).
#[test]
fn the_sftp_form_says_what_is_kept_without_reading_it() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "vps-prod", "kind": "sftp", "host": "srv.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    let written = core.connection_form(id).unwrap();
    assert_eq!(
        written["keeps"],
        json!({ "password": true, "passphrase": false, "secretKey": false })
    );
    assert!(!written.to_string().contains(PASSWORD));
    // nothing kept: both false
    store.delete(&format!("Hold/{id}/password")).unwrap();
    assert_eq!(
        core.connection_form(id).unwrap()["keeps"],
        json!({ "password": false, "passphrase": false, "secretKey": false })
    );
}

/// « Appliquer » with « Retenir » unticked forgets the password kept, even with one typed; the
/// form's « Appliquer » with « Retenir » still ticked and nothing typed keeps it.
#[test]
fn applying_the_sftp_form_without_retenir_forgets_the_password() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "vps-prod", "kind": "sftp", "host": "srv.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    let written = core.connection_form(id).unwrap();
    // ticked, nothing typed: kept
    core.connection_apply_form(id, connection_draft(&written).unwrap(), None, false);
    assert_eq!(store.targets(), [format!("Hold/{id}/password")]);
    // unticked, a password typed: forgotten all the same, not kept
    let mut unticked = written.clone();
    unticked["remember"] = json!(false);
    let (applied, _) = core.connection_apply_form(
        id,
        connection_draft(&unticked).unwrap(),
        Some(Secret::new("autre")),
        false,
    );
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    assert!(store.targets().is_empty());
    assert_eq!(alert(&core), None);
}

/// « Appliquer » with the authentication changed forgets the secret the old one kept: the
/// password for « Clé » or « Agent SSH », the passphrase for « Mot de passe » or « Agent SSH ».
#[test]
fn applying_another_authentication_forgets_the_old_secret() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "vps-prod", "kind": "sftp", "host": "srv.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    // to « Clé », its passphrase typed: the password goes, the passphrase is kept
    let mut key = core.connection_form(id).unwrap();
    key["auth"] = json!("key");
    key["key"] = json!(r"C:\Users\alice\.ssh\id_ed25519");
    core.connection_apply_form(
        id,
        connection_draft(&key).unwrap(),
        Some(Secret::new("phrase")),
        false,
    );
    assert_eq!(store.targets(), [format!("Hold/{id}/passphrase")]);
    assert_eq!(
        core.connection_form(id).unwrap()["keeps"],
        json!({ "password": false, "passphrase": true, "secretKey": false })
    );
    // to « Agent SSH »: the passphrase goes too
    let mut agent = core.connection_form(id).unwrap();
    agent["auth"] = json!("agent");
    core.connection_apply_form(id, connection_draft(&agent).unwrap(), None, false);
    assert!(store.targets().is_empty());
}

/// Windows refusing to forget does not stop « Appliquer » (decision 44): the change is applied,
/// and the alert line says it with Windows' answer.
#[test]
fn a_password_windows_does_not_forget_is_said_and_the_change_applied() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "vps-prod", "kind": "sftp", "host": "srv.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    let mut unticked = core.connection_form(id).unwrap();
    unticked["remember"] = json!(false);
    unticked["port"] = json!(2222);
    store.fail_with(Some("Accès refusé (5)"));
    let (applied, _) =
        core.connection_apply_form(id, connection_draft(&unticked).unwrap(), None, false);
    store.fail_with(None);
    assert_eq!(applied.line.as_deref(), Some("Appliqué."));
    assert!(!core.connection(id).unwrap().remember);
    assert_eq!(
        alert(&core).as_deref(),
        Some(
            "Le mot de passe et la phrase de passe retenus n'ont pas pu être effacés : Windows a répondu Accès refusé (5). Ils restent dans le Gestionnaire d'identification de Windows."
        ),
        "a store that cannot say what it keeps is asked to forget both, as at a removal"
    );
}

/// « Appliquer » with another server, user or key and nothing typed forgets the old account's
/// secret: it never goes to the new one (M1 of review-qa on the SFTP form).
#[test]
fn applying_another_account_forgets_the_old_one_s_secret() {
    let (mut core, store) = core_with(Settings::default());
    let form = json!({ "name": "vps-prod", "kind": "sftp", "host": "srv.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true });
    let (answer, _) = core.connection_create_form(
        connection_draft(&form).unwrap(),
        Some(Secret::new(PASSWORD)),
        false,
    );
    let id = answer.id.unwrap();
    // another user, nothing typed: forgotten
    let mut other = core.connection_form(id).unwrap();
    other["user"] = json!("alice");
    core.connection_apply_form(id, connection_draft(&other).unwrap(), None, false);
    assert!(store.targets().is_empty());
    // another server with a password typed: the new one is kept
    other["host"] = json!("srv2.exemple.lan");
    core.connection_apply_form(
        id,
        connection_draft(&other).unwrap(),
        Some(Secret::new("autre")),
        false,
    );
    assert_eq!(store.targets(), [format!("Hold/{id}/password")]);
    // a key's passphrase, then another key: forgotten
    let mut key = core.connection_form(id).unwrap();
    key["auth"] = json!("key");
    key["key"] = json!(r"C:\Users\alice\.ssh\id_ed25519");
    core.connection_apply_form(
        id,
        connection_draft(&key).unwrap(),
        Some(Secret::new("phrase")),
        false,
    );
    assert_eq!(store.targets(), [format!("Hold/{id}/passphrase")]);
    key["key"] = json!(r"C:\Users\alice\.ssh\id_rsa");
    core.connection_apply_form(id, connection_draft(&key).unwrap(), None, false);
    assert!(store.targets().is_empty());
}

/// S3 with « Clés d'accès »: the form says whether its secret key is kept, and « Appliquer »
/// forgets it with « Profil AWS », « Retenir » unticked, or another key id or endpoint
/// (the old account's), as for SFTP.
#[test]
fn the_s3_form_keeps_its_secret_key_only_for_the_same_keys() {
    let store = Arc::new(MemoryStore::default());
    let env = Env {
        secrets: store.clone(),
        offered: &[crate::remote::RemoteKind::S3],
        ..Env::plain()
    };
    let mut core = Core::new(Settings::default(), PathBuf::from(r"D:\Projets"), env);
    let form = json!({ "name": "aws-compat", "kind": "s3", "service": "compatible",
        "endpoint": "https://s3.exemple.lan:9000", "access": "keys",
        "accessKeyId": "AKIAEXEMPLE", "remember": true });
    let typed = || Some(Secret::new("cle-secrete"));
    let (answer, _) = core.connection_create_form(connection_draft(&form).unwrap(), typed(), false);
    let id = answer.id.unwrap();
    let key = format!("Hold/{id}/secret-key");
    assert_eq!(store.targets(), std::slice::from_ref(&key));
    let written = core.connection_form(id).unwrap();
    assert_eq!(
        written["keeps"],
        json!({ "password": false, "passphrase": false, "secretKey": true })
    );
    assert!(!written.to_string().contains("cle-secrete"));
    // the same keys, nothing typed: kept
    core.connection_apply_form(id, connection_draft(&written).unwrap(), None, false);
    assert_eq!(store.targets(), std::slice::from_ref(&key));
    // another key id, nothing typed: the old account's secret goes
    let mut other = written.clone();
    other["accessKeyId"] = json!("AKIAAUTRE");
    core.connection_apply_form(id, connection_draft(&other).unwrap(), None, false);
    assert!(store.targets().is_empty());
    // typed again, then « Profil AWS »: forgotten
    core.connection_apply_form(id, connection_draft(&other).unwrap(), typed(), false);
    assert_eq!(store.targets(), std::slice::from_ref(&key));
    let mut profile = core.connection_form(id).unwrap();
    profile["access"] = json!("profile");
    core.connection_apply_form(id, connection_draft(&profile).unwrap(), None, false);
    assert!(store.targets().is_empty());
    assert_eq!(alert(&core), None);
}

/// The password kept for a connection is kept for the way it goes (`server_by`): the form's
/// dots, the deletion's question and « Appliquer » follow the bastion.
#[test]
fn a_password_is_kept_for_the_bastion_passed_through() {
    let (mut core, store) = core_with(Settings {
        bastions: json!([
            { "id": "b1", "name": "Bastion prod", "host": "bastion.exemple.fr", "user": "alice" },
            { "id": "b2", "name": "Bastion client", "host": "client.exemple.fr", "user": "alice" },
        ]),
        ..Settings::default()
    });
    let form = json!({ "name": "srv-interne", "kind": "sftp", "host": "srv-interne.exemple.lan",
        "port": 22, "user": "deploy", "auth": "password", "remember": true, "bastion": "b1" });
    let typed = || Some(Secret::new(PASSWORD));
    let (answer, _) = core.connection_create_form(connection_draft(&form).unwrap(), typed(), false);
    let id = answer.id.unwrap();
    let target = format!("Hold/{id}/password");
    let by = |host: &str| {
        format!("sftp://deploy@srv-interne.exemple.lan:22 via ssh://alice@{host}.exemple.fr:22")
    };
    assert_eq!(store.holds(&target, &by("bastion")), Ok(true));
    let written = core.connection_form(id).unwrap();
    assert_eq!(written["keeps"]["password"], json!(true));
    let asked = core.connection_delete_question(id).unwrap();
    assert!(
        asked.contains("Son mot de passe retenu est effacé"),
        "{asked}"
    );
    // the same bastion: kept; another one: the old password is forgotten
    core.connection_apply_form(id, connection_draft(&written).unwrap(), None, false);
    assert_eq!(store.targets(), std::slice::from_ref(&target));
    let mut other = written.clone();
    other["bastion"] = json!("b2");
    core.connection_apply_form(id, connection_draft(&other).unwrap(), None, false);
    assert!(store.targets().is_empty());
    core.connection_apply_form(id, connection_draft(&other).unwrap(), typed(), false);
    assert_eq!(store.holds(&target, &by("client")), Ok(true));
    // its bastion gone: no dots, nothing new kept, and « Retenir » unticked still forgets
    core.bastions = crate::remote::Bastions::default();
    let gone = core.connection_form(id).unwrap();
    assert_eq!(gone["keeps"]["password"], json!(false));
    let mut unticked = gone.clone();
    unticked["remember"] = json!(false);
    core.connection_apply_form(id, connection_draft(&unticked).unwrap(), None, false);
    assert!(store.targets().is_empty());
    core.connection_apply_form(id, connection_draft(&gone).unwrap(), typed(), false);
    assert!(store.targets().is_empty(), "no way to keep it for");
}

/// Folds `path` in the sidebar, or unfolds it, as a click on its row does.
fn fold(core: &mut Core, path: &str, on: bool) {
    let path = path.into();
    core.apply_setting(SettingChange::SidebarConnectionsFolded(ConnectionsFold {
        path,
        on,
    }));
}

#[test]
fn a_folder_folded_in_the_bar_is_still_folded_at_the_next_launch() {
    let (mut core, _) = core_with(Settings::default());
    core.connection_folder_create(None);
    core.connection_folder_create(None);
    fold(&mut core, "Nouveau dossier (2)", true);
    fold(&mut core, "Inconnu", true);
    let folded = |core: &Core| core.snapshot().sidebar.connections_folded.clone();
    assert_eq!(folded(&core), ["Nouveau dossier (2)"]);
    assert!(core.settings_view().last.is_none(), "said nowhere");

    // (through the file, as a launch reads it)
    let file = serde_json::to_value(core.settings()).unwrap();
    let (mut next, _) = core_with(serde_json::from_value(file).unwrap());
    assert_eq!(folded(&next), ["Nouveau dossier (2)"]);
    fold(&mut next, "Nouveau dossier (2)", false);
    let file = serde_json::to_value(next.settings()).unwrap();
    assert_eq!(
        file["connectionGroupsFolded"],
        json!([]),
        "written even empty: a key left out keeps its old value"
    );
}

#[test]
fn a_fold_follows_its_folder_renamed_moved_and_removed() {
    let (mut core, _) = core_with(Settings::default());
    let settings = Settings {
        connection_groups: json!(["Travail", "Travail/Prod", "Perso"]),
        connection_groups_folded: vec!["Travail".into(), "Travail/Prod".into(), "Parti".into()],
        ..core.settings()
    };
    core.reload_settings(Some(core.settings()), settings, Vec::new());
    let folded = |core: &Core| core.snapshot().sidebar.connections_folded.clone();
    assert_eq!(folded(&core), ["Travail", "Travail/Prod"]);
    core.connection_folder_rename("Travail", "Clients").unwrap();
    assert_eq!(folded(&core), ["Clients", "Clients/Prod"]);
    core.connection_folder_move("Clients", Some("Perso"));
    assert_eq!(folded(&core), ["Perso/Clients", "Perso/Clients/Prod"]);
    // its own fold goes with it, and does not pass to its parent
    core.connection_folder_remove("Perso/Clients");
    assert_eq!(folded(&core), ["Perso/Prod"]);

    // the file changed by hand while Hold runs: the folds alone
    let read = Settings {
        connection_groups_folded: vec!["Perso".into()],
        ..core.settings()
    };
    core.reload_settings(Some(core.settings()), read, Vec::new());
    assert_eq!(folded(&core), ["Perso"]);
}
