//! Names and paths shown as they are: a character that does not show, or that moves the others
//! about, is written out. A name may hold any but Windows' forbidden ones, and
//! `facture<U+202E>fdp.exe` reads `factureexe.pdf`: what the person allows to be deleted must not be
//! able to pass for something else.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Whether `c` shows nothing, or changes how what is around it shows: a control character, a mark
/// of the direction of the text, a joiner, a filler, a tag.
pub fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{2800}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

/// Whether `c` is a space other than the one of the keyboard: a name that has it reads as another.
pub fn is_odd_space(c: char) -> bool {
    c.is_whitespace() && c != ' ' && !is_hidden(c)
}

/// The no-break spaces French writes before « : » or « % ».
fn is_no_break(c: char) -> bool {
    matches!(c, '\u{A0}' | '\u{202F}')
}

/// Whether `c` passes for a character that has a meaning in a path: `\`, `/`, `:`, `.`.
fn is_look_alike(c: char) -> bool {
    matches!(
        c,
        // the bars, with those that are put over the letter before
        '\u{337}'..='\u{338}'
            | '\u{2044}'
            | '\u{20E5}'
            | '\u{2215}'..='\u{2216}'
            | '\u{244A}'
            | '\u{2571}'..='\u{2572}'
            | '\u{27CB}'
            | '\u{27CD}'
            | '\u{29F5}'
            | '\u{29F8}'..='\u{29F9}'
            | '\u{FE68}'
            | '\u{FF0F}'
            | '\u{FF3C}'
            // `:`
            | '\u{2D0}'
            | '\u{589}'
            | '\u{2236}'
            | '\u{A789}'
            | '\u{FE13}'
            | '\u{FE55}'
            | '\u{FF1A}'
            // `.`
            | '\u{2024}'
            | '\u{FE52}'
            | '\u{FF0E}'
    )
}

/// Whether `c` has no drawing of its own: a private one, or what stands for one that cannot be read.
fn is_unknown(c: char) -> bool {
    matches!(
        c,
        '\u{E000}'..='\u{F8FF}' | '\u{F0000}'.. | '\u{FDD0}'..='\u{FDEF}' | '\u{FFFD}'
    ) || (c as u32) & 0xFFFE == 0xFFFE
}

fn write_out(out: &mut String, c: char) {
    out.push_str(&format!("[U+{:04X}]", c as u32));
}

