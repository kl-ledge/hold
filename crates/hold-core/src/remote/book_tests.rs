use serde_json::json;

use super::*;
use crate::remote::connection::{ConnectionSettings, FtpTls, SftpAuth, SmbAccount};
use crate::remote::{MemoryStore, Secret};
use crate::settings::{Settings, merged};

fn sftp(name: &str, host: &str, user: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), name, RemoteKind::Sftp);
    c.settings = ConnectionSettings::Sftp {
        host: host.into(),
        port: 22,
        user: user.into(),
        auth: SftpAuth::Agent,
        key: String::new(),
    };
    c
}

fn s3(name: &str, bucket: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), name, RemoteKind::S3);
    if let ConnectionSettings::S3 { bucket: b, .. } = &mut c.settings {
        *b = bucket.into();
    }
    c
}

fn smb(name: &str, share: &str, account: SmbAccount, user: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Saved(0), name, RemoteKind::Smb);
    c.settings = ConnectionSettings::Smb {
        share: share.into(),
        account,
        user: user.into(),
        letter: None,
    };
    c
}

const ALL: &[RemoteKind] = &RemoteKind::ALL;

/// Windows takes one account a server (decision 50).
#[test]
fn a_second_account_on_the_same_server_is_refused() {
    let mut book = Book::default();
    let other = SmbAccount::Other;
    let first = book
        .create(smb("photos", r"\\nas\photos", other, r"NAS\jdupont"))
        .unwrap();
    let refused = book.create(smb("films", r"\\NAS\films", other, r"NAS\autre"));
    let Err(BookError::Fields(errors)) = refused else {
        panic!("refused")
    };
    assert_eq!(errors[0].field, Field::Share);
    assert_eq!(
        errors[0].text,
        r"\\NAS a déjà une connexion avec NAS\jdupont : Windows n'accepte qu'un compte par serveur."
    );
    // the same account (whatever its case), the Windows account, another server: taken
    (book.create(smb("films", r"\\nas\films", other, r"nas\JDUPONT"))).unwrap();
    let windows = smb("nas", r"\\nas", SmbAccount::Windows, "");
    book.create(windows).unwrap();
    (book.create(smb("dev", r"\\dev\depot", other, r"DEV\autre"))).unwrap();
    // « photos » may not change its account while « films » keeps NAS\jdupont
    let changed = smb("photos", r"\\nas\photos", other, r"NAS\autre");
    let Err(BookError::Fields(_)) = book.apply(first, changed) else {
        panic!("refused")
    };
}

#[test]
fn ids_are_given_in_order_and_never_reused() {
    let mut book = Book::default();
    let a = book.create(sftp("a", "h", "u")).unwrap();
    let b = book.create(sftp("b", "h", "u")).unwrap();
    assert_eq!((a, b), (ConnectionId::Saved(1), ConnectionId::Saved(2)));
    book.delete(b, &MemoryStore::default()).unwrap();
    let c = book.create(sftp("c", "h", "u")).unwrap();
    assert_eq!(c, ConnectionId::Saved(3));
    // and after a save and a read
    let mut settings = Settings::default();
    book.delete(c, &MemoryStore::default()).unwrap();
    book.write(&mut settings);
    let mut again = Book::read(&settings);
    assert_eq!(
        again.create(sftp("d", "h", "u")).unwrap(),
        ConnectionId::Saved(4)
    );
}

#[test]
fn create_refuses_with_the_spec_texts() {
    let mut book = Book::default();
    book.create(sftp("vps-prod", "h", "u")).unwrap();
    let Err(BookError::Fields(errors)) = book.create(sftp("VPS-prod", "", "u")) else {
        panic!("refused")
    };
    let texts: Vec<&str> = errors.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["Ce nom est déjà pris.", "Indiquez un hôte."]);
    assert_eq!(book.connections().len(), 1);
}

