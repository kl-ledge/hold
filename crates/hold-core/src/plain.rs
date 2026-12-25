//! Names and paths shown as they are: a character that does not show, or that moves the others
//! about, is written out. A name may hold any but Windows' forbidden ones, and
//! `facture<U+202E>fdp.exe` reads `factureexe.pdf`: what the person allows to be deleted must not be
//! able to pass for something else.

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

/// `text` with each character that does not show, and each space that is not the keyboard's,
/// written as its number: `facture[U+202E]fdp.exe`.
pub fn shown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match is_hidden(c) || is_odd_space(c) {
            true => out.push_str(&format!("[U+{:04X}]", c as u32)),
            false => out.push(c),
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
        assert_eq!(shown("a\u{A0}b\u{2003}c"), "a[U+00A0]b[U+2003]c");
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
}
