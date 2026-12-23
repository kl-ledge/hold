//! The masks of « Marquer » and « Démarquer » (Num+, Num-), as Total Commander reads them:
//! several masks split by `;` (`*.rs;*.toml`), `?` for one character and `*` for any number,
//! without case. A mask without a dot is matched against the whole name (`*abc*`); a mask
//! with a dot sees a name without one as ending with a dot, so that `*.*` takes every file
//! and `*.` the files without an extension. A mask ending with `\` (`src\`) is for folders,
//! and only such a mask is: the others are for files.

/// One mask of the list: its characters in lower case, and whether it is for folders.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    pattern: Vec<char>,
    dirs: bool,
    dotted: bool,
}

/// A list of masks, as typed in the mask dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    parts: Vec<Part>,
}

impl Mask {
    /// The masks of `text`: split by `;`, each trimmed; empty ones are left out.
    pub fn parse(text: &str) -> Self {
        let parts = text
            .split(';')
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .filter_map(|m| {
                let (m, dirs) = match m.strip_suffix('\\') {
                    Some(rest) => (rest, true),
                    None => (m, false),
                };
                (!m.is_empty()).then(|| Part {
                    pattern: m.chars().flat_map(char::to_lowercase).collect(),
                    dirs,
                    dotted: m.contains('.'),
                })
            })
            .collect();
        Self { parts }
    }

    /// Whether the entry `name` (a folder when `is_dir`) matches one of the masks.
    pub fn matches(&self, name: &str, is_dir: bool) -> bool {
        let lower: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
        let mut dotted: Option<Vec<char>> = None;
        self.parts.iter().filter(|p| p.dirs == is_dir).any(|p| {
            if p.dotted && !lower.contains(&'.') {
                let with_dot = dotted.get_or_insert_with(|| {
                    let mut d = lower.clone();
                    d.push('.');
                    d
                });
                wildcard(&p.pattern, with_dot)
            } else {
                wildcard(&p.pattern, &lower)
            }
        })
    }
}

/// Whether `text` matches `pattern`, `?` one character and `*` any number.
pub(crate) fn wildcard(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    // the last `*` seen, and where in `text` it started
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, t));
                p += 1;
            }
            Some(&c) if c == '?' || c == text[t] => {
                p += 1;
                t += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    p = sp + 1;
                    t = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(mask: &str, name: &str) -> bool {
        Mask::parse(mask).matches(name, false)
    }

    fn folder(mask: &str, name: &str) -> bool {
        Mask::parse(mask).matches(name, true)
    }

    #[test]
    fn several_masks_split_by_semicolons() {
        assert!(file("*.rs;*.toml", "main.rs"));
        assert!(file("*.rs;*.toml", "Cargo.toml"));
        assert!(file("*.rs ; *.toml", "Cargo.toml"));
        assert!(!file("*.rs;*.toml", "README.md"));
        assert!(!file("", "a.txt"));
        assert!(!file(";;", "a.txt"));
    }

    #[test]
    fn a_question_mark_is_one_character() {
        assert!(file("a?.txt", "ab.txt"));
        assert!(!file("a?.txt", "a.txt"));
        assert!(!file("a?.txt", "abc.txt"));
        assert!(file("???", "abc"));
    }

    #[test]
    fn a_mask_without_a_dot_is_for_the_whole_name() {
        assert!(file("*abc*", "xabcx.txt"));
        assert!(file("*abc*", "abc"));
        assert!(file("*abc*", "notes.abc"));
        assert!(!file("*abc*", "ab.c"));
        assert!(file("*", "a.b.c"));
    }

    #[test]
    fn star_dot_star_takes_every_file_and_star_dot_those_without_extension() {
        assert!(file("*.*", "a.txt"));
        assert!(file("*.*", "README"));
        assert!(file("*.*", ".gitignore"));
        assert!(file("*.", "README"));
        assert!(!file("*.", "a.txt"));
        assert!(file("*.gz", "archive.tar.gz"));
    }

    #[test]
    fn without_case() {
        assert!(file("*.RS", "main.rs"));
        assert!(file("*.rs", "MAIN.RS"));
        assert!(file("été*", "Été 2026.jpg"));
    }

    #[test]
    fn a_backslash_at_the_end_is_for_folders_alone() {
        assert!(folder(r"src\", "src"));
        assert!(folder(r"src\", "SRC"));
        assert!(!file(r"src\", "src"));
        assert!(folder(r"*\", "anything"));
        assert!(!folder("*.*", "src"));
        assert!(!folder("src", "src"));
        assert!(folder(r"*.rs;s*\", "sous"));
        assert!(!folder(r"\", "src"));
    }
}