#[test]
fn apply_changes_the_name_everywhere_and_says_when_the_session_keeps_the_old_settings() {
    let mut book = Book::default();
    let id = book.create(sftp("vps-prod", "h", "deploy")).unwrap();
    let mut renamed = book.find(id).unwrap().clone();
    renamed.name = "vps-production".into();
    renamed.group = Some(" TRAVAIL ".into());
    assert_eq!(book.apply(id, renamed), Ok(false));
    assert_eq!(book.name_of(id), Some("vps-production"));
    assert_eq!(book.groups(), ["TRAVAIL"]);
    let mut moved = book.find(id).unwrap().clone();
    moved.settings = sftp("x", "autre-hote", "deploy").settings;
    assert_eq!(book.apply(id, moved), Ok(true));
    // its own name is not taken by itself
    let same = book.find(id).unwrap().clone();
    assert_eq!(book.apply(id, same), Ok(false));
    assert_eq!(
        book.apply(ConnectionId::Saved(9), sftp("z", "h", "u")),
        Err(BookError::Unknown)
    );
}

#[test]
fn duplicate_names_the_copy_and_puts_it_after() {
    let mut book = Book::default();
    let a = book.create(sftp("vps", "h", "u")).unwrap();
    book.create(sftp("other", "h", "u")).unwrap();
    let b = book.duplicate(a).unwrap();
    let c = book.duplicate(a).unwrap();
    let names: Vec<&str> = book.connections().iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["vps", "vps (3)", "vps (2)", "other"]);
    assert_eq!((b, c), (ConnectionId::Saved(3), ConnectionId::Saved(4)));
}

#[test]
fn delete_forgets_its_secrets_and_only_its() {
    let store = MemoryStore::default();
    let mut book = Book::default();
    let a = book.create(sftp("a", "h", "u")).unwrap();
    let b = book.create(sftp("b", "h", "u")).unwrap();
    assert_eq!(
        remember(
            &store,
            book.find(a).unwrap(),
            &book.find(a).unwrap().server(),
            SecretSlot::Password,
            &Secret::new("x")
        ),
        None
    );
    assert_eq!(
        remember(
            &store,
            book.find(b).unwrap(),
            &book.find(b).unwrap().server(),
            SecretSlot::Password,
            &Secret::new("y")
        ),
        None
    );
    let (gone, alert) = book.delete(a, &store).unwrap();
    assert_eq!((gone.id, alert), (a, None));
    assert_eq!(store.targets(), ["Hold/c2/password"]);
    // Windows refusing does not keep the connection
    store.fail_with(Some("élément introuvable (1168)"));
    let (_, alert) = book.delete(b, &store).unwrap();
    assert_eq!(
        alert.as_deref(),
        Some(
            "Les secrets retenus n'ont pas pu être effacés : Windows a répondu élément introuvable (1168). Ils restent dans le Gestionnaire d'identification de Windows."
        )
    );
    assert!(book.connections().is_empty());
}

#[test]
fn a_store_error_does_not_block_and_gives_the_alert_line() {
    let store = MemoryStore::default();
    store.fail_with(Some("le profil itinérant n'est pas disponible"));
    let mut c = sftp("x", "h", "u");
    c.id = ConnectionId::Saved(1);
    let alert = remember(
        &store,
        &c,
        &c.server(),
        SecretSlot::Password,
        &Secret::new("x"),
    );
    assert_eq!(
        alert.as_deref(),
        Some(
            "Le mot de passe n'a pas pu être retenu : Windows a répondu le profil itinérant n'est pas disponible."
        )
    );
}

#[test]
fn arranging() {
    let mut book = Book::default();
    let a = book.create(sftp("a", "h", "u")).unwrap();
    let b = book.create(sftp("b", "h", "u")).unwrap();
    let mut c = sftp("c", "h", "u");
    c.group = Some("TRAVAIL".into());
    let c = book.create(c).unwrap();
    let shown = |book: &Book| {
        book.displayed()
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&book), ["a", "b", "c"]);
    assert!(book.move_by(b, -1));
    assert!(!book.move_by(b, -1), "first of its group");
    assert!(!book.move_by(c, -1), "Alt ↑ stays in its group");
    assert_eq!(shown(&book), ["b", "a", "c"]);
    // dragged into TRAVAIL, first
    assert!(book.place(a, Some("travail"), 0));
    assert_eq!(book.find(a).unwrap().group.as_deref(), Some("TRAVAIL"));
    assert_eq!(shown(&book), ["b", "a", "c"]);
    assert!(book.place(b, Some("TRAVAIL"), 9));
    assert_eq!(shown(&book), ["a", "c", "b"]);
}

