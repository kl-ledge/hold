//! The `ProxyCommand` of `~/.ssh/config` (spec `2026-12-29-hold-proxycommand-design.md`): the
//! program through which `ssh`, and Hold as it does, reaches a host. Read here, started by
//! `hold-remote`.
//!
//! It is started without a shell. A line that needs one (a pipe, a redirection, a batch file) is
//! refused, as is what a host or a user could add to the command.

use std::fmt;

/// A program and its arguments, ready to start.
#[derive(Clone, PartialEq, Eq)]
pub struct ProxyCommand {
    /// The program, as written: a full path, or a name `PATH` finds.
    pub program: String,
    /// Its arguments. They may hold the password of a proxy: never shown nor traced.
    pub args: Vec<String>,
}

impl ProxyCommand {
    /// The program's file name (`connect.exe`), the only part that is ever shown.
    pub fn name(&self) -> &str {
        self.program.rsplit(['/', '\\']).next().unwrap_or_default()
    }
}

impl fmt::Debug for ProxyCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ProxyCommand({})", self.name())
    }
}

/// A `ProxyCommand` that does not read, or that Hold will not start: to be refused, never
/// dropped for a direct connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread;

/// What the `%` of the line stand for.
pub(super) struct Place<'a> {
    /// `%n`: the host as typed.
    pub typed: &'a str,
    /// `%h`: the host connected to.
    pub host: &'a str,
    /// `%p`.
    pub port: u16,
    /// `%r`.
    pub user: &'a str,
}

/// The command `line` (the value of a `ProxyCommand`, as written) gives for `place`.
pub(super) fn read(line: &str, place: &Place<'_>) -> Result<ProxyCommand, Unread> {
    let mut words = split(line)?.into_iter();
    let program = words.next().filter(|p| startable(p)).ok_or(Unread)?;
    let args = words.map(|word| fill(&word, place));
    Ok(ProxyCommand {
        program,
        args: args.collect::<Result<_, _>>()?,
    })
}

/// Whether Hold starts `program`: not a batch file, which Windows gives to `cmd.exe`, under any
/// spelling (`x.bat.`, `x.bat\.`, `x.bat::$DATA`), nor a path that depends on the folder or the
/// drive Hold runs in, nor a name with a `%`.
fn startable(program: &str) -> bool {
    let b = program.as_bytes();
    let drive = b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && is_slash(b[2]);
    let rest = if drive { &program[3..] } else { program };
    // (on Windows one slash alone is a folder of the current drive)
    let slashes = b.iter().take_while(|&&c| is_slash(c)).count();
    let whole = drive || slashes == 2 || (cfg!(not(windows)) && program.starts_with('/'));
    let bare = !rest.contains(['/', '\\']);
    let mut parts = rest.trim_start_matches(['/', '\\']).split(['/', '\\']);
    let file = parts.clone().next_back().unwrap_or_default();
    // (Windows drops the dots and spaces that end a name)
    let file = file.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    !file.is_empty()
        && !file.ends_with(".bat")
        && !file.ends_with(".cmd")
        && !rest.contains(['%', ':'])
        && parts.all(|part| !matches!(part, "." | ".."))
        && (whole || bare)
}

fn is_slash(b: u8) -> bool {
    matches!(b, b'/' | b'\\')
}

/// The words of `line`, by the rules of a Windows command line: spaces part them but between
/// quotes, and a `\` is itself unless it stands before a quote.
fn split(line: &str) -> Result<Vec<String>, Unread> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let (mut quoted, mut slashes) = (false, 0usize);
    for c in line.chars() {
        if c == '\\' {
            slashes += 1;
            word.get_or_insert_default().push(c);
            continue;
        }
        let before = std::mem::take(&mut slashes);
        match c {
            '"' => {
                let word = word.get_or_insert_default();
                word.truncate(word.len() - before.div_ceil(2));
                match before % 2 {
                    1 => word.push('"'),
                    _ => quoted = !quoted,
                }
            }
            _ if c.is_control() && c != '\t' => return Err(Unread),
            _ if quoted => word.get_or_insert_default().push(c),
            ' ' | '\t' => words.extend(word.take()),
            // (a shell's: Hold starts none)
            '|' | '<' | '>' | '&' | '^' => return Err(Unread),
            _ => word.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return Err(Unread);
    }
    words.extend(word);
    Ok(words)
}

/// `word`, its `%h`, `%n`, `%p`, `%r` and `%%` replaced. What replaces them stays in the word.
fn fill(word: &str, place: &Place<'_>) -> Result<String, Unread> {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('h') => out.push_str(plain(place.host)?),
            Some('n') => out.push_str(plain(place.typed)?),
            Some('r') => out.push_str(user(place.user)?),
            Some('p') => out.push_str(&place.port.to_string()),
            _ => return Err(Unread),
        }
    }
    Ok(out)
}