/// `text` with each character `odd` tells of written as its number, and a number the name itself has
/// told from ours.
fn written(text: &str, mut odd: impl FnMut(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for (at, c) in text.char_indices() {
        match odd(c) || text[at..].starts_with("[U+") {
            true => write_out(&mut out, c),
            false => out.push(c),
        }
    }
    out
}

/// `text` for a line of the panel: each character that does not show, and each space that is neither
/// the keyboard's nor French, is written as its number: `facture[U+202E]fdp.exe`.
pub fn shown(text: &str) -> String {
    written(text, |c| {
        is_hidden(c) || (is_odd_space(c) && !is_no_break(c))
    })
}

/// `text` for a question of an agent, where the name decides: as [`shown`], and what passes for a
/// bar, a colon or a dot, what has no drawing, and what is not in composed form (`e` and its accent
/// apart are another name than `é`).
pub fn asked(text: &str) -> String {
    strict(text, |c| is_odd_space(c) && !is_no_break(c))
}

/// `path` for a permanent deletion: as [`asked`], and the no-break spaces, and the spaces at either
/// end of a name, which nothing shows.
pub fn exact(path: &str) -> String {
    let names = path.split('\\').map(|name| {
        let start = name.len() - name.trim_start_matches(' ').len();
        let inner = name[start..].trim_end_matches(' ');
        let end = name.len() - start - inner.len();
        let spaces = |n| "[U+0020]".repeat(n);
        let inner = strict(inner, is_odd_space);
        format!("{}{inner}{}", spaces(start), spaces(end))
    });
    names.collect::<Vec<_>>().join("\\")
}

/// `text` in composed form: `é` in one character.
pub fn composed(text: &str) -> String {
    text.nfc().collect()
}

fn strict(text: &str, space: impl Fn(char) -> bool) -> String {
    let composed = is_nfc(text);
    // what was read since the last character written out, in composed form
    let mut run = String::new();
    let mut start = true;
    written(text, |c| {
        let mut odd = is_hidden(c)
            || space(c)
            || is_look_alike(c)
            || is_unknown(c)
            // (an accent alone would be drawn over the bar before it)
            || (start && is_combining_mark(c));
        if !odd && !composed {
            run.push(c);
            odd = !is_nfc(&run);
        }
        if odd {
            run.clear();
        }
        start = c == '\\';
        odd
    })
}

/// Whether `c` is read from right to left.
fn is_right_to_left(c: char) -> bool {
    matches!(
        c,
        '\u{590}'..='\u{8FF}'
            | '\u{FB1D}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFE}'
            | '\u{10800}'..='\u{10FFF}'
            | '\u{1E800}'..='\u{1EFFF}'
    )
}

/// `path` drawn in the order of the disk whatever letters it has: each of its names, and what follows
/// each dot, keeps its place, where names written from right to left would change places. Isolates,
/// which draw nothing, are put around those only.
pub fn in_order(path: &str) -> String {
    if !path.chars().any(is_right_to_left) {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len() + 12);
    for part in path.split_inclusive(['\\', '.']) {
        let name = part.trim_end_matches(['\\', '.']);
        match name.chars().any(is_right_to_left) {
            true => {
                out.push('\u{2066}');
                out.push_str(name);
                out.push('\u{2069}');
                out.push_str(&part[name.len()..]);
            }
            false => out.push_str(part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_are_left_as_they_are() {
        for name in [
            "Relevé de compte (2).pdf",
            r"\\nas\commun\Été 2026",
            "写真 фото صور.jpg",
            "l’été – notes… 100 %.txt",
        ] {
            assert_eq!(shown(name), name);
        }
    }

    #[test]
    fn what_does_not_show_is_written_out() {
        assert_eq!(
            shown("facture\u{202E}fdp.exe"),
            "facture[U+202E]fdp.exe",
            "the rest is not turned round"
        );
        assert_eq!(shown("a\u{200B}b\r\nc"), "a[U+200B]b[U+000D][U+000A]c");
        assert_eq!(shown("a\u{A0}b\u{2003}c"), "a\u{A0}b[U+2003]c", "French");
        for c in [
            '\u{2066}',
            '\u{2069}',
            '\u{200F}',
            '\u{61C}',
            '\u{FEFF}',
            '\u{E0041}',
        ] {
            assert!(is_hidden(c), "{:X}", c as u32);
        }
    }

    /// As it is written, for [`shown`], [`asked`] and [`exact`].
    fn three(name: &str) -> [String; 3] {
        [shown(name), asked(name), exact(name)]
    }

    #[test]
    fn a_question_leaves_ordinary_names_as_they_are() {
        for name in [
            r"\\nas\commun\Été 2026",
            "写真 фото صور.jpg",
            "l’été – notes… 100 %.txt",
            // (marks that have no composed form)
            "हिन्दी ไทย.txt",
        ] {
            assert_eq!(three(name), [name; 3]);
        }
    }

    #[test]
    fn a_bar_that_is_not_one_is_written_out() {
        for (c, number) in [
            ('\u{FF3C}', "FF3C"),
            ('\u{2215}', "2215"),
            ('\u{29F5}', "29F5"),
            ('\u{FE68}', "FE68"),
            ('\u{2044}', "2044"),
            ('\u{2216}', "2216"),
            ('\u{FF1A}', "FF1A"),
            ('\u{2024}', "2024"),
            ('\u{338}', "0338"),
        ] {
            let name = format!(r"D:\Temp{c}a.pdf");
            let out = format!(r"D:\Temp[U+{number}]a.pdf");
            assert_eq!(three(&name), [name.clone(), out.clone(), out]);
        }
    }

    #[test]
    fn what_has_no_drawing_is_written_out() {
        for (c, number) in [
            ('\u{E000}', "E000"),
            ('\u{F8FF}', "F8FF"),
            ('\u{F0001}', "F0001"),
            ('\u{10FFFD}', "10FFFD"),
            ('\u{FFFD}', "FFFD"),
            ('\u{FFFF}', "FFFF"),
        ] {
            assert_eq!(exact(&format!("a{c}b")), format!("a[U+{number}]b"));
        }
    }

    /// `é` in two characters is another name than in one, drawn the same.
    #[test]
    fn a_name_not_in_composed_form_is_written_out() {
        for (name, out) in [
            ("e\u{301}te\u{301}.txt", "e[U+0301]te[U+0301].txt"),
            ("300 \u{212A}.txt", "300 [U+212A].txt"),
            ("\u{1100}\u{1161}", "\u{1100}[U+1161]"),
            // (both in a wrong order: the first stays, as it is alone)
            ("q\u{301}\u{323}", "q\u{301}[U+0323]"),
        ] {
            assert_eq!(asked(name), out);
            assert_eq!(exact(name), out);
        }
        assert_eq!(asked("D:\\\u{302}a"), r"D:\[U+0302]a", "over the bar");
    }

    #[test]
    fn a_permanent_deletion_writes_out_every_space_that_is_not_the_keyboard_s() {
        let name = "a\u{A0}b\u{202F}c";
        assert_eq!(three(name), [name, name, "a[U+00A0]b[U+202F]c"]);
        assert_eq!(
            exact(r"D:\ a b \c  "),
            r"D:\[U+0020]a b[U+0020]\c[U+0020][U+0020]"
        );
    }

    #[test]
    fn a_number_that_the_name_has_is_not_taken_for_ours() {
        assert_eq!(three("a[U+202E]b"), ["a[U+005B]U+202E]b"; 3]);
        assert_eq!(exact("a[1]"), "a[1]");
    }

    #[test]
    fn a_path_keeps_the_order_of_the_disk() {
        assert_eq!(in_order(r"D:\Été\a.pdf"), r"D:\Été\a.pdf", "untouched");
        assert_eq!(
            in_order("D:\\א\\ב ג.7z\\x"),
            "D:\\\u{2066}א\u{2069}\\\u{2066}ב ג\u{2069}.7z\\x"
        );
    }
}