#[test]
fn folders_never_lose_a_connection() {
    let mut book = Book::default();
    let mut c = sftp("a", "h", "u");
    c.group = Some("travail/Prod".into());
    let a = book.create(c).unwrap();
    assert_eq!(book.groups(), ["travail", "travail/Prod"]);
    assert_eq!(book.folder_rename("travail", "Bureau").unwrap(), "Bureau");
    assert_eq!(book.find(a).unwrap().group.as_deref(), Some("Bureau/Prod"));
    book.folder_remove("Bureau/Prod");
    assert_eq!(book.find(a).unwrap().group.as_deref(), Some("Bureau"));
    book.folder_remove("Bureau");
    assert_eq!(book.find(a).unwrap().group, None);
    assert!(book.groups().is_empty());
}

#[test]
fn moved_and_merged_folders_keep_every_connection_in_sight() {
    let mut book = Book::default();
    for (name, group) in [
        ("a", "Clients/Prod"),
        ("b", "Perso"),
        ("c", "Perso/Archive/prod"),
        ("d", "Perso/Archive/PROD/Web"),
    ] {
        let mut c = sftp(name, "h", "u");
        c.group = Some(group.into());
        book.create(c).unwrap();
    }
    let held = |book: &Book| {
        for c in book.connections() {
            let group = c.group.as_ref().expect("still in a folder");
            assert!(book.groups().contains(group), "{group}");
        }
        assert_eq!(book.displayed().len(), book.connections().len());
    };
    let moved = book.folder_move("Clients", Some("Perso/Archive"));
    assert_eq!(moved.as_deref(), Some("Perso/Archive/Clients"));
    held(&book);
    assert_eq!(
        book.folder_move("Perso/Archive/Clients/Prod", Some("Perso"))
            .as_deref(),
        Some("Perso/Prod")
    );
    held(&book);
    // its « prod » meets the « Prod » one level up, written in another case
    book.folder_remove("Perso/Archive");
    held(&book);
    let group = |i: usize| book.connections()[i].group.as_deref();
    assert_eq!(group(2), Some("Perso/Prod"));
    assert_eq!(group(3), Some("Perso/Prod/Web"));
}

#[test]
fn todays_groups_are_read_as_paths() {
    let settings = Settings {
        connection_groups: json!(["Travail", "travail / Prod", "//", "Vide"]),
        connections: json!([
            {"id": "c1", "kind": "sftp", "name": "a", "host": "h", "user": "u", "group": "TRAVAIL/prod"},
            {"id": "c2", "kind": "sftp", "name": "b", "host": "h", "user": "u", "group": " / "}
        ]),
        ..Settings::default()
    };
    let book = Book::read(&settings);
    assert_eq!(book.groups(), ["Travail", "Travail/Prod", "Vide"]);
    let group = |i: usize| book.connections()[i].group.as_deref();
    assert_eq!((group(0), group(1)), (Some("Travail/Prod"), None));
}

#[test]
fn nothing_typed_is_an_address_of_a_kind_not_offered() {
    let mut book = Book::default();
    book.create(sftp("vps-prod", "vps-prod.exemple.fr", "deploy"))
        .unwrap();
    for text in [
        "sftp://vps-prod/var/www",
        "s3://photos/x",
        "ftps://h/",
        "sftp://h:0/",
        r"C:\x",
    ] {
        assert_eq!(
            book.resolve(text, &[crate::remote::RemoteKind::Smb]),
            None,
            "{text}"
        );
    }
}

