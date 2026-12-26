//! Writing the settings over the document as it was read, so that what Hold does not own
//! survives a save: keys this version does not know, at every level, and the order the
//! keys were written in (`serde_json`'s `preserve_order`). Lot 6.

use serde_json::{Map, Value};

use super::schema::Settings;

/// The top-level keys [`Settings`] leaves out when they are empty (`skip_serializing_if`):
/// known keys, so removed from the document when Hold no longer writes them.
const SKIPPED_WHEN_EMPTY: &[&str] = &["keymap", "editor"];

/// Keys an earlier Hold wrote that a newer setting replaced, by their place: read once as
/// the newer one, then removed from the document (`display.textSize`, now `display.uiScale`).
const REPLACED: &[(&str, &str)] = &[("display", "textSize")];

/// `settings` laid over `document`: an object is merged key by key (a key `document` has
/// and `settings` does not write stays where it is, a key `settings` adds goes at the end),
/// any other value is replaced. A known top-level key that `settings` no longer writes is
/// removed. A `document` that is not an object (a first run) gives `settings` alone.
///
/// # Panics
///
/// Never: [`Settings`] always serializes to an object.
pub fn merged(document: &Value, settings: &Settings) -> Value {
    let Value::Object(mut written) =
        serde_json::to_value(settings).expect("settings serialize to JSON")
    else {
        unreachable!("settings serialize to an object")
    };
    let Value::Object(read) = document else {
        return Value::Object(written);
    };
    let mut out = read.clone();
    for key in SKIPPED_WHEN_EMPTY {
        if !written.contains_key(*key) {
            out.shift_remove(*key);
        }
    }
    for (parent, key) in REPLACED {
        if let Some(Value::Object(o)) = out.get_mut(*parent) {
            o.shift_remove(*key);
        }
    }
    for (key, value) in std::mem::take(&mut written) {
        lay(&mut out, key, value);
    }
    Value::Object(out)
}

