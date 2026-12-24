use std::path::Path;

use super::*;

fn q(text: &str) -> Query {
    Query::parse(text)
}

fn name(query: &str, name: &str) -> bool {
    q(query).matches_name(&fold(name))
}

#[test]
fn words_in_any_order() {
    assert!(name("facture 2025", "2025-facture.pdf"));
    assert!(name("2025 facture", "facture 2025.pdf"));
    assert!(!name("facture 2024", "2025-facture.pdf"));
}

#[test]
fn glob_matches_the_whole_name() {
    assert!(name("*.pdf", "rapport.pdf"));
    assert!(!name("*.pdf", "rapport.pdf.txt"));
    assert!(name("a?c", "abc"));
    assert!(name("a?c", "ABC"));
    assert!(!name("a?c", "abcd"));
    assert!(!name("a?c", "xabc"));
    // a glob and a plain word together
    assert!(name("*.pdf moreau", "facture-moreau.pdf"));
    assert!(!name("*.pdf moreau", "facture-dupont.pdf"));
}

#[test]
fn backslash_word_searches_the_path() {
    let query = q(r"projets\ facture");
    assert!(query.needs_path());
    assert!(query.matches_name(&fold("facture.pdf")));
    assert!(query.matches_path(&fold(r"D:\Projets\2024\facture.pdf")));
    assert!(!query.matches_path(&fold(r"D:\Documents\facture.pdf")));
    assert!(!q("facture").needs_path());
    // a path word alone takes every name
    assert!(q(r"projets\").matches_name(&fold("x.txt")));
}

#[test]
fn case_and_accents_are_folded() {
    assert!(name("ETE", "été"));
    assert!(name("été", "ETE.txt"));
    assert!(name("oeuvre", "Œuvre complète.docx"));
    assert!(name("aeternam", "Æternam"));
    assert!(name("ile", "Île de Ré"));
    assert!(name("chateau", "Château"));
    assert!(name("noel", "Noël"));
    assert!(name("a", "Ä"));
    assert!(name("strasse", "Straße"));
    // Turkish: the dotted capital and the dotless small i both read as i
    assert!(name("istanbul", "İstanbul"));
    assert!(name("ilik", "ılık"));
    assert_eq!(fold("İ"), vec!['i']);
    // a name written decomposed (e + combining acute) reads as the composed one
    assert_eq!(fold("e\u{301}te"), fold("été"));
    assert_eq!(fold("ÉTÉ"), vec!['e', 't', 'e']);
}

#[test]
fn every_latin_letter_folds_to_plain_ascii() {
    for c in ('\u{c0}'..='\u{17f}').filter(|&c| c != '×' && c != '÷') {
        let folded = fold(&c.to_string());
        assert!(
            !folded.is_empty() && folded.iter().all(|f| f.is_ascii_lowercase()),
            "{c} folds to {folded:?}"
        );
    }
}

#[test]
fn empty_and_spaces_only_search_nothing() {
    for text in ["", " ", "   \t "] {
        let query = q(text);
        assert!(query.is_empty());
        assert!(!query.matches_name(&fold("abc")));
    }
}

#[test]
fn highlight_marks_each_word() {
    assert_eq!(
        q("facture 2025").highlight("2025-facture.pdf"),
        vec![(0, 4), (5, 12)]
    );
    // byte ranges of the name as written, accents and ligatures included
    let name = "Œuvre été.txt";
    let ranges = q("oeuvre ete").highlight(name);
    let marked: Vec<&str> = ranges.iter().map(|&(a, b)| &name[a..b]).collect();
    assert_eq!(marked, vec!["Œuvre", "été"]);
    // a glob marks its literal parts
    assert_eq!(q("*.pdf").highlight("a.pdf"), vec![(1, 5)]);
    // overlapping words merge
    assert_eq!(q("fac act").highlight("facture"), vec![(0, 4)]);
    assert!(q("zzz").highlight("facture").is_empty());
}

#[test]
fn highlight_in_utf16_units_for_the_views() {
    let name = "Œuvre été.txt";
    let ranges = utf16_ranges(name, &q("ete").highlight(name));
    assert_eq!(ranges, vec![(6, 9)]);
    let units: Vec<u16> = name.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[6..9]).unwrap(), "été");
    // outside the BMP: an emoji counts two units
    let name = "😀 œuvre";
    assert_eq!(
        utf16_ranges(name, &q("oeuvre").highlight(name)),
        vec![(3, 8)]
    );
}

fn ranked(query: &str, name: &str, is_dir: bool, path: &str) -> Rank {
    let path = Path::new(path);
    rank(
        &q(query),
        name,
        is_dir,
        path.as_os_str().len(),
        is_system(path),
    )
}