#[test]
fn a_typed_address_names_its_connection() {
    let mut book = Book::default();
    let vps = book
        .create(sftp("vps-prod", "vps-prod.exemple.fr", "deploy"))
        .unwrap();
    let saved = |path: &str| {
        Some(Ok(Resolved::Saved(RemoteLocation {
            kind: RemoteKind::Sftp,
            connection: vps,
            path: path.into(),
        })))
    };
    assert_eq!(
        book.resolve("sftp://vps-prod/var/www", ALL),
        saved("/var/www")
    );
    assert_eq!(book.resolve("sftp://VPS-PROD/var", ALL), saved("/var"));
    // by host and user: the same connection
    assert_eq!(
        book.resolve("sftp://deploy@vps-prod.exemple.fr/x", ALL),
        saved("/x")
    );
    assert_eq!(
        book.resolve("sftp://deploy@vps-prod.exemple.fr:22/x", ALL),
        saved("/x")
    );
    // another user, another port: none
    let typed = book.resolve("sftp://root@vps-prod.exemple.fr/x", ALL);
    assert!(matches!(typed, Some(Ok(Resolved::Typed(_)))));
    assert!(matches!(
        book.resolve("sftp://deploy@vps-prod.exemple.fr:2222/", ALL),
        Some(Ok(Resolved::Typed(_)))
    ));
    // two: the candidates
    let twin = book
        .create(sftp("twin", "vps-prod.exemple.fr", "deploy"))
        .unwrap();
    assert_eq!(
        book.resolve("sftp://deploy@vps-prod.exemple.fr/", ALL),
        Some(Ok(Resolved::Candidates(vec![vps, twin])))
    );
    // a name of another kind is not this one's
    assert!(matches!(
        book.resolve("ftp://vps-prod/", ALL),
        Some(Ok(Resolved::Typed(_)))
    ));
    // a wrong address of an offered kind is refused with its text
    assert_eq!(
        book.resolve("sftp://h:0/", ALL),
        Some(Err("Le port est un nombre de 1 à 65535.".into()))
    );
}

#[test]
fn s3_with_a_fixed_bucket_opens_it_at_its_root_and_refuses_another() {
    let mut book = Book::default();
    let id = book.create(s3("aws-perso", "photos-famille")).unwrap();
    assert_eq!(
        book.resolve("s3://aws-perso/photos-famille/2026/Noël 01.jpg", ALL),
        Some(Ok(Resolved::Saved(RemoteLocation {
            kind: RemoteKind::S3,
            connection: id,
            path: "/photos-famille/2026/Noël 01.jpg".into(),
        })))
    );
    assert_eq!(
        book.resolve("s3://aws-perso/2026/Noël 01.jpg", ALL),
        Some(Err("aws-perso est limitée au bucket photos-famille.".into()))
    );
    // its root is its bucket, also when it is named after it (recette 5.1)
    for typed in ["s3://aws-perso/", "s3://aws-perso"] {
        assert_eq!(
            book.resolve(typed, ALL),
            Some(Ok(Resolved::Saved(RemoteLocation {
                kind: RemoteKind::S3,
                connection: id,
                path: "/photos-famille".into(),
            }))),
            "{typed}"
        );
    }
    let named = book.create(s3("recette", "recette")).unwrap();
    assert_eq!(
        book.resolve("s3://recette/", ALL),
        Some(Ok(Resolved::Saved(RemoteLocation {
            kind: RemoteKind::S3,
            connection: named,
            path: "/recette".into(),
        })))
    );
    let open = book.create(s3("aws-tout", "")).unwrap();
    let Some(Ok(Resolved::Saved(at))) = book.resolve("s3://aws-tout/docs/rapport%20final.pdf", ALL)
    else {
        panic!()
    };
    assert_eq!(
        (at.connection, at.path.as_str(), at.bucket()),
        (open, "/docs/rapport%20final.pdf", Some("docs"))
    );
}

