//! The rules of a name Hold gives (F2 in the list, F7, Shift F4, Shift F5, a conflict's
//! « Renommer… »), checked before anything touches the disk, and the free name of a copy
//! (`rapport (2).pdf`). What Windows refuses on its own is `hold-win`'s.

use crate::entry::Entry;

/// The characters a name cannot hold, in the order the refusal writes them.
pub const FORBIDDEN: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Names Windows keeps for its devices, with or without an extension.
const RESERVED: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// Why a name is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameRefusal {
    /// Nothing typed.
    Empty,
    /// A character of [`FORBIDDEN`] (a control character too).
    Forbidden,
    /// `CON`, `NUL`, `COM1`…: the name as typed.
    Reserved(String),
    /// A last character that is a dot or a space.
    Trailing,
    /// Another entry of the folder has this name, without case: its name as it is there.
    Exists(String),
}

impl NameRefusal {
    /// The sentence under the field, word for word from the spec.
    pub fn text(&self) -> String {
        match self {
            NameRefusal::Empty => "Indiquez un nom.".to_string(),
            NameRefusal::Forbidden => {
                r#"Un nom ne peut pas contenir \ / : * ? " < > |"#.to_string()
            }
            NameRefusal::Reserved(name) => format!("« {name} » est un nom réservé par Windows."),
            NameRefusal::Trailing => {
                "Un nom ne peut pas finir par un point ou une espace.".to_string()
            }
            NameRefusal::Exists(name) => format!("« {name} » existe déjà ici."),
        }
    }
}

/// Whether `name` (one name, no separator) is one Windows keeps for a device: `CON`,
/// `con.txt`, `COM1`, `LPT9.log`.
pub fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    if RESERVED.contains(&upper.as_str()) {
        return true;
    }
    let b = upper.as_bytes();
    b.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && (b'1'..=b'9').contains(&b[3])
}

/// Checks one name, without separator.
fn check_one(name: &str) -> Result<(), NameRefusal> {
    if name.is_empty() {
        return Err(NameRefusal::Empty);
    }
    if name
        .chars()
        .any(|c| FORBIDDEN.contains(&c) || c.is_control())
    {
        return Err(NameRefusal::Forbidden);
    }
    if is_reserved(name) {
        return Err(NameRefusal::Reserved(name.to_string()));
    }
    if name.ends_with(['.', ' ']) {
        return Err(NameRefusal::Trailing);
    }
    Ok(())
}

/// Checks `name` as typed. With `nested` (F7), `\` separates folders made at once
/// (`a\b\c`), each checked; otherwise `\` is a forbidden character like the others.
pub fn check(name: &str, nested: bool) -> Result<(), NameRefusal> {
    if !nested {
        return check_one(name);
    }
    if name.is_empty() {
        return Err(NameRefusal::Empty);
    }
    if name.starts_with('\\') || name.ends_with('\\') || name.contains("\\\\") {
        return Err(NameRefusal::Forbidden);
    }
    name.split('\\').try_for_each(check_one)
}

/// The first level of a name typed for F7 (`a` for `a\b\c`): the entry the cursor goes to.
pub fn first_level(name: &str) -> &str {
    name.split('\\').next().unwrap_or(name)
}

/// The entry of `entries` named `name` without case, other than `except` (the entry being
/// renamed: a change of case alone renames it).
pub fn exists_here<'a>(
    entries: &'a [Entry],
    name: &str,
    except: Option<&str>,
) -> Option<&'a Entry> {
    let folded = name.to_lowercase();
    entries
        .iter()
        .filter(|e| except != Some(&*e.name))
        .find(|e| e.name.to_lowercase() == folded)
}

/// Splits `name` into its stem and its extension with the dot (`rapport`, `.pdf`); a folder,
/// a name without a dot and a name that only starts with one (`.gitignore`) have no extension.
pub fn stem_and_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(0) | None => (name, ""),
        Some(i) => name.split_at(i),
    }
}

