// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-core/src/whats_new.rs at 8cb193e4, adapted for Hold.

//! « Quoi de neuf »: the release notes built into Hold, and which of them the window shows.

use std::cmp::{Ordering, Reverse};
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

/// A `major.minor.patch` version with an optional `-pre` suffix.
///
/// A final version sorts above its own pre-releases; pre-releases of the same
/// triple compare as semver does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Version {
    /// Reads `x.y.z` or `x.y.z-pre`. Anything else (`0.18`, `v0.18.0`, `dev`)
    /// is `None`.
    pub fn parse(text: &str) -> Option<Version> {
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = number(parts.next()?)?;
        let patch = number(parts.next()?)?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }
}

/// A plain decimal number without sign or leading zero.
fn number(part: &str) -> Option<u64> {
    let plain = !part.is_empty()
        && part.bytes().all(|b| b.is_ascii_digit())
        && (part == "0" || !part.starts_with('0'));
    if plain { part.parse().ok() } else { None }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => pre_cmp(a, b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Orders two pre-release suffixes as semver does: identifier by identifier
/// (split on `.`), numeric ones by value, a numeric one below an alphanumeric
/// one, others as text; when one is a prefix of the other, the shorter is
/// lower. `rc.9` < `rc.10`, `alpha` < `alpha.1`, `1` < `alpha`.
fn pre_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        let order = match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match (number(x), number(y)) {
                (Some(m), Some(n)) => m.cmp(&n),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => x.cmp(y),
            },
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

/// One new thing of a version: its clip and the words under it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Feature {
    /// The name of the clip's files, unique in its version.
    pub id: String,
    /// How long the clip lasts.
    pub seconds: u32,
    /// The title, in French.
    pub title: String,
    /// One or two sentences, in French.
    pub text: String,
}

/// The release notes of one version: `apps/hold/whats-new/<version>/notes.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notes {
    /// The version they are for.
    pub version: String,
    /// Its new things, in the order they are shown.
    pub features: Vec<Feature>,
}

/// Where the settings Hold started with come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Read from `settings.json`.
    Kept,
    /// There is no `settings.json` yet: the first start after the install.
    FirstRun,
    /// The file was unreadable and was set aside.
    SetAside,
    /// Hold will not write the file (a newer Hold's, or one it cannot read).
    NotKept,
}

/// What the start of an ordinary Hold does about the notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtStart {
    /// The notes to show, newest first; empty, no page.
    pub show: Vec<Notes>,
    /// The version last seen, when `show` has several versions.
    pub from: Option<String>,
    /// The version to keep as seen right away; `None`, nothing changes.
    pub seen: Option<String>,
}

/// The notes built into this Hold, newest first.
pub fn embedded() -> &'static [Notes] {
    static NOTES: LazyLock<Vec<Notes>> = LazyLock::new(|| {
        let mut all: Vec<Notes> =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/whats_new.json")))
                .expect("build.rs checked the notes");
        all.sort_by_cached_key(|notes| Reverse(Version::parse(&notes.version)));
        all
    });
    &NOTES
}

/// The notes of a readable version at or below `installed`, newest first. Those without a feature
/// are left out: the page would be open with nothing drawn, and no way to close it.
fn up_to<'a>(all: &'a [Notes], installed: &Version) -> Vec<(Version, &'a Notes)> {
    let mut list: Vec<(Version, &Notes)> = all
        .iter()
        .filter(|notes| !notes.features.is_empty())
        .filter_map(|notes| Version::parse(&notes.version).map(|v| (v, notes)))
        .filter(|(v, _)| v <= installed)
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}