#[test]
fn settings_keep_connections_without_a_secret_and_an_earlier_hold_keeps_them() {
    let store = MemoryStore::default();
    let mut book = Book::default();
    let mut c = sftp("vps-prod", "h", "deploy");
    c.settings = ConnectionSettings::Sftp {
        host: "h".into(),
        port: 22,
        user: "deploy".into(),
        auth: SftpAuth::Password,
        key: String::new(),
    };
    let id = book.create(c).unwrap();
    let secret = "S3cr3t-Hunter2-Zq9";
    assert_eq!(
        remember(
            &store,
            book.find(id).unwrap(),
            &book.find(id).unwrap().server(),
            SecretSlot::Password,
            &Secret::new(secret)
        ),
        None
    );
    let mut settings = Settings::default();
    book.write(&mut settings);
    let file = serde_json::to_string(&settings).unwrap();
    assert!(!file.contains(secret), "{file}");
    assert!(file.contains("\"connections\""));
    // read back
    let read = Book::read(&serde_json::from_str(&file).unwrap());
    assert_eq!(read.connections(), book.connections());
    // an earlier Hold (no such field) rewriting the file keeps the three keys
    let document: Value = serde_json::from_str(&file).unwrap();
    let earlier = Settings {
        connections: Value::Null,
        connection_groups: Value::Null,
        next_connection_id: Value::Null,
        ..settings.clone()
    };
    let rewritten = merged(&document, &earlier);
    for key in ["connections", "connectionGroups", "nextConnectionId"] {
        assert_eq!(rewritten[key], document[key], "{key}");
    }
}

#[test]
fn no_connection_writes_no_key() {
    let mut settings = Settings::default();
    Book::default().write(&mut settings);
    let file = serde_json::to_value(&settings).unwrap();
    for key in ["connections", "connectionGroups", "nextConnectionId"] {
        assert!(file.get(key).is_none(), "{key}");
    }
}

#[test]
fn entries_written_by_hand_are_mended_and_unknown_ones_kept() {
    let settings: Settings = serde_json::from_value(json!({
        "connections": [
            {"id": "c2", "name": "nas", "kind": "smb", "share": "\\\\nas"},
            {"id": "c2", "name": "NAS", "kind": "sftp", "host": "h", "group": "PERSO"},
            {"id": "c7", "name": "dav", "kind": "webdav"},
            {"id": "c3", "name": " a/b ", "kind": "ftp", "host": "h"},
            {"id": "c4", "name": "", "kind": "s3"}
        ],
        "connectionGroups": ["TRAVAIL"],
        "nextConnectionId": 1
    }))
    .unwrap();
    let book = Book::read(&settings);
    let seen: Vec<(String, String)> = (book.connections().iter())
        .map(|c| (c.id.to_string(), c.name.clone()))
        .collect();
    let want = [
        ("c2", "nas"),
        ("c8", "NAS (2)"),
        ("c3", "a-b"),
        ("c4", "c4"),
    ];
    assert_eq!(seen, want.map(|(a, b)| (a.to_string(), b.to_string())));
    assert_eq!(book.groups(), ["TRAVAIL", "PERSO"]);
    let mut out = Settings::default();
    book.write(&mut out);
    // the webdav entry stays, at the end, as written; the next id is above c8
    assert_eq!(
        out.connections[4],
        json!({"id": "c7", "name": "dav", "kind": "webdav"})
    );
    assert_eq!(out.next_connection_id, json!(9));
}

#[test]
fn the_delete_question_and_the_applied_line() {
    use SecretSlot::*;
    assert_eq!(
        delete_question("vps-prod", 2, 1, &[Password]),
        "Supprimer vps-prod ? 2 onglets y sont ouverts, 1 copie est en cours. Son mot de passe retenu est effacé."
    );
    assert_eq!(
        delete_question("vps-prod", 0, 0, &[]),
        "Supprimer vps-prod ?"
    );
    assert_eq!(
        delete_question("aws", 1, 3, &[SecretKey]),
        "Supprimer aws ? 1 onglet y est ouvert, 3 copies sont en cours. Sa clé secrète retenue est effacée."
    );
    assert_eq!(
        delete_question("x", 0, 0, &[Password, Passphrase]),
        "Supprimer x ? Son mot de passe et sa phrase de passe retenus sont effacés."
    );
    assert_eq!(
        applied_line(true, 1),
        "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion · 1 copie en cours continue."
    );
    assert_eq!(applied_line(false, 1), "Appliqué.");
    assert_eq!(
        applied_line(true, 0),
        "Appliqué. La session ouverte garde les anciens réglages jusqu'à la déconnexion."
    );
}

