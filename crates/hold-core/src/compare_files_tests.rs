use super::*;

fn text(s: &str) -> Text {
    decode(s.as_bytes()).expect("text")
}

/// A deadline no small diff reaches.
fn far() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// Every row of each side, by its number, in the order shown.
fn sides(d: &Diff) -> [Vec<usize>; 2] {
    let side = |left: bool| -> Vec<usize> {
        (d.rows.iter())
            .filter_map(|row| if left { &row.left } else { &row.right }.as_ref())
            .map(|h| h.number)
            .collect()
    };
    [side(true), side(false)]
}

/// `n` lines, each pair of them swapped on the right: half the lines the same, but only a
/// search of every line finds them (Myers: n² steps).
fn swapped_pairs(n: usize) -> (Text, Text) {
    let left: String = (0..n).map(|i| format!("ligne {i}\n")).collect();
    let right: String = (0..n).map(|i| format!("ligne {}\n", i ^ 1)).collect();
    (text(&left), text(&right))
}

#[test]
fn the_search_stops_at_its_deadline_with_an_answer_still_true() {
    // (review m1, decision 244) the count runs under the window's lock: past its deadline the
    // search stops, and what is left is shown changed as a whole. Counted by the answer, not
    // by the clock, so that a loaded machine does not fail it: a search that went on past its
    // deadline (n² steps) would find the 1 000 lines the same, and many differences.
    let n = 2_000;
    let (l, r) = swapped_pairs(n);
    let searched = diff_until(&l, &r, false, far());
    // (the whole search: a difference for each pair swapped)
    assert!(searched.count >= n / 2, "{}", searched.count);
    let stopped = diff_until(&l, &r, false, Instant::now());
    assert!(stopped.count <= 2, "{}", stopped.count);
    assert!(stopped.rows.iter().all(|row| row.kind != RowKind::Same));
    // still true: every row of each side is there, in its order
    let all: Vec<usize> = (1..=n).collect();
    assert_eq!(sides(&stopped), [all.clone(), all]);
}

#[test]
fn two_big_texts_all_different_are_still_shown_whole_past_the_deadline() {
    // 5,5 Mo of lines, every one moved: past the deadline, the answer is coarser, still true
    let n = 480_000;
    let left: String = (0..n).map(|i| format!("ligne {i}\n")).collect();
    let right: String = (0..n).rev().map(|i| format!("ligne {i}\n")).collect();
    let d = diff_until(&text(&left), &text(&right), false, Instant::now());
    let all: Vec<usize> = (1..=n).collect();
    assert_eq!(sides(&d), [all.clone(), all]);
    assert!(d.count > 0);
}