#[test]
fn exact_then_prefix_then_rest() {
    let exact = ranked("rapport", "Rapport", false, r"D:\a\Rapport");
    let prefix = ranked(
        "rapport",
        "rapport-final.docx",
        false,
        r"D:\rapport-final.docx",
    );
    let rest = ranked(
        "rapport",
        "vieux rapport.docx",
        false,
        r"D:\vieux rapport.docx",
    );
    assert!(
        exact < prefix && prefix < rest,
        "{exact:?} {prefix:?} {rest:?}"
    );
    assert_eq!((exact.class, prefix.class, rest.class), (0, 1, 2));
    // accents and case are folded here too
    assert_eq!(ranked("ete", "Été", false, r"D:\Été").class, 0);
}

#[test]
fn folders_first_on_ties_then_shorter_path() {
    let folder = ranked(
        "photos",
        "photos 2024",
        true,
        r"D:\un\long\chemin\photos 2024",
    );
    let file = ranked("photos", "photos 2024.zip", false, r"D:\photos 2024.zip");
    assert!(folder < file);
    let short = ranked("photos", "photos.zip", false, r"D:\photos.zip");
    let long = ranked("photos", "photos.zip", false, r"D:\a\b\photos.zip");
    assert!(short < long);
    let mut hits = [
        Hit {
            path: r"D:\a\b\photos.zip".into(),
            is_dir: false,
            rank: long,
            attrs: 0,
        },
        Hit {
            path: r"D:\photos.zip".into(),
            is_dir: false,
            rank: short,
            attrs: 0,
        },
    ];
    hits.sort();
    assert_eq!(hits[0].rank, short);
}

#[test]
fn system_folders_come_last_not_hidden() {
    assert!(is_system(Path::new(r"C:\Windows\System32\notepad.exe")));
    assert!(is_system(Path::new(r"C:\Program Files\Hold\hold.exe")));
    assert!(is_system(Path::new(r"D:\Program Files (x86)\x")));
    assert!(is_system(Path::new(r"C:\ProgramData\x")));
    assert!(is_system(Path::new(r"c:\windows")));
    assert!(!is_system(Path::new(r"C:\Users\moi\Windows\notes.txt")));
    assert!(!is_system(Path::new(r"C:\")));
    let system = ranked("notepad", "notepad.exe", false, r"C:\Windows\notepad.exe");
    let rest = ranked(
        "notepad",
        "mon notepad.txt",
        false,
        r"D:\a\b\c\mon notepad.txt",
    );
    assert!(rest < system);
    // still found: it only sorts after
    assert!(name("notepad", "notepad.exe"));
}

#[test]
fn texts_of_the_header() {
    assert_eq!(messages::results(1, false, false), "1 résultat");
    assert_eq!(
        messages::results(1284, false, false),
        "1\u{a0}284 résultats"
    );
    assert_eq!(
        messages::results(10, false, true),
        "10 résultats pour l'instant"
    );
    assert_eq!(
        messages::results(10_000, true, false),
        "Plus de 10\u{a0}000 résultats"
    );
    assert_eq!(
        messages::no_name_contains("facture 2025", false),
        "Aucun nom ne contient « facture 2025 »."
    );
}

#[test]
fn drives_say_whether_they_are_indexed() {
    use crate::drive::{Drive, DriveKind};
    use std::path::PathBuf;
    let drive = |letter: char, kind: DriveKind| Drive {
        letter,
        kind,
        ..Drive::wsl()
    };
    let drives = [
        drive('C', DriveKind::Fixed),
        drive('E', DriveKind::Removable),
        drive('G', DriveKind::Optical),
        Drive::wsl(),
    ];
    let roots = [(PathBuf::from(r"C:\"), RootState::Ready)];
    let got = indexing(&drives, &roots);
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].letter, got[0].state), ('C', Some(RootState::Ready)));
    assert_eq!(
        (got[1].letter, got[1].kind, got[1].state),
        ('E', DriveKind::Removable, None)
    );
    assert_eq!(root_letter(std::path::Path::new(r"d:\")), Some('D'));
    assert_eq!(root_letter(std::path::Path::new(r"\\srv\share")), None);
    assert_eq!(
        serde_json::to_value(RootState::Building { percent: Some(62) }).unwrap(),
        serde_json::json!({"kind": "building", "percent": 62})
    );
    assert_eq!(
        serde_json::to_value(RootState::Failed { old: true }).unwrap(),
        serde_json::json!({"kind": "failed", "old": true})
    );
}
