//! The shortcuts of the toolbar: functions of Hold and programs of this PC, in the person's
//! order (`docs/specs/2026-12-28-hold-raccourcis-design.md`).
//!
//! Like the favourites, the settings keep the list as written: [`read`] takes what it can use
//! and says what it skipped, and [`edit`] changes the written list in place, so that an entry
//! this Hold cannot read is neither an error nor lost. An entry is known by its place in the
//! written list.
//!
//! Nothing here touches the disk.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::keymap::Action;
use crate::path;

/// What a program is given on its command line (« Lui donner »).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Give {
    /// Nothing.
    #[default]
    None,
    /// The active pane's folder.
    Folder,
    /// The marked entries, else the one under the cursor.
    Marked,
    /// The active pane's folder, then the other pane's.
    Both,
    /// The person's own line ([`Program::line`]).
    Own,
}

/// A program of the toolbar.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// What the button is called.
    pub name: String,
    /// Its full path, as written (`%LOCALAPPDATA%\…` is fine).
    pub program: String,
    /// What it is given.
    #[serde(default)]
    pub give: Give,
    /// Its own line, for [`Give::Own`]: `{dossier}`, `{autre}`, `{marqués}` and `{curseur}` are
    /// replaced.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
}

/// An entry of the toolbar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Shortcut {
    /// A function of Hold.
    Function {
        /// The action it runs.
        function: Action,
    },
    /// A program.
    Program(Program),
    /// A line between two groups.
    Separator {
        /// Always `true`.
        separator: bool,
    },
}

/// A change of the list. Places are those of the written list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ShortcutEdit {
    /// A new entry, before another or last.
    Add {
        /// The entry.
        shortcut: Shortcut,
        /// The entry it goes before; `None`: at the end.
        before: Option<usize>,
    },
    /// A program changed.
    Set {
        /// Its place.
        at: usize,
        /// What it becomes.
        program: Program,
    },
    /// An entry taken out.
    Remove {
        /// Its place.
        at: usize,
    },
    /// An entry moved, before another or last.
    Move {
        /// Its place.
        at: usize,
        /// The entry it goes before; `None`: at the end.
        before: Option<usize>,
    },
}

/// The entries of the settings' `shortcuts` that read, each with its place, and a note for
/// each of the others.
pub fn read(written: &Value) -> (Vec<(usize, Shortcut)>, Vec<String>) {
    let Some(list) = written.as_array() else {
        let notes = match written {
            Value::Null => Vec::new(),
            other => vec![format!("shortcuts: {other} is not a list")],
        };
        return (Vec::new(), notes);
    };
    let mut read = Vec::new();
    let mut notes = Vec::new();
    for (at, entry) in list.iter().enumerate() {
        match serde_json::from_value::<Shortcut>(entry.clone()) {
            Ok(Shortcut::Separator { separator: false }) | Err(_) => {
                notes.push(format!("shortcuts: {entry} not understood"));
            }
            Ok(Shortcut::Program(p)) if p.name.trim().is_empty() => {
                notes.push(format!("shortcuts: {entry} has no name"));
            }
            Ok(shortcut) => read.push((at, shortcut)),
        }
    }
    (read, notes)
}

