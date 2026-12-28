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
    core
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
    };
    assert_eq!(core.received_from(&received).as_deref(), Some("vps-prod"));
    let field = |value: &str| crate::ops::view::FieldView {
        value: value.to_string(),
        select: [0, 0],
    };
    assert_eq!(
        core.replaced_is_lost(Some(&field(r"<sftp c1>/var/www/site\")))
            .as_deref(),
        Some("Sur vps-prod, un fichier remplacé ne va pas à la corbeille : il est perdu.")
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
