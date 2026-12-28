//! The key of a row's picture: which icon or thumbnail the view asks the `hold-icon`
//! protocol for. A type's icon is shared by every file of the type (`t:md:16`); a file whose
//! icon is its own (a program, a shortcut, a folder with an icon of its own) has a key of
//! its own (`f:<hash>:16`), and so has a thumbnail (`m:<hash>:96x80`, Icons view only: the
//! box the picture fits in, its shape kept).
//!
//! A file's key is a hash of its path, size and last write: a changed file has another key,
//! so the view and the WebView's cache never show an old picture. The key carries no path;
//! the `rows` command hands the paths of a page's keys to the icon service.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::entry::{Entry, EntryKind, attrs};
use crate::state::View;

/// The size of a row's icon in Details, in CSS pixels.
pub const DETAILS_PX: u32 = 16;
/// The size of a tile's icon in Icons, in CSS pixels: the mockup's folder, square, inside the
/// tile's art box.
pub const ICONS_PX: u32 = 72;
/// The tile's art box in Icons, in CSS pixels: a thumbnail fits in it, its shape kept.
pub const THUMB_BOX: (u32, u32) = (96, 80);

/// The extension that stands for a folder in a type key: a real extension never starts
/// with a dot.
const FOLDER: &str = ".folder";

/// What a row's picture is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconKey {
    /// The icon of a type: `ext` lower case (`""` for none), or a plain folder.
    Type {
        /// The extension, lower case, ASCII letters, digits and `-_+~` only.
        ext: String,
        /// A plain folder rather than a file.
        folder: bool,
        /// Its size, in CSS pixels.
        size: u32,
    },
    /// A file's own icon.
    File {
        /// The hash of the file's path, size and last write.
        hash: u64,
        /// Its size, in CSS pixels.
        size: u32,
    },
    /// A file's thumbnail (its icon when the shell has no picture of it).
    Thumb {
        /// The hash of the file's path, size and last write.
        hash: u64,
        /// The width of the box it fits in, in CSS pixels.
        width: u32,
        /// The height of the box it fits in, in CSS pixels.
        height: u32,
    },
}

impl IconKey {
    /// The box the picture fits in, in CSS pixels: width and height (a square for an icon).
    pub fn bounds(&self) -> (u32, u32) {
        match self {
            Self::Type { size, .. } | Self::File { size, .. } => (*size, *size),
            Self::Thumb { width, height, .. } => (*width, *height),
        }
    }
}

impl fmt::Display for IconKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Type {
                folder: true, size, ..
            } => write!(f, "t:{FOLDER}:{size}"),
            Self::Type { ext, size, .. } => write!(f, "t:{ext}:{size}"),
            Self::File { hash, size } => write!(f, "f:{hash:016x}:{size}"),
            Self::Thumb {
                hash,
                width,
                height,
            } => write!(f, "m:{hash:016x}:{width}x{height}"),
        }
    }
}

/// A text that is not an icon key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadKey;

impl FromStr for IconKey {
    type Err = BadKey;

    fn from_str(text: &str) -> Result<Self, BadKey> {
        let mut parts = text.split(':');
        let (Some(kind), Some(what), Some(size), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(BadKey);
        };
        let px = |text: &str| match text.parse::<u32>() {
            Ok(n) if (1..=256).contains(&n) && !text.starts_with('0') => Ok(n),
            _ => Err(BadKey),
        };
        if kind == "m" {
            let (width, height) = size.split_once('x').ok_or(BadKey)?;
            let (width, height) = (px(width)?, px(height)?);
            let hash = (what.len() == 16)
                .then(|| u64::from_str_radix(what, 16).ok())
                .flatten()
                .ok_or(BadKey)?;
            return Ok(Self::Thumb {
                hash,
                width,
                height,
            });
        }
        let size = px(size)?;
        let hash = || {
            (what.len() == 16)
                .then(|| u64::from_str_radix(what, 16).ok())
                .flatten()
                .ok_or(BadKey)
        };
        match kind {
            "t" if what == FOLDER => Ok(Self::Type {
                ext: String::new(),
                folder: true,
                size,
            }),
            "t" if safe_ext(what) => Ok(Self::Type {
                ext: what.to_string(),
                folder: false,
                size,
            }),
            "f" => Ok(Self::File {
                hash: hash()?,
                size,
            }),
            _ => Err(BadKey),
        }
    }
}

/// Whether `ext` can stand in a type key, and so in a URL and in a file name: ASCII
/// letters (lower case), digits and `-_+~`, 32 at most.
fn safe_ext(ext: &str) -> bool {
    ext.len() <= 32
        && ext
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_+~".contains(&b))
}

