//! A pane on a remote source (sources distantes, PR 4; spec, « Le volet sur une source
//! distante »): chip, path line, side, summary, tab title and address.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::tests::{Feed, dir, file, tab_view};
use super::*;
use crate::remote::{ConnectionId, Health, MemoryStore, RemoteKind};
use crate::settings::Settings;

const C1: ConnectionId = ConnectionId::Saved(1);

/// A state with the connection `c1` of `connection`, its kind offered, opened at `path` and
/// listed with `entries`.
fn opened(
    connection: serde_json::Value,
    kind: RemoteKind,
    path: &str,
    entries: Vec<crate::entry::Entry>,
) -> Core {
    opened_at(connection, kind, path, entries).0
}

/// [`opened`], with the attempt its session opened at.
fn opened_at(
    connection: serde_json::Value,
    kind: RemoteKind,
    path: &str,
    entries: Vec<crate::entry::Entry>,
) -> (Core, u64) {
    let settings = Settings {
        connections: json!([connection]),
        ..Settings::default()
    };
    let offered: &'static [RemoteKind] = match kind {
        RemoteKind::Sftp => &[RemoteKind::Sftp],
        RemoteKind::Ftp => &[RemoteKind::Ftp],
        RemoteKind::S3 => &[RemoteKind::S3],
        RemoteKind::Smb => &[RemoteKind::Smb],
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered,
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, C1);
    let attempt = fx.connect[0].attempt;
    let path = path.to_string();
    let fx = core.on_remote_open(C1, attempt, Ok(()));
    let mut feed = Feed::of(&fx);
    assert!(
        feed.job.dir.to_string_lossy().ends_with(&path),
        "opened at {path}"
    );
    feed.batch(&mut core, entries, true);
    (core, attempt)
}

fn vps() -> serde_json::Value {
    json!({ "id": "c1", "name": "vps-prod", "kind": "sftp", "host": "vps-prod.exemple.fr",
            "user": "deploy", "auth": "agent", "start": "/var/www/site" })
}

#[test]
fn a_remote_pane_shows_its_connection_where_a_drive_would_be() {
    let core = opened(
        vps(),
        RemoteKind::Sftp,
        "/var/www/site",
        vec![dir("assets"), file("index.html", 2048)],
    );
    let tab = tab_view(&core);
    assert_eq!(tab.drive, "vps-prod", "the chip: the connection's name");
    let crumbs: Vec<(&str, &str)> = tab
        .crumbs
        .iter()
        .map(|c| (c.name.as_str(), c.path.as_str()))
        .collect();
    assert_eq!(
        crumbs,
        [
            ("vps-prod", "<sftp c1>/"),
            ("var", "<sftp c1>/var"),
            ("www", "<sftp c1>/var/www"),
            ("site", "<sftp c1>/var/www/site"),
        ]
    );
    assert_eq!(
        tab.free.as_deref(),
        Some("sftp"),
        "the server gives no free space"
    );
    assert_eq!(
        tab.summary,
        "1 dossier · 1 fichier, 2,0\u{a0}Ko · sur vps-prod"
    );
    let s = core.snapshot();
    let pane = &s.panes[s.active_pane];
    assert_eq!(pane.tabs[pane.active_tab].title, "site");
    assert_eq!(
        pane.tabs[pane.active_tab].kind,
        Some(RemoteKind::Sftp),
        "its icon"
    );
    assert_eq!(s.prompt, "sftp://vps-prod/var/www/site>");
}

#[test]
fn a_lost_connection_says_hors_ligne() {
    let mut core = opened(
        vps(),
        RemoteKind::Sftp,
        "/var/www/site",
        vec![dir("assets")],
    );
    core.on_remote_health(C1, Health::Lost { tries: 1 });
    let tab = tab_view(&core);
    assert_eq!(tab.free.as_deref(), Some("sftp · hors ligne"));
    assert!(tab.summary.ends_with(" · hors ligne"), "{}", tab.summary);
}

#[test]
fn ftp_s3_and_the_root_have_their_own_words() {
    let ftp = |tls: &str| {
        opened(
            json!({ "id": "c1", "name": "ovh-perso", "kind": "ftp", "host": "ftp.cluster021.web.exemple.fr",
                    "user": "moiperso", "tls": tls, "start": "" }),
            RemoteKind::Ftp,
            "/",
            vec![dir("www")],
        )
    };
    let core = ftp("explicit");
    let tab = tab_view(&core);
    assert_eq!(tab.free.as_deref(), Some("ftps"));
    assert_eq!(
        core.snapshot().prompt,
        "ftps://ovh-perso/>",
        "the address says ftps too"
    );
    assert_eq!(tab.crumbs.len(), 1, "at the root, the connection alone");
    let s = core.snapshot();
    let pane = &s.panes[s.active_pane];
    assert_eq!(
        pane.tabs[pane.active_tab].title, "ovh-perso",
        "the root's tab: the connection's name"
    );
    assert_eq!(tab_view(&ftp("none")).free.as_deref(), Some("ftp"));
    let core = opened(
        json!({ "id": "c1", "name": "aws-perso", "kind": "s3", "region": "eu-west-3",
                "bucket": "photos-famille", "start": "" }),
        RemoteKind::S3,
        "/photos-famille",
        vec![dir("2026")],
    );
    let tab = tab_view(&core);
    assert_eq!(tab.free.as_deref(), Some("s3 · eu-west-3"));
    assert_eq!(tab.summary, "1 dossier · 0 fichier, 0\u{a0}o · bucket s3");
}

