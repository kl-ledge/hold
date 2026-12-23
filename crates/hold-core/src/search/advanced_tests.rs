use std::path::PathBuf;

use super::advanced::days_from_civil;
use super::*;

fn advanced(places: Places) -> Advanced {
    Advanced::named("*.pdf", places)
}

fn content(text: &str) -> ContentRule {
    ContentRule {
        text: text.into(),
        case: false,
        whole_words: false,
        regex: false,
    }
}

/// Whether `rule` is found in `bytes` fed as blocks of `block` bytes.
fn found_in(rule: &ContentRule, bytes: &[u8], block: usize) -> bool {
    let mut matcher = ContentMatcher::new(rule).unwrap();
    bytes.chunks(block).any(|b| matcher.feed(b))
}

#[test]
fn indexed_places_only_for_name_alone() {
    assert_eq!(advanced(Places::Indexed).check(), Ok(()));
    let folders_only =
        "Choisissez où chercher : le contenu, la taille et la date se lisent dossier par dossier.";
    let mut with_content = advanced(Places::Indexed);
    with_content.content = Some(content("facture"));
    assert_eq!(with_content.check(), Err(folders_only.to_string()));
    let mut with_size = advanced(Places::Indexed);
    with_size.size = Some(SizeRule::Over(10));
    assert_eq!(with_size.check(), Err(folders_only.to_string()));
    let mut with_date = advanced(Places::Indexed);
    with_date.modified = Some(DateRule::Since { ms: 0 });
    assert_eq!(with_date.check(), Err(folders_only.to_string()));
    // the same rules in a folder are fine
    with_date.places = Places::folders(r"D:\Projets");
    assert_eq!(with_date.check(), Ok(()));
    assert_eq!(
        advanced(Places::folders(" ; ")).check(),
        Err("Choisissez où chercher.".to_string())
    );
}

#[test]
fn folders_split_on_semicolon() {
    assert_eq!(
        Places::folders(r" D:\Projets ;C:\Users\moi\Documents;; "),
        Places::Folders(vec![
            PathBuf::from(r"D:\Projets"),
            PathBuf::from(r"C:\Users\moi\Documents"),
        ])
    );
    assert_eq!(Places::folders(""), Places::Folders(Vec::new()));
}

#[test]
fn size_units() {
    assert_eq!(size_in_bytes(260, "o"), Some(260));
    assert_eq!(size_in_bytes(3, "Ko"), Some(3 * 1024));
    assert_eq!(size_in_bytes(2, "Mo"), Some(2 << 20));
    assert_eq!(size_in_bytes(5, "Go"), Some(5 << 30));
    assert_eq!(size_in_bytes(1, "To"), None);
    assert_eq!(size_in_bytes(u64::MAX, "Go"), None, "overflow");
    assert!(SizeRule::Over(1024).matches(1025));
    assert!(!SizeRule::Over(1024).matches(1024));
    assert!(SizeRule::Under(1024).matches(1023));
    assert!(!SizeRule::Under(1024).matches(1024));
}

/// Unix milliseconds of a UTC date and time.
fn utc(year: i64, month: u32, day: u32, hour: i64) -> i64 {
    (days_from_civil(year, month, day) * 86_400 + hour * 3600) * 1000
}

#[test]
fn last_n_months_from_now() {
    let months = |count| DateRule::Last {
        count,
        unit: Unit::Months,
    };
    let now = utc(2026, 12, 23, 15);
    assert_eq!(months(3).since_ms(now), utc(2026, 9, 23, 15));
    assert_eq!(months(12).since_ms(now), utc(2025, 12, 23, 15));
    assert_eq!(months(14).since_ms(now), utc(2025, 10, 23, 15));
    // a day the month has not: its last day
    assert_eq!(months(1).since_ms(utc(2026, 3, 31, 8)), utc(2026, 2, 28, 8));
    assert_eq!(months(1).since_ms(utc(2028, 3, 31, 8)), utc(2028, 2, 29, 8));
    let days = DateRule::Last {
        count: 10,
        unit: Unit::Days,
    };
    assert_eq!(days.since_ms(now), utc(2026, 12, 13, 15));
    assert_eq!(DateRule::Since { ms: 42 }.since_ms(now), 42);
}

