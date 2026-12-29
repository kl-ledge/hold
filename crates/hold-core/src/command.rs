//! The command line: what a line typed means, and the names Tab completes.
//!
//! - `cd <chemin>` goes to a folder: absolute, relative to the open folder, UNC, `..`,
//!   `\` for the root; `cd` alone does nothing. `cd..` and `cd\` read as cmd reads them, and
//!   cmd's `/d` is skipped.
//! - `md <nom>` and `mkdir <nom>` make a folder (lot 3), as F7 does: relative to the open
//!   folder or absolute, `\` making the folders between; `md` alone does nothing.
//! - `X:` alone goes to the root of drive X.
//! - A path typed alone (a single word with a `\`, a `/` or a `%`, or `.` and `..`) goes to
//!   its folder if it is one; otherwise it is launched. A URL (`https://…`, `mailto:…`) is no
//!   path: it is launched as typed.
//! - Anything else is launched as Windows' Run box does: the first word (quoted if it has a
//!   space) is the program, the rest its arguments.
//!
//! Written on strings with `\` as the separator, as [`crate::path`], so that the rules run
//! in the Linux tests. Environment variables are the caller's (the state's `ExpandVars`).

use std::path::{Path, PathBuf};

use crate::path;

/// What a line of the command line asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// An empty line: Enter opens the entry under the cursor.
    Empty,
    /// `cd` alone: nothing.
    Stay,
    /// `cd <chemin>`: the folder as typed, quotes taken off, to [`resolve`].
    Cd(String),
    /// `X:` alone: the drive's root.
    Drive(char),
    /// `md <nom>`, `mkdir <nom>`: the folder as typed, quotes taken off.
    MakeDir(String),
    /// A path typed alone, quotes taken off: its folder if it is one, else launched.
    Path(String),
    /// A program, quotes taken off, and its arguments as typed.
    Launch {
        /// The first word.
        program: String,
        /// The rest, trimmed.
        args: String,
    },
}

/// What `text` asks.
pub fn parse(text: &str) -> Command {
    let text = text.trim();
    if text.is_empty() {
        return Command::Empty;
    }
    if let Some(folder) = cd_argument(text) {
        let folder = folder
            .strip_prefix("/d ")
            .or_else(|| folder.strip_prefix("/D "))
            .unwrap_or(folder);
        let folder = unquoted(folder.trim());
        return if folder.is_empty() {
            Command::Stay
        } else {
            Command::Cd(folder.to_string())
        };
    }
    if let Some(name) = md_argument(text) {
        let name = unquoted(name.trim());
        return if name.is_empty() {
            Command::Stay
        } else {
            Command::MakeDir(name.to_string())
        };
    }
    let b = text.as_bytes();
    if b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return Command::Drive(char::from(b[0].to_ascii_uppercase()));
    }
    let (program, args) = split_program(text);
    let pathlike = program.contains(['\\', '/', '%']) || program == "." || program == "..";
    if args.is_empty() && pathlike && !has_scheme(&program) {
        Command::Path(program)
    } else {
        Command::Launch { program, args }
    }
}

/// Whether `text` starts with a URL scheme and its `:` (`https:`, `mailto:`, `ms-settings:`):
/// a letter, then letters, digits, `+`, `-` or `.`, two characters at least, so that a drive
/// (`C:`) is not one. Such a text is handed to the shell as typed, never made a path.
pub fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    scheme.len() >= 2
        && chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// What follows `cd` in `text`, `None` when `text` is not a `cd`: `cd` and a space, as
/// cmd also `cd..` and `cd\`; any case.
fn cd_argument(text: &str) -> Option<&str> {
    let head = text.get(..2)?;
    if !head.eq_ignore_ascii_case("cd") {
        return None;
    }
    let rest = &text[2..];
    if rest.is_empty() {
        Some("")
    } else if rest.starts_with(char::is_whitespace) {
        Some(rest.trim_start())
    } else if rest.starts_with(['.', '\\', '/']) {
        Some(rest)
    } else {
        None
    }
}

/// What follows `md` or `mkdir` and a space in `text`, any case; `None` when it is neither.
fn md_argument(text: &str) -> Option<&str> {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (word.eq_ignore_ascii_case("md") || word.eq_ignore_ascii_case("mkdir")).then_some(rest)
}

