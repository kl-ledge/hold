//! The theme and accent the windows wear (lot 6): Hold's own settings, or Berth's, read
//! from Berth's `settings.json` and followed as it changes, and Windows' accent colour when
//! Berth's accent is Windows' (as Berth does).
//!
//! Berth's file and keys, as Berth writes them (`berth-core` at fde6d58,
//! `settings/schema.rs` and `appearance/accent.rs`): `theme` is `auto`, `light` or `dark`;
//! `accent` is `coral`, `amber`, `sage`, `blue`, `lavender`, `windows` or `custom`, the free
//! colour in `accentCustom` (`#rrggbb`). This module reads bytes and never the disk.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::{Accent, Prefs, ThemeChoice, UiScale};

/// Berth's theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BerthTheme {
    /// Follows Windows.
    Auto,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

/// Berth's accent, as its settings name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BerthAccent {
    /// Coral, Berth's default.
    Coral,
    /// Amber.
    Amber,
    /// Sage.
    Sage,
    /// Blue.
    Blue,
    /// Lavender.
    Lavender,
    /// Windows' accent colour.
    Windows,
    /// A free colour, `accentCustom`.
    Custom,
}

/// What Hold takes from Berth's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BerthLook {
    /// `theme`.
    pub theme: BerthTheme,
    /// `accent`.
    pub accent: BerthAccent,
    /// `accentCustom`, when it is a `#rrggbb` colour.
    pub custom: Option<String>,
}

/// Berth's settings file read. Not a JSON object (broken by hand, empty), it gives Berth's
/// defaults, as Berth's own reading does (as Windows, coral): « Comme Berth » stays while the
/// file is there (spec l. 83). A key missing or not understood takes Berth's default too.
#[must_use]
pub fn berth_look(bytes: &[u8]) -> BerthLook {
    let doc = serde_json::from_slice::<Value>(bytes)
        .ok()
        .filter(Value::is_object)
        .unwrap_or(Value::Null);
    let field = |key: &str| doc.get(key).cloned().unwrap_or(Value::Null);
    BerthLook {
        theme: serde_json::from_value(field("theme")).unwrap_or(BerthTheme::Auto),
        accent: serde_json::from_value(field("accent")).unwrap_or(BerthAccent::Coral),
        custom: doc
            .get("accentCustom")
            .and_then(Value::as_str)
            .filter(|c| is_hex(c))
            .map(str::to_ascii_lowercase),
    }
}

/// `#rrggbb`.
fn is_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|d| d.is_ascii_hexdigit())
}

/// Berth's palette, `(light, dark)`, as `berth-core::appearance::accent::palette` has it.
fn berth_palette(accent: BerthAccent) -> Option<(&'static str, &'static str)> {
    Some(match accent {
        BerthAccent::Coral => ("#d6543d", "#f27a63"),
        BerthAccent::Amber => ("#b36109", "#f0a43a"),
        BerthAccent::Sage => ("#4f7d4a", "#8cc084"),
        BerthAccent::Blue => ("#2f63c8", "#7aa2f7"),
        BerthAccent::Lavender => ("#7350c4", "#b49cf2"),
        BerthAccent::Windows | BerthAccent::Custom => return None,
    })
}

/// The theme a window wears.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Worn {
    /// Windows' app theme, followed as it changes.
    Auto,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

/// Where the accent the windows wear comes from, and what it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AccentWorn {
    /// One of Hold's five (`accent`, coral when none is chosen and Berth is not followed).
    Hold {
        /// Which.
        name: Accent,
    },
    /// Berth's, followed: its colour for each theme, as Berth shows it (a preset, its free
    /// colour, or Windows' accent colour read by Hold).
    Berth {
        /// For the light theme, `#rrggbb`.
        light: String,
        /// For the dark theme, `#rrggbb`.
        dark: String,
        /// Berth's accent is Windows' colour.
        windows: bool,
    },
    /// Berth's accent is Windows' colour and Hold could not read it: coral meanwhile.
    BerthWindowsUnread,
}

/// `Snapshot.theme`: what both windows wear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeView {
    /// The theme.
    pub theme: Worn,
    /// The accent.
    pub accent: AccentWorn,
    /// The interface's size (`display.uiScale`).
    pub ui_scale: UiScale,
}