/// Makes `change` in the written list; `false` when it changes nothing (a place no longer
/// there, an entry moved where it is, or something written by hand that is not a list).
pub fn edit(written: &mut Value, change: ShortcutEdit) -> bool {
    if written.is_null() {
        *written = Value::Array(Vec::new());
    }
    let Some(list) = written.as_array_mut() else {
        return false;
    };
    match change {
        ShortcutEdit::Add { shortcut, before } => {
            let entry = match shortcut {
                Shortcut::Separator { .. } => json!({ "separator": true }),
                other => match serde_json::to_value(other) {
                    Ok(v) => v,
                    Err(_) => return false,
                },
            };
            list.insert(before.unwrap_or(list.len()).min(list.len()), entry);
            true
        }
        ShortcutEdit::Set { at, program } => {
            let Some(entry) = list.get_mut(at) else {
                return false;
            };
            let Ok(Value::Object(new)) = serde_json::to_value(program) else {
                return false;
            };
            // (what this Hold does not know of the entry stays)
            let mut kept = entry.as_object().cloned().unwrap_or_else(Map::new);
            kept.shift_remove("line");
            kept.extend(new);
            let kept = Value::Object(kept);
            let changed = *entry != kept;
            *entry = kept;
            changed
        }
        ShortcutEdit::Remove { at } => {
            if at >= list.len() {
                return false;
            }
            list.remove(at);
            true
        }
        ShortcutEdit::Move { at, before } => {
            let to = before.unwrap_or(list.len()).min(list.len());
            if at >= list.len() || to == at || to == at + 1 {
                return false;
            }
            let entry = list.remove(at);
            list.insert(if to > at { to - 1 } else { to }, entry);
            true
        }
    }
}

/// Whether a file of this name may be a shortcut: a program, a script of `cmd`, or a Windows
/// shortcut to one.
pub fn is_launchable(name: &str) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    ["exe", "com", "bat", "cmd", "lnk"]
        .iter()
        .any(|e| e.eq_ignore_ascii_case(ext))
}

/// Why a program is not given what it asks for.
pub mod why {
    /// The folder is in an archive.
    pub const IN_ARCHIVE: &str = "Pas dans une archive";
    /// The folder is on a server: no program of this PC reads it there.
    pub const ON_SERVER: &str = "Pas sur un serveur";
    /// One pane.
    pub const ONE_PANE: &str = "Il faut deux volets";
    /// The other pane's folder is none of this PC's.
    pub const OTHER_PANE: &str = "L’autre volet n’est pas un dossier de Windows";
    /// No entry marked, and the cursor on `..`.
    pub const NO_ENTRY: &str = "Aucun élément sous le curseur";
    /// The program is no longer there.
    pub const MISSING: &str = "Programme introuvable";
    /// Not a full path.
    pub const NOT_FULL: &str = "Il faut le chemin complet du programme";
    /// Not a program's name.
    pub const NOT_PROGRAM: &str = "Ce fichier n’est pas un programme";
    /// `%` in a path given to what is not an `.exe`.
    pub const PERCENT: &str = "Un nom contient « % », que ce programme pourrait lire autrement";
    /// A sign of a command in a path given to a command interpreter.
    pub const COMMAND: &str = "Un nom contient un signe que ce programme lirait comme une commande";
    /// `shortcuts` was written by hand as something else than a list.
    pub const NOT_A_LIST: &str =
        "Dans settings.json, « shortcuts » n’est pas une liste : rien n’a été changé";
    /// A name that ends in a dot or a space.
    pub const ENDING: &str =
        "Un nom finit par un point ou une espace : le programme ouvrirait autre chose";
    /// More than Windows takes.
    pub const TOO_LONG: &str = "Trop d’éléments pour une seule commande";
}

/// What a program may be given now, or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Here {
    /// The active pane's folder.
    pub folder: Result<PathBuf, &'static str>,
    /// The other pane's.
    pub other: Result<PathBuf, &'static str>,
    /// The marked entries, else the one under the cursor.
    pub marked: Result<Vec<PathBuf>, &'static str>,
    /// The entry under the cursor.
    pub cursor: Result<PathBuf, &'static str>,
}

/// The longest line given, in UTF-16 units: Windows takes 32,767 with the program's own path.
const LONGEST: usize = 30_000;

/// The words of an own line that are replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// `{dossier}`.
    Folder,
    /// `{autre}`.
    Other,
    /// `{marqués}`.
    Marked,
    /// `{curseur}`.
    Cursor,
}

const WORDS: [(&str, Word); 4] = [
    ("{dossier}", Word::Folder),
    ("{autre}", Word::Other),
    ("{marqués}", Word::Marked),
    ("{curseur}", Word::Cursor),
];

