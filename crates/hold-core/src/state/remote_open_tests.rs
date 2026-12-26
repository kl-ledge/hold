//! A connection chosen in the drives' window opens at its start folder (sources distantes,
//! PR 4; spec, « Lecteurs et connexions »; decision 64).

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use super::remote_open::start_path;
use super::tests::{Feed, dir, tab_view};
use super::*;
use crate::remote::{Connection, ConnectionId, MemoryStore, RemoteKind, RemoteLocation};
use crate::settings::Settings;

const C1: ConnectionId = ConnectionId::Saved(1);

/// A state on `D:\Projets`, listed, with the connections of `list` and the kinds `offered`.
fn with(list: serde_json::Value, offered: &'static [RemoteKind]) -> Core {
    let settings = Settings {
        connections: list,
        ..Settings::default()
    };
    let env = Env {
        secrets: Arc::new(MemoryStore::default()),
        offered,
        ..Env::plain()
    };
    let mut core = Core::new(settings, PathBuf::from(r"D:\Projets"), env);
    let mut feed = Feed::of(&core.start());
    feed.batch(&mut core, vec![dir("berth")], true);
    core
}

fn vps(start: &str) -> serde_json::Value {
    json!([{ "id": "c1", "name": "vps-prod", "kind": "sftp", "host": "vps-prod.exemple.fr",
             "user": "deploy", "auth": "agent", "start": start }])
}

fn sftp(path: &str) -> PathBuf {
    RemoteLocation {
        kind: RemoteKind::Sftp,
        connection: C1,
        path: path.into(),
    }
    .to_path()
    .unwrap()
}

fn connection(core: &Core) -> &Connection {
    core.connection(C1).unwrap()
}

#[test]
fn a_connection_opens_at_its_start_folder() {
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, C1);
    let job = &fx.connect[0];
    assert_eq!(job.connection.id, C1);
    let fx = core.on_remote_open(C1, job.attempt, Ok(()));
    assert_eq!(fx.list[0].dir, sftp("/var/www"));
}

#[test]
fn the_start_folder_is_the_address_s_path() {
    let at = |list: serde_json::Value| {
        let core = with(list, &[]);
        start_path(connection(&core))
    };
    assert_eq!(at(vps("")), "/", "no start folder: the server's root");
    assert_eq!(at(vps("var/www/")), "/var/www");
    let s3 = |bucket: &str, start: &str| {
        at(
            json!([{ "id": "c1", "name": "aws-perso", "kind": "s3", "region": "eu-west-3",
                    "bucket": bucket, "start": start }]),
        )
    };
    assert_eq!(s3("photos-famille", ""), "/photos-famille", "its bucket");
    assert_eq!(s3("", ""), "/", "the list of the buckets");
    assert_eq!(s3("", "photos-famille/2026"), "/photos-famille/2026");
    let smb = |start: &str| {
        at(
            json!([{ "id": "c1", "name": "photos", "kind": "smb", "share": r"\\nas\photos",
                    "start": start }]),
        )
    };
    assert_eq!(smb(""), r"\\nas\photos", "its share");
    assert_eq!(smb("2026/été"), r"\\nas\photos\2026\été");
}

#[test]
fn a_locked_tab_opens_the_connection_in_a_new_tab() {
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    core.tab_lock(tab);
    let fx = core.connection_open(tab, C1);
    assert_eq!(fx.connect.len(), 1);
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 2);
    assert_ne!(s.panes[0].tab.id, tab);
}

#[test]
fn nothing_for_a_kind_not_offered_or_a_connection_gone() {
    let mut core = with(vps("/var/www"), &[]);
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, C1);
    assert!(fx.connect.is_empty() && fx.list.is_empty());
    assert_eq!(tab_view(&core).path, r"D:\Projets");
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, ConnectionId::Saved(9));
    assert!(fx.connect.is_empty() && fx.list.is_empty());
    assert_eq!(tab_view(&core).path, r"D:\Projets");
}
