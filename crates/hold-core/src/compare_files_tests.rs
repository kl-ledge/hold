use super::*;

fn text(s: &str) -> Text {
    decode(s.as_bytes()).expect("text")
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
    let (l, r) = words("un été chaud", "un hiver chaud");
    assert_eq!((l, r), (vec![[3, 6]], vec![[3, 8]]));
    // (an emoji is two UTF-16 units)
    let (l, _) = words("🙂 a b", "🙂 x b");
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
    // the blocks, for the arrows
    let d = diff(&text("a\nb\nc\nd\n"), &text("a\nx\nc\n"), false);
    assert_eq!(d.blocks, [(1..2, 1..2), (3..4, 3..3)]);
}

#[test]
fn the_first_byte_that_differs() {
    assert_eq!(first_difference(b"abc", b"abc"), None);
    assert_eq!(first_difference(b"abc", b"abd"), Some(2));
    assert_eq!(first_difference(b"ab", b"abc"), Some(2));
}