#[test]
fn what_is_text_and_how_it_is_written() {
    let t = text("un\r\ndeux\r\n");
    assert_eq!((t.encoding, t.line_ends), (Encoding::Utf8, LineEnds::Crlf));
    assert_eq!(t.lines, ["un", "deux"]);
    let t = decode(b"\xEF\xBB\xBFun\ndeux").unwrap();
    assert_eq!((t.encoding, t.line_ends), (Encoding::Utf8Bom, LineEnds::Lf));
    assert_eq!(t.lines, ["un", "deux"]);
    let le: Vec<u8> = [0xFF, 0xFE]
        .into_iter()
        .chain("é\r\nb\n".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    let t = decode(&le).unwrap();
    assert_eq!(
        (t.encoding, t.line_ends),
        (Encoding::Utf16Le, LineEnds::Mixed)
    );
    assert_eq!(t.lines, ["é", "b"]);
    let be: Vec<u8> = [0xFE, 0xFF]
        .into_iter()
        .chain("x".encode_utf16().flat_map(u16::to_be_bytes))
        .collect();
    assert_eq!(decode(&be).unwrap().encoding, Encoding::Utf16Be);
    // not text: a nul in the first 8 KB, invalid UTF-8, UTF-16 without its BOM
    assert_eq!(decode(b"a\0b"), None);
    assert_eq!(decode(b"\xFF\xFFabc"), None);
    assert_eq!(
        decode(
            &"ab"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
        ),
        None
    );
    assert_eq!(text("").lines, Vec::<String>::new());
}

#[test]
fn rows_side_by_side_and_the_words_changed() {
    let left = text("a\nb\nle chat dort\nd\n");
    let right = text("a\nle chien dort\nd\ne\n");
    let d = diff(&left, &right, false);
    let kinds: Vec<RowKind> = d.rows.iter().map(|r| r.kind).collect();
    use RowKind::*;
    assert_eq!(kinds, [Same, Changed, Left, Same, Right]);
    assert_eq!((d.count, d.starts.clone()), (2, vec![1, 4]));
    // `b` against `le chien dort`, then `le chat dort` alone on the left
    let changed = &d.rows[1];
    assert_eq!(changed.left.as_ref().unwrap().number, 2);
    assert_eq!(changed.right.as_ref().unwrap().text, "le chien dort");
    assert_eq!(d.rows[2].right, None);
    assert_eq!(d.rows[4].left, None);
    assert_eq!(d.rows[4].right.as_ref().unwrap().number, 4);
    assert_eq!(
        d.rows.iter().map(|r| r.diff).collect::<Vec<_>>(),
        [None, Some(0), Some(0), None, Some(1)]
    );
}

#[test]
fn the_words_changed_count_as_javascript_does() {
    let (l, r) = words("un été chaud", "un hiver chaud", far());
    assert_eq!((l, r), (vec![[3, 6]], vec![[3, 8]]));
    // (an emoji is two UTF-16 units)
    let (l, _) = words("🙂 a b", "🙂 x b", far());
    assert_eq!(l, vec![[3, 4]]);
}

#[test]
fn spaces_and_line_ends_ignored_are_counted() {
    let left = text("a b\r\nc\r\nd\r\n");
    let right = text("a  b\nc\nD\n");
    let plain = diff(&left, &right, false);
    assert_eq!(plain.count, 1, "one run of three changed lines");
    // (three changes apart: two lines changed side by side would be one difference)
    let left = text("a b\nc\nd\ne\nf\n");
    let right = text("a  b\nc\nx\ne\nf \n");
    assert_eq!(diff(&left, &right, false).count, 3);
    let ignoring = diff(&left, &right, true);
    assert_eq!((ignoring.count, ignoring.ignored), (1, 2));
    // a missing last end is no difference
    assert_eq!(diff(&text("a\nb"), &text("a\nb\n"), false).count, 0);
}

#[test]
fn lines_changed_keep_the_texts_ends() {
    // CRLF: the new lines take CRLF
    let mut t = text("a\r\nb\r\nc\r\n");
    t.splice(1..2, vec!["x".into(), "y".into()]);
    assert_eq!(t.lines, ["a", "x", "y", "c"]);
    assert_eq!(t.ends, ["\r\n"; 4]);
    // without an end after its last line: still none, wherever the last line comes from
    let mut t = text("a\nb");
    t.splice(1..2, vec!["x".into(), "y".into()]);
    assert_eq!(t.ends, ["\n", "\n", ""]);
    t.splice(1..3, Vec::new());
    assert_eq!(
        (t.lines.clone(), t.ends.clone()),
        (vec!["a".to_string()], vec![""])
    );
    // the whole side, as the screen sends it
    let mut t = text("a\r\nb\r\n");
    t.replace_all("un\ndeux\ntrois");
    assert_eq!(t.lines, ["un", "deux", "trois"]);
    assert_eq!(t.ends, ["\r\n"; 3]);
    t.replace_all("");
    assert!(t.lines.is_empty() && t.ends.is_empty());
    // mixed ends (review M1): the lines that did not change keep theirs
    let mut t = text("a\r\nb\nc\r\nd\n");
    t.replace_all("a\nbX\nc\nd");
    assert_eq!(t.lines, ["a", "bX", "c", "d"]);
    assert_eq!(t.ends, ["\r\n", "\n", "\r\n", "\n"]);
    let mut t = text("a\r\nb\nc\r\nd\n");
    t.replace_all("a\nb\nnew\nc\nd");
    assert_eq!(t.ends, ["\r\n", "\n", "\r\n", "\r\n", "\n"]);
    // still no end after the last line
    let mut t = text("x\ny");
    t.replace_all("z");
    assert_eq!(t.ends, [""]);
    let mut t = text("a\r\nb");
    t.replace_all("a\nbX\nc");
    assert_eq!(t.ends, ["\r\n", "\r\n", ""]);
    // the blocks, for the arrows
    let d = diff(&text("a\nb\nc\nd\n"), &text("a\nx\nc\n"), false);
    assert_eq!(d.blocks, [(1..2, 1..2), (3..4, 3..3)]);
}

#[test]
fn a_text_is_written_back_as_it_was_read() {
    // byte for byte: BOM, UTF-16 both ways, mixed ends, no end after the last line, empty
    let utf16 = |s: &str, le: bool| -> Vec<u8> {
        let mut b = if le {
            vec![0xFF, 0xFE]
        } else {
            vec![0xFE, 0xFF]
        };
        for u in s.encode_utf16() {
            b.extend(if le { u.to_le_bytes() } else { u.to_be_bytes() });
        }
        b
    };
    let samples: Vec<Vec<u8>> = vec![
        b"\xEF\xBB\xBFun\r\ndeux\r\n".to_vec(),
        b"a\nb\r\nc".to_vec(),
        "été\n".as_bytes().to_vec(),
        utf16("un\r\nd\u{e9}ux", true),
        utf16("un\ndeux\n", false),
        Vec::new(),
    ];
    for bytes in samples {
        let t = decode(&bytes).unwrap();
        assert_eq!(t.encode(), bytes, "{t:?}");
    }
    // a line changed takes the text's end, in its encoding
    let mut t = text("\u{feff}a\r\nb\r\n");
    t.splice(1..2, vec!["é".into()]);
    assert_eq!(t.encode(), "\u{feff}a\r\né\r\n".as_bytes());
    // (review, M1 of 0bfd5199) a line added after the last one of a text without an end after
    // it: the old last line takes an end, the new one has none
    let mut t = text("a\r\nb\nc");
    t.replace_all("a\nb\nc\nd");
    assert_eq!(t.encode(), b"a\r\nb\nc\r\nd");
    let mut t = text("a\nb");
    t.splice(2..2, vec!["c".into()]);
    assert_eq!(t.encode(), b"a\nb\nc");
    let mut t = text("a");
    t.replace_all("x\na");
    assert_eq!(t.encode(), b"x\na");
}

#[test]
fn the_first_byte_that_differs() {
    assert_eq!(first_difference(b"abc", b"abc"), None);
    assert_eq!(first_difference(b"abc", b"abd"), Some(2));
    assert_eq!(first_difference(b"ab", b"abc"), Some(2));
}