/// The first name of `stem (2)ext`, `stem (3)ext`… that `taken` does not hold (compared
/// without case); `name` itself when it is free.
pub fn free_name(name: &str, is_dir: bool, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let (stem, ext) = stem_and_ext(name, is_dir);
    (2u32..)
        .map(|i| format!("{stem} ({i}){ext}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| name.to_string())
}

/// The free name of a copy of `name` in a folder listed as `entries`.
pub fn free_name_in(entries: &[Entry], name: &str, is_dir: bool) -> String {
    free_name(name, is_dir, |n| exists_here(entries, n, None).is_some())
}

/// The part of `name` a field selects when it opens: the stem of a file, the whole name of a
/// folder; as a range of UTF-16 units, as a text field counts them.
pub fn selection(name: &str, is_dir: bool) -> (u32, u32) {
    let (stem, _) = stem_and_ext(name, is_dir);
    (0, stem.encode_utf16().count() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;

    fn file(name: &str) -> Entry {
        Entry::new(name, EntryKind::File, 1, 0, 0)
    }

    #[test]
    fn invalid_chars_reserved_trailing() {
        for bad in [
            "a\\b", "a/b", "a:b", "a*", "a?", "a\"b", "a<b", "a>b", "a|b", "a\u{7}",
        ] {
            assert_eq!(check(bad, false), Err(NameRefusal::Forbidden), "{bad}");
        }
        assert_eq!(
            NameRefusal::Forbidden.text(),
            r#"Un nom ne peut pas contenir \ / : * ? " < > |"#
        );
        for reserved in ["CON", "con", "Nul.txt", "COM1", "lpt9.log", "AUX"] {
            assert!(
                matches!(check(reserved, false), Err(NameRefusal::Reserved(_))),
                "{reserved}"
            );
        }
        assert_eq!(
            check("CON", false).unwrap_err().text(),
            "« CON » est un nom réservé par Windows."
        );
        for fine in ["CONSOLE", "COM10", "com", "LPT0", "contrat.pdf"] {
            assert_eq!(check(fine, false), Ok(()), "{fine}");
        }
        assert_eq!(check("a.", false), Err(NameRefusal::Trailing));
        assert_eq!(check("a ", false), Err(NameRefusal::Trailing));
        assert_eq!(
            NameRefusal::Trailing.text(),
            "Un nom ne peut pas finir par un point ou une espace."
        );
        assert_eq!(check("", false), Err(NameRefusal::Empty));
        assert_eq!(check(".gitignore", false), Ok(()));
    }

    #[test]
    fn exists_here_checked_on_listing_case_insensitive() {
        let entries = [file("Rapport.pdf"), file("notes.md")];
        assert_eq!(
            exists_here(&entries, "rapport.PDF", None).map(|e| &*e.name),
            Some("Rapport.pdf")
        );
        assert!(exists_here(&entries, "autre.pdf", None).is_none());
        // the entry renamed is not in its own way: a change of case alone renames
        assert!(exists_here(&entries, "RAPPORT.pdf", Some("Rapport.pdf")).is_none());
        assert_eq!(
            NameRefusal::Exists("rapport.pdf".into()).text(),
            "« rapport.pdf » existe déjà ici."
        );
        assert!(exists_here(&entries, "École", None).is_none());
        let accents = [file("École")];
        assert!(exists_here(&accents, "école", None).is_some());
    }

    #[test]
    fn nested_allowed_for_new_folder_only() {
        assert_eq!(check(r"a\b\c", true), Ok(()));
        assert_eq!(check(r"a\b\c", false), Err(NameRefusal::Forbidden));
        assert_eq!(check(r"a\\b", true), Err(NameRefusal::Forbidden));
        assert_eq!(check(r"\a", true), Err(NameRefusal::Forbidden));
        assert_eq!(check(r"a\", true), Err(NameRefusal::Forbidden));
        assert!(matches!(
            check(r"a\CON\c", true),
            Err(NameRefusal::Reserved(n)) if n == "CON"
        ));
        assert_eq!(check(r"a\b.", true), Err(NameRefusal::Trailing));
        assert_eq!(check(r"a\b:c", true), Err(NameRefusal::Forbidden));
        assert_eq!(first_level(r"a\b\c"), "a");
        assert_eq!(first_level("seul"), "seul");
    }

    #[test]
    fn free_name_2_3() {
        let entries = [file("rapport.pdf"), file("Rapport (2).pdf"), file("src")];
        assert_eq!(
            free_name_in(&entries, "rapport.pdf", false),
            "rapport (3).pdf"
        );
        assert_eq!(free_name_in(&entries, "neuf.pdf", false), "neuf.pdf");
        let dirs = [Entry::new("v1.2", EntryKind::Dir, 0, 0, 0)];
        assert_eq!(
            free_name_in(&dirs, "v1.2", true),
            "v1.2 (2)",
            "a folder keeps its dot"
        );
        let dots = [file(".gitignore"), file("archive.tar.gz")];
        assert_eq!(free_name_in(&dots, ".gitignore", false), ".gitignore (2)");
        assert_eq!(
            free_name_in(&dots, "archive.tar.gz", false),
            "archive.tar (2).gz"
        );
    }

    #[test]
    fn rename_selects_stem_folder_whole() {
        assert_eq!(selection("rapport.pdf", false), (0, 7));
        assert_eq!(selection("v1.2", true), (0, 4));
        assert_eq!(selection(".gitignore", false), (0, 10));
        assert_eq!(selection("Été.txt", false), (0, 3));
        // UTF-16 units: an emoji counts two
        assert_eq!(selection("😀.txt", false), (0, 2));
        assert_eq!(selection("nouveau.txt", false), (0, 7));
    }
}
