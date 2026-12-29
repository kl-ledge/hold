//! Paths as the agent writes them and as Hold does: an agent in WSL says `/mnt/c/Users` and
//! `/home/me`, Hold `C:\Users` and `\\wsl.localhost\Ubuntu\home\me`.

/// Who launched this program, which says how paths are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Caller {
    /// A program of Windows: its paths are Hold's.
    Windows,
    /// A program in WSL.
    Wsl {
        /// Its distribution; `None` when not known: only `/mnt/<drive>` can be translated.
        distro: Option<String>,
    },
}

/// The characters a Windows name cannot hold and a Linux one can. WSL shows each to Windows as
/// the character [`MAPPED`] further, and back, as it does the control characters.
const RESERVED: &str = "\"*:<>?|\\";
const MAPPED: u32 = 0xF000;

/// The caller, from `--distro` and the folder it launched this program in, `cwd`:
/// `\\wsl.localhost\Ubuntu\home\moi` or `\\wsl$\…` says WSL and its distribution. The option
/// wins; an empty one says WSL only.
pub fn caller(distro_arg: Option<&str>, cwd: &str) -> Caller {
    let given = distro_arg.map(str::trim);
    if let Some(distro) = given.filter(|d| !d.is_empty()) {
        return Caller::Wsl {
            distro: Some(distro.into()),
        };
    }
    let distro = in_wsl(cwd).map(|(distro, _)| distro.to_string());
    if given.is_some() || distro.is_some() {
        Caller::Wsl { distro }
    } else {
        Caller::Windows
    }
}

/// The path to give Hold for the `path` an agent wrote.
///
/// # Errors
/// Says why it cannot be given: not absolute, of an unknown distribution, or with a name Windows
/// paths cannot carry.
pub fn to_windows(path: &str, caller: &Caller) -> Result<String, String> {
    if is_windows(path) {
        return Ok(path.to_string());
    }
    let distro = match caller {
        Caller::Wsl { distro } if path.starts_with('/') => distro,
        Caller::Wsl { .. } => {
            return Err(format!(
                r"path must be absolute, like /home/me/a.txt, /mnt/c/Users or C:\Users: {path:?} is not"
            ));
        }
        // (what is relative to the current drive is not absolute, but a UNC path is)
        Caller::Windows => {
            let hint = if path.starts_with('/') {
                " (for the paths of WSL, start hold-mcp with --distro <name>)"
            } else {
                ""
            };
            return Err(format!(
                r"path must be absolute, like C:\Users\me: {path:?} is not{hint}"
            ));
        }
    };
    let mut names: Vec<&str> = Vec::new();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    let (mut out, names) = match names.as_slice() {
        // (WSL mounts the drives in lower case, and agents write them so; `/mnt/C` is taken for the
        // drive too, as a slip: a folder of that name in `/mnt` is far less likely)
        ["mnt", drive, rest @ ..] if is_letter(drive) => {
            (format!("{}:", drive.to_ascii_uppercase()), rest)
        }
        names => match distro {
            Some(distro) => (format!(r"\\wsl.localhost\{distro}"), names),
            None => {
                return Err(format!(
                    "the WSL distribution is not known, so {path:?} cannot be found: start hold-mcp with --distro <name>"
                ));
            }
        },
    };
    for name in names {
        out.push('\\');
        out.push_str(&windows_name(name)?);
    }
    if out.ends_with(':') {
        out.push('\\');
    }
    Ok(out)
}

/// `path`, which Hold gave, as the agent writes it. What the agent has no other way to write
/// stays as it is: `\\nas\share`, another distribution than its own.
pub fn to_caller(path: &str, caller: &Caller) -> String {
    let Caller::Wsl { distro } = caller else {
        return path.to_string();
    };
    let (mut out, rest) = if let Some((theirs, rest)) = in_wsl(path) {
        let own = |own: &String| own.to_lowercase() == theirs.to_lowercase();
        if !distro.as_ref().is_some_and(own) {
            return path.to_string();
        }
        (String::new(), rest)
    } else {
        match path.split_once(':') {
            Some((drive, rest)) if is_letter(drive) && (rest.is_empty() || is_rooted(rest)) => {
                (format!("/mnt/{}", drive.to_ascii_lowercase()), rest)
            }
            _ => return path.to_string(),
        }
    };
    for name in rest.split(['\\', '/']).filter(|name| !name.is_empty()) {
        out.push('/');
        out.extend(name.chars().map(linux_char));
    }
    if out.is_empty() {
        out.push('/');
    }
    out
}

