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
    assert_eq!(
        s3("photos-famille", "2026"),
        "/photos-famille/2026",
        "a folder in its bucket"
    );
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

#[test]
fn reessayer_goes_again_to_the_folder_of_a_connection_that_did_not_open() {
    use crate::remote::Refusal;
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::Unreachable));
    let v = tab_view(&core);
    assert_eq!(v.path, r"D:\Projets");
    assert_eq!(
        v.alert.map(|a| a.text()).as_deref(),
        Some("vps-prod.exemple.fr ne répond pas (délai de 15 s dépassé).")
    );
    assert_eq!(v.retry.as_deref(), Some("Réessayer"));
    let fx = core.alert_retry(tab);
    assert_eq!(fx.connect.len(), 1, "it connects again");
    assert_eq!(tab_view(&core).alert, None);
    assert_eq!(tab_view(&core).retry, None);
    let attempt = fx.connect[0].attempt;
    let fx = core.on_remote_open(C1, attempt, Ok(()));
    assert_eq!(fx.list[0].dir, sftp("/var/www"));
}

#[test]
fn no_reessayer_for_another_refusal_nor_once_the_alert_has_gone() {
    use crate::remote::Refusal;
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::NameNotFound));
    assert_eq!(tab_view(&core).retry.as_deref(), Some("Réessayer"));
    // the next action takes the alert away: no button, nothing to retry
    core.navigate(tab, r"D:\Projets\berth");
    assert_eq!(tab_view(&core).retry, None);
    assert!(core.alert_retry(tab).connect.is_empty());
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(
        C1,
        attempt,
        Err(Refusal::Refused {
            why: "accès fermé".into(),
        }),
    );
    assert!(tab_view(&core).alert.is_some());
    assert_eq!(tab_view(&core).retry, None);
}

#[test]
fn a_locked_tab_keeps_reessayer_in_the_tab_it_came_from() {
    use crate::remote::Refusal;
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    core.tab_lock(tab);
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::Unreachable));
    let s = core.snapshot();
    assert_eq!(s.panes[0].tabs.len(), 1);
    assert_eq!(s.panes[0].tab.retry.as_deref(), Some("Réessayer"));
}

/// From review-qa2 (PR 4): a locked tab's connection that does not open puts « Réessayer » on
/// its own alert only; an alert of another cause in the other pane gets none.
#[test]
fn an_unrelated_alert_in_the_other_pane_gets_no_reessayer() {
    use super::archive_tests::act;
    use crate::keymap::Action;
    use crate::remote::Refusal;
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    act(&mut core, Action::TwoPanes);
    assert_eq!(core.panes.len(), 2, "two panes");
    let other = core.panes[1].active;
    let other_id = core.tab_mut(1, other).id;
    core.tab_mut(1, other).alert = Some(crate::messages::Alert {
        before: "Accès refusé : ".into(),
        subject: r"E:\Privé".into(),
        after: String::new(),
    });
    if core.snapshot().active_pane != 0 {
        act(&mut core, Action::OtherPane);
    }
    let tab = tab_view(&core).id;
    assert_ne!(tab, other_id);
    core.tab_lock(tab);
    let attempt = core.connection_open(tab, C1).connect[0].attempt;
    core.on_remote_open(C1, attempt, Err(Refusal::Unreachable));
    let s = core.snapshot();
    assert!(
        s.panes[1].tab.alert.is_some(),
        "the unrelated alert still shows"
    );
    assert_eq!(s.panes[1].tab.retry, None, "unrelated alert got Réessayer");
    // (its own pane's alert keeps it)
    assert_eq!(s.panes[0].tab.retry.as_deref(), Some("Réessayer"));
}

/// An SMB connection with a drive letter opens at its share and has its letter given (decision
/// 28, dev-back's contract); without a letter, or another kind, nothing is given.
#[test]
fn an_smb_connection_with_a_letter_has_it_given_as_it_opens() {
    let core_with = |letter: serde_json::Value| {
        with(
            json!([{ "id": "c1", "name": "photos", "kind": "smb", "share": r"\\nas\photos",
                    "account": "other", "user": r"NAS\moi", "letter": letter }]),
            &[RemoteKind::Smb],
        )
    };
    let mut core = core_with(json!("z"));
    let tab = tab_view(&core).id;
    let fx = core.connection_open(tab, C1);
    let given: Vec<_> = (fx.letters.iter())
        .map(|j| (j.share.clone(), j.letter))
        .collect();
    assert_eq!(given.len(), 1, "one letter");
    assert_eq!(given[0].0, PathBuf::from(r"\\nas\photos"));
    assert!(given[0].1.eq_ignore_ascii_case(&'z'));
    let mut core = core_with(serde_json::Value::Null);
    let tab = tab_view(&core).id;
    assert!(
        core.connection_open(tab, C1).letters.is_empty(),
        "no letter"
    );
    let mut core = with(vps("/var/www"), &[RemoteKind::Sftp]);
    let tab = tab_view(&core).id;
    assert!(core.connection_open(tab, C1).letters.is_empty(), "sftp");
}