/// The words `program` asks for, in order.
pub fn words(program: &Program) -> Vec<Word> {
    match program.give {
        Give::None => Vec::new(),
        Give::Folder => vec![Word::Folder],
        Give::Marked => vec![Word::Marked],
        Give::Both => vec![Word::Folder, Word::Other],
        Give::Own => pieces(&program.line)
            .into_iter()
            .filter_map(|p| match p {
                Piece::Word(w) => Some(w),
                Piece::Text(_) => None,
            })
            .collect(),
    }
}

enum Piece<'a> {
    Text(&'a str),
    Word(Word),
}

/// An own line cut at its words.
fn pieces(line: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some((at, text, word)) = WORDS
        .iter()
        .filter_map(|&(text, word)| rest.find(text).map(|at| (at, text, word)))
        .min_by_key(|&(at, ..)| at)
    {
        let (before, after) = (&rest[..at], &rest[at + text.len()..]);
        out.push(Piece::Text(before));
        out.push(Piece::Word(word));
        rest = after;
    }
    out.push(Piece::Text(rest));
    out
}

/// The arguments `program` is launched with, or why it is not. `expand` replaces the variables
/// of the person's own line, never those a path would seem to hold.
pub fn arguments(
    program: &Program,
    here: &Here,
    expand: &dyn Fn(&str) -> String,
) -> Result<String, &'static str> {
    // (cmd replaces `%NAME%` even between quotes, and has no way to write it; a Windows
    // shortcut may lead to a script)
    let exe = program
        .program
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.trim().eq_ignore_ascii_case("exe"));
    let shell = reads_commands(program);
    let checked = |p: &Path| match checked(p, exe)? {
        text if shell && text.contains(is_of_a_command) => Err(why::COMMAND),
        text => Ok(text),
    };
    let paths = |word: Word| -> Result<Vec<String>, &'static str> {
        let one =
            |p: &Result<PathBuf, &'static str>| Ok(vec![checked(p.as_ref().map_err(|e| *e)?)?]);
        match word {
            Word::Folder => one(&here.folder),
            Word::Other => one(&here.other),
            Word::Cursor => one(&here.cursor),
            Word::Marked => {
                let marked = here.marked.as_ref().map_err(|e| *e)?;
                marked.iter().map(|p| checked(p)).collect()
            }
        }
    };
    let given = |word: Word| -> Result<String, &'static str> {
        let all = paths(word)?;
        Ok(all.iter().map(|p| quoted(p)).collect::<Vec<_>>().join(" "))
    };
    let line = if program.give == Give::Own {
        let mut line = String::new();
        let mut inside = false;
        let mut left = pieces(&program.line).into_iter().peekable();
        while let Some(piece) = left.next() {
            match piece {
                Piece::Text(text) => {
                    inside ^= quotes(text) % 2 == 1;
                    line.push_str(&expand(text));
                }
                // (`"--ouvrir={dossier}"`: the person's own quotes hold it)
                Piece::Word(word) if inside => {
                    let mut all = paths(word)?.join("\" \"");
                    let closes = matches!(left.peek(), Some(Piece::Text(t)) if t.trim_start_matches('\\').starts_with('"'));
                    if closes {
                        all.push_str(&"\\".repeat(slashes(&all)));
                    }
                    line.push_str(&all);
                }
                Piece::Word(word) => line.push_str(&given(word)?),
            }
        }
        line.trim().to_string()
    } else {
        let all: Result<Vec<_>, _> = words(program).into_iter().map(given).collect();
        all?.join(" ")
    };
    if line.encode_utf16().count() > LONGEST {
        return Err(why::TOO_LONG);
    }
    Ok(line)
}

/// Whether `program`, or one its own line names (`wt.exe` with `cmd /k …`), reads what it is
/// given again as commands: quotes do not keep a path from them there.
fn reads_commands(program: &Program) -> bool {
    const SHELLS: [&str; 8] = [
        "cmd",
        "powershell",
        "pwsh",
        "bash",
        "sh",
        "zsh",
        "fish",
        "wsl",
    ];
    let named = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|word| SHELLS.iter().any(|s| s.eq_ignore_ascii_case(word)))
    };
    let file = program.program.rsplit(['\\', '/']).next();
    let stem = file.map(|f| f.rsplit_once('.').map_or(f, |(stem, _)| stem));
    stem.is_some_and(named) || (program.give == Give::Own && named(&program.line))
}

