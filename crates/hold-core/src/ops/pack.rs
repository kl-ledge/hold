//! Whole archives: the name a new one is proposed under (Alt F5), its format and its extension, and
//! which of the files marked are archives of their own (Alt F9, Alt Shift F9).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::names::stem_and_ext;
use super::request::Source;
use crate::archive::same_archive;
use crate::path;

/// What a new archive is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackFormat {
    /// zip.
    #[default]
    Zip,
    /// 7z.
    SevenZ,
    /// tar compressed with gzip.
    TarGz,
    /// tar compressed with zstd.
    TarZst,
}

impl PackFormat {
    /// All of them, in the order the window shows them.
    pub const ALL: [PackFormat; 4] = [
        PackFormat::Zip,
        PackFormat::SevenZ,
        PackFormat::TarGz,
        PackFormat::TarZst,
    ];

    /// Its extension, without the dot: also how it is shown.
    pub fn extension(self) -> &'static str {
        match self {
            PackFormat::Zip => "zip",
            PackFormat::SevenZ => "7z",
            PackFormat::TarGz => "tar.gz",
            PackFormat::TarZst => "tar.zst",
        }
    }

    /// The format the name of `path` says, if it says one of them.
    pub fn of(path: &str) -> Option<PackFormat> {
        split(path).1
    }
}

/// What the name of an archive can end with, the longest first; [`PackFormat`] makes no plain tar.
const ENDS: [(&str, Option<PackFormat>); 7] = [
    (".tar.zst", Some(PackFormat::TarZst)),
    (".tar.gz", Some(PackFormat::TarGz)),
    (".tzst", Some(PackFormat::TarZst)),
    (".tgz", Some(PackFormat::TarGz)),
    (".zip", Some(PackFormat::Zip)),
    (".tar", None),
    (".7z", Some(PackFormat::SevenZ)),
];

/// `path` without the extension of [`ENDS`] its name has, and what that says. A name that is only
/// an extension has none.
fn split(path: &str) -> (&str, Option<PackFormat>) {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    for (end, format) in ENDS {
        let Some(at) = path.len().checked_sub(end.len()) else {
            continue;
        };
        let ends = path.get(at..).is_some_and(|e| e.eq_ignore_ascii_case(end));
        if ends && name.len() > end.len() {
            return (&path[..at], format);
        }
    }
    (path, None)
}

/// `name` without the extension of a format.
pub fn without_format(name: &str) -> &str {
    split(name).0
}

/// The name proposed for an archive of `sources`, entries of `folder`: that of the only one,
/// without its extension, or the folder's; at a drive's root, its letter.
pub fn archive_name(sources: &[Source], folder: &Path, format: PackFormat) -> String {
    let stem = match sources {
        [one] if one.is_dir => one.name.clone(),
        [one] => match split(&one.name).0 {
            whole if whole == one.name => stem_and_ext(whole, false).0.to_string(),
            stem => stem.to_string(),
        },
        _ => {
            let title = path::title(folder);
            let last = title.rsplit('\\').next().unwrap_or_default();
            last.trim_end_matches(':').to_string()
        }
    };
    format!("{stem}.{}", format.extension())
}

/// `path` with the extension of `format` in the place of another format's, or after its name. A
/// folder (`E:\x\`) stays as it is. The spaces around it go.
pub fn with_format(path: &str, format: PackFormat) -> String {
    let path = path.trim();
    if path.is_empty() || path.ends_with(['\\', '/']) {
        return path.to_string();
    }
    let (stem, now) = split(path);
    if now == Some(format) {
        return path.to_string();
    }
    format!("{stem}.{}", format.extension())
}

/// `archives` without the other parts of a set several of them are (`x.part1.rar`, `x.part2.rar`):
/// its first part stands for it. Those of two folders are two archives, whatever their names.
pub fn one_of_each(archives: &[Source]) -> Vec<&Source> {
    let first = |s: &Source| {
        let name = s.name.to_lowercase();
        (!name.ends_with(".rar"), name.len(), name)
    };
    let folder = |s: &Source| path::parent(&s.path).map(|up| path::key(&up));
    let same = |a: &Source, b: &Source| same_archive(&a.name, &b.name) && folder(a) == folder(b);
    let mut kept: Vec<&Source> = Vec::new();
    for a in archives {
        match kept.iter_mut().find(|k| same(k, a)) {
            Some(k) if first(a) < first(k) => *k = a,
            Some(_) => {}
            None => kept.push(a),
        }
    }
    kept
}