/// `text` without the quotes around it.
fn unquoted(text: &str) -> &str {
    let inner = text.strip_prefix('"').unwrap_or(text);
    inner.strip_suffix('"').unwrap_or(inner)
}

/// The first word of `text` (inside its quotes when it starts with one) and the rest,
/// trimmed.
pub fn split_program(text: &str) -> (String, String) {
    let text = text.trim();
    let (program, rest) = match text.strip_prefix('"') {
        Some(inner) => inner.split_once('"').unwrap_or((inner, "")),
        None => text.split_once(char::is_whitespace).unwrap_or((text, "")),
    };
    (program.to_string(), rest.trim().to_string())
}

/// The folder `typed` names from `cwd`: absolute (`D:\x`, `\\server\share`), from the
/// root (`\`, `\x`), or relative (`x`, `..`, `..\y`), tidied as [`crate::path::clean`]
/// does. `None` when it names no folder (`C:relatif`, empty).
pub fn resolve(cwd: &Path, typed: &str) -> Option<PathBuf> {
    let typed = unquoted(typed.trim());
    if typed.is_empty() {
        return None;
    }
    let slash = |c: char| c == '\\' || c == '/';
    let b = typed.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let unc = typed.starts_with("\\\\") || typed.starts_with("//");
    if drive || unc {
        return path::clean(typed);
    }
    if typed.starts_with(slash) {
        let root = path::root(cwd)?;
        return path::clean(&format!("{}\\{typed}", root.to_string_lossy()));
    }
    path::clean(&format!("{}\\{typed}", cwd.to_string_lossy()))
}

