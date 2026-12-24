//! Pins the JSON shape Paramètres › Raccourcis clavier reads: the section's view, the notes of
//! its amber banner, and two answers of `keymap_try`. The TypeScript tests read the same
//! file (`apps/hold/src/settings/keys.fixture.json`). Set `HOLD_BLESS=1` to rewrite it after
//! an intended change; a missing fixture is created and the test fails once so the new file
//! gets reviewed.

use std::path::{Path, PathBuf};

use hold_core::keymap::Action;
use hold_core::settings::Settings;
use hold_core::state::{Core, Env};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/hold/src/settings/keys.fixture.json")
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
            std::fs::write(path, got).unwrap();
            panic!("fixture was missing and has been created at {path:?}; review it");
        }
    }
}

/// Two changes (Dossiers favoris Ctrl Maj D, Vue icônes Ctrl 1), Quitter without Alt F4, two
/// unknown actions, and Ctrl+Q given to Copier le chemin (Aperçu rapide loses it); the
/// Settings window open on them.
#[test]
fn the_keys_section_keeps_its_shape() {
    let settings = Settings {
        keymap: serde_json::json!([
            { "action": "favorites", "keys": ["Ctrl+Shift+D"] },
            { "action": "viewIcons", "keys": ["Ctrl+Digit1"] },
            { "action": "quit", "keys": ["Ctrl+Shift+Q"] },
            { "action": "openPalette", "keys": ["Ctrl+K"] },
            { "action": "newTab", "keys": ["Ctrl+Hyper+K"] },
            { "action": "copyPath", "keys": ["Ctrl+Q"] }
        ]),
        ..Settings::default()
    };
    let mut core = Core::new(settings, PathBuf::from(r"C:\Users\moi"), Env::plain());
    core.start();
    core.settings_window_open(true);
    let view = core.snapshot().settings;
    let out = serde_json::json!({
        "keys": view.keys,
        "notes": view.notes,
        "notDefault": view.not_default,
        "tryTaken": core.keymap_try(Action::SwapPanes, 0, "Alt+ArrowDown"),
        "tryWin": core.keymap_try(Action::SwapPanes, 0, "Meta+E"),
    });
    let mut got = serde_json::to_string_pretty(&out).unwrap();
    got.push('\n');
    check(&fixture(), &got);
}