#[test]
fn match_across_a_block_boundary() {
    let mut text = vec![b'x'; 100];
    text.extend_from_slice(b"facture moreau");
    text.extend(vec![b'y'; 100]);
    for block in [1, 3, 7, 105, 110] {
        assert!(
            found_in(&content("facture moreau"), &text, block),
            "{block}"
        );
        let regex = ContentRule {
            regex: true,
            ..content(r"fact\w+ mor[a-z]+")
        };
        assert!(found_in(&regex, &text, block), "{block}");
    }
    assert!(!found_in(&content("facture dupont"), &text, 7));
    // a UTF-8 character cut between two blocks
    let accented = "xxxxé facturé".as_bytes();
    for block in 1..accented.len() {
        assert!(found_in(&content("é facturé"), accented, block), "{block}");
    }
}

#[test]
fn utf16_and_1252_files_match() {
    let mut le = vec![0xff, 0xfe];
    le.extend("relevé été".encode_utf16().flat_map(u16::to_le_bytes));
    let mut be = vec![0xfe, 0xff];
    be.extend("relevé été".encode_utf16().flat_map(u16::to_be_bytes));
    let mut bom8 = b"\xef\xbb\xbf".to_vec();
    bom8.extend("relevé été".as_bytes());
    let latin = b"relev\xe9 \xe9t\xe9";
    for block in [1, 2, 3, 5, 64] {
        for bytes in [&le[..], &be[..], &bom8[..], &latin[..]] {
            assert!(
                found_in(&content("vé été"), bytes, block),
                "{block} {bytes:?}"
            );
            assert!(
                !found_in(&content("ete"), bytes, block),
                "{block} {bytes:?}"
            );
        }
    }
    // a surrogate pair cut between blocks
    let mut emoji = vec![0xff, 0xfe];
    emoji.extend("a\u{1f600}b".encode_utf16().flat_map(u16::to_le_bytes));
    for block in 1..emoji.len() {
        assert!(found_in(&content("a\u{1f600}b"), &emoji, block), "{block}");
    }
}

#[test]
fn whole_words_and_case() {
    let text = "La Facture de Moreau, refactures, émis.".as_bytes();
    assert!(found_in(&content("facture"), text, 8));
    let case = ContentRule {
        case: true,
        ..content("facture")
    };
    assert!(found_in(&case, text, 8), "in « refactures »");
    let case_word = ContentRule {
        whole_words: true,
        ..case.clone()
    };
    assert!(!found_in(&case_word, text, 8));
    let word = ContentRule {
        whole_words: true,
        ..content("FACTURE")
    };
    assert!(found_in(&word, text, 8));
    let part = ContentRule {
        whole_words: true,
        ..content("factur")
    };
    assert!(!found_in(&part, text, 8));
    // an accented letter is part of the word
    let accent = ContentRule {
        whole_words: true,
        ..content("mis")
    };
    assert!(!found_in(&accent, text, 8));
    // plain text is not a pattern
    assert!(!found_in(&content("F.cture"), text, 8));
    assert!(found_in(&content("Moreau,"), text, 8));
}

#[test]
fn bad_regex_says_why() {
    let rule = ContentRule {
        regex: true,
        ..content("facture (2025")
    };
    let error = ContentMatcher::new(&rule).err();
    assert_eq!(error, Some(ContentError::Invalid));
    assert_eq!(
        messages::content_error(ContentError::Invalid),
        "Expression régulière invalide : vérifiez les parenthèses, crochets et barres obliques inverses."
    );
    // the same text, plain, is fine
    assert!(ContentMatcher::new(&content("facture (2025")).is_ok());
}