/// A sign that ends, starts or replaces something in a command of `cmd`, PowerShell (which takes
/// the typographic quotes for quotes) or a Unix shell.
fn is_of_a_command(c: char) -> bool {
    "&;|%$()^`'!<>{}\u{2018}\u{2019}\u{201a}\u{201b}\u{201c}\u{201d}\u{201e}".contains(c)
        || c.is_control()
}

/// How many quotes of `text` open or close an argument: `\"` is one of its characters.
fn quotes(text: &str) -> usize {
    text.match_indices('"')
        .filter(|&(at, _)| slashes(&text[..at]).is_multiple_of(2))
        .count()
}

/// A path as text, unless a program could read another one in it.
fn checked(p: &Path, exe: bool) -> Result<String, &'static str> {
    let text = p.to_string_lossy();
    if !exe && text.contains('%') {
        return Err(why::PERCENT);
    }
    if text.split('\\').any(|part| part.ends_with(['.', ' '])) {
        return Err(why::ENDING);
    }
    Ok(text.into_owned())
}

/// How many backslashes `text` ends with.
fn slashes(text: &str) -> usize {
    text.len() - text.trim_end_matches('\\').len()
}

/// A path as one argument: always between quotes (a `&` of a name is then nothing to a script),
/// its trailing backslashes doubled so that they do not escape the last quote.
fn quoted(path: &str) -> String {
    format!("\"{path}{}\"", "\\".repeat(slashes(path)))
}