#[test]
fn a_kept_secret_goes_only_to_its_server() {
    let store = MemoryStore::default();
    let mut book = Book::default();
    let id = book.create(sftp("vps", "vps-old", "deploy")).unwrap();
    let old = book.find(id).unwrap().clone();
    assert_eq!(
        remember(
            &store,
            &old,
            &old.server(),
            SecretSlot::Password,
            &Secret::new("hunter2")
        ),
        None
    );
    assert_eq!(
        recall(&store, &old, &old.server(), SecretSlot::Password)
            .unwrap()
            .unwrap()
            .expose(),
        "hunter2"
    );
    // settings.json reset or restored: the same c1 now names another server
    let mut other = sftp("vps", "203.0.113.10", "root");
    other.id = id;
    assert_eq!(
        recall(&store, &other, &other.server(), SecretSlot::Password).unwrap(),
        None
    );
    assert!(
        store.targets().is_empty(),
        "the old secret is removed, never sent"
    );
}

#[test]
fn a_connection_of_a_day_keeps_no_secret() {
    let store = MemoryStore::default();
    let mut day = sftp("x", "203.0.113.10", "deploy");
    day.id = ConnectionId::Typed(1);
    assert_eq!(
        remember(
            &store,
            &day,
            &day.server(),
            SecretSlot::Password,
            &Secret::new("hunter2")
        ),
        None
    );
    assert!(store.targets().is_empty(), "{:?}", store.targets());
    assert_eq!(
        recall(&store, &day, &day.server(), SecretSlot::Password).unwrap(),
        None
    );
}

/// « jdupont », « NAS\\jdupont » and « jdupont@nas.lan » are one account on « nas »: not a second
/// one (review-qa, PR 3, finding 4).
#[test]
fn one_account_written_three_ways_is_not_a_second_one() {
    use super::same_account;
    assert!(same_account("nas", "jdupont", r"NAS\jdupont"));
    assert!(same_account("nas", "JDupont@dom.lan", r"DOM\jdupont"));
    assert!(!same_account("nas", "jdupont", r"DOM\jdupont"));
    assert!(!same_account("nas", r"NAS\jdupont", r"NAS\autre"));
}

/// A saved FTP connection of `settings.json` on `srv.exemple.lan`, its encryption `tls`, its port
/// `port` when one is written; and the book that holds it.
fn ftp_book(tls: &str, port: Option<u16>) -> (Book, ConnectionId, u16) {
    let mut written = json!({"id": "c1", "name": "depot", "kind": "ftp",
        "host": "srv.exemple.lan", "user": "moi", "tls": tls});
    if let Some(port) = port {
        written["port"] = port.into();
    }
    let c = Connection::read(&written).unwrap();
    let ConnectionSettings::Ftp { port, tls, .. } = c.settings else {
        panic!("{c:?}")
    };
    let mut book = Book::default();
    let id = book.create(c).unwrap();
    (book, id, tls.port(port))
}

fn on(book: &Book, address: &str) -> Option<ConnectionId> {
    match book.resolve(address, ALL) {
        Some(Ok(Resolved::Saved(at))) => Some(at.connection),
        _ => None,
    }
}

/// Implicit FTPS without a port is on 990 (rule validated by Ledge for PR 12).
#[test]
fn implicit_ftps_without_a_port_is_on_990() {
    assert_eq!(FtpTls::Implicit.default_port(), 990);
    let (book, id, port) = ftp_book("implicit", None);
    assert_eq!(port, 990);
    assert_eq!(on(&book, "ftps://moi@srv.exemple.lan/www"), Some(id));
    assert_eq!(on(&book, "ftps://moi@srv.exemple.lan:990/www"), Some(id));
    assert_eq!(on(&book, "ftps://moi@srv.exemple.lan:21/www"), None);
}

/// A port written is kept, `:21` in implicit FTPS too.
#[test]
fn implicit_ftps_on_21_written_stays_on_21() {
    let (book, id, port) = ftp_book("implicit", Some(21));
    assert_eq!(port, 21);
    assert_eq!(on(&book, "ftps://moi@srv.exemple.lan:21/www"), Some(id));
    assert_eq!(on(&book, "ftps://moi@srv.exemple.lan/www"), None);
}

