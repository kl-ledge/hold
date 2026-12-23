use std::path::PathBuf;

use super::advanced::days_from_civil;
use super::*;
use crate::format::FixedOffset;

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

/// Whether `rule` is found in `bytes` fed as blocks of `block` bytes, then the end.
fn found_in(rule: &ContentRule, bytes: &[u8], block: usize) -> bool {
    let mut matcher = ContentMatcher::new(rule).unwrap();
    bytes.chunks(block).any(|b| matcher.feed(b)) || matcher.finish()
}

/// Whether `rule` is found in `blocks` fed in turn, then the end.
fn found_in_blocks(rule: &ContentRule, blocks: &[&[u8]]) -> bool {
    let mut matcher = ContentMatcher::new(rule).unwrap();
    blocks.iter().any(|b| matcher.feed(b)) || matcher.finish()
}

fn regex(text: &str) -> ContentRule {
    ContentRule {
        regex: true,
        ..content(text)
    }
}

fn whole_word(text: &str) -> ContentRule {
    ContentRule {
        whole_words: true,
        ..content(text)
    }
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
const UTC: FixedOffset = FixedOffset(0);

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
    assert_eq!(months(3).since_ms(now, &UTC), utc(2026, 9, 23, 15));
    assert_eq!(months(12).since_ms(now, &UTC), utc(2025, 12, 23, 15));
    assert_eq!(months(14).since_ms(now, &UTC), utc(2025, 10, 23, 15));
    // a day the month has not: its last day
    assert_eq!(
        months(1).since_ms(utc(2026, 3, 31, 8), &UTC),
        utc(2026, 2, 28, 8)
    );
    assert_eq!(
        months(1).since_ms(utc(2028, 3, 31, 8), &UTC),
        utc(2028, 2, 29, 8)
    );
    // a count past the calendar goes as far back as it can, without overflowing
    assert!(months(u32::MAX).since_ms(now, &UTC) < 0);
    let days = DateRule::Last {
        count: 10,
        unit: Unit::Days,
    };
    assert_eq!(days.since_ms(now, &UTC), utc(2026, 12, 13, 15));
    assert_eq!(DateRule::Since { ms: 42 }.since_ms(now, &UTC), 42);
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
fn whole_words_see_the_characters_around_a_block_boundary() {
    // a word cut by the boundary is not a whole word
    assert!(!found_in_blocks(
        &whole_word("facture"),
        &[b"la facture", b"s de mars"]
    ));
    assert!(!found_in_blocks(
        &regex(r"\bfacture\b"),
        &[b"la facture", b"s"]
    ));
    // a kept tail that starts inside a word: « refacture » is no « facture »
    let mut first = b"re".to_vec();
    first.extend_from_slice(b"facture ");
    first.extend(vec![b'y'; 4096 - 8]);
    assert!(!found_in_blocks(&regex(r"\bfacture\b"), &[&first, b" fin"]));
    assert!(!found_in_blocks(
        &ContentRule {
            whole_words: true,
            ..regex("facture")
        },
        &[&first, b" fin"]
    ));
}

#[test]
fn a_whole_word_across_a_block_boundary_or_at_the_end_is_found() {
    let text = b"la facture est due";
    for block in 1..text.len() {
        assert!(found_in(&whole_word("facture"), text, block), "{block}");
        assert!(found_in(&regex(r"\bfacture\b"), text, block), "{block}");
    }
    let end = b"voici la facture";
    for block in 1..=end.len() {
        assert!(found_in(&whole_word("facture"), end, block), "{block}");
        assert!(found_in(&regex(r"facture$"), end, block), "{block}");
    }
}

/// One long line, as minified JSON or a log without line ends, read by 1 MiB blocks.
const BLOCK: usize = 1 << 20;

#[test]
fn a_long_match_across_a_block_boundary_is_found() {
    // review-qa's cases: the match starts far more than the overlap before the boundary
    let mut x = b"facture".to_vec();
    x.extend(vec![b'x'; 2 * BLOCK]);
    assert!(found_in(&regex("facture.*"), &x, BLOCK));
    let mut y = b"fact".to_vec();
    y.extend(vec![b'y'; BLOCK + 10]);
    assert!(found_in(&regex(r"fact\w+"), &y, BLOCK));
    // a match the end of the line alone decides, the line going on in the next block
    let mut line = b"facture ".to_vec();
    line.extend(vec![b'z'; BLOCK]);
    line.extend_from_slice(b" fin\nsuite");
    assert!(found_in(&regex(r"facture[^\n]*$"), &line, BLOCK));
    // and one the next block undoes: the line goes on, and ends on another letter
    let mut word = b"x".to_vec();
    word.extend(vec![b'a'; 5000]);
    assert!(!found_in_blocks(&regex("xa+$"), &[&word, b"aaa b"]));
    assert!(found_in_blocks(&regex("xa+$"), &[&word, b"aaa\nb"]));
    // past DEFERRED (1 MiB) waiting, a match is counted found: a bounded tail
    let mut long = b"x".to_vec();
    long.extend(vec![b'a'; BLOCK + 10]);
    assert!(found_in_blocks(&regex("xa+$"), &[&long, b"aaa b"]));
}

#[test]
fn caret_and_dollar_hold_for_each_line() {
    for block in [1, 2, 5, 64] {
        assert!(found_in(&regex("^TODO"), b"a\nTODO fix", block), "{block}");
        // (Windows' line ends too)
        assert!(
            found_in(&regex("total$"), b"le total\r\nest faux", block),
            "{block}"
        );
        assert!(
            found_in(&regex("^est"), b"le total\r\nest faux", block),
            "{block}"
        );
        assert!(
            found_in(&regex("total$"), b"le total\nest faux", block),
            "{block}"
        );
        assert!(!found_in(&regex("^fix"), b"a\nTODO fix", block), "{block}");
    }
    // the end of a block is not the end of a line
    assert!(!found_in_blocks(
        &regex("total$"),
        &[b"le total", b" est faux"]
    ));
    assert!(!found_in_blocks(
        &regex("^est"),
        &[b"le total ", b"est faux"]
    ));
    assert!(found_in_blocks(
        &regex("^est"),
        &[b"le total\n", b"est faux"]
    ));
}

#[test]
fn windows_1252_file_ending_on_an_accent_is_found() {
    let text = b"un caf\xe9";
    for block in 1..=text.len() {
        assert!(found_in(&content("café"), text, block), "{block}");
        assert!(found_in(&whole_word("café"), text, block), "{block}");
    }
    assert!(found_in(&content("É"), b"CAF\xc9", 64));
    // a UTF-8 file stays UTF-8
    assert!(found_in(&content("café"), "un café".as_bytes(), 3));
    assert!(!found_in(&content("cafÃ"), "un café".as_bytes(), 3));
    // a file shorter than a byte order mark
    assert!(found_in(&content("ï"), b"\xef", 64));
}

#[test]
fn a_fresh_matcher_forgets_the_file_before() {
    let mut first = ContentMatcher::new(&content("facture")).unwrap();
    assert!(first.feed(b"une facture ici"));
    let mut second = first.fresh();
    assert!(!second.feed(b"rien "));
    assert!(!second.finish());
    let mut third = first.fresh();
    assert!(!third.feed(b"fac"));
    assert!(third.feed(b"ture ici"));
}

#[test]
fn utf16_without_a_mark_is_told_by_its_zero_bytes() {
    let text = "Facture n° 12 : relevé été, à payer";
    let le: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let be: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    for block in [64, BLOCK] {
        for bytes in [&le, &be] {
            assert!(found_in(&content("relevé été"), bytes, block), "{block}");
            assert!(!found_in(&content("ete"), bytes, block), "{block}");
        }
    }
    // a binary file has zeros on both sides: not UTF-16, its ASCII still found
    let mut binary = vec![0u8; 100];
    binary.extend_from_slice(b"facture");
    binary.extend([0, 0, 1, 0, 0, 2]);
    assert!(found_in(&content("facture"), &binary, BLOCK));
    // nor is a text without zeros
    assert!(found_in(&content("été"), "relevé été".as_bytes(), BLOCK));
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

#[test]
fn the_last_months_and_days_are_counted_in_local_time() {
    let paris = FixedOffset(3600);
    let months = |count| DateRule::Last {
        count,
        unit: Unit::Months,
    };
    // 1 March 2026 at 00:30 in Paris is still 28 February at 23:30 in UTC: a month before is
    // 1 February at 00:30 in Paris, not 28 January
    let now = utc(2026, 2, 28, 23) + 30 * 60_000;
    assert_eq!(
        months(1).since_ms(now, &paris),
        utc(2026, 1, 31, 23) + 30 * 60_000
    );
    // 31 March at 00:30 in Paris (30 March in UTC): a month before is the last of February
    let now = utc(2026, 3, 30, 23) + 30 * 60_000;
    assert_eq!(
        months(1).since_ms(now, &paris),
        utc(2026, 2, 27, 23) + 30 * 60_000
    );
    let days = DateRule::Last {
        count: 1,
        unit: Unit::Days,
    };
    assert_eq!(days.since_ms(now, &paris), now - 86_400_000);
}
