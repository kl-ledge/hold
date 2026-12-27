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
    SecretSlot,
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
fn core_with(settings: Settings) -> (Core, Arc<MemoryStore>) {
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
        !snapshot.connections_settings,
        "until Paramètres › Connexions"
    );
    let json = serde_json::to_value(&snapshot).unwrap();
    assert!(json.get("offeredKinds").is_some());
    assert_eq!(json["connectionsSettings"], json!(false));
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
    assert_eq!(core.connection_group_add("TRAVAIL").unwrap(), "TRAVAIL");
    assert_eq!(
        core.connection_group_add("travail").unwrap_err(),
        "Un groupe porte déjà ce nom."
    );
    assert!(core.connection_place(b, Some("TRAVAIL"), 0));
    assert_eq!(names(&core), ["a", "b"], "those without a group first");
    core.connection_group_rename("TRAVAIL", "CLIENTS").unwrap();
    assert_eq!(
        core.connection(b).unwrap().group.as_deref(),
        Some("CLIENTS")
    );
    core.connection_group_remove("CLIENTS");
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