/// What Windows says of a type's pictures: on Windows, the registry
/// (`hold_win::thumbs`); elsewhere and in tests, [`PlainKinds`].
pub trait IconKinds: Send + Sync {
    /// Whether each file of type `ext` (lower case) has an icon of its own: `exe`, `lnk`…
    fn own_icon(&self, ext: &str) -> bool;
    /// Whether the shell can draw a thumbnail of a file of type `ext`.
    fn thumbnail(&self, ext: &str) -> bool;
    /// Whether Windows knows type `ext` (it has an association): the icon of a type it does
    /// not know is the generic one, under the key of no extension (`t::16`), so that
    /// archives cut in `.001` to `.999` or logs named by date share one icon.
    fn known(&self, ext: &str) -> bool;
}

/// The types every Windows draws so, without asking the registry.
pub struct PlainKinds;

impl IconKinds for PlainKinds {
    fn own_icon(&self, ext: &str) -> bool {
        matches!(
            ext,
            "exe" | "ico" | "lnk" | "url" | "cur" | "ani" | "scr" | "cpl" | "msc"
        )
    }

    fn thumbnail(&self, ext: &str) -> bool {
        matches!(
            ext,
            "jpg"
                | "jpeg"
                | "png"
                | "gif"
                | "bmp"
                | "tif"
                | "tiff"
                | "webp"
                | "heic"
                | "mp4"
                | "mov"
                | "avi"
                | "mkv"
                | "wmv"
        )
    }

    fn known(&self, _: &str) -> bool {
        true
    }
}

/// The key of a plain folder's icon in `view`: also `..`'s, which goes to one.
pub fn folder_key(view: View) -> IconKey {
    IconKey::Type {
        ext: String::new(),
        folder: true,
        size: view_px(view),
    }
}

/// The size of a row's icon in `view`, in CSS pixels.
fn view_px(view: View) -> u32 {
    match view {
        View::Details => DETAILS_PX,
        View::Icons => ICONS_PX,
    }
}

/// The key of the icon of `entry`'s type, whatever the entry itself: all there is for a file
/// inside an archive, of which the shell knows nothing.
pub fn type_key(entry: &Entry, view: View, kinds: &dyn IconKinds) -> IconKey {
    let folder = entry.kind == EntryKind::Dir;
    let ext = &*entry.ext;
    let ext = if folder || !safe_ext(ext) || !kinds.known(ext) {
        String::new()
    } else {
        ext.to_string()
    };
    IconKey::Type {
        ext,
        folder,
        size: view_px(view),
    }
}

/// The key of the icon of an entry known by its name alone (a result of « Rechercher
/// partout »), at the Details view's size.
pub fn name_key(name: &str, folder: bool, kinds: &dyn IconKinds) -> IconKey {
    let ext = match name.rfind('.') {
        Some(i) if i > 0 && !folder => name[i + 1..].to_lowercase(),
        _ => String::new(),
    };
    let ext = if safe_ext(&ext) && kinds.known(&ext) {
        ext
    } else {
        String::new()
    };
    IconKey::Type {
        ext,
        folder,
        size: DETAILS_PX,
    }
}

/// The key of `entry`'s picture in a list of `dir` shown in `view`, and the path the icon
/// service needs for a key of a file (none for a type's).
pub fn key_for(
    entry: &Entry,
    dir: &Path,
    view: View,
    kinds: &dyn IconKinds,
) -> (IconKey, Option<PathBuf>) {
    let size = view_px(view);
    let ext = &*entry.ext;
    let own = match entry.kind {
        // (Windows reads a folder's desktop.ini only when it is read-only or a system folder)
        EntryKind::Dir => entry.attrs & (attrs::READONLY | attrs::SYSTEM) != 0,
        // (an extension a type key cannot hold is asked of the file itself)
        EntryKind::File => kinds.own_icon(ext) || !safe_ext(ext),
    };
    let thumb = view == View::Icons && entry.kind == EntryKind::File && kinds.thumbnail(ext);
    if !own && !thumb {
        return (type_key(entry, view, kinds), None);
    }
    let path = dir.join(&*entry.name);
    let hash = file_hash(&path, entry.size, entry.modified_ms);
    let key = if thumb {
        let (width, height) = THUMB_BOX;
        IconKey::Thumb {
            hash,
            width,
            height,
        }
    } else {
        IconKey::File { hash, size }
    };
    (key, Some(path))
}