/// Decides what a start shows. With a readable `last_seen`, the notes after it
/// up to `installed`; without one, the newest only. Settings that are not
/// [`Origin::Kept`] show nothing, and so does an unreadable `installed`, which
/// changes nothing either.
pub fn at_start(
    all: &[Notes],
    installed: &str,
    last_seen: Option<&str>,
    origin: Origin,
) -> AtStart {
    let nothing = |seen: Option<&str>| AtStart {
        show: Vec::new(),
        from: None,
        seen: seen.map(str::to_string),
    };
    let Some(current) = Version::parse(installed) else {
        return nothing(None);
    };
    match origin {
        Origin::Kept => {}
        Origin::FirstRun | Origin::SetAside => return nothing(Some(installed)),
        Origin::NotKept => return nothing(None),
    }
    let last = last_seen.and_then(|text| Version::parse(text).map(|v| (text, v)));
    let newer = up_to(all, &current).into_iter();
    let show: Vec<Notes> = match &last {
        // The same version, or an older Hold: what was seen never goes down.
        Some((_, seen)) if *seen >= current => return nothing(None),
        Some((_, seen)) => newer
            .filter(|(v, _)| v > seen)
            .map(|(_, notes)| notes.clone())
            .collect(),
        None => newer.take(1).map(|(_, notes)| notes.clone()).collect(),
    };
    if show.is_empty() {
        return nothing(Some(installed));
    }
    let from = last
        .filter(|_| show.len() > 1)
        .map(|(text, _)| text.to_string());
    AtStart {
        show,
        from,
        seen: None,
    }
}