#[test]
fn a_local_pane_is_as_before() {
    let core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    assert_eq!(core.remote_pane(std::path::Path::new(r"D:\Projets")), None);
    assert_eq!(
        core.remote_pane(std::path::Path::new(r"\\nas\photos")),
        None,
        "SMB keeps the lot 1 pane"
    );
}

#[test]
fn cards_and_the_copy_window_write_a_server_as_its_address() {
    let core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    assert_eq!(
        core.with_addresses("3 dossiers → <sftp c1>/var/www/site"),
        "3 dossiers → sftp://vps-prod/var/www/site"
    );
    // (a local path, and a `<` that heads no source, stay as they are)
    assert_eq!(
        core.with_addresses(r"a<b.txt → D:\Archives"),
        r"a<b.txt → D:\Archives"
    );
    let received = crate::ops::Work::Transfer {
        mode: crate::ops::Mode::Copy,
        sources: vec![crate::ops::Source {
            path: PathBuf::from("<sftp c1>/var/www/site/index.html"),
            name: "index.html".to_string(),
            is_dir: false,
        }],
        dest: PathBuf::from(r"D:\Projets"),
        folder: true,
        on_conflict: crate::ops::OnConflict::Ask,
        answers: Vec::new(),
        asked: Vec::new(),
        flat: None,
    };
    assert_eq!(core.received_from(&received).as_deref(), Some("vps-prod"));
    let field = |value: &str| crate::ops::view::FieldView {
        value: value.to_string(),
        select: [0, 0],
    };
    assert_eq!(
        core.replaced_is_lost(Some(&field(r"<sftp c1>/var/www/site\")))
            .as_deref(),
        Some(
            "Sur vps-prod, un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé."
        ),
        "its rename not known yet: the prudent line"
    );
    assert_eq!(core.replaced_is_lost(Some(&field(r"E:\Sauvegarde\"))), None);
}

/// Connexions in the sidebar (PR 6): offered with a remote kind, its row lit when the active pane
/// is on the connection; left out of the bar and of Paramètres while no kind is offered.
#[test]
fn the_sidebar_offers_connexions_and_lights_the_pane_s_connection() {
    use crate::settings::SectionId;
    let ids = |core: &Core| -> Vec<SectionId> {
        (core.snapshot().sidebar.settings.sections.iter())
            .map(|s| s.id)
            .collect()
    };
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    assert!(ids(&core).contains(&SectionId::Connections));
    assert_eq!(core.snapshot().sidebar.lit, None, "unchecked by default");
    core.apply_setting(SettingChange::SidebarSectionShown(SectionSwitch {
        id: SectionId::Connections,
        on: true,
    }));
    assert_eq!(
        core.snapshot().sidebar.lit.as_deref(),
        Some("connection:c1")
    );

    // no remote kind offered (SMB is, since PR 5): no Connexions section
    let plain = Core::new(
        Settings::default(),
        PathBuf::from(r"D:\Projets"),
        Env {
            offered: &[],
            ..Env::plain()
        },
    );
    assert!(!ids(&plain).contains(&SectionId::Connections));
    let view = plain.settings_view();
    let has = |p: &crate::settings::Prefs| {
        (p.sidebar.known_sections().iter()).any(|s| s.id == SectionId::Connections)
    };
    assert!(!has(&view.values.prefs) && !has(&view.defaults.prefs));
}

/// An SMB connection with a letter says it (« SMB · Z: ») and, once Windows has that letter on
/// its share, is a drive of LECTEURS only (spec l. 82, design-ux, PR 6); the letter on another
/// share, or no letter, leaves it in CONNEXIONS.
#[test]
fn an_smb_connection_whose_letter_is_connected_is_a_drive() {
    use crate::drive::{Drive, DriveKind};
    let settings = Settings {
        connections: json!([
            { "id": "c1", "name": "photos", "kind": "smb", "share": r"\\nas\photos",
              "account": "windows", "letter": "z" },
            { "id": "c2", "name": "films", "kind": "smb", "share": r"\\nas\films" },
        ]),
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered: &[RemoteKind::Smb],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let view = |core: &Core| {
        (core.snapshot().connections.list.iter())
            .map(|c| (c.letter.clone(), c.in_drives))
            .collect::<Vec<_>>()
    };
    assert_eq!(view(&core), [(Some("Z:".into()), false), (None, false)]);
    let z = |share: &str| Drive {
        root: PathBuf::from(r"Z:\"),
        letter: 'Z',
        label: String::new(),
        kind: DriveKind::Network,
        total: 0,
        free: 0,
        no_media: false,
        share: Some(share.into()),
    };
    core.set_drives(vec![z(r"\\NAS\photos")]);
    assert_eq!(view(&core), [(Some("Z:".into()), true), (None, false)]);
    core.set_drives(vec![z(r"\\nas\autre")]);
    assert_eq!(
        view(&core)[0],
        (Some("Z:".into()), false),
        "Z: on another share"
    );
}

/// The sidebar lights an SMB connection's row while the active pane is on its share or under it
/// (spec of the sidebar l.56; review-qa, PR 6 M1), not while its letter is a drive of LECTEURS.
#[test]
fn the_sidebar_lights_an_smb_connection_on_its_share() {
    use crate::drive::{Drive, DriveKind};
    use crate::settings::SectionId;
    let settings = Settings {
        connections: json!([
            { "id": "c1", "name": "films", "kind": "smb", "share": r"\\nas\films" },
            { "id": "c2", "name": "photos", "kind": "smb", "share": r"\\nas\photos",
              "account": "windows", "letter": "z" },
        ]),
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered: &[RemoteKind::Smb],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    core.apply_setting(SettingChange::SidebarSectionShown(SectionSwitch {
        id: SectionId::Connections,
        on: true,
    }));
    let lit_at = |core: &mut Core, at: &str| {
        let tab = super::tests::tab_view(core).id;
        core.navigate(tab, at);
        assert_eq!(super::tests::tab_view(core).path, at, "the pane went there");
        core.snapshot().sidebar.lit
    };
    assert_eq!(
        lit_at(&mut core, r"\\nas\films").as_deref(),
        Some("connection:c1")
    );
    assert_eq!(
        lit_at(&mut core, r"\\NAS\Films\2024").as_deref(),
        Some("connection:c1"),
        "under it, any case"
    );
    assert_eq!(
        lit_at(&mut core, r"\\nas\photos\x").as_deref(),
        Some("connection:c2")
    );
    assert_eq!(lit_at(&mut core, r"\\nas\autre"), None);
    // c2's letter connected to its share: a drive of LECTEURS, its row is not lit
    core.set_drives(vec![Drive {
        root: PathBuf::from(r"Z:\"),
        letter: 'Z',
        label: String::new(),
        kind: DriveKind::Network,
        total: 0,
        free: 0,
        no_media: false,
        share: Some(r"\\nas\photos".into()),
    }]);
    assert_ne!(
        lit_at(&mut core, r"\\nas\photos").as_deref(),
        Some("connection:c2")
    );
}

/// An FTP connection that encrypts is « FTPS » in the sidebar and the drives' window, a plain one
/// « FTP » (spec l.169, design-ux, PR 6): the snapshot says which.
#[test]
fn an_ftp_connection_says_whether_it_encrypts() {
    let settings = Settings {
        connections: json!([
            { "id": "c1", "name": "ovh-perso", "kind": "ftp", "host": "ftp.exemple.fr" },
            { "id": "c2", "name": "vieux", "kind": "ftp", "host": "ftp.exemple.fr", "tls": "implicit" },
            { "id": "c3", "name": "clair", "kind": "ftp", "host": "ftp.exemple.fr", "tls": "none" },
            { "id": "c4", "name": "vps", "kind": "sftp", "host": "vps.exemple.fr" },
        ]),
        ..Settings::default()
    };
    let core = Core::new(settings, PathBuf::from(r"D:\Projets"), Env::plain());
    let ftps: Vec<_> = (core.snapshot().connections.list.iter())
        .map(|c| c.ftps)
        .collect();
    assert_eq!(ftps, [true, true, false, false]);
}

/// A finished copy with a server says what it kept there and gives its buttons (design-ux, PR 9;
/// spec l.283–308).
#[test]
fn a_copy_with_a_server_ends_with_what_it_kept_there() {
    use super::ops::ServerEnd;
    use crate::ops::view::KeptKind;
    let core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let at = |name: &str| PathBuf::from(format!("<sftp c1>/var/www/site/{name}"));
    let end = |sources: usize, olds: &[&str], restarted| {
        core.server_end(&ServerEnd {
            verified: false,
            kept_sources: (0..sources).map(|i| at(&format!("f{i}.txt"))).collect(),
            kept_old: olds.iter().map(|o| at(o)).collect(),
            restarted,
        })
    };
    let line = |sources, olds: &[&str], restarted| end(sources, olds, restarted).0;
    let buttons = |sources, olds: &[&str]| {
        (end(sources, olds, 0).1.into_iter())
            .map(|a| (a.kind, a.label))
            .collect::<Vec<_>>()
    };
    assert_eq!(line(0, &[], 0), None);
    assert_eq!(
        line(0, &[".rapport.pdf.hold-3-ancien"], 0).as_deref(),
        Some("rapport.pdf remplacé · l'ancien est gardé sous .rapport.pdf.hold-3-ancien")
    );
    let twelve: Vec<String> = (0..12).map(|i| format!(".f{i}.hold-3-ancien")).collect();
    let twelve: Vec<&str> = twelve.iter().map(String::as_str).collect();
    assert_eq!(
        line(0, &twelve, 0).as_deref(),
        Some("12 fichiers remplacés · les anciens sont gardés à côté, en fichiers cachés")
    );
    assert_eq!(
        line(1, &[], 0).as_deref(),
        Some("Copie faite. La source sur vps-prod est gardée.")
    );
    assert_eq!(
        line(3, &[], 0).as_deref(),
        Some("Copie faite. Les 3 sources sur vps-prod sont gardées.")
    );
    assert_eq!(
        line(3, &[".a.hold-1-ancien", ".b.hold-1-ancien"], 0).as_deref(),
        Some("Copie faite. Les 3 sources et les 2 anciens remplacés sont gardés sur vps-prod.")
    );
    assert_eq!(
        line(1, &[".a.hold-1-ancien"], 0).as_deref(),
        Some("Copie faite. La source et l'ancien remplacé sont gardés sur vps-prod.")
    );
    assert_eq!(
        line(3, &[".a.hold-1-ancien"], 0).as_deref(),
        Some("Copie faite. Les 3 sources et l'ancien remplacé sont gardés sur vps-prod.")
    );
    assert_eq!(
        line(0, &[], 1).as_deref(),
        Some("1 fichier repris depuis le début")
    );
    assert_eq!(
        line(1, &[], 2).as_deref(),
        Some("Copie faite. La source sur vps-prod est gardée. · 2 fichiers repris depuis le début")
    );
    assert_eq!(buttons(0, &[]), []);
    assert_eq!(
        buttons(3, &[".a.hold-1-ancien", ".b.hold-1-ancien"]),
        [
            (
                KeptKind::Sources,
                "Supprimer les sources sur vps-prod…".to_string()
            ),
            (KeptKind::Olds, "Supprimer les 2 anciens…".to_string()),
        ]
    );
    assert_eq!(
        buttons(1, &[".a.hold-1-ancien"]),
        [
            (
                KeptKind::Sources,
                "Supprimer la source sur vps-prod…".to_string()
            ),
            (KeptKind::Olds, "Supprimer l'ancien…".to_string()),
        ]
    );
}

/// An outcome that put the old file `name` of `/etc/nginx` aside on vps-prod.
fn put_aside(names: &[&str]) -> crate::ops::Outcome {
    crate::ops::Outcome {
        kept_old: (names.iter())
            .map(|n| PathBuf::from(format!("<sftp c1>/etc/nginx/{n}")))
            .collect(),
        ..Default::default()
    }
}

/// The ids of Paramètres › « Anciens fichiers gardés », by group.
fn kept_ids(core: &Core) -> Vec<(String, Vec<String>)> {
    (core.snapshot().kept_old.into_iter())
        .map(|g| (g.name, g.items.into_iter().map(|i| i.id).collect()))
        .collect()
}

/// Every old file a replacement puts aside joins « Anciens fichiers gardés », grouped by
/// server, the most recent first; the list goes to `anciens.json` and comes back from it
/// (PR 8b3, maquette `rubriques-f4`, scène `anciens`).
#[test]
fn the_old_files_kept_on_a_server_are_listed_by_server() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    assert!(core.snapshot().kept_old.is_empty());
    let rev = core.kept_olds_revision();
    core.on_op_done(
        crate::ops::OpId(900),
        put_aside(&[".nginx.conf.hold-2c71-ancien"]),
    );
    assert_ne!(core.kept_olds_revision(), rev);
    let groups = core.snapshot().kept_old;
    assert_eq!(groups.len(), 1);
    assert_eq!(
        (groups[0].connection.as_str(), groups[0].name.as_str()),
        ("c1", "vps-prod")
    );
    let item = &groups[0].items[0];
    assert_eq!(item.name, ".nginx.conf.hold-2c71-ancien");
    assert_eq!(item.replaced, "sftp://vps-prod/etc/nginx/nginx.conf");
    assert!(item.at.contains(" à "), "{}", item.at);
    // a name Hold does not give is not one of its old files
    core.on_op_done(crate::ops::OpId(901), put_aside(&["nginx.conf"]));
    assert_eq!(kept_ids(&core)[0].1.len(), 1);
    // read back at the next launch, after what this one kept
    let json = core.kept_olds_json();
    let mut next = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    next.set_kept_olds(crate::kept_olds::KeptOlds::from_json(&json).unwrap());
    assert_eq!(kept_ids(&next), kept_ids(&core));
}

/// « Supprimer les 2 anciens… »: the « Supprimer définitivement » window with the server's
/// limit; confirmed, the deletion goes, and what went, or was already gone, leaves the list,
/// the card saying « déjà absent de vps-prod » without an error (spec l.308, `rubriques-f4`).
#[test]
fn deleting_kept_old_files_says_the_limit_and_takes_them_off_the_list() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let clock = super::ops_tests::clocked(&mut core);
    let names = [".a.hold-1-ancien", ".b.hold-2-ancien", ".c.hold-3-ancien"];
    core.on_op_done(crate::ops::OpId(900), put_aside(&names));
    let ids = kept_ids(&core)[0].1.clone();
    let a = ids
        .iter()
        .find(|i| i.ends_with("/.a.hold-1-ancien"))
        .unwrap()
        .clone();
    let b = ids
        .iter()
        .find(|i| i.ends_with("/.b.hold-2-ancien"))
        .unwrap()
        .clone();
    core.kept_old_delete(&[a.clone(), b.clone()]);
    let d = core.snapshot().dialog.expect("the window");
    assert_eq!(d.title, "Supprimer définitivement");
    assert!(d.danger);
    assert_eq!(
        d.note.as_deref(),
        Some(
            "vps-prod ne permet pas de supprimer à condition : une modification faite sur l'ancien depuis le remplacement serait perdue."
        )
    );
    let fx = core.dialog_submit("", crate::ops::OnConflict::default(), false, d.shown);
    let job = &fx.ops[0];
    let crate::ops::Work::Delete { sources, seen } = &job.work else {
        panic!("{:?}", job.work);
    };
    assert!(seen.is_empty());
    assert_eq!(
        sources.iter().map(|s| s.path.clone()).collect::<Vec<_>>(),
        vec![
            PathBuf::from("<sftp c1>/etc/nginx/.a.hold-1-ancien"),
            PathBuf::from("<sftp c1>/etc/nginx/.b.hold-2-ancien"),
        ]
    );
    core.on_op_lanes(
        job.id,
        crate::ops::queue::Lanes {
            connections: vec![C1],
            ..Default::default()
        },
    );
    // (long enough for a card)
    super::ops_tests::advance(&clock, 700);
    core.tick_ops();
    // .b was deleted outside Hold: already gone, no failure
    let outcome = crate::ops::Outcome {
        failed: vec![crate::ops::Failure {
            name: ".b.hold-2-ancien".into(),
            message: "introuvable".into(),
            check: None,
        }],
        absent: vec![PathBuf::from("<sftp c1>/etc/nginx/.b.hold-2-ancien")],
        ..Default::default()
    };
    core.on_op_done(job.id, outcome);
    assert_eq!(kept_ids(&core)[0].1.len(), 1, "only .c is left");
    let card = (core.snapshot().ops.cards.into_iter())
        .find(|c| c.id == job.id)
        .expect("its card");
    assert!(card.errors.is_empty());
    assert!(
        card.detail.ends_with(" · déjà absent de vps-prod"),
        "{}",
        card.detail
    );
}

/// A deletion that failed, or that was cancelled, leaves the old files on the list; the window
/// closed without it, nothing goes.
#[test]
fn kept_old_files_not_deleted_stay_on_the_list() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    core.on_op_done(crate::ops::OpId(900), put_aside(&[".a.hold-1-ancien"]));
    let id = kept_ids(&core)[0].1[0].clone();
    core.kept_old_delete(std::slice::from_ref(&id));
    let shown = core.snapshot().dialog.unwrap().shown;
    core.dialog_cancel(shown);
    assert!(core.snapshot().dialog.is_none());
    core.kept_old_delete(std::slice::from_ref(&id));
    let shown = core.snapshot().dialog.unwrap().shown;
    let fx = core.dialog_submit("", crate::ops::OnConflict::default(), false, shown);
    let failed = crate::ops::Outcome {
        failed: vec![crate::ops::Failure {
            name: ".a.hold-1-ancien".into(),
            message: "accès refusé".into(),
            check: None,
        }],
        ..Default::default()
    };
    core.on_op_done(fx.ops[0].id, failed);
    assert_eq!(kept_ids(&core)[0].1, vec![id]);
}

/// Two old files of one name in two folders, one already gone, the other refused: only the one
/// gone leaves the list, and the refusal stays said (review m2).
#[test]
fn kept_old_files_of_one_name_are_told_apart_by_their_path() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let olds = crate::ops::Outcome {
        kept_old: vec![
            PathBuf::from("<sftp c1>/site/a/.index.html.hold-1-ancien"),
            PathBuf::from("<sftp c1>/site/b/.index.html.hold-1-ancien"),
        ],
        ..Default::default()
    };
    core.on_op_done(crate::ops::OpId(900), olds);
    let ids = kept_ids(&core)[0].1.clone();
    core.kept_old_delete(&ids);
    let shown = core.snapshot().dialog.unwrap().shown;
    let fx = core.dialog_submit("", crate::ops::OnConflict::default(), false, shown);
    let failure = |message: &str| crate::ops::Failure {
        name: ".index.html.hold-1-ancien".into(),
        message: message.into(),
        check: None,
    };
    let done = crate::ops::Outcome {
        failed: vec![failure("introuvable"), failure("accès refusé")],
        absent: vec![PathBuf::from("<sftp c1>/site/a/.index.html.hold-1-ancien")],
        ..Default::default()
    };
    let job = fx.ops[0].id;
    core.on_op_lanes(
        job,
        crate::ops::queue::Lanes {
            connections: vec![C1],
            ..Default::default()
        },
    );
    core.on_op_done(job, done);
    assert_eq!(
        kept_ids(&core)[0].1,
        vec!["c1:/site/b/.index.html.hold-1-ancien"]
    );
}

/// A deleted connection's old files stay listed, said unreachable (review m4).
#[test]
fn kept_old_files_of_a_deleted_connection_say_it() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let gone = crate::ops::Outcome {
        kept_old: vec![PathBuf::from("<sftp c9>/etc/.a.hold-1-ancien")],
        ..Default::default()
    };
    core.on_op_done(crate::ops::OpId(900), put_aside(&[".a.hold-1-ancien"]));
    core.on_op_done(crate::ops::OpId(901), gone);
    let groups = core.snapshot().kept_old;
    let gone: Vec<(String, bool)> = (groups.into_iter())
        .map(|g| (g.connection, g.connection_gone))
        .collect();
    assert_eq!(gone, [("c1".into(), false), ("c9".into(), true)]);
}

/// « Ouvrir le dossier »: the server's folder in the active pane.
#[test]
fn opening_a_kept_old_file_s_folder_goes_there() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    core.on_op_done(crate::ops::OpId(900), put_aside(&[".a.hold-1-ancien"]));
    let id = kept_ids(&core)[0].1[0].clone();
    let fx = core.kept_old_open_folder(&id);
    let feed = Feed::of(&fx);
    assert_eq!(feed.job.dir, PathBuf::from("<sftp c1>/etc/nginx"));
}

#[test]
fn the_copy_window_says_the_limit_of_replace_on_a_server_that_overwrites_as_data() {
    let settings = Settings {
        connections: json!([vps()]),
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    let tab = tab_view(&core).id;
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(C1, attempt, Ok(()));
    let field = |value: &str| crate::ops::view::FieldView {
        value: value.to_string(),
        select: [0, 0],
    };
    let there = field(r"<sftp c1>/var/www/site\");
    let said = Some(crate::ops::view::LimitView {
        kind: LimitKind::Overwrites,
        server: "vps-prod".into(),
        send_back: false,
    });
    // (not known yet: said, as the engine does)
    assert_eq!(core.replace_limit(Some(&there)), said);
    // the field written as an address, as Ctrl L reads it (PR 40): the same server
    assert_eq!(
        core.replace_limit(Some(&field("sftp://vps-prod/var/www/site/"))),
        said
    );
    core.on_remote_names(C1, attempt, true);
    assert_eq!(core.replace_limit(Some(&there)), said);
    assert_eq!(
        serde_json::to_value(core.replace_limit(Some(&there))).unwrap(),
        json!({ "kind": "overwrites", "server": "vps-prod", "sendBack": false })
    );
    // a late answer is not taken
    core.on_remote_names(C1, attempt + 7, false);
    assert_eq!(core.replace_limit(Some(&there)), said);
    // its rename refuses a name taken: « Remplacer » promises, nothing said
    core.on_remote_names(C1, attempt, false);
    assert_eq!(core.replace_limit(Some(&there)), None);
    // a disk: nothing
    assert_eq!(core.replace_limit(Some(&field(r"E:\Sauvegarde\"))), None);
}

#[test]
fn whether_a_server_overwrites_is_asked_when_the_copy_window_opens_toward_it_once() {
    let settings = Settings {
        connections: json!([vps()]),
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered: &[RemoteKind::Sftp],
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    let tab = tab_view(&core).id;
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    // browsing it asks nothing (asking writes two test names)
    let fx = core.on_remote_open(C1, attempt, Ok(()));
    assert!(fx.probe_names.is_empty());
    let a = crate::ops::Source::new(std::path::Path::new(r"D:\Projets"), "a.txt", false);
    let toward = |core: &mut Core| {
        // (one pane: the window offers the pane's own folder, the server's)
        let (p, t) = core.locate(tab).unwrap();
        core.open_transfer_of(p, t, crate::ops::Mode::Copy, vec![a.clone()]);
        let mut fx = Effects::default();
        core.ask_names_for_dialog(&mut fx);
        let shown = core.dialog_shown();
        core.dialog_cancel(shown);
        fx.probe_names
    };
    assert_eq!(
        toward(&mut core),
        [NamesJob {
            connection: C1,
            attempt,
            folder: "/var/www/site".into(),
        }],
        "in the folder the copy goes to"
    );
    assert!(toward(&mut core).is_empty(), "once per session");
}

#[test]
fn a_rename_on_s3_that_kept_the_old_object_says_where() {
    let mut core = opened(
        json!({ "id": "c1", "name": "s3-compat", "kind": "s3", "service": "compatible",
                "endpoint": "https://s3.exemple.lan", "bucket": "photos", "start": "" }),
        RemoteKind::S3,
        "/photos",
        vec![file("photo.jpg", 3)],
    );
    let tab = tab_view(&core).id;
    core.act(crate::keymap::Action::Down, 10, 1); // (off `..`)
    core.act(crate::keymap::Action::RenameInPlace, 10, 1);
    let job = core
        .rename_commit(tab, "photo-2026.jpg", false)
        .ops
        .remove(0);
    let crate::ops::Work::Rename { from, .. } = &job.work else {
        panic!("a rename: {:?}", job.work);
    };
    // (the service did not promise If-Match: the copy is made, the old one stays)
    let from = from.clone();
    core.on_op_done(
        job.id,
        crate::ops::Outcome {
            kept_sources: vec![from],
            ..crate::ops::Outcome::default()
        },
    );
    assert_eq!(
        tab_view(&core).alert.unwrap().text(),
        "photo.jpg renommé en photo-2026.jpg · l'ancien est gardé sur s3-compat."
    );
}

/// The line under « Si un fichier existe » of the Copy or Move window toward a server (spec,
/// « Garanties et cas limites »), by the destination's field as the window reads it.
fn line_toward(core: &Core, value: &str) -> Option<String> {
    core.replaced_is_lost(Some(&crate::ops::view::FieldView {
        value: value.to_string(),
        select: [0, 0],
    }))
}

const OLD_KEPT: &str =
    "l'ancien fichier est gardé à côté sous un nom caché ; vous pourrez le supprimer ensuite.";
const MAY_BE_OVERWRITTEN: &str =
    "un fichier créé par quelqu'un d'autre pendant l'envoi pourrait être écrasé.";

#[test]
fn replace_toward_an_sftp_server_says_what_its_rename_keeps() {
    let (mut core, attempt) = opened_at(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let prudent = Some(format!("Sur vps-prod, {MAY_BE_OVERWRITTEN}"));
    // (its rename not tried yet: the prudent line, l.311)
    assert_eq!(line_toward(&core, r"<sftp c1>/var/www/site\"), prudent);
    // its rename overwrites a name taken: l.311
    core.on_remote_names(C1, attempt, true);
    assert_eq!(line_toward(&core, r"<sftp c1>/var/www/site\"), prudent);
    // it refuses one: the old file is kept beside, l.313, the field written either way
    core.on_remote_names(C1, attempt, false);
    let kept = Some(format!("Sur vps-prod, {OLD_KEPT}"));
    assert_eq!(line_toward(&core, r"<sftp c1>/var/www/site\"), kept);
    assert_eq!(line_toward(&core, "sftp://vps-prod/var/www/site/"), kept);
    // a disk: nothing
    assert_eq!(line_toward(&core, r"E:\Sauvegarde\"), None);
}

#[test]
fn replace_toward_an_ftp_server_says_what_its_rename_keeps() {
    let (mut core, attempt) = opened_at(
        json!({ "id": "c1", "name": "ovh-perso", "kind": "ftp", "host": "ftp.cluster021.web.exemple.fr",
                "user": "moiperso", "tls": "explicit", "start": "" }),
        RemoteKind::Ftp,
        "/",
        vec![dir("www")],
    );
    assert_eq!(
        line_toward(&core, "<ftp c1>/www"),
        Some(format!("Sur ovh-perso, {MAY_BE_OVERWRITTEN}"))
    );
    core.on_remote_names(C1, attempt, false);
    assert_eq!(
        line_toward(&core, "<ftp c1>/www"),
        Some(format!("Sur ovh-perso, {OLD_KEPT}"))
    );
}

#[test]
fn replace_toward_s3_says_the_old_file_is_lost() {
    let core = opened(
        json!({ "id": "c1", "name": "aws-perso", "kind": "s3", "region": "eu-west-3",
                "bucket": "photos-famille", "start": "" }),
        RemoteKind::S3,
        "/photos-famille",
        vec![dir("2026")],
    );
    // (whether the bucket keeps the versions is not known: the line of l.202, never none)
    assert_eq!(
        line_toward(&core, "<s3 c1>/photos-famille/2026"),
        Some("Sur aws-perso, un fichier remplacé ne va pas à la corbeille : il est perdu.".into())
    );
    // the limit of an SFTP or FTP rename is not S3's
    assert_eq!(
        core.replace_limit(Some(&crate::ops::view::FieldView {
            value: "<s3 c1>/photos-famille/2026".into(),
            select: [0, 0],
        })),
        None
    );
}

/// 3.10 of the Windows acceptance: on a server's folder, the command line understands `cd`
/// only; another word launches nothing on this PC and says so (spec l.178).
#[test]
fn the_command_line_of_a_server_understands_cd_only() {
    let mut core = opened(
        vps(),
        RemoteKind::Sftp,
        "/var/www/site",
        vec![dir("assets")],
    );
    for line in [
        "notepad.exe",
        "md nouveau",
        "calc",
        r"C:\Windows\notepad.exe",
    ] {
        let fx = core.run_command(line);
        assert!(fx.commands.is_empty(), "{line}: nothing launched");
        assert_eq!(
            tab_view(&core).alert.unwrap().text(),
            "Sur vps-prod, la ligne de commande ne comprend que cd.",
            "{line}"
        );
    }
    let to = |core: &mut Core, line: &str| {
        let fx = core.run_command(line);
        assert!(
            fx.commands.is_empty(),
            "{line}: no worker looks on the disk"
        );
        let mut feed = Feed::of(&fx);
        let dir = feed.job.dir.clone();
        feed.batch(core, vec![], true);
        dir
    };
    assert_eq!(
        to(&mut core, "cd assets"),
        PathBuf::from("<sftp c1>/var/www/site/assets")
    );
    assert_eq!(
        to(&mut core, "cd .."),
        PathBuf::from("<sftp c1>/var/www/site")
    );
    assert_eq!(
        to(&mut core, "cd /etc/nginx"),
        PathBuf::from("<sftp c1>/etc/nginx")
    );
}

/// Acceptance 16:00Z: the alert line writes a server's folder by its address, with the
/// connection's name, never Hold's own `<sftp c1>`.
#[test]
fn the_alert_line_names_a_server_never_by_its_identifier() {
    let mut core = opened(vps(), RemoteKind::Sftp, "/var/www/site", vec![]);
    let (p, t) = core.active();
    core.tab_mut(p, t).alert = Some(crate::messages::folder_not_found("<sftp c1>/var/www/x"));
    let text = tab_view(&core).alert.unwrap().text();
    assert_eq!(text, "Dossier introuvable : sftp://vps-prod/var/www/x");
    assert!(!text.contains("<sftp"));
}

/// Recette 5.6: Shift F6 on an S3 folder says why before any field opens; a file still opens
/// it.
#[test]
fn shift_f6_on_an_s3_folder_says_it_does_not_rename_and_opens_no_field() {
    let mut core = opened(
        json!({ "id": "c1", "name": "s3-compat", "kind": "s3", "service": "compatible",
                "endpoint": "https://s3.exemple.lan", "bucket": "photos", "start": "" }),
        RemoteKind::S3,
        "/photos",
        vec![dir("2026"), file("photo.jpg", 3)],
    );
    let on = |core: &mut Core, name: &str| {
        core.act(crate::keymap::Action::First, 10, 1);
        for _ in 0..4 {
            if super::tests::under_cursor(core) == name {
                return;
            }
            core.act(crate::keymap::Action::Down, 10, 1);
        }
        panic!("{name} not found");
    };
    on(&mut core, "2026");
    core.act(crate::keymap::Action::RenameInPlace, 10, 1);
    assert!(tab_view(&core).rename.is_none(), "no field");
    assert_eq!(
        tab_view(&core).alert.map(|a| a.text()).as_deref(),
        Some(
            "Un dossier S3 ne se renomme pas : copiez-le sous le nouveau nom, puis supprimez l'ancien."
        )
    );
    on(&mut core, "photo.jpg");
    core.act(crate::keymap::Action::RenameInPlace, 10, 1);
    assert!(tab_view(&core).rename.is_some(), "a file opens its field");
}