/// What `prefs` asks for, given Berth's settings (`None`: Berth not installed) and Windows'
/// accent colour (`(light, dark)`, Windows' `AccentPalette` 4 and 1 as Berth takes them;
/// `None`: not read).
pub fn worn(
    prefs: &Prefs,
    berth: Option<&BerthLook>,
    windows_accent: Option<&(String, String)>,
) -> ThemeView {
    let follow_berth = prefs.theme == ThemeChoice::Berth;
    let theme = match (prefs.theme, berth) {
        (ThemeChoice::Light, _) => Worn::Light,
        (ThemeChoice::Dark, _) => Worn::Dark,
        (ThemeChoice::Berth, Some(b)) => match b.theme {
            BerthTheme::Auto => Worn::Auto,
            BerthTheme::Light => Worn::Light,
            BerthTheme::Dark => Worn::Dark,
        },
        (ThemeChoice::Berth | ThemeChoice::System, _) => Worn::Auto,
    };
    let hold = AccentWorn::Hold {
        name: prefs.accent.unwrap_or(Accent::Coral),
    };
    // (under « Comme Berth » with Berth there, Hold's own accents are greyed: Berth's wins)
    let accent = match berth.filter(|_| follow_berth) {
        None => hold,
        Some(b) => match (b.accent, berth_palette(b.accent)) {
            (_, Some((light, dark))) => AccentWorn::Berth {
                light: light.into(),
                dark: dark.into(),
                windows: false,
            },
            (BerthAccent::Custom, None) => {
                // (Berth's own fallback for a free colour it cannot read is coral too)
                let c = b.custom.clone().unwrap_or_else(|| "#d6543d".into());
                AccentWorn::Berth {
                    light: c.clone(),
                    dark: c,
                    windows: false,
                }
            }
            _ => match windows_accent {
                Some((light, dark)) => AccentWorn::Berth {
                    light: light.clone(),
                    dark: dark.clone(),
                    windows: true,
                },
                None => AccentWorn::BerthWindowsUnread,
            },
        },
    };
    ThemeView {
        theme,
        accent,
        ui_scale: prefs.display.ui_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn berth(theme: BerthTheme, accent: BerthAccent) -> BerthLook {
        BerthLook {
            theme,
            accent,
            custom: Some("#a00000".into()),
        }
    }

    #[test]
    fn berth_s_file_reads_as_berth_writes_it() {
        let b = berth_look(
            br##"{"version": 19, "theme": "dark", "accent": "custom", "accentCustom": "#A00000"}"##,
        );
        assert_eq!(b, berth(BerthTheme::Dark, BerthAccent::Custom));
        let defaults = berth_look(br#"{"theme": 3, "accent": "teal"}"#);
        assert_eq!(defaults.theme, BerthTheme::Auto);
        assert_eq!(defaults.accent, BerthAccent::Coral);
        assert_eq!(defaults.custom, None);
        // not an object (broken, empty): Berth's defaults, as Berth reads it (M1)
        for bytes in [&b"not json"[..], b"[1]", b""] {
            assert_eq!(berth_look(bytes), berth_look(b"{}"));
        }
        assert_eq!(berth_look(b"{}").theme, BerthTheme::Auto);
        assert_eq!(berth_look(b"{}").accent, BerthAccent::Coral);
    }

    #[test]
    fn hold_s_own_choice_wins() {
        let mut p = Prefs {
            theme: ThemeChoice::Light,
            accent: Some(Accent::Lavender),
            ..Prefs::default()
        };
        let b = berth(BerthTheme::Dark, BerthAccent::Blue);
        let v = worn(&p, Some(&b), None);
        assert_eq!(v.theme, Worn::Light);
        assert_eq!(
            v.accent,
            AccentWorn::Hold {
                name: Accent::Lavender
            }
        );
        p.theme = ThemeChoice::System;
        p.accent = None;
        let v = worn(&p, Some(&b), None);
        assert_eq!(v.theme, Worn::Auto);
        assert_eq!(
            v.accent,
            AccentWorn::Hold {
                name: Accent::Coral
            },
            "not Berth's"
        );
    }

    #[test]
    fn as_berth_follows_berth() {
        let p = Prefs::default();
        let v = worn(&p, Some(&berth(BerthTheme::Dark, BerthAccent::Sage)), None);
        assert_eq!(v.theme, Worn::Dark);
        assert_eq!(
            v.accent,
            AccentWorn::Berth {
                light: "#4f7d4a".into(),
                dark: "#8cc084".into(),
                windows: false
            }
        );
        let custom = worn(
            &p,
            Some(&berth(BerthTheme::Auto, BerthAccent::Custom)),
            None,
        );
        assert_eq!(custom.theme, Worn::Auto);
        assert!(matches!(custom.accent, AccentWorn::Berth { ref light, .. } if light == "#a00000"));
    }

    #[test]
    fn berth_s_windows_accent_is_windows_colour_never_another() {
        let p = Prefs::default();
        let b = berth(BerthTheme::Auto, BerthAccent::Windows);
        let read = ("#005a9e".to_string(), "#99ebff".to_string());
        assert_eq!(
            worn(&p, Some(&b), Some(&read)).accent,
            AccentWorn::Berth {
                light: "#005a9e".into(),
                dark: "#99ebff".into(),
                windows: true
            }
        );
        assert_eq!(
            worn(&p, Some(&b), None).accent,
            AccentWorn::BerthWindowsUnread
        );
    }

    #[test]
    fn as_berth_hold_s_accent_waits_greyed() {
        let p = Prefs {
            accent: Some(Accent::Lavender),
            ..Prefs::default()
        };
        let b = berth(BerthTheme::Auto, BerthAccent::Blue);
        assert!(matches!(
            worn(&p, Some(&b), None).accent,
            AccentWorn::Berth { .. }
        ));
        assert_eq!(
            worn(&p, None, None).accent,
            AccentWorn::Hold {
                name: Accent::Lavender
            }
        );
    }

    #[test]
    fn as_berth_without_berth_is_as_windows() {
        let v = worn(&Prefs::default(), None, None);
        assert_eq!(v.theme, Worn::Auto);
        assert_eq!(
            v.accent,
            AccentWorn::Hold {
                name: Accent::Coral
            }
        );
    }
}