/// The newest notes at or below `installed`: those shown again by hand.
pub fn latest(all: &[Notes], installed: &str) -> Option<Notes> {
    let current = Version::parse(installed)?;
    up_to(all, &current)
        .first()
        .map(|(_, notes)| (*notes).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(version: &str) -> Notes {
        Notes {
            version: version.to_string(),
            features: vec![Feature {
                id: "exemple".to_string(),
                seconds: 10,
                title: "Titre".to_string(),
                text: "Texte.".to_string(),
            }],
        }
    }

    fn all() -> Vec<Notes> {
        vec![notes("0.13.0"), notes("0.12.0"), notes("0.11.0")]
    }

    /// `at_start` on [`all`]: the versions shown, `from` and `seen`.
    fn check(
        installed: &str,
        last_seen: Option<&str>,
        origin: Origin,
        show: &[&str],
        from: Option<&str>,
        seen: Option<&str>,
    ) {
        let got = at_start(&all(), installed, last_seen, origin);
        let versions: Vec<&str> = got.show.iter().map(|n| n.version.as_str()).collect();
        assert_eq!(
            (
                versions.as_slice(),
                got.from.as_deref(),
                got.seen.as_deref()
            ),
            (show, from, seen)
        );
    }

    #[test]
    fn an_update_shows_what_came_since() {
        check(
            "0.13.0",
            Some("0.12.0"),
            Origin::Kept,
            &["0.13.0"],
            None,
            None,
        );
    }

    #[test]
    fn skipped_versions_come_newest_first() {
        check(
            "0.13.0",
            Some("0.11.0"),
            Origin::Kept,
            &["0.13.0", "0.12.0"],
            Some("0.11.0"),
            None,
        );
    }

    #[test]
    fn an_update_without_notes_is_marked_seen() {
        check(
            "0.13.1",
            Some("0.13.0"),
            Origin::Kept,
            &[],
            None,
            Some("0.13.1"),
        );
    }

    #[test]
    fn settings_from_before_show_the_newest_only() {
        check("0.13.1", None, Origin::Kept, &["0.13.0"], None, None);
    }

    #[test]
    fn an_unreadable_version_counts_as_none() {
        check(
            "0.13.0",
            Some("demain"),
            Origin::Kept,
            &["0.13.0"],
            None,
            None,
        );
    }

    #[test]
    fn a_first_run_shows_nothing() {
        check("0.13.0", None, Origin::FirstRun, &[], None, Some("0.13.0"));
    }

    #[test]
    fn settings_set_aside_show_nothing() {
        check("0.13.0", None, Origin::SetAside, &[], None, Some("0.13.0"));
    }

    #[test]
    fn settings_not_kept_show_nothing() {
        check("0.13.0", None, Origin::NotKept, &[], None, None);
    }

    #[test]
    fn the_same_version_shows_nothing() {
        check("0.13.0", Some("0.13.0"), Origin::Kept, &[], None, None);
    }

    #[test]
    fn an_older_hold_never_lowers_it() {
        check("0.12.0", Some("0.13.0"), Origin::Kept, &[], None, None);
    }

    #[test]
    fn a_prerelease_does_not_show_its_final() {
        check(
            "0.13.0-beta.1",
            Some("0.12.0"),
            Origin::Kept,
            &[],
            None,
            Some("0.13.0-beta.1"),
        );
    }

    #[test]
    fn the_final_after_its_prerelease_shows() {
        check(
            "0.13.0",
            Some("0.13.0-beta.1"),
            Origin::Kept,
            &["0.13.0"],
            None,
            None,
        );
    }

    #[test]
    fn an_unreadable_installed_version_changes_nothing() {
        for origin in [
            Origin::Kept,
            Origin::FirstRun,
            Origin::SetAside,
            Origin::NotKept,
        ] {
            check("dev", Some("0.12.0"), origin, &[], None, None);
        }
        assert_eq!(latest(&all(), "dev"), None);
    }

    #[test]
    fn settings_from_before_and_older_than_every_note_are_marked_seen() {
        check("0.10.0", None, Origin::Kept, &[], None, Some("0.10.0"));
        check(
            "0.10.0",
            Some("demain"),
            Origin::Kept,
            &[],
            None,
            Some("0.10.0"),
        );
    }

    #[test]
    fn the_order_of_the_list_does_not_matter() {
        let shuffled = [notes("0.11.0"), notes("0.13.0"), notes("0.12.0")];
        let got = at_start(&shuffled, "0.13.0", Some("0.11.0"), Origin::Kept);
        assert_eq!(got.show, [notes("0.13.0"), notes("0.12.0")]);
        assert_eq!(latest(&shuffled, "0.13.0"), Some(notes("0.13.0")));
    }

    #[test]
    fn latest_is_the_newest_at_or_below_the_installed_version() {
        assert_eq!(latest(&all(), "0.12.5"), Some(notes("0.12.0")));
        assert_eq!(latest(&all(), "0.12.0"), Some(notes("0.12.0")));
        assert_eq!(latest(&all(), "0.10.0"), None);
    }

    #[test]
    fn notes_without_a_feature_are_skipped() {
        let empty = Notes {
            features: Vec::new(),
            ..notes("0.13.0")
        };
        let list = [empty.clone(), notes("0.12.0")];
        let got = at_start(&list, "0.13.0", Some("0.11.0"), Origin::Kept);
        assert_eq!(got.show, [notes("0.12.0")]);
        assert_eq!(latest(&list, "0.13.0"), Some(notes("0.12.0")));
        // (alone, nothing opens: there would be nothing to close it with)
        let alone = at_start(&[empty], "0.13.0", Some("0.12.0"), Origin::Kept);
        assert_eq!((alone.show, alone.seen), (vec![], Some("0.13.0".into())));
    }

    #[test]
    fn embedded_notes_are_readable_and_newest_first() {
        let versions: Vec<Version> = embedded()
            .iter()
            .map(|n| Version::parse(&n.version).expect("an unreadable version in the notes"))
            .collect();
        assert!(!versions.is_empty());
        assert!(versions.windows(2).all(|pair| pair[0] > pair[1]));
    }

    #[test]
    fn versions_are_read_strictly() {
        for text in [
            "0.18", "v0.18.0", "dev", "0.18.0.1", "0.18.0-", "0.018.0", "",
        ] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
        assert!(Version::parse("0.9.9") < Version::parse("0.10.0"));
    }

    #[test]
    fn prereleases_order_like_semver() {
        let v = |text: &str| Version::parse(text).unwrap();
        assert!(v("1.0.0-rc.9") < v("1.0.0-rc.10"));
        assert!(v("1.0.0-alpha") < v("1.0.0-alpha.1"));
        assert!(v("1.0.0-1") < v("1.0.0-alpha"));
        assert!(v("1.0.0-alpha.beta") < v("1.0.0-beta"));
        assert!(v("1.0.0-rc.10") < v("1.0.0"));
        assert_eq!(v("1.0.0-rc.1").cmp(&v("1.0.0-rc.1")), Ordering::Equal);
        assert_ne!(v("1.0.0-rc.01").cmp(&v("1.0.0-rc.1")), Ordering::Equal);
    }
}