/// The key of a file's own icon at the size of a row in Details, from its size and last write.
pub fn own_key(path: &Path, size: u64, modified_ms: i64) -> IconKey {
    IconKey::File {
        hash: file_hash(path, size, modified_ms),
        size: DETAILS_PX,
    }
}

/// FNV-1a of the path (lower case: Windows paths do not care for case), the size and the
/// last write.
fn file_hash(path: &Path, size: u64, modified_ms: i64) -> u64 {
    let text = format!(
        "{}\n{size}\n{modified_ms}",
        path.to_string_lossy().to_lowercase()
    );
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 10, 1_000, 0)
    }

    fn key(entry: &Entry, view: View) -> (String, Option<PathBuf>) {
        let (k, p) = key_for(entry, Path::new(r"D:\x"), view, &PlainKinds);
        (k.to_string(), p)
    }

    #[test]
    fn a_readme_has_its_type_s_icon() {
        assert_eq!(
            key(&file("README.md"), View::Details),
            ("t:md:16".into(), None)
        );
        assert_eq!(
            key(&file("Makefile"), View::Details),
            ("t::16".into(), None)
        );
        let folder = Entry::new("src", EntryKind::Dir, 0, 0, 0);
        assert_eq!(key(&folder, View::Details), ("t:.folder:16".into(), None));
        assert_eq!(
            key(&file("README.md"), View::Icons),
            ("t:md:72".into(), None)
        );
    }

    /// Windows without an association for `001`.
    struct No001;

    impl IconKinds for No001 {
        fn own_icon(&self, ext: &str) -> bool {
            PlainKinds.own_icon(ext)
        }
        fn thumbnail(&self, ext: &str) -> bool {
            PlainKinds.thumbnail(ext)
        }
        fn known(&self, ext: &str) -> bool {
            ext != "001"
        }
    }

    #[test]
    fn a_type_windows_does_not_know_has_the_generic_icon() {
        let at = |name: &str| {
            key_for(&file(name), Path::new(r"D:\x"), View::Details, &No001)
                .0
                .to_string()
        };
        assert_eq!(at("archive.7z.001"), "t::16");
        assert_eq!(at("README.md"), "t:md:16");
    }

    #[test]
    fn a_program_has_its_own_icon() {
        let (k, path) = key(&file("setup.exe"), View::Details);
        assert!(k.starts_with("f:") && k.ends_with(":16"), "{k}");
        assert_eq!(path, Some(Path::new(r"D:\x").join("setup.exe")));
        // a folder with an icon of its own: read-only or system
        let custom = Entry::new("Photos", EntryKind::Dir, 0, 0, attrs::READONLY);
        assert!(key(&custom, View::Details).0.starts_with("f:"));
        // an extension a URL or a file name cannot hold
        assert!(
            key(&file("lettre.résumé"), View::Details)
                .0
                .starts_with("f:")
        );
    }

    #[test]
    fn no_thumbnail_in_details() {
        assert_eq!(
            key(&file("IMG_4102.jpg"), View::Details),
            ("t:jpg:16".into(), None)
        );
        let (k, path) = key(&file("IMG_4102.jpg"), View::Icons);
        assert!(k.starts_with("m:") && k.ends_with(":96x80"), "{k}");
        assert!(path.is_some());
    }

    #[test]
    fn a_changed_file_has_another_key() {
        let before = key(&file("setup.exe"), View::Details).0;
        let after = key(
            &Entry::new("setup.exe", EntryKind::File, 11, 1_000, 0),
            View::Details,
        )
        .0;
        assert_ne!(before, after);
        // Windows paths do not care for case
        assert_eq!(before, key(&file("SETUP.EXE"), View::Details).0);
    }

    #[test]
    fn keys_read_back() {
        for text in [
            "t:md:16",
            "t::16",
            "t:.folder:72",
            "f:00ff00ff00ff00ff:16",
            "m:0123456789abcdef:96x80",
        ] {
            assert_eq!(text.parse::<IconKey>().unwrap().to_string(), text);
        }
        for bad in [
            "",
            "t:md",
            "t:md:0",
            "t:md:999",
            "t:../x:16",
            "t:MD:16",
            "f:12:16",
            "x:md:16",
            "t:md:16:1",
            "m:0123456789abcdef:96",
            "m:0123456789abcdef:96x0",
            "m:0123456789abcdef:x80",
            "t:md:016",
        ] {
            assert_eq!(bad.parse::<IconKey>(), Err(BadKey), "{bad}");
        }
    }
}
