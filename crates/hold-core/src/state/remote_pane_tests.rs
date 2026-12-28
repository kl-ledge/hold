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
