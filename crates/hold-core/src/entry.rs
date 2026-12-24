// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/entry.rs at 00303a5, adapted for Hold.

//! One item of a folder, and which items the list shows.

use std::sync::Arc;

/// Windows file attribute bits Hold reads (the values of `FILE_ATTRIBUTE_*`).
pub mod attrs {
    /// `FILE_ATTRIBUTE_READONLY`.
    pub const READONLY: u32 = 0x1;
    /// `FILE_ATTRIBUTE_HIDDEN`.
    pub const HIDDEN: u32 = 0x2;
    /// `FILE_ATTRIBUTE_SYSTEM`.
    pub const SYSTEM: u32 = 0x4;
    /// `FILE_ATTRIBUTE_DIRECTORY`.
    pub const DIRECTORY: u32 = 0x10;
    /// `FILE_ATTRIBUTE_ARCHIVE`.
    pub const ARCHIVE: u32 = 0x20;
    /// `FILE_ATTRIBUTE_REPARSE_POINT`.
    pub const REPARSE_POINT: u32 = 0x400;
    /// `FILE_ATTRIBUTE_COMPRESSED`.
    pub const COMPRESSED: u32 = 0x800;
    /// `FILE_ATTRIBUTE_ENCRYPTED`.
    pub const ENCRYPTED: u32 = 0x4000;
}

/// A folder or a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A folder.
    Dir,
    /// A file.
    File,
}

/// One item inside a folder listing. The folder's path is stored once on the listing, so
/// an entry only carries its own name (keeps 100 000-item folders compact).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name on disk.
    pub name: Arc<str>,
    /// Lower-case extension without the dot (`""` for none and for folders), shared between
    /// the entries of a listing; for sorting and icons. The Ext. column shows the name's own
    /// spelling: see [`split_name_and_ext`].
    pub ext: Arc<str>,
    /// Folder or file.
    pub kind: EntryKind,
    /// Size in bytes (0 for a folder).
    pub size: u64,
    /// Last write, in milliseconds since 1970-01-01 UTC (0 = unknown).
    pub modified_ms: i64,
    /// `FILE_ATTRIBUTE_*` bits (see [`attrs`]).
    pub attrs: u32,
    /// A symbolic link or a junction: the item stands for another place. Set by the
    /// folder listing.
    pub link: bool,
}

impl Entry {
    /// An entry, its extension taken from its name.
    pub fn new(name: &str, kind: EntryKind, size: u64, modified_ms: i64, attrs: u32) -> Self {
        let ext = shared_ext(split_name_and_ext(name, kind).1);
        Self {
            name: name.into(),
            ext,
            kind,
            size,
            modified_ms,
            attrs,
            link: false,
        }
    }

    /// Whether this is a folder.
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Dir
    }

    /// Whether the hidden attribute is set.
    pub fn is_hidden(&self) -> bool {
        self.attrs & attrs::HIDDEN != 0
    }

    /// Whether the system attribute is set.
    pub fn is_system(&self) -> bool {
        self.attrs & attrs::SYSTEM != 0
    }

    /// The name the Name column shows: [`name`](Self::name), but for a search's result,
    /// whose `name` is its whole path, the last part of it.
    pub fn shown_name(&self) -> &str {
        shown_name(&self.name)
    }

    /// The folder a search's result is in (`D:\Projets\2024`); `""` for an entry of a folder,
    /// whose name has no `\`.
    pub fn folder(&self) -> &str {
        self.name.rsplit_once('\\').map_or("", |(dir, _)| dir)
    }
}

/// The last part of `name`, after its last `\`: the whole of a folder's entry name, the file
/// name of a search's result (see [`Entry::shown_name`]).
pub fn shown_name(name: &str) -> &str {
    name.rsplit('\\').next().unwrap_or(name)
}

/// The entry of a search's result: named by its whole `path` (a folder's entries are
/// named by their name), its extension that of `entry`'s name.
pub fn result_entry(path: &str, entry: &Entry) -> Entry {
    let mut e = entry.clone();
    e.name = path.into();
    e
}

/// The Name and Ext. columns of an item: for a file, the extension is what follows the
/// last dot (`README.md` → `README`, `md`); a name that starts with a dot and has no other
/// (`.gitignore`) keeps its whole name and has no extension, and so does a name ending
/// with a dot (`nom.`). A folder never has an extension.
pub fn split_name_and_ext(name: &str, kind: EntryKind) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if kind == EntryKind::File && i > 0 && i + 1 < name.len() => {
            (&name[..i], &name[i + 1..])
        }
        _ => (name, ""),
    }
}

/// Which items of a listing the list shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// Show hidden items, the hidden system ones included (Ctrl H).
    pub show_hidden: bool,
    /// The quick filter (Ctrl S): only the names that contain this text, already
    /// [`fold`](crate::jump::fold)ed (without case or accents). `None` shows every name.
    pub name: Option<Arc<str>>,
}