#[test]
fn huge_regex_is_refused() {
    let rule = ContentRule {
        regex: true,
        ..content(r"\w{1000}\w{1000}")
    };
    assert_eq!(ContentMatcher::new(&rule).err(), Some(ContentError::TooBig));
    assert_eq!(
        messages::content_error(ContentError::TooBig),
        "Expression régulière trop lourde : simplifiez-la."
    );
}

#[test]
fn binary_file_with_nul_still_searched_as_bytes() {
    // valid UTF-8 with nulls
    let mut utf8 = vec![0u8; 50];
    utf8.extend_from_slice(b"MZ\0\0facture\0");
    assert!(found_in(&content("facture"), &utf8, 16));
    // not UTF-8: each byte a Windows-1252 character
    let mut binary = vec![0u8, 0xff, 0xfe, 0x80, 0x00, 0xc3];
    binary.extend_from_slice(b"\0facture\x81\x90");
    assert!(found_in(&content("facture"), &binary, 4));
    assert!(!found_in(&content("moreau"), &binary, 4));
}

#[test]
fn advanced_round_trips_with_its_text() {
    let mut rule = Advanced::named("facture *.pdf", Places::folders(r"D:\Projets"));
    rule.content = Some(content("Moreau"));
    rule.size = Some(SizeRule::Over(1024));
    rule.modified = Some(DateRule::Last {
        count: 3,
        unit: Unit::Months,
    });
    let json = serde_json::to_string(&rule).unwrap();
    let back: Advanced = serde_json::from_str(&json).unwrap();
    assert_eq!(back, rule);
    assert_eq!(back.name, Query::parse("facture *.pdf"));

    // the shapes the window sends (dev-front's types)
    rule.modified = Some(DateRule::Since { ms: 42 });
    let json = serde_json::to_value(&rule).unwrap();
    assert_eq!(
        json["modified"],
        serde_json::json!({"kind": "since", "ms": 42})
    );
    assert_eq!(
        json["size"],
        serde_json::json!({"kind": "over", "bytes": 1024})
    );
    assert_eq!(
        json["places"],
        serde_json::json!({"kind": "folders", "paths": [r"D:\Projets"]})
    );
    let back: Advanced = serde_json::from_value(json).unwrap();
    assert_eq!(back, rule);
    let indexed = serde_json::to_value(Advanced::named("", Places::Indexed)).unwrap();
    assert_eq!(indexed["places"], serde_json::json!({"kind": "indexed"}));
}

#[test]
fn results_line_says_every_rule_as_the_spec_writes_it() {
    use crate::format::{FixedOffset, NBSP};
    let utc = FixedOffset(0);
    let mut rule = advanced(Places::folders(r"D:\Projets"));
    rule.content = Some(content("facture"));
    assert_eq!(
        messages::results_line(&rule, &utc),
        r"*.pdf · contenu « facture » · dans D:\Projets"
    );
    rule.content = None;
    rule.size = Some(SizeRule::Over(10 << 20));
    rule.modified = Some(DateRule::Last {
        count: 7,
        unit: Unit::Days,
    });
    assert_eq!(
        messages::results_line(&rule, &utc),
        format!(r"*.pdf · plus de 10{NBSP}Mo · ces 7 derniers jours · dans D:\Projets")
    );
    rule.size = Some(SizeRule::Under(500 << 10));
    rule.modified = Some(DateRule::Last {
        count: 1,
        unit: Unit::Months,
    });
    rule.places = Places::folders(r"D:\Projets ; E:\Archives");
    assert_eq!(
        messages::results_line(&rule, &utc),
        format!(r"*.pdf · moins de 500{NBSP}Ko · le dernier mois · dans D:\Projets ; E:\Archives")
    );
    let mut all = Advanced::named("", Places::Indexed);
    all.modified = Some(DateRule::Since {
        ms: days_from_civil(2026, 12, 1) * 86_400_000,
    });
    assert_eq!(
        messages::results_line(&all, &utc),
        "tous les fichiers · depuis le 01/12/2026 · dans tous les lecteurs indexés"
    );
}