/// `message`, which Hold wrote, with the paths it has between « » as the agent writes them. (Hold
/// puts there the paths of what it refuses; a name alone, or another text, stays.)
pub fn in_words(message: &str, caller: &Caller) -> String {
    let mut out = String::new();
    let mut rest = message;
    while let Some((before, after)) = rest.split_once("« ") {
        out.push_str(before);
        out.push_str("« ");
        rest = after;
        if let Some((quoted, after)) = rest.split_once(" »")
            && is_windows(quoted)
        {
            out.push_str(&to_caller(quoted, caller));
            out.push_str(" »");
            rest = after;
        }
    }
    out + rest
}

/// The name of an item an operation did not do, as the agent writes it: it may be a path, whole or
/// from the folder of the operation.
pub fn item_name(name: &str, caller: &Caller) -> String {
    match caller {
        Caller::Windows => name.to_string(),
        Caller::Wsl { .. } if is_windows(name) => to_caller(name, caller),
        Caller::Wsl { .. } => (name.chars())
            .map(|c| if c == '\\' { '/' } else { linux_char(c) })
            .collect(),
    }
}

/// The path of `name`, as the agent writes it, in `folder`, as Hold does.
///
/// # Errors
/// It is not the name of one item of the folder, or Windows paths cannot carry it.
pub fn child(folder: &str, name: &str, caller: &Caller) -> Result<String, String> {
    let windows = matches!(caller, Caller::Windows);
    if ["", ".", ".."].contains(&name) || name.contains('/') || (windows && name.contains('\\')) {
        return Err(format!(
            "names are those of items directly in the folder, not paths: {name:?} is not one."
        ));
    }
    let name = if windows {
        name.to_string()
    } else {
        windows_name(name)?
    };
    let sep = if folder.ends_with(['\\', '/']) {
        ""
    } else {
        "\\"
    };
    Ok(format!("{folder}{sep}{name}"))
}

/// Whether `path` is an absolute path of Windows: `C:\…`, `C:/…` or `\\server…`.
fn is_windows(path: &str) -> bool {
    let unc = path.strip_prefix(r"\\");
    unc.is_some_and(|server| !server.is_empty() && !is_rooted(server))
        || path
            .split_once(':')
            .is_some_and(|(drive, rest)| is_letter(drive) && is_rooted(rest))
}

fn is_rooted(rest: &str) -> bool {
    rest.starts_with(['\\', '/'])
}

fn is_letter(drive: &str) -> bool {
    matches!(drive.as_bytes(), [letter] if letter.is_ascii_alphabetic())
}

/// The distribution of a path of Windows' own server for WSL, and what follows it.
fn in_wsl(path: &str) -> Option<(&str, &str)> {
    let path = path
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| path.strip_prefix(r"\\"))?;
    let (server, rest) = path.split_once('\\')?;
    if !["wsl.localhost", "wsl$"]
        .iter()
        .any(|wsl| server.eq_ignore_ascii_case(wsl))
    {
        return None;
    }
    let (distro, rest) = rest.split_once('\\').unwrap_or((rest, ""));
    (!distro.is_empty()).then_some((distro, rest))
}

/// The Linux name `name` as WSL shows it to Windows.
fn windows_name(name: &str) -> Result<String, String> {
    // (Windows drops a dot or a space at the end: that would be another file)
    if name.contains('\\') || name.ends_with(['.', ' ']) {
        return Err(format!(
            r"Hold cannot reach {name:?}: a Windows path cannot carry a name that holds a \ or ends with a dot or a space"
        ));
    }
    Ok(name.chars().map(windows_char).collect())
}

/// A part of a name, as Hold has it.
pub fn part_of_name(text: &str, caller: &Caller) -> String {
    match caller {
        Caller::Windows => text.to_string(),
        Caller::Wsl { .. } => text.chars().map(windows_char).collect(),
    }
}

fn windows_char(c: char) -> char {
    let reserved = RESERVED.contains(c) || c < ' ';
    let shown = char::from_u32(MAPPED + u32::from(c));
    shown.filter(|_| reserved).unwrap_or(c)
}