impl Filter {
    /// Whether the list shows `e`.
    pub fn accepts(&self, e: &Entry) -> bool {
        (self.show_hidden || !e.is_hidden())
            && self
                .name
                .as_deref()
                .is_none_or(|n| crate::jump::contains(e.shown_name(), n))
    }

    /// Whether every entry this filter shows, `other` shows too: the same hidden files, and a
    /// quick filter's text that contains `other`'s. The entries `other` shows, filtered by
    /// this one, are then all this one shows.
    pub fn narrows(&self, other: &Filter) -> bool {
        self.show_hidden == other.show_hidden
            && match (&self.name, &other.name) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(a), Some(b)) => a.contains(&**b),
            }
    }
}

/// One `Arc` per extension and listing thread instead of one per entry: a folder of 100,000
/// photos holds a handful of different extensions, each then counted, not copied.
fn shared_ext(raw: &str) -> Arc<str> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static EXTS: RefCell<HashMap<Box<str>, Arc<str>>> = RefCell::new(HashMap::new());
    }
    // most extensions are lower-case already: no allocation to look them up
    let lower;
    let key: &str = if raw.bytes().any(|b| b.is_ascii_uppercase()) || !raw.is_ascii() {
        lower = raw.to_lowercase();
        &lower
    } else {
        raw
    };
    EXTS.with(|m| {
        let mut m = m.borrow_mut();
        if let Some(a) = m.get(key) {
            return a.clone();
        }
        let a: Arc<str> = key.into();
        // long-tail extensions (hashes, numbered parts) must not grow it without bound
        if m.len() < 4096 {
            m.insert(key.into(), a.clone());
        }
        a
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 0, 0, 0)
    }

    #[test]
    fn ext_parsing() {
        assert_eq!(&*file("a.TXT").ext, "txt");
        assert_eq!(&*file(".gitignore").ext, "");
        assert_eq!(&*file("noext").ext, "");
        assert_eq!(&*file("trailing.").ext, "");
        assert_eq!(&*Entry::new("dir.d", EntryKind::Dir, 0, 0, 0).ext, "");
        // lower-casing changes byte length: must not split a char
        assert_eq!(&*file("x.İİİ").ext, "i̇i̇i̇");
    }

    #[test]
    fn split_name_and_ext_cases() {
        use EntryKind::{Dir, File};
        assert_eq!(split_name_and_ext("README.md", File), ("README", "md"));
        assert_eq!(split_name_and_ext(".gitignore", File), (".gitignore", ""));
        assert_eq!(
            split_name_and_ext("archive.tar.gz", File),
            ("archive.tar", "gz")
        );
        assert_eq!(
            split_name_and_ext("sans-extension", File),
            ("sans-extension", "")
        );
        assert_eq!(split_name_and_ext("nom.", File), ("nom.", ""));
        assert_eq!(split_name_and_ext("v1.2", Dir), ("v1.2", ""));
        assert_eq!(
            split_name_and_ext("PHOTO.JPG", File),
            ("PHOTO", "JPG"),
            "the name's own spelling"
        );
        assert_eq!(split_name_and_ext("..x", File), (".", "x"));
        assert_eq!(split_name_and_ext("été.ODT", File), ("été", "ODT"));
    }

    #[test]
    fn extensions_are_shared_between_entries() {
        let (a, b) = (file("a.png"), file("b.PNG"));
        assert!(Arc::ptr_eq(&a.ext, &b.ext));
    }

    #[test]
    fn filter_hidden() {
        let hidden = Entry::new("h", EntryKind::File, 0, 0, attrs::HIDDEN);
        let system = Entry::new(
            "pagefile.sys",
            EntryKind::File,
            0,
            0,
            attrs::HIDDEN | attrs::SYSTEM,
        );
        let only_system = Entry::new("s", EntryKind::File, 0, 0, attrs::SYSTEM);
        let normal = file("Rapport.pdf");
        let f = Filter::default();
        assert!(!f.accepts(&hidden) && !f.accepts(&system));
        assert!(f.accepts(&normal) && f.accepts(&only_system));
        let f = Filter {
            show_hidden: true,
            ..Filter::default()
        };
        assert!(
            f.accepts(&hidden) && f.accepts(&system),
            "hidden system files follow the same setting"
        );
    }

    #[test]
    fn filter_by_name() {
        let named = |n: &str| Filter {
            name: Some(crate::jump::fold(n).into()),
            ..Filter::default()
        };
        let f = named("RAP");
        assert!(f.accepts(&file("mon-rapport.pdf")));
        assert!(!f.accepts(&file("notes.md")));
        assert!(
            !f.accepts(&Entry::new("rapide", EntryKind::File, 0, 0, attrs::HIDDEN)),
            "a hidden name stays hidden"
        );
        assert!(named("rapp").narrows(&named("rap")));
        assert!(named("rap").narrows(&Filter::default()));
        assert!(!named("ra").narrows(&named("rap")), "a shorter text widens");
        assert!(!Filter::default().narrows(&named("rap")));
        let shown = Filter {
            show_hidden: true,
            ..named("rapp")
        };
        assert!(!shown.narrows(&named("rap")), "the hidden files changed");
    }
}
