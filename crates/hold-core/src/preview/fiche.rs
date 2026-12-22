//! What the details of a file (the "fiche") say of it.

use super::image;
use crate::entry::{EntryKind, split_name_and_ext};

/// The extensions of the images the view draws.
const DRAWN: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg"];

/// The type of an item as the details write it, from its name alone: `Image PNG`,
/// `Fichier MKV`, `Fichier` without an extension, `Dossier`.
pub fn type_name(name: &str, is_dir: bool) -> String {
    if is_dir {
        return "Dossier".to_owned();
    }
    let ext = split_name_and_ext(name, EntryKind::File).1.to_lowercase();
    if ext.is_empty() {
        return "Fichier".to_owned();
    }
    let what = if DRAWN.contains(&ext.as_str()) || image::is_shell_ext(&ext) {
        "Image"
    } else {
        "Fichier"
    };
    format!("{what} {}", ext.to_uppercase())
}
