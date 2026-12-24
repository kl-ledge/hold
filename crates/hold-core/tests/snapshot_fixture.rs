// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/tests/snapshot_fixture.rs at fde6d58, adapted for Hold.

//! Pins the JSON shape of the snapshot and of a page of rows: they are the contract with
//! the views. The TypeScript tests read the same fixture. Set `HOLD_BLESS=1` to rewrite it
//! after an intended change; a missing fixture is created and the test fails once so the
//! new file gets reviewed.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hold_core::drive::{Drive, DriveKind};
use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::favorites::{Favorite, written};
use hold_core::keymap::Action;
use hold_core::listing::ListError;
use hold_core::settings::{PaneSession, Session, Settings, TabSession};
use hold_core::sort::{SortDir, SortKey, SortSpec};
use hold_core::state::{Content, Core, Env, View};
use hold_core::update::UpdateView;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn check(path: &Path, got: &str) {
    if std::env::var("HOLD_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(path, got).unwrap();
        return;
    }
    match std::fs::read_to_string(path) {
        Ok(want) => assert_eq!(
            got, want,
            "{path:?} changed; rerun with HOLD_BLESS=1 to accept"
        ),
        Err(_) => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, got).unwrap();
            panic!("fixture was missing and has been created at {path:?}; review it");
        }
    }
}

/// Two tabs, the first locked; the second on `D:\Projets\berth`, listed, its cursor on the
/// folder `src`, with an alert left by a folder it could not enter; two drives; Hold 0.2.0
/// downloaded and ready to install; a group of favourites holding the second tab's folder,
/// and a favourite.
fn state() -> Core {
    let tab = |path: &str, locked| TabSession {
        path: path.into(),
        sort: SortSpec::default(),
        view: View::Details,
        locked,
    };
    let settings = Settings {
        session: Session {
            panes: vec![PaneSession {
                tabs: vec![tab(r"C:\Users\moi", true), tab(r"D:\Projets\berth", false)],
                active: 1,
            }],
            active_pane: 0,
            split: false,
        },
        favorites: written(&[
            Favorite::group(
                "Projets",
                vec![
                    Favorite::folder("berth", r"D:\Projets\berth"),
                    Favorite::folder("hold", r"D:\Projets\hold"),
                ],
            ),
            Favorite::folder("Documents", r"C:\Users\moi\Documents"),
        ]),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    let fx = core.start();
    let job = &fx.list[0];
    let at = 1_766_244_780_000;
    let entries: Arc<[Entry]> = vec![
        Entry::new("src", EntryKind::Dir, 0, at, 0),
        Entry::new("README.md", EntryKind::File, 260, at, 0),
        Entry::new("Cargo.toml", EntryKind::File, 24_576, at, attrs::ARCHIVE),
        Entry::new(".git", EntryKind::Dir, 0, at, attrs::HIDDEN),
    ]
    .into();
    let order: Arc<[u32]> = vec![0, 2, 1].into();
    core.on_progress(job.tab, job.generation, entries, order, true);
    core.act(Action::Down, 20, 1);
    let tab = core.snapshot().panes[0].tab.id;
    let fx = core.navigate(tab, r"D:\System Volume Information");
    core.on_failed(
        fx.list[0].tab,
        fx.list[0].generation,
        ListError::AccessDenied,
    );
    core.set_drives(vec![
        Drive {
            root: r"C:\".into(),
            letter: 'C',
            label: "Système".into(),
            kind: DriveKind::Fixed,
            total: 511_101_108_224,
            free: 201_863_462_912,
            no_media: false,
        },
        Drive {
            root: r"D:\".into(),
            letter: 'D',
            label: String::new(),
            kind: DriveKind::Fixed,
            total: 1_979_120_929_996,
            free: 657_129_996_288,
            no_media: false,
        },
    ]);
    core.set_update(UpdateView::Ready {
        version: "0.2.0".into(),
    });
    // (lot 6: Berth installed, its accent Windows'; the terminals found)
    core.set_look(
        hold_core::look::berth_look(br#"{"theme": "dark", "accent": "windows"}"#),
        Some(("#005a9e".into(), "#99ebff".into())),
    );
    core.set_terminals(hold_core::terminal::Installed {
        wt: true,
        pwsh: false,
        distros: vec!["Ubuntu".into()],
    });
    // (the settings not saved, five times running: the disk full)
    core.settings_save_failed(hold_core::state::SaveFailure {
        kind: hold_core::state::SaveFailKind::DiskFull,
        code: Some(112),
        message: "There is not enough space on the disk. (os error 112)".into(),
        path: r"C:\Users\jde\AppData\Roaming\Hold\settings.json".into(),
    });
    core
}

#[test]
fn snapshot_matches_fixture() {
    let core = state();
    let got = serde_json::to_string_pretty(&core.snapshot()).unwrap() + "\n";
    check(&fixture("snapshot.json"), &got);
}

/// The quick view with each content, and the viewer: their own fixture, `snapshot.json` keeping
/// both closed.
#[test]
fn previews_match_fixture() {
    let mut core = state();
    core.act(Action::Down, 20, 1); // Cargo.toml
    let ask = core
        .act(Action::QuickView, 20, 1)
        .preview
        .flatten()
        .unwrap();
    core.act(Action::View, 20, 1);
    let contents = [
        Content::Reading,
        Content::Text { note: None },
        Content::Text {
            note: Some("Début du fichier : 2 Mo sur 480 Mo".into()),
        },
        Content::Image {
            width: Some(8192),
            height: Some(4572),
        },
        Content::Image {
            width: None,
            height: None,
        },
        Content::Pdf {
            pages: vec![[595.0, 842.0], [842.5, 595.0]],
        },
        Content::Info { line: None },
        Content::Info {
            line: Some("Ce fichier est en ligne seulement.".into()),
        },
        Content::Failed {
            message: "Impossible de lire ce fichier : Accès refusé.".into(),
        },
    ];
    let previews: Vec<_> = contents
        .into_iter()
        .map(|content| {
            core.on_preview(ask.token, content, vec![["Pages".into(), "2".into()]]);
            core.snapshot().preview.unwrap()
        })
        .collect();
    let viewer = core.snapshot().viewer.unwrap();
    let all = serde_json::json!({ "previews": previews, "viewer": viewer });
    let got = serde_json::to_string_pretty(&all).unwrap() + "\n";
    check(&fixture("previews.json"), &got);
}

#[test]
fn rows_match_fixture() {
    let core = state();
    let tab = core.snapshot().panes[0].tab.clone();
    let page = core.rows(tab.id, tab.generation, 0, 128).unwrap();
    let got = serde_json::to_string_pretty(&page).unwrap() + "\n";
    check(&fixture("rows.json"), &got);
}

#[test]
fn the_sort_in_the_fixture_is_the_default_one() {
    // the fixture shows `{"key":"name","dir":"asc"}`: a change of default shows here first
    assert_eq!(
        SortSpec::default(),
        SortSpec {
            key: SortKey::Name,
            dir: SortDir::Asc
        }
    );
}
