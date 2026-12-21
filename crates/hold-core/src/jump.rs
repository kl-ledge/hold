//! The quick jump's matching (Ctrl Alt lettre): a name starts with the text typed, without
//! case and without telling accents apart, so that `ec` finds `École` and `Écoles` alike.

use serde::{Deserialize, Serialize};

/// Where the quick jump looks for the next name that starts with its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JumpFrom {
    /// The first one of the list: a letter typed or erased.
    First,
    /// The next one after the cursor (↓).
    Next,
    /// The one before the cursor (↑).
    Previous,
}

/// The letters a lower-case letter with an accent stands for; `None` for any other character.
fn plain(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

/// Whether `c` is a combining accent (a name written decomposed, `e` then U+0301).
fn combining(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}

/// The characters of `text` without case and without accents, one at a time.
fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|&c| !combining(c))
        .flat_map(|c| {
            let (one, many) = match plain(c) {
                Some(s) => (None, s.chars()),
                None => (Some(c), "".chars()),
            };
            one.into_iter().chain(many)
        })
}

/// `text` without case and without accents: `Écoles` is `ecoles`, `Œuvre` `oeuvre`.
pub fn fold(text: &str) -> String {
    folded(text).collect()
}

/// Whether `name` starts with `prefix`, already [`fold`]ed. An empty prefix matches nothing.
/// Reads `name` only as far as `prefix` goes, without allocating: the quick jump asks it of
/// every name of the list on each key, under the state's lock.
pub fn starts_with(name: &str, prefix: &str) -> bool {
    if prefix.is_empty() {
        return false;
    }
    let mut name = folded(name);
    prefix.chars().all(|p| name.next() == Some(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_drops_case_and_accents() {
        assert_eq!(fold("Écoles"), "ecoles");
        assert_eq!(fold("ÇA"), "ca");
        assert_eq!(fold("Œuvre"), "oeuvre");
        assert_eq!(fold("Straße"), "strasse");
        assert_eq!(fold("e\u{0301}te\u{0301}"), "ete", "accents written apart");
        assert_eq!(fold("Cargo.toml"), "cargo.toml");
        assert_eq!(fold("日本"), "日本");
    }

    #[test]
    fn a_name_starts_with_the_text_typed_however_written() {
        let p = fold("ec");
        assert!(starts_with("École", &p));
        assert!(starts_with("ecran.png", &p));
        assert!(starts_with("ECHO", &p));
        assert!(!starts_with("Le cercle", &p));
        assert!(starts_with("élan", &fold("É")));
        assert!(!starts_with("anything", ""), "no text, no match");
        assert!(
            starts_with("Œuvre", "o"),
            "a prefix that ends inside a letter's two"
        );
        assert!(starts_with("Œuvre", "oe"));
        assert!(!starts_with("Œ", "oeu"), "the name ends first");
        assert!(starts_with("e\u{0301}te\u{0301}", "et"));
    }
}