fn linux_char(c: char) -> char {
    let own = u32::from(c).checked_sub(MAPPED).and_then(char::from_u32);
    own.filter(|&c| c != '\0' && (c < ' ' || RESERVED.contains(c)))
        .unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ubuntu() -> Caller {
        Caller::Wsl {
            distro: Some("Ubuntu".into()),
        }
    }

    #[test]
    fn a_name_is_one_item_of_its_folder() {
        let at = |folder, name, caller: &Caller| child(folder, name, caller);
        assert_eq!(at(r"C:\x", "a b.txt", &ubuntu()).unwrap(), r"C:\x\a b.txt");
        assert_eq!(at(r"C:\", "a", &Caller::Windows).unwrap(), r"C:\a");
        // (as in a whole path)
        let own = to_windows("/h/a:b", &ubuntu()).unwrap();
        let folder = to_windows("/h", &ubuntu()).unwrap();
        assert_eq!(at(&folder, "a:b", &ubuntu()).unwrap(), own);
        for name in ["", ".", "..", "../a", "/a", "a/b", r"a\b", r"..\a"] {
            assert!(at(r"C:\x", name, &ubuntu()).is_err(), "{name}");
            assert!(at(r"C:\x", name, &Caller::Windows).is_err(), "{name}");
        }
    }

    #[test]
    fn the_paths_of_a_message_are_the_agent_s() {
        let said = |message| in_words(message, &ubuntu());
        for (hold, agent) in [
            (
                r"« C:\x\a b.txt » n'existe pas.",
                "« /mnt/c/x/a b.txt » n'existe pas.",
            ),
            (
                r"ni « D:\a », ni « \\wsl.localhost\Ubuntu\h\b », ni « \\nas\p\c » : non",
                r"ni « /mnt/d/a », ni « /h/b », ni « \\nas\p\c » : non",
            ),
            (
                r"« b.txt » existe déjà dans « C:\x »",
                "« b.txt » existe déjà dans « /mnt/c/x »",
            ),
            (
                r"« Un nom » et « C:\x sans fin",
                r"« Un nom » et « C:\x sans fin",
            ),
            ("« ", "« "),
        ] {
            assert_eq!(said(hold), agent);
            assert_eq!(in_words(hold, &Caller::Windows), hold);
        }
        assert_eq!(
            item_name(r"a.zip\sous\b.txt", &ubuntu()),
            "a.zip/sous/b.txt"
        );
        assert_eq!(item_name(r"C:\x\b.txt", &ubuntu()), "/mnt/c/x/b.txt");
        assert_eq!(item_name(r"sous\b.txt", &Caller::Windows), r"sous\b.txt");
    }

    fn unknown() -> Caller {
        Caller::Wsl { distro: None }
    }

    #[test]
    fn paths_are_given_to_hold_as_windows_ones() {
        for (given, windows) in [
            ("/mnt/c/Users/moi", r"C:\Users\moi"),
            ("/mnt/c", r"C:\"),
            ("/mnt/c/", r"C:\"),
            ("/mnt/C/Users/", r"C:\Users"),
            (
                "/home/moi/a b.txt",
                r"\\wsl.localhost\Ubuntu\home\moi\a b.txt",
            ),
            ("/home/moi/", r"\\wsl.localhost\Ubuntu\home\moi"),
            ("/", r"\\wsl.localhost\Ubuntu"),
            ("/mnt", r"\\wsl.localhost\Ubuntu\mnt"),
            ("/mnt/data/x", r"\\wsl.localhost\Ubuntu\mnt\data\x"),
            (r"C:\a", r"C:\a"),
            ("C:/a", "C:/a"),
            (r"\\nas\p\x", r"\\nas\p\x"),
        ] {
            assert_eq!(
                to_windows(given, &ubuntu()).as_deref(),
                Ok(windows),
                "{given}"
            );
        }
    }

    #[test]
    fn dots_are_resolved_before_the_drive_is_looked_for() {
        for (given, windows) in [
            ("/mnt/c/..", r"\\wsl.localhost\Ubuntu\mnt"),
            ("/mnt/c/../d/x", r"D:\x"),
            ("/mnt/c/a/./../b", r"C:\b"),
            ("/home/../mnt/c/a", r"C:\a"),
            ("/../..", r"\\wsl.localhost\Ubuntu"),
            ("//home//moi", r"\\wsl.localhost\Ubuntu\home\moi"),
        ] {
            assert_eq!(
                to_windows(given, &ubuntu()).as_deref(),
                Ok(windows),
                "{given}"
            );
        }
        let error = to_windows("/mnt/c/..", &unknown()).unwrap_err();
        assert!(error.contains("--distro"), "{error}");
    }

    #[test]
    fn without_a_distribution_only_the_drives_are_known() {
        assert_eq!(to_windows("/mnt/c/a", &unknown()).as_deref(), Ok(r"C:\a"));
        for path in ["/home/moi", "/mnt/data/x", "/"] {
            let error = to_windows(path, &unknown()).unwrap_err();
            assert!(error.contains("--distro"), "{error}");
        }
    }

    #[test]
    fn a_path_that_is_not_absolute_is_refused() {
        for path in ["a.txt", "./a", "C:a", "C:", "", r"\a", r"\\", "~/a"] {
            for caller in [ubuntu(), unknown(), Caller::Windows] {
                let error = to_windows(path, &caller).unwrap_err();
                assert!(error.contains("path must be absolute"), "{path}: {error}");
            }
        }
        for path in ["/home/x", "/mnt/c/x"] {
            let error = to_windows(path, &Caller::Windows).unwrap_err();
            assert!(error.contains("path must be absolute"), "{error}");
        }
        for path in [r"C:\a", r"\\nas\p\x"] {
            assert_eq!(to_windows(path, &Caller::Windows).as_deref(), Ok(path));
        }
    }

    #[test]
    fn a_name_windows_cannot_carry_is_refused() {
        for path in [r"/home/a\b", "/home/a./b", "/mnt/c/a "] {
            let error = to_windows(path, &ubuntu()).unwrap_err();
            assert!(error.contains("cannot carry"), "{path}: {error}");
        }
    }

    #[test]
    fn a_reserved_character_travels_as_wsl_writes_it() {
        let windows = "\\\\wsl.localhost\\Ubuntu\\home\\a\u{f03a}b\u{f03f}";
        assert_eq!(to_windows("/home/a:b?", &ubuntu()).as_deref(), Ok(windows));
        assert_eq!(to_caller(windows, &ubuntu()), "/home/a:b?");
        assert_eq!(to_caller("C:\\a\u{f05c}b", &ubuntu()), r"/mnt/c/a\b");
        // (any other private character is the name's own)
        assert_eq!(
            to_caller("C:\\\u{f041}\u{f000}", &ubuntu()),
            "/mnt/c/\u{f041}\u{f000}"
        );
    }

    #[test]
    fn paths_come_back_as_the_caller_writes_them() {
        for (windows, given) in [
            (r"C:\Users\moi", "/mnt/c/Users/moi"),
            (r"C:\", "/mnt/c"),
            (
                r"\\wsl.localhost\Ubuntu\home\moi\a b.txt",
                "/home/moi/a b.txt",
            ),
            (r"\\wsl$\Ubuntu\home\moi", "/home/moi"),
            (r"\\WSL.LOCALHOST\ubuntu\home", "/home"),
            (r"\\wsl.localhost\Ubuntu\mnt\data\x", "/mnt/data/x"),
            (r"\\wsl.localhost\Ubuntu", "/"),
            (r"\\wsl.localhost\Ubuntu\", "/"),
            (r"\\nas\p\x", r"\\nas\p\x"),
            (
                r"\\wsl.localhost\Debian\home",
                r"\\wsl.localhost\Debian\home",
            ),
            (r"\\wsl.localhost", r"\\wsl.localhost"),
        ] {
            assert_eq!(to_caller(windows, &ubuntu()), given);
            assert_eq!(to_caller(windows, &Caller::Windows), windows);
        }
        let home = r"\\wsl.localhost\Ubuntu\home";
        assert_eq!(to_caller(home, &unknown()), home);
        assert_eq!(to_caller(r"D:\a", &unknown()), "/mnt/d/a");
    }

    #[test]
    fn the_folder_says_the_distribution() {
        for cwd in [
            r"\\wsl.localhost\Ubuntu\home\moi",
            r"\\wsl$\Ubuntu\home",
            r"\\wsl.localhost\Ubuntu",
            r"\\?\UNC\wsl.localhost\Ubuntu\home",
        ] {
            assert_eq!(caller(None, cwd), ubuntu(), "{cwd}");
        }
        for cwd in [r"C:\Users\moi", r"\\nas\p", r"\\wsl.localhost", ""] {
            assert_eq!(caller(None, cwd), Caller::Windows, "{cwd}");
        }
    }

    #[test]
    fn the_option_wins() {
        let debian = Caller::Wsl {
            distro: Some("Debian".into()),
        };
        assert_eq!(
            caller(Some("Debian"), r"\\wsl.localhost\Ubuntu\home"),
            debian
        );
        assert_eq!(caller(Some("Debian"), r"C:\Users"), debian);
        // `--distro "$WSL_DISTRO_NAME"` where the variable is not set
        assert_eq!(caller(Some(""), r"C:\Users"), unknown());
        assert_eq!(caller(Some(""), r"\\wsl$\Ubuntu\home"), ubuntu());
    }
}