/// Puts `value` at `key` in `into`, merging into an object already there.
fn lay(into: &mut Map<String, Value>, key: String, value: Value) {
    match (into.get_mut(&key), value) {
        (Some(Value::Object(old)), Value::Object(new)) => {
            for (k, v) in new {
                lay(old, k, v);
            }
        }
        (Some(old), value) => *old = value,
        (None, value) => {
            into.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Letters, PaneSession, Session, TabSession, WindowPlace};
    use serde_json::json;

    fn keys(v: &Value) -> Vec<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }

    #[test]
    fn unknown_keys_and_order_survive_a_save() {
        let document: Value = serde_json::from_str(
            r#"{
              "mine": { "kept": 1 },
              "version": 2,
              "functionBar": true,
              "session": { "split": true, "note": "à moi", "panes": [], "activePane": 0 },
              "showHidden": false,
              "window": { "x": 1, "y": 2, "width": 1200, "height": 800, "maximized": false, "screen": "DISPLAY2" }
            }"#,
        )
        .unwrap();
        let settings = Settings {
            show_hidden: true,
            window: Some(WindowPlace {
                x: 5,
                y: 6,
                width: 1300,
                height: 900,
                maximized: true,
            }),
            ..Settings::default()
        };
        let out = merged(&document, &settings);
        // the keys read keep their place; the others come after
        assert_eq!(
            &keys(&out)[..6],
            [
                "mine",
                "version",
                "functionBar",
                "session",
                "showHidden",
                "window"
            ]
        );
        assert_eq!(out["mine"], json!({ "kept": 1 }));
        assert_eq!(out["showHidden"], json!(true));
        assert_eq!(out["session"]["note"], json!("à moi"));
        assert_eq!(out["session"]["split"], json!(false));
        assert_eq!(
            keys(&out["session"]),
            ["split", "note", "panes", "activePane"]
        );
        assert_eq!(out["window"]["screen"], json!("DISPLAY2"));
        assert_eq!(out["window"]["width"], json!(1300));
        // nothing Hold writes is lost: the result reads back as the settings
        let back: Settings = serde_json::from_value(out).unwrap();
        assert_eq!(back, settings);
    }

    #[test]
    fn known_keys_dropped_are_removed() {
        let document = json!({ "editor": "C:\\vim.exe", "keymap": [], "zzz": 1 });
        let out = merged(&document, &Settings::default());
        assert!(out.get("editor").is_none());
        assert!(out.get("keymap").is_none());
        assert_eq!(out["zzz"], json!(1));
    }

    /// The owner's choice (2026-12-24): « Taille du texte » is read once as the interface's
    /// size, then leaves the file; what else `display` holds stays.
    #[test]
    fn a_text_size_written_before_leaves_the_file_as_its_scale() {
        let document = json!({ "version": 3, "display": { "textSize": "large", "zzz": 1 } });
        let s: Settings = serde_json::from_value(document.clone()).unwrap();
        let out = merged(&document, &s);
        assert_eq!(out["display"]["uiScale"], json!(125));
        assert_eq!(out["display"]["zzz"], json!(1));
        assert!(
            out["display"].get("textSize").is_none(),
            "{}",
            out["display"]
        );
    }

    #[test]
    fn lists_are_replaced_not_merged() {
        let document = json!({ "commandHistory": ["a", "b", "c"] });
        let settings = Settings {
            command_history: vec!["z".into()],
            ..Settings::default()
        };
        assert_eq!(merged(&document, &settings)["commandHistory"], json!(["z"]));
    }

    #[test]
    fn first_run_writes_the_settings_alone() {
        let settings = Settings::default();
        assert_eq!(
            merged(&Value::Null, &settings),
            serde_json::to_value(&settings).unwrap()
        );
    }

    /// A key added to [`Settings`] with `skip_serializing_if` must be listed in
    /// [`SKIPPED_WHEN_EMPTY`], or a cleared value would stay in the file.
    #[test]
    fn every_known_key_is_written_or_listed() {
        let full = Settings {
            keymap: json!([]),
            editor: Some("x".into()),
            letters: Letters::QuickJump,
            session: Session {
                panes: vec![PaneSession {
                    tabs: vec![TabSession {
                        path: r"C:\".into(),
                        sort: crate::sort::SortSpec::default(),
                        view: crate::state::View::Details,
                        locked: false,
                        group_by: Default::default(),
                    }],
                    active: 0,
                }],
                ..Session::default()
            },
            ..Settings::default()
        };
        let mut full = full;
        full.prefs.command_line.terminal = Some(crate::settings::Terminal {
            distro: Some("Ubuntu".into()),
            ..Default::default()
        });
        let all = serde_json::to_value(&full).unwrap();
        // (a nested object present but each value at its default: none may be left out,
        // the merge would keep what was written before)
        let mut defaults = Settings::default();
        defaults.prefs.command_line.terminal = Some(Default::default());
        let by_default = serde_json::to_value(&defaults).unwrap();
        for key in keys(&all) {
            assert!(
                by_default.get(key).is_some() || SKIPPED_WHEN_EMPTY.contains(&key),
                "{key} is left out when empty: add it to SKIPPED_WHEN_EMPTY"
            );
        }
        nested_keys_kept(&all, &by_default, "");
    }

    /// Every key of an object nested in `all` is in `by_default` too.
    fn nested_keys_kept(all: &Value, by_default: &Value, at: &str) {
        let (Value::Object(all), Value::Object(by_default)) = (all, by_default) else {
            return;
        };
        for (key, value) in all {
            let Some(default) = by_default.get(key) else {
                assert!(at.is_empty(), "{at}.{key} is left out when empty: write it");
                continue;
            };
            nested_keys_kept(value, default, &format!("{at}.{key}"));
        }
    }

    /// The review's probe: « WSL : la distribution par défaut » after Ubuntu leaves no
    /// `distro` in the file.
    #[test]
    fn a_cleared_distribution_leaves_the_file() {
        use crate::settings::{Shell, Terminal};
        let document = json!({ "version": 2, "commandLine": { "visible": true,
            "terminal": { "host": "wt", "shell": "wsl", "distro": "Ubuntu" } } });
        let mut s: Settings = serde_json::from_value(document.clone()).unwrap();
        s.prefs.command_line.terminal = Some(Terminal {
            shell: Shell::Wsl,
            ..Terminal::default()
        });
        let out = merged(&document, &s);
        let back: Settings = serde_json::from_value(out.clone()).unwrap();
        assert_eq!(
            back.prefs.command_line.terminal.unwrap().distro,
            None,
            "the file says {}",
            out["commandLine"]
        );
    }
}