/// Where a program written `typed` is, its variables replaced: a full path (`C:\…`,
/// `\\serveur\…`). `None` for anything else: a bare name is looked for by Windows in the open
/// folder too, where another program may have taken it.
pub fn program_file(typed: &str) -> Option<PathBuf> {
    let typed = typed.trim().trim_matches('"');
    let b = typed.as_bytes();
    let drive =
        b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    if !drive && !typed.starts_with(r"\\") {
        return None;
    }
    path::clean(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(give: Give, line: &str) -> Program {
        Program {
            name: "Éditeur".into(),
            program: r"C:\Outils\editeur.exe".into(),
            give,
            line: line.into(),
        }
    }

    fn here() -> Here {
        Here {
            folder: Ok(r"D:\Mes projets".into()),
            other: Ok(r"E:\".into()),
            marked: Ok(vec![
                r"D:\Mes projets\a.txt".into(),
                r"D:\Mes projets\b & c.txt".into(),
            ]),
            cursor: Ok(r"D:\Mes projets\b & c.txt".into()),
        }
    }

    fn line(p: &Program, here: &Here) -> Result<String, &'static str> {
        arguments(p, here, &|t| t.replace("%MOI%", "alice"))
    }

    #[test]
    fn each_kind_gives_its_paths_between_quotes() {
        let here = here();
        for (give, want) in [
            (Give::None, ""),
            (Give::Folder, r#""D:\Mes projets""#),
            (
                Give::Marked,
                r#""D:\Mes projets\a.txt" "D:\Mes projets\b & c.txt""#,
            ),
            // (a root's backslash does not escape the quote)
            (Give::Both, r#""D:\Mes projets" "E:\\""#),
        ] {
            assert_eq!(
                line(&program(give, ""), &here).as_deref(),
                Ok(want),
                "{give:?}"
            );
        }
    }

    #[test]
    fn an_own_line_has_its_words_and_variables_replaced() {
        let here = here();
        let own = |text: &str| line(&program(Give::Own, text), &here).unwrap();
        assert_eq!(own(r#"-d "{dossier}" -n"#), r#"-d "D:\Mes projets" -n"#);
        assert_eq!(
            own(r#""--o={dossier}" "{autre}""#),
            r#""--o=D:\Mes projets" "E:\\""#
        );
        assert_eq!(own(r#""{autre}x\y""#), r#""E:\x\y""#);
        assert_eq!(own("/g:{autre} %MOI%"), r#"/g:"E:\\" alice"#);
        assert_eq!(own("{curseur}{marqués}").matches('"').count(), 6);
        assert_eq!(own("--aide"), "--aide");
    }

    #[test]
    fn an_escaped_quote_of_the_line_does_not_close_it() {
        let here = here();
        let own = |text: &str| line(&program(Give::Own, text), &here).unwrap();
        assert_eq!(
            own(r#"-x "ouvre \"{dossier}\"""#),
            r#"-x "ouvre \"D:\Mes projets\"""#
        );
        assert_eq!(own(r#"-x "ouvre \"{autre}\"""#), r#"-x "ouvre \"E:\\\"""#);
    }

    #[test]
    fn a_name_is_never_a_command_of_an_interpreter() {
        let mut here = here();
        let refused = Err(why::COMMAND);
        for name in ["a&calc", "a;calc", "a$(calc)", "a%PATH%", "l’eau"] {
            here.folder = Ok(PathBuf::from(format!(r"D:\{name}")));
            for (file, give, text) in [
                ("cmd.exe", Give::Own, r#"/k "cd /d {dossier}""#),
                ("PowerShell.exe", Give::Own, "-Command cd {dossier}"),
                ("pwsh.exe", Give::Folder, ""),
                ("wt.exe", Give::Own, r#"cmd /k "cd /d {dossier}""#),
            ] {
                let p = Program {
                    program: format!(r"C:\Outils\{file}"),
                    ..program(give, text)
                };
                assert_eq!(line(&p, &here), refused, "{file} {name}");
            }
            // (another program is given the name as it is)
            assert!(line(&program(Give::Folder, ""), &here).is_ok());
        }
        here.folder = Ok(r"D:\Mes projets".into());
        let p = Program {
            program: r"C:\Windows\System32\cmd.exe".into(),
            ..program(Give::Own, "/k cd /d {dossier}")
        };
        assert_eq!(
            line(&p, &here).as_deref(),
            Ok(r#"/k cd /d "D:\Mes projets""#)
        );
    }

    #[test]
    fn what_is_not_a_list_is_left_as_written() {
        let mut written = json!({ "function": "undo" });
        let before = written.clone();
        let add = || ShortcutEdit::Add {
            shortcut: Shortcut::Separator { separator: true },
            before: None,
        };
        assert!(!edit(&mut written, add()));
        assert_eq!(written, before);
        let mut none = Value::Null;
        assert!(edit(&mut none, add()));
        assert_eq!(none, json!([{ "separator": true }]));
    }

    #[test]
    fn a_path_is_never_read_as_a_variable_nor_as_another_word() {
        let mut here = here();
        here.folder = Ok(r"D:\%MOI%\{autre}".into());
        let p = program(Give::Own, "{dossier}");
        assert_eq!(line(&p, &here).as_deref(), Ok(r#""D:\%MOI%\{autre}""#));
        // a script would replace it, and a Windows shortcut may lead to one
        for name in [r"C:\Outils\x.cmd", r"C:\Outils\x.lnk"] {
            let script = Program {
                program: name.into(),
                ..p.clone()
            };
            assert_eq!(line(&script, &here), Err(why::PERCENT));
        }
    }

    #[test]
    fn what_cannot_be_given_says_why() {
        let mut here = here();
        here.other = Err(why::ONE_PANE);
        assert_eq!(line(&program(Give::Both, ""), &here), Err(why::ONE_PANE));
        assert_eq!(
            line(&program(Give::Own, "{autre}"), &here),
            Err(why::ONE_PANE)
        );
        assert!(line(&program(Give::Folder, ""), &here).is_ok());
        here.marked = Ok(vec![r"D:\x\fin. ".into()]);
        assert_eq!(line(&program(Give::Marked, ""), &here), Err(why::ENDING));
        here.marked = Ok(vec![r"D:\x\un-nom-assez-long.txt".into(); 2_000]);
        assert_eq!(line(&program(Give::Marked, ""), &here), Err(why::TOO_LONG));
    }

    #[test]
    fn a_program_is_a_full_path() {
        assert_eq!(
            program_file(r#" "C:\Outils\x.exe" "#),
            Some(PathBuf::from(r"C:\Outils\x.exe"))
        );
        assert!(program_file(r"\\nas\outils\x.exe").is_some());
        for typed in [
            "",
            "x.exe",
            r"outils\x.exe",
            r"\x.exe",
            "C:x.exe",
            "https://exemple.fr",
        ] {
            assert_eq!(program_file(typed), None, "{typed}");
        }
        assert!(is_launchable("A.EXE") && is_launchable("a.lnk"));
        assert!(!is_launchable("exe") && !is_launchable("a.txt"));
    }

    #[test]
    fn the_list_reads_what_it_can_and_keeps_the_rest() {
        let mut written = json!([
            { "function": "multiRename" },
            { "separator": true },
            { "function": "teleport" },
            { "name": "Éditeur", "program": r"C:\e.exe", "give": "marked", "mine": 1 },
            { "name": "Simple", "program": r"C:\s.exe" },
            "?"
        ]);
        let (list, notes) = read(&written);
        assert_eq!(
            list.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [0, 1, 3, 4]
        );
        assert_eq!(notes.len(), 2, "{notes:?}");
        // changed: the unknown key stays, and so does the entry not understood
        let program = program(Give::Own, "-n");
        assert!(edit(
            &mut written,
            ShortcutEdit::Set {
                at: 3,
                program: program.clone()
            }
        ));
        assert_eq!(written[3]["mine"], 1);
        assert_eq!(written[3]["line"], "-n");
        assert_eq!(written[2]["function"], "teleport");
        let plain = Program {
            give: Give::None,
            line: String::new(),
            ..program
        };
        assert!(edit(
            &mut written,
            ShortcutEdit::Set {
                at: 3,
                program: plain
            }
        ));
        assert_eq!(written[3].get("line"), None);
        assert_eq!(read(&json!(3)).1.len(), 1);
        assert_eq!(read(&Value::Null), (Vec::new(), Vec::new()));
    }

    #[test]
    fn entries_are_added_moved_and_taken_out() {
        let names = |v: &Value| {
            let of = |e: &Value| e["function"].as_str().unwrap_or("-").to_string();
            v.as_array()
                .unwrap()
                .iter()
                .map(of)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut v = Value::Null;
        let add = |action, before| ShortcutEdit::Add {
            shortcut: Shortcut::Function { function: action },
            before,
        };
        edit(&mut v, add(Action::Undo, None));
        edit(&mut v, add(Action::Redo, None));
        edit(&mut v, add(Action::Compress, Some(0)));
        let separator = Shortcut::Separator { separator: true };
        edit(
            &mut v,
            ShortcutEdit::Add {
                shortcut: separator,
                before: Some(1),
            },
        );
        assert_eq!(names(&v), "compress - undo redo");
        assert_eq!(read(&v).0.len(), 4);
        assert!(edit(
            &mut v,
            ShortcutEdit::Move {
                at: 0,
                before: Some(3)
            }
        ));
        assert_eq!(names(&v), "- undo compress redo");
        assert!(edit(
            &mut v,
            ShortcutEdit::Move {
                at: 1,
                before: None
            }
        ));
        assert_eq!(names(&v), "- compress redo undo");
        assert!(edit(
            &mut v,
            ShortcutEdit::Move {
                at: 3,
                before: Some(0)
            }
        ));
        assert_eq!(names(&v), "undo - compress redo");
        for still in [Some(2), Some(3)] {
            assert!(!edit(
                &mut v,
                ShortcutEdit::Move {
                    at: 2,
                    before: still
                }
            ));
        }
        assert!(edit(&mut v, ShortcutEdit::Remove { at: 1 }));
        assert!(!edit(&mut v, ShortcutEdit::Remove { at: 9 }));
        assert_eq!(names(&v), "undo compress redo");
    }
}