/// Where the program `typed` is, run from `dir`: absolute, from the root (`\x.exe`), relative to a
/// drive (`E:x.exe`: to `dir` if it is on it, else to its root), or a relative path with a folder
/// in it (`outils\x.exe`, `.\build.bat`), tidied and without quotes, which no name has. A form of
/// Windows' own (`\\?\Volume{…}\x.exe`) is given as typed. `None` for what the shell finds itself:
/// a URL, a bare name (App Paths, the `PATH`).
///
/// What is looked at before a launch and what is launched both come from here.
pub fn program_path(typed: &str, dir: &Path) -> Option<PathBuf> {
    if has_scheme(typed) {
        return None;
    }
    let typed = typed.replace('"', "").replace('/', "\\");
    let typed = typed.trim_start();
    // (`\\.\E:\x` is `E:\x` too)
    let device = typed.strip_prefix(r"\\.\").and_then(path::clean);
    if device.is_some() {
        return device;
    }
    let drive = typed.get(..2).filter(|d| {
        let d = d.as_bytes();
        d[0].is_ascii_alphabetic() && d[1] == b':'
    });
    let found = match (drive, typed.get(2..).unwrap_or_default()) {
        (Some(_), "") => return None,
        (Some(drive), rest) if !rest.starts_with('\\') => {
            let here = dir.to_string_lossy();
            let on_it = here.get(..2).is_some_and(|d| d.eq_ignore_ascii_case(drive));
            let from = if on_it { &here } else { drive };
            path::clean(&format!("{from}\\{rest}"))
        }
        (Some(_), _) => path::clean(typed),
        (None, _) if typed.starts_with("\\\\") => path::clean(typed),
        (None, _) if typed.contains('\\') => {
            let from = match typed.starts_with('\\') {
                true => path::root(dir)?,
                false => dir.to_path_buf(),
            };
            path::clean(&format!("{}\\{typed}", from.to_string_lossy()))
        }
        (None, _) => return None,
    };
    Some(found.unwrap_or_else(|| typed.into()))
}

/// The paths the `file:` URL `typed` in `dir` may name, for looking at: the URL itself is what is
/// launched. Two when it has a `#` or a `?`, which end an address but which a name may have.
/// Nothing for another text.
pub fn file_url_paths(typed: &str, dir: &Path) -> Vec<PathBuf> {
    let typed = typed.replace('"', "");
    let url = typed.trim();
    let is_file = url
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    if !is_file {
        return Vec::new();
    }
    let whole = &url[5..];
    let cut = whole.split(['#', '?']).next().unwrap_or_default();
    let mut found = Vec::new();
    for part in [whole, cut] {
        let path = url_path(part).and_then(|p| program_path(&p, dir));
        if let Some(path) = path.filter(|p| !found.contains(p)) {
            found.push(path);
        }
    }
    found
}

/// What follows `file:` in an address, as a path to read with [`program_path`].
fn url_path(rest: &str) -> Option<String> {
    let text = percent_decoded(rest).replace('/', "\\");
    let bare = text.trim_start_matches('\\');
    let slashes = text.len() - bare.len();
    let local = bare
        .get(..10)
        .filter(|h| slashes >= 2 && h.eq_ignore_ascii_case(r"localhost\"));
    let bare = local.map_or(bare, |h| bare[h.len()..].trim_start_matches('\\'));
    let b = bare.as_bytes();
    Some(match b {
        // (`E|`, as addresses once wrote a drive)
        [d, b':' | b'|', ..] if d.is_ascii_alphabetic() => format!("{}:{}", *d as char, &bare[2..]),
        _ if slashes >= 2 && local.is_none() => format!(r"\\{bare}"),
        _ if slashes == 1 => format!(r"\{bare}"),
        [] => return None,
        // (relative: a bare name is one too)
        _ => format!(r".\{bare}"),
    })
}

/// `text` with its `%C3%A9` read: as UTF-8, else each as a letter of Western Europe's page.
fn percent_decoded(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |at: usize| b.get(at).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|e| e.as_bytes().iter().map(|&c| c as char).collect())
}

/// `name` as the command line writes it: between quotes when it has a space.
pub fn quoted(name: &str) -> String {
    if name.contains(' ') {
        format!("\"{name}\"")
    } else {
        name.to_string()
    }
}

/// The lines Tab gives for `text`: its last word (after the last space, or after an opening
/// quote not closed) completed with each name of `names` it starts, without case, in
/// `names`' order; the name between quotes when it has a space. A word with a `\` or a `/`
/// is not completed: Tab completes names of the open folder only.
pub fn complete<'a>(text: &str, names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let quotes = text.matches('"').count();
    let start = if quotes % 2 == 1 {
        text.rfind('"').unwrap_or(0)
    } else {
        text.rfind(char::is_whitespace).map_or(0, |i| i + 1)
    };
    let (head, word) = text.split_at(start);
    let prefix = word.strip_prefix('"').unwrap_or(word).to_lowercase();
    if prefix.contains(['\\', '/']) {
        return Vec::new();
    }
    names
        .into_iter()
        .filter(|n| n.to_lowercase().starts_with(&prefix))
        .map(|n| format!("{head}{}", quoted(n)))
        .collect()
}

/// `text` (UTF-16, as Windows takes it) with each of its quotes written `\"`, the backslashes
/// before it doubled so that they do not escape that one.
/// https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-commandlinetoargvw
pub fn escaped_quotes(text: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(text.len());
    let mut slashes = 0;
    for &unit in text {
        if unit == u16::from(b'"') {
            out.extend(std::iter::repeat_n(u16::from(b'\\'), slashes + 1));
        }
        slashes = if unit == u16::from(b'\\') {
            slashes + 1
        } else {
            0
        };
        out.push(unit);
    }
    out
}

/// `text` as one argument of a command line: between quotes, its own [escaped](escaped_quotes),
/// and its trailing backslashes doubled so that they do not escape the last one.
pub fn quoted_argument(text: &[u16]) -> Vec<u16> {
    let slash = u16::from(b'\\');
    let trailing = text.iter().rev().take_while(|u| **u == slash).count();
    let mut out = vec![u16::from(b'"')];
    out.extend(escaped_quotes(text));
    out.extend(std::iter::repeat_n(slash, trailing));
    out.push(u16::from(b'"'));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(program: &str, args: &str) -> Command {
        Command::Launch {
            program: program.into(),
            args: args.into(),
        }
    }

    fn at(cwd: &str, typed: &str) -> Option<String> {
        resolve(Path::new(cwd), typed).map(|p| p.to_string_lossy().into_owned())
    }

    #[test]
    fn cd_takes_a_folder() {
        assert_eq!(parse(r"cd D:\x"), Command::Cd(r"D:\x".into()));
        assert_eq!(parse("cd .."), Command::Cd("..".into()));
        assert_eq!(parse(r"cd \"), Command::Cd(r"\".into()));
        assert_eq!(parse("  CD   src  "), Command::Cd("src".into()));
        assert_eq!(
            parse(r#"cd "D:\Mes projets""#),
            Command::Cd(r"D:\Mes projets".into())
        );
        // as cmd: a space is part of the folder without quotes, `cd..` and `cd\` need none
        assert_eq!(
            parse(r"cd D:\Mes projets"),
            Command::Cd(r"D:\Mes projets".into())
        );
        assert_eq!(parse("cd.."), Command::Cd("..".into()));
        assert_eq!(parse(r"cd\"), Command::Cd(r"\".into()));
        assert_eq!(parse(r"cd /d E:\photos"), Command::Cd(r"E:\photos".into()));
    }

    #[test]
    fn cd_alone_does_nothing_and_an_empty_line_opens() {
        assert_eq!(parse("cd"), Command::Stay);
        assert_eq!(parse("  cd  "), Command::Stay);
        assert_eq!(parse(""), Command::Empty);
        assert_eq!(parse("   "), Command::Empty);
    }

    #[test]
    fn md_and_mkdir_make_a_folder() {
        assert_eq!(parse("md neuf"), Command::MakeDir("neuf".into()));
        assert_eq!(parse(r#"MKDIR "a b\c""#), Command::MakeDir(r"a b\c".into()));
        assert_eq!(parse("md"), Command::Stay);
        assert_eq!(parse("mkdir   "), Command::Stay);
        assert_eq!(parse("mdx"), launch("mdx", ""), "another program");
    }

    #[test]
    fn a_drive_letter_alone_is_its_root() {
        assert_eq!(parse("d:"), Command::Drive('D'));
        assert_eq!(parse(" E: "), Command::Drive('E'));
        assert_eq!(parse("1:"), launch("1:", ""));
    }

    #[test]
    fn a_path_typed_alone_is_a_folder_or_a_program() {
        assert_eq!(parse(r"D:\Projets"), Command::Path(r"D:\Projets".into()));
        assert_eq!(parse(".."), Command::Path("..".into()));
        assert_eq!(parse(r"src\tests"), Command::Path(r"src\tests".into()));
        assert_eq!(parse("%APPDATA%"), Command::Path("%APPDATA%".into()));
        assert_eq!(
            parse(r#""C:\Program Files""#),
            Command::Path(r"C:\Program Files".into())
        );
        // with arguments, it is a program
        assert_eq!(
            parse(r"C:\outils\x.exe -v"),
            launch(r"C:\outils\x.exe", "-v")
        );
    }

    #[test]
    fn anything_else_is_launched_with_its_arguments() {
        assert_eq!(parse("notepad a.txt"), launch("notepad", "a.txt"));
        assert_eq!(parse("notepad"), launch("notepad", ""));
        assert_eq!(
            parse(r#""C:\Program Files\x.exe" -a "b c""#),
            launch(r"C:\Program Files\x.exe", r#"-a "b c""#)
        );
        assert_eq!(parse("cdrom.exe /x"), launch("cdrom.exe", "/x"));
        // `md` makes a folder since lot 3; a program named so is launched by its path
        assert_eq!(parse("md.exe nouveau"), launch("md.exe", "nouveau"));
        assert_eq!(parse("rapport.pdf"), launch("rapport.pdf", ""));
    }

    #[test]
    fn a_url_is_handed_to_the_shell_as_typed() {
        assert_eq!(
            parse("https://example.com/a/b"),
            launch("https://example.com/a/b", "")
        );
        assert_eq!(parse("mailto:a@b.fr"), launch("mailto:a@b.fr", ""));
        assert_eq!(
            parse("ms-settings:display"),
            launch("ms-settings:display", "")
        );
        assert!(has_scheme("https://example.com"));
        assert!(has_scheme("ms-settings:"));
        assert!(!has_scheme(r"C:\x"), "a drive is not a scheme");
        assert!(!has_scheme("C:"));
        assert!(!has_scheme(r"\\srv\a:b"));
        assert!(!has_scheme("notepad"));
        assert!(!has_scheme("1x:y"));
        assert_eq!(parse(r"C:\x"), Command::Path(r"C:\x".into()));
    }

    #[test]
    fn the_program_is_the_first_word() {
        assert_eq!(
            split_program(r#"  "a b.exe"   x  y "#),
            ("a b.exe".into(), "x  y".into())
        );
        assert_eq!(split_program("git status"), ("git".into(), "status".into()));
        assert_eq!(
            split_program(r#""sans fin"#),
            ("sans fin".into(), String::new())
        );
    }

    #[test]
    fn folders_are_resolved_from_the_open_one() {
        let cwd = r"D:\Projets\berth";
        assert_eq!(at(cwd, r"D:\x").as_deref(), Some(r"D:\x"));
        assert_eq!(at(cwd, "..").as_deref(), Some(r"D:\Projets"));
        assert_eq!(at(cwd, r"..\hold").as_deref(), Some(r"D:\Projets\hold"));
        assert_eq!(at(cwd, "src").as_deref(), Some(r"D:\Projets\berth\src"));
        assert_eq!(
            at(cwd, "src/ui/").as_deref(),
            Some(r"D:\Projets\berth\src\ui")
        );
        assert_eq!(at(cwd, r"\").as_deref(), Some(r"D:\"));
        assert_eq!(at(cwd, r"\Docs").as_deref(), Some(r"D:\Docs"));
        assert_eq!(at(cwd, "e:").as_deref(), Some(r"E:\"));
        assert_eq!(at(cwd, r"\\nas\partage").as_deref(), Some(r"\\nas\partage"));
        assert_eq!(
            at(r"\\nas\partage\x", r"\").as_deref(),
            Some(r"\\nas\partage")
        );
        assert_eq!(
            at(r"\\nas\partage\x", "..").as_deref(),
            Some(r"\\nas\partage")
        );
        assert_eq!(at(r"D:\", "..").as_deref(), Some(r"D:\"));
        assert_eq!(at(cwd, "C:relatif"), None);
        assert_eq!(at(cwd, ""), None);
    }

    #[test]
    fn a_program_s_path_is_read_from_the_folder() {
        let at = |typed: &str, dir: &str| {
            program_path(typed, Path::new(dir)).map(|p| p.to_string_lossy().into_owned())
        };
        let here = r"E:\arch";
        for (typed, want) in [
            (r"C:\x\y.exe", r"C:\x\y.exe"),
            (r"outils\x.exe", r"E:\arch\outils\x.exe"),
            ("outils/x.exe", r"E:\arch\outils\x.exe"),
            (r".\build.bat", r"E:\arch\build.bat"),
            (r"..\b\x.exe", r"E:\b\x.exe"),
            (r"a.zip\..\b\x.exe", r"E:\arch\b\x.exe"),
            (r"\b\x.exe", r"E:\b\x.exe"),
            ("/b/x.exe", r"E:\b\x.exe"),
            // relative to a drive: the folder on its own, the root on another
            (r"e:a.zip\x.exe", r"E:\arch\a.zip\x.exe"),
            ("E:x.exe", r"E:\arch\x.exe"),
            (r"D:a\x.exe", r"D:\a\x.exe"),
            // quotes, from a variable: no name of Windows has one
            (r#""E:\a b\x.exe""#, r"E:\a b\x.exe"),
            (r#"a.zip"\x.exe"#, r"E:\arch\a.zip\x.exe"),
            (r"\\nas\p\x.exe", r"\\nas\p\x.exe"),
            (r"\\?\E:\a.zip\x.exe", r"E:\a.zip\x.exe"),
            (r"\\.\E:\a.zip\x.exe", r"E:\a.zip\x.exe"),
            // (such a name is the launch's to refuse: Windows would run another file)
            (r"outils\x.exe ", r"E:\arch\outils\x.exe "),
        ] {
            assert_eq!(at(typed, here).as_deref(), Some(want), "{typed}");
        }
        assert_eq!(
            at(r"\x\y.exe", r"\\nas\p\z").as_deref(),
            Some(r"\\nas\p\x\y.exe")
        );
        for typed in [
            "notepad",
            "notepad.exe",
            "",
            "https://example.com/a/b",
            "mailto:a@b.fr",
            "ms-settings:display",
        ] {
            assert_eq!(at(typed, here), None, "{typed}");
        }
    }

    #[test]
    fn a_file_url_is_the_path_it_names() {
        let at = |typed: &str| -> Vec<String> {
            let found = file_url_paths(typed, Path::new(r"E:\arch"));
            found
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        };
        for (typed, want) in [
            ("file:///E:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("FILE://E:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file:/E:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file:E:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file:///E|/a.zip/x.exe", r"E:\a.zip\x.exe"),
            (r"file:\\\E:\a.zip\x.exe", r"E:\a.zip\x.exe"),
            ("file://localhost/E:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file:///E:/%C3%A9t%C3%A9.zip/x.exe", r"E:\été.zip\x.exe"),
            // (Windows' own page, as older programs write it)
            ("file:///E:/%E9t%E9.zip/x.exe", r"E:\été.zip\x.exe"),
            ("file:///E:/100%/x.exe", r"E:\100%\x.exe"),
            ("file:///E:/b/../a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file:a.zip/x.exe", r"E:\arch\a.zip\x.exe"),
            ("file:/a.zip/x.exe", r"E:\a.zip\x.exe"),
            ("file://nas/p/a.zip/x.exe", r"\\nas\p\a.zip\x.exe"),
            (r#""file:///E:/a.zip/x.exe""#, r"E:\a.zip\x.exe"),
        ] {
            assert_eq!(at(typed), [want], "{typed}");
        }
        // what follows a `#` or a `?`, which a name may have too: read both ways
        assert_eq!(
            at("file:///E:/a.zip/x.exe#/../.."),
            [r"E:\", r"E:\a.zip\x.exe"]
        );
        for typed in ["https://a.fr/x", r"E:\x.exe", "notepad", "filet:x/y"] {
            assert!(at(typed).is_empty(), "{typed}");
        }
    }

    #[test]
    fn a_name_with_a_space_is_quoted() {
        assert_eq!(quoted("a.txt"), "a.txt");
        assert_eq!(quoted("Mes documents"), r#""Mes documents""#);
    }

    #[test]
    fn tab_completes_a_prefix_from_the_open_folder() {
        let names = [
            "Cargo.toml",
            "cargo-lock.txt",
            "src",
            "Mes notes.md",
            "README.md",
        ];
        assert_eq!(
            complete("notepad car", names),
            ["notepad Cargo.toml", "notepad cargo-lock.txt"]
        );
        assert_eq!(
            complete("notepad mes", names),
            [r#"notepad "Mes notes.md""#]
        );
        assert_eq!(
            complete(r#"notepad "mes n"#, names),
            [r#"notepad "Mes notes.md""#]
        );
        assert_eq!(complete("s", names), ["src"]);
        assert!(complete("notepad zzz", names).is_empty());
        assert!(complete(r"cd src\a", names).is_empty());
        assert_eq!(complete("cd ", names).len(), names.len());
    }

    /// Windows' rule of a command line, which `ssh` and Windows Terminal read by.
    #[test]
    fn a_quote_and_the_backslashes_before_it_are_escaped() {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        let quoted = |s: &str| String::from_utf16(&quoted_argument(&wide(s))).unwrap();
        let escaped = |s: &str| String::from_utf16(&escaped_quotes(&wide(s))).unwrap();
        for (text, argument) in [
            ("", r#""""#),
            (r"D:\Mes notes\a.txt", r#""D:\Mes notes\a.txt""#),
            (r"C:\", r#""C:\\""#),
            (r"C:\a\\", r#""C:\a\\\\""#),
            (r#"say "a b""#, r#""say \"a b\"""#),
            (r#"a\"b \\"c"#, r#""a\\\"b \\\\\"c""#),
        ] {
            assert_eq!(quoted(text), argument, "{text:?}");
        }
        // without a quote, nothing to escape
        assert_eq!(escaped(r"C:\a b\"), r"C:\a b\");
        assert_eq!(escaped(r#"a\"b"#), r#"a\\\"b"#);
        // half of a surrogate pair, as a file's name may hold, stays
        let lone = [0x61, 0xd800, u16::from(b'"')];
        assert_eq!(
            escaped_quotes(&lone),
            [0x61, 0xd800, u16::from(b'\\'), u16::from(b'"')]
        );
    }
}