/// [`plain`], for a user: a Windows account may have spaces, which stay in the word.
fn user(value: &str) -> Result<&str, Unread> {
    match plain(&value.replace(' ', "")) {
        Ok(_) if !value.starts_with(' ') => Ok(value),
        _ => Err(Unread),
    }
}

/// `value`, a host or a user, when it can be nothing else for the program: not an option, and
/// without a character that a shell or a quote gives a meaning to.
fn plain(value: &str) -> Result<&str, Unread> {
    let taken = |c: char| c.is_alphanumeric() || "._-:@\\+".contains(c);
    match !value.is_empty() && !value.starts_with('-') && value.chars().all(taken) {
        true => Ok(value),
        false => Err(Unread),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Place<'_> = Place {
        typed: "bastion-prod",
        host: "bastion.exemple.fr",
        port: 2222,
        user: "alice",
    };

    fn words(line: &str) -> Result<Vec<String>, Unread> {
        read(line, &PLACE).map(|c| [vec![c.program], c.args].concat())
    }

    #[test]
    fn a_program_with_spaces_and_its_place() {
        let line =
            r#""C:\Program Files\Git\mingw64\bin\connect.exe" -H proxy.exemple.lan:3128 %h %p"#;
        let command = read(line, &PLACE).unwrap();
        assert_eq!(command.name(), "connect.exe");
        assert_eq!(
            command.args,
            ["-H", "proxy.exemple.lan:3128", "bastion.exemple.fr", "2222"]
        );
        assert_eq!(format!("{command:?}"), "ProxyCommand(connect.exe)");
    }

    #[test]
    fn words_split_as_on_windows() {
        for (line, expected) in [
            ("nc  -x\ta b", vec!["nc", "-x", "a", "b"]),
            (r#"nc "a b"c """#, vec!["nc", "a bc", ""]),
            (r#"nc "C:\a b\\" d"#, vec!["nc", r"C:\a b\", "d"]),
            (r#"nc \"a\" C:\b\c"#, vec!["nc", r#""a""#, r"C:\b\c"]),
            (r#"nc "a|b>c""#, vec!["nc", "a|b>c"]),
            (
                "nc %r@%n:%p 100%%",
                vec!["nc", "alice@bastion-prod:2222", "100%"],
            ),
        ] {
            let expected: Vec<String> = expected.into_iter().map(Into::into).collect();
            assert_eq!(words(line), Ok(expected), "{line}");
        }
    }

    #[test]
    fn what_needs_a_shell_or_does_not_read_is_refused() {
        for line in [
            "",
            "nc %h %p | tee x",
            "nc %h > x",
            "nc %h & calc",
            "nc ^%h",
            "nc \"%h %p",
            "nc %h %",
            "nc %d",
            "nc %USERNAME%",
            "\"\" %h",
            r"C:\outils\relais.bat %h",
            r"C:\outils\relais.CMD. %h",
            r"C:\outils\relais.bat\. %h",
            r"C:\outils\relais.bat/. %h",
            r"C:\outils\relais.bat\x\.. %h",
            r"C:\outils\relais.bat::$DATA %h",
            r"C:\outils\relais.exe\ %h",
            r"outils\relais.exe %h",
            r"\outils\relais.exe %h",
            r".\relais.exe %h",
            "C:relais.exe %h",
            "%h %p",
        ] {
            assert_eq!(words(line), Err(Unread), "{line}");
        }
    }

    #[test]
    fn a_host_or_a_user_adds_nothing_to_the_command() {
        for bad in [
            "-oProxyCommand=calc",
            "a b",
            "a;b",
            "$(calc)",
            "a\"b",
            "a`b",
            "a|b",
            "",
        ] {
            let host = Place { host: bad, ..PLACE };
            assert_eq!(read("nc %h", &host), Err(Unread), "{bad}");
            let user = Place { user: bad, ..PLACE };
            if bad != "a b" {
                assert_eq!(read("nc -l %r", &user), Err(Unread), "{bad}");
            }
            // (not asked for, it is not in the command)
            assert!(read("nc %p", &user).is_ok());
        }
        let ip = Place {
            host: "2001:db8::7",
            user: r"DOMAINE\alice",
            ..PLACE
        };
        assert!(read("nc %r %h", &ip).is_ok());
        // a Windows account's name stays one argument
        let spaced = Place {
            user: "Alice Martin",
            ..PLACE
        };
        assert_eq!(
            read("nc -l %r", &spaced).unwrap().args,
            ["-l", "Alice Martin"]
        );
    }
}