/// The paths of `archives`, a set in several parts once.
pub fn paths_of_each(archives: &[Source]) -> Vec<PathBuf> {
    let each = one_of_each(archives).into_iter();
    each.map(|a| a.path.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_archives_of_one_name_are_both_kept() {
        let mut both = src(r"D:\un", &[("x.zip", false)]);
        both.extend(src(r"D:\deux", &[("x.zip", false)]));
        assert_eq!(paths_of_each(&both).len(), 2);
    }

    fn src(dir: &str, names: &[(&str, bool)]) -> Vec<Source> {
        let of = |(name, dir_): &(&str, bool)| Source::new(Path::new(dir), name, *dir_);
        names.iter().map(of).collect()
    }

    fn name(dir: &str, names: &[(&str, bool)]) -> String {
        archive_name(&src(dir, names), Path::new(dir), PackFormat::Zip)
    }

    #[test]
    fn name_of_one_entry_or_of_the_folder() {
        let one = |n, is_dir| name(r"D:\Projets", &[(n, is_dir)]);
        assert_eq!(one("photos", true), "photos.zip");
        assert_eq!(one("rapport.pdf", false), "rapport.zip");
        // a folder's dot is no extension, nor is the one a name begins with
        assert_eq!(one("v1.2", true), "v1.2.zip");
        assert_eq!(one(".gitignore", false), ".gitignore.zip");
        assert_eq!(one("photos.tar.gz", false), "photos.zip");
        let two = [("a", true), ("b.txt", false)];
        assert_eq!(name(r"D:\Projets", &two), "Projets.zip");
        assert_eq!(name(r"D:\Projets\v1.2", &two), "v1.2.zip");
        let gz = archive_name(&src(r"D:\x", &two), Path::new(r"D:\x"), PackFormat::TarGz);
        assert_eq!(gz, "x.tar.gz");
    }

    #[test]
    fn at_a_drive_root() {
        let two = [("a", true), ("b.txt", false)];
        assert_eq!(name(r"D:\", &two), "D.zip");
        assert_eq!(name(r"\\nas\partage", &two), "partage.zip");
        assert_eq!(name(r"D:\", &[("a", true)]), "a.zip");
    }

    /// The view knows the same extensions: its test reads the same file.
    #[test]
    fn the_view_knows_these_extensions() {
        let ends: std::collections::BTreeMap<_, _> = ENDS.into_iter().collect();
        let got = serde_json::to_string_pretty(&ends).unwrap() + "\n";
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pack_formats.json"
        );
        if std::env::var("HOLD_BLESS").is_ok_and(|v| v == "1") {
            std::fs::write(path, &got).unwrap();
        }
        let want = std::fs::read_to_string(path).unwrap();
        assert_eq!(got, want.replace('\r', ""), "HOLD_BLESS=1 to accept");
    }

    #[test]
    fn format_changes_the_extension() {
        for (from, format, to) in [
            (r"E:\a.tar.gz", PackFormat::Zip, r"E:\a.zip"),
            (r"E:\a.zip", PackFormat::TarGz, r"E:\a.tar.gz"),
            (r"E:\A.ZIP", PackFormat::SevenZ, r"E:\A.7z"),
            (r"E:\a.7z", PackFormat::TarZst, r"E:\a.tar.zst"),
            (r"E:\a.tar", PackFormat::TarZst, r"E:\a.tar.zst"),
            // what is no format's keeps its point
            (r"E:\v1.2", PackFormat::Zip, r"E:\v1.2.zip"),
            (r"E:\v1.2.zip", PackFormat::SevenZ, r"E:\v1.2.7z"),
            // another way to write it stays
            (r"E:\a.tgz", PackFormat::TarGz, r"E:\a.tgz"),
            (r"E:\a.tgz", PackFormat::Zip, r"E:\a.zip"),
            // only the name counts, and a folder has none
            (r"E:\x.zip\a", PackFormat::SevenZ, r"E:\x.zip\a.7z"),
            (r"E:\x\", PackFormat::Zip, r"E:\x\"),
            (r"E:\x\.zip", PackFormat::SevenZ, r"E:\x\.zip.7z"),
            ("", PackFormat::Zip, ""),
            // the spaces around are not the name's
            (" E:\\a.zip  ", PackFormat::SevenZ, r"E:\a.7z"),
        ] {
            assert_eq!(with_format(from, format), to, "{from}");
        }
        for f in PackFormat::ALL {
            assert_eq!(PackFormat::of(&with_format(r"E:\été", f)), Some(f));
        }
        assert_eq!(PackFormat::of("a.rar"), None);
        assert_eq!(PackFormat::of(".zip"), None);
        let json = serde_json::to_string(&PackFormat::ALL).unwrap();
        assert_eq!(json, r#"["zip","sevenZ","tarGz","tarZst"]"#);
    }

    /// The parts of one archive are not so many archives.
    #[test]
    fn a_set_counts_once() {
        let of = |names: &[&str]| {
            let all: Vec<_> = names.iter().map(|n| (*n, false)).collect();
            let all = src(r"E:\", &all);
            let one = one_of_each(&all).into_iter().map(|s| s.name.clone());
            one.collect::<Vec<_>>()
        };
        assert_eq!(of(&["b.zip", "a.zip", "a.7z"]), ["b.zip", "a.zip", "a.7z"]);
        assert_eq!(
            of(&["x.part2.rar", "x.part1.rar", "x.part10.rar", "y.zip"]),
            ["x.part1.rar", "y.zip"]
        );
        assert_eq!(of(&["x.r00", "x.r01", "X.rar"]), ["X.rar"]);
        assert_eq!(of(&["x.rar", "x.part1.rar"]), ["x.rar", "x.part1.rar"]);
    }
}