/// Explicit FTPS (and plain FTP) without a port is on 21.
#[test]
fn explicit_ftps_without_a_port_is_on_21() {
    for tls in ["explicit", "none"] {
        let (book, id, port) = ftp_book(tls, None);
        assert_eq!(port, 21, "{tls}");
        assert_eq!(
            on(&book, "ftps://moi@srv.exemple.lan/www"),
            Some(id),
            "{tls}"
        );
        assert_eq!(
            on(&book, "ftp://moi@srv.exemple.lan:21/www"),
            Some(id),
            "{tls}"
        );
        assert_eq!(
            on(&book, "ftps://moi@srv.exemple.lan:990/www"),
            None,
            "{tls}"
        );
    }
    // an address typed without a connection: never implicit, on 21
    let typed = Connection::typed(
        ConnectionId::Typed(1),
        &crate::remote::Address::parse("ftps://moi@srv.exemple.lan/").unwrap(),
    );
    assert!(matches!(
        typed.settings,
        ConnectionSettings::Ftp {
            port: None,
            tls: FtpTls::Explicit,
            ..
        }
    ));
}

/// A port never written stays unwritten: saved, read back and written again, it is still the
/// encryption's, so that choosing implicit FTPS later moves it to 990 (rule 1); a port written,
/// `:21` included, stays written whatever the encryption (lead, from dev-back2's note on PR 12).
#[test]
fn an_unwritten_ftp_port_follows_the_encryption_after_saving() {
    let (book, id, port) = ftp_book("explicit", None);
    assert_eq!(port, 21);
    let saved = book.find(id).unwrap();
    let written = saved.write();
    assert!(written.get("port").is_none(), "{written}");
    let mut again = Connection::read(&written).unwrap();
    let ConnectionSettings::Ftp { port, tls, .. } = &mut again.settings else {
        panic!("{again:?}")
    };
    assert_eq!(*port, None);
    *tls = FtpTls::Implicit;
    assert_eq!(tls.port(*port), 990);
    assert_eq!(again.server(), "ftp://moi@srv.exemple.lan:990");
    // written: kept, and written again
    let (book, id, port) = ftp_book("explicit", Some(21));
    assert_eq!(port, 21);
    let written = book.find(id).unwrap().write();
    assert_eq!(written["port"], 21);
    let mut again = Connection::read(&written).unwrap();
    let ConnectionSettings::Ftp { port, tls, .. } = &mut again.settings else {
        panic!("{again:?}")
    };
    *tls = FtpTls::Implicit;
    assert_eq!(tls.port(*port), 21);
}

#[test]
fn a_connection_keeps_its_bastion() {
    for kind in RemoteKind::ALL {
        for written in ["b1", "zz9"] {
            let value = json!({"id": "c1", "name": "x", "kind": kind, "bastion": written});
            let c = Connection::read(&value).unwrap();
            assert_eq!(c.bastion.as_deref(), Some(written), "{kind:?}");
            assert!(c.extra.is_empty());
            assert_eq!(c.write()["bastion"], json!(written));
        }
        let c = Connection::new(ConnectionId::Saved(1), "x", kind);
        assert_eq!(c.bastion, None);
        assert!(c.write().get("bastion").is_none(), "{kind:?}");
    }
    // unreadable by hand: never taken for « none »
    let read = |v: Value| Connection::read(&json!({"id": "c1", "kind": "sftp", "bastion": v}));
    assert_eq!(read(json!(3)).unwrap().bastion.as_deref(), Some("3"));
    assert_eq!(read(Value::Null).unwrap().bastion, None);

    let mut book = Book::default();
    let mut draft = sftp("a", "h", "u");
    draft.bastion = Some("b1".into());
    let id = book.create(draft.clone()).unwrap();
    let copy = book.duplicate(id).unwrap();
    assert_eq!(book.find(copy).unwrap().bastion.as_deref(), Some("b1"));
    // another bastion is another way to the server: an open session keeps the old one
    draft.bastion = None;
    assert!(book.apply(id, draft).unwrap());
}
