// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-archive/src/names.rs at 00303a5, adapted for Hold.

//! ZIP entry names. Entries without the UTF-8 flag are in the creating PC's OEM code page:
//! Explorer's "Compressed (zipped) folder" on a French Windows writes CP850, on a Turkish one
//! CP857, where the `zip` crate reads CP437 and shows other letters. Decode like Explorer does instead.

use std::borrow::Cow;
#[cfg(not(windows))]
use std::sync::OnceLock;

#[cfg(windows)]
pub(crate) use hold_win::archive_sys::{decode_codepage, legacy_oem_codepage};

/// Off Windows there is no OEM code page setting; take the one Windows would use for the
/// user's language (LC_ALL / LC_CTYPE / LANG), since the
/// archives in question were made on Windows PCs of that language.
#[cfg(not(windows))]
pub(crate) fn legacy_oem_codepage() -> u32 {
    static CP: OnceLock<u32> = OnceLock::new();
    *CP.get_or_init(|| {
        let lang = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
            .unwrap_or_default()
            .to_ascii_lowercase();
        oem_codepage_for_language(lang.get(..2).unwrap_or(""))
    })
}

/// Windows' default OEM code page per language (LOCALE_IDEFAULTCODEPAGE).
#[cfg(not(windows))]
fn oem_codepage_for_language(lang: &str) -> u32 {
    match lang {
        "tr" => 857,
        "ru" | "uk" | "be" | "bg" | "sr" | "mk" | "kk" | "ky" | "tt" => 866,
        "el" => 737,
        "pl" | "cs" | "sk" | "hu" | "hr" | "sl" | "ro" | "bs" | "sq" => 852,
        "lt" | "lv" | "et" => 775,
        "he" => 862,
        "ar" | "fa" | "ur" => 720,
        "pt" => 850,
        "de" | "fr" | "es" | "it" | "nl" | "da" | "nb" | "nn" | "no" | "sv" | "fi" | "is"
        | "ca" | "eu" | "gl" => 850,
        "th" => 874,
        "ja" => 932,
        "zh" => 936,
        "ko" => 949,
        "vi" => 1258,
        _ => 437,
    }
}

#[cfg(not(windows))]
pub(crate) fn decode_codepage(raw: &[u8], cp: u32) -> Option<String> {
    let table = oem_cp::code_table::DECODING_TABLE_CP_MAP.get(&(cp as u16))?;
    Some(table.decode_string_lossy(raw))
}

/// Best name for an entry: valid UTF-8 bytes are UTF-8 (flagged or not); a name the reader
/// already resolved from the Info-ZIP Unicode Path field stays as it is; anything else is the
/// legacy OEM code page; `fallback` (the reader's own decoding) if that fails too.
pub(crate) fn entry_name<'a>(raw: &[u8], fallback: Cow<'a, str>) -> Cow<'a, str> {
    entry_name_in(raw, fallback, legacy_oem_codepage())
}

/// [`entry_name`] with the OEM code page `cp`.
pub(crate) fn entry_name_in<'a>(raw: &[u8], fallback: Cow<'a, str>, cp: u32) -> Cow<'a, str> {
    if raw.is_ascii() {
        return fallback;
    }
    if let Ok(s) = std::str::from_utf8(raw) {
        return Cow::Owned(s.to_string());
    }
    // A resolved Unicode Path name is not the code page 437 reading of the header bytes and it
    // is the archive's own word for the entry, so keep it. The plain 437 reading means no
    // better name was stored and the header bytes still need the OEM page below (#4346).
    if decode_codepage(raw, 437).as_deref() != Some(fallback.as_ref()) {
        return fallback;
    }
    match decode_codepage(raw, cp) {
        Some(s) => Cow::Owned(s),
        None => fallback,
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
