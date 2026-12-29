//! Ctrl Alt T's terminal (lot 6): which hosts and shells this PC has, and which one opens
//! when the one chosen in Ligne de commande is not there.
//!
//! Windows' console, Windows PowerShell and the command prompt are always there; Windows
//! Terminal, PowerShell 7 and the WSL distributions may not be.

use std::ffi::OsString;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::command::escaped_quotes;
use crate::messages::Alert;
use crate::remote::Hop;
use crate::settings::{Shell, Terminal, TerminalHost};

/// What this PC has, found by `hold-win` (Windows Terminal and PowerShell 7 on the `PATH` or
/// as apps, the WSL distributions in the registry).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    /// Windows Terminal (`wt.exe`).
    pub wt: bool,
    /// PowerShell 7 (`pwsh.exe`).
    pub pwsh: bool,
    /// The WSL distributions, by name, the default first.
    pub distros: Vec<String>,
}

impl Installed {
    /// Whether `host` is there.
    pub fn has_host(&self, host: TerminalHost) -> bool {
        match host {
            TerminalHost::Wt => self.wt,
            TerminalHost::Console => true,
        }
    }

    /// Whether the shell of `terminal` is there (a WSL shell: its distribution, or any
    /// when it names none).
    pub fn has_shell(&self, terminal: &Terminal) -> bool {
        match terminal.shell {
            Shell::Pwsh => self.pwsh,
            Shell::Powershell | Shell::Cmd => true,
            Shell::Wsl => match &terminal.distro {
                Some(d) => self.distros.iter().any(|x| x.eq_ignore_ascii_case(d)),
                None => !self.distros.is_empty(),
            },
        }
    }

    /// The default: Windows Terminal and PowerShell 7 when they are there, else the console
    /// and Windows PowerShell; each part by itself.
    pub fn default_terminal(&self) -> Terminal {
        Terminal {
            host: if self.wt {
                TerminalHost::Wt
            } else {
                TerminalHost::Console
            },
            shell: if self.pwsh {
                Shell::Pwsh
            } else {
                Shell::Powershell
            },
            distro: None,
        }
    }

    /// The names of the parts of `chosen` this PC does not have, as Ligne de commande's
    /// lists show them: the host, then the shell.
    pub fn missing(&self, chosen: &Terminal) -> Vec<String> {
        let mut names = Vec::new();
        if !self.has_host(chosen.host) {
            names.push(host_name(chosen.host).to_string());
        }
        if !self.has_shell(chosen) {
            names.push(shell_name(chosen));
        }
        names
    }

    /// What Ctrl Alt T opens for `chosen`: itself when it is all there, else the default
    /// for each part that is missing. The second is `true` when it is not the one chosen.
    pub fn resolve(&self, chosen: &Terminal) -> (Terminal, bool) {
        let default = self.default_terminal();
        let host_ok = self.has_host(chosen.host);
        let shell_ok = self.has_shell(chosen);
        let opened = Terminal {
            host: if host_ok { chosen.host } else { default.host },
            shell: if shell_ok {
                chosen.shell
            } else {
                default.shell
            },
            distro: if shell_ok {
                chosen.distro.clone()
            } else {
                None
            },
        };
        (opened, !(host_ok && shell_ok))
    }
}

/// A host as Ligne de commande's first list names it.
pub fn host_name(host: TerminalHost) -> &'static str {
    match host {
        TerminalHost::Wt => "Terminal Windows",
        TerminalHost::Console => "Console Windows",
    }
}

/// A shell as Ligne de commande's second list names it (« Ubuntu (WSL) »).
pub fn shell_name(terminal: &Terminal) -> String {
    match terminal.shell {
        Shell::Pwsh => "PowerShell 7".into(),
        Shell::Powershell => "Windows PowerShell".into(),
        Shell::Cmd => "Invite de commandes".into(),
        Shell::Wsl => match &terminal.distro {
            Some(d) => format!("{d} (WSL)"),
            None => "WSL".into(),
        },
    }
}

/// The program that starts first for `terminal`: what the alert names when it does not.
pub fn program(terminal: &Terminal) -> &'static str {
    match (terminal.host, terminal.shell) {
        (TerminalHost::Wt, _) => "wt.exe",
        (TerminalHost::Console, Shell::Pwsh) => "pwsh.exe",
        (TerminalHost::Console, Shell::Powershell) => "powershell.exe",
        (TerminalHost::Console, Shell::Cmd) => "cmd.exe",
        (TerminalHost::Console, Shell::Wsl) => "wsl.exe",
    }
}

/// What starts for a terminal: the program, and its arguments as they are (each to be
/// quoted on the command line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// `wt.exe`, or `conhost.exe` (Windows' console, whatever the default terminal is).
    pub program: &'static str,
    /// The arguments.
    pub args: Vec<OsString>,
}

/// The command that opens `terminal` in the folder `dir`. The program starts in `dir` too.
pub fn command(terminal: &Terminal, dir: &Path) -> Command {
    let mut shell: Vec<OsString> = vec![
        match terminal.shell {
            Shell::Pwsh => "pwsh.exe",
            Shell::Powershell => "powershell.exe",
            Shell::Cmd => "cmd.exe",
            Shell::Wsl => "wsl.exe",
        }
        .into(),
    ];
    if terminal.shell == Shell::Wsl {
        if let Some(distro) = &terminal.distro {
            shell.extend(["-d".into(), distro.into()]);
        }
        shell.extend(["--cd".into(), dir.into()]);
    }
    match terminal.host {
        TerminalHost::Wt => {
            // (Windows Terminal reads a `;` as the start of another command, in any of its
            // arguments: `\;` is one)
            let mut args = vec!["-d".into(), dir.into()];
            args.extend(shell);
            Command {
                program: "wt.exe",
                args: args.iter().map(wt_escaped).collect(),
            }
        }
        TerminalHost::Console => Command {
            program: "conhost.exe",
            args: shell,
        },
    }
}

/// Ctrl Alt T on an SFTP pane (sources distantes, « Le volet »): `ssh` on its server, in its
/// folder. Nothing secret: a password is typed in the terminal, as `ssh` asks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ssh {
    /// The host, or a name of `~/.ssh/config`.
    pub host: String,
    /// The port; 22 is not written.
    pub port: u16,
    /// The user; empty: `ssh`'s own (`~/.ssh/config`, else the Windows one).
    pub user: String,
    /// The key file of a connection that signs in with one.
    pub key: Option<String>,
    /// The folder on the server, from `/`.
    pub dir: String,
    /// The bastion chosen in Hold, which `ssh` is told to go through. A `ProxyJump` of
    /// `~/.ssh/config` is not given: `ssh` follows it by itself.
    pub bastion: Option<Hop>,
}

/// `hop` if [`ssh_command`] can give `ssh` its key. `ssh` looks for the file of `-i` under the
/// name as written, then expands `%` and `${…}` in it, so no escaping gives such a file back;
/// a quote, a control character or a last `\` would leave the quotes the path goes between.
///
/// # Errors
///
/// The alert line: the terminal cannot use that key.
pub fn writable(hop: Hop) -> Result<Hop, Alert> {
    let unreadable = |key: &str| {
        key.contains(|c: char| c == '%' || c == '"' || c.is_control())
            || key.contains("${")
            || key.ends_with('\\')
    };
    match hop.own_key() {
        Some(key) if unreadable(key) => Err(crate::messages::terminal_bastion_key(&hop.name)),
        _ => Ok(hop),
    }
}

/// `ssh`'s options to go through `hop`. `-J` takes no key: with one, a `ProxyCommand`, in one
/// argument, where `ssh` reads `%` ([`writable`] refuses it in the key; a host or a user has
/// none). A port of 22 is written in neither: `~/.ssh/config` may give another to its host.
fn through(hop: &Hop) -> [String; 2] {
    let Some(key) = hop.own_key() else {
        let jump = crate::remote::bastion::address(&hop.user, &hop.host, hop.port);
        return ["-J".into(), jump];
    };
    let user = match hop.user.is_empty() {
        true => String::new(),
        false => format!(" -l {}", hop.user),
    };
    let port = match hop.port {
        22 => String::new(),
        port => format!(" -p {port}"),
    };
    let command = format!(
        "ProxyCommand=ssh.exe -i \"{key}\"{user}{port} -W [%h]:%p -- {}",
        hop.host,
    );
    ["-o".into(), command]
}

/// The command that opens a terminal of `host` with `ssh` on `ssh`'s server, a shell started
/// in its folder; the program starts in the local folder `dir` (none: Windows' own).
pub fn ssh_command(host: TerminalHost, ssh: &Ssh, dir: &Path) -> Command {
    let mut line: Vec<OsString> = vec!["ssh.exe".into(), "-t".into()];
    if ssh.port != 22 {
        line.extend(["-p".into(), ssh.port.to_string().into()]);
    }
    if let Some(key) = &ssh.key {
        line.extend(["-i".into(), key.into()]);
    }
    if !ssh.user.is_empty() {
        line.extend(["-l".into(), ssh.user.as_str().into()]);
    }
    if let Some(hop) = &ssh.bastion {
        line.extend(through(hop).map(OsString::from));
    }
    line.extend([
        "--".into(),
        ssh.host.as_str().into(),
        format!("cd {} && exec $SHELL -l", remote_folder(&ssh.dir)).into(),
    ]);
    match host {
        TerminalHost::Wt => {
            let mut args: Vec<OsString> = Vec::new();
            if !dir.as_os_str().is_empty() {
                args.extend(["-d".into(), dir.into()]);
            }
            args.extend(line.iter().map(wt_quoted));
            Command {
                program: "wt.exe",
                args: args.iter().map(wt_escaped).collect(),
            }
        }
        TerminalHost::Console => Command {
            program: "conhost.exe",
            args: line,
        },
    }
}

/// The folder `dir` as the server's shell reads it: between single quotes (each of its own
/// written `'\''`), but for a home folder `/~` (the account's, which a chrooted server calls
/// `/` and others resolve), which is `~` outside the quotes so that the shell gives it.
fn remote_folder(dir: &str) -> String {
    let quoted = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    match dir.strip_prefix("/~") {
        Some("" | "/") => "~".to_string(),
        Some(rest) if rest.starts_with('/') => format!("~/{}", quoted(&rest[1..])),
        _ => quoted(dir),
    }
}

/// `arg` of the command Windows Terminal is to run: it puts one with a space between quotes and
/// leaves those it holds as they are, so they are [escaped](escaped_quotes) here.
fn wt_quoted(arg: &OsString) -> OsString {
    let wide: Vec<u16> = arg.to_string_lossy().encode_utf16().collect();
    String::from_utf16_lossy(&escaped_quotes(&wide)).into()
}

/// `arg` with each `;` written `\;`, as Windows Terminal reads it.
fn wt_escaped(arg: &OsString) -> OsString {
    let mut out = OsString::new();
    for (i, part) in arg.to_string_lossy().split(';').enumerate() {
        if i > 0 {
            out.push("\\;");
        }
        out.push(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::connection::SftpAuth;

    /// The review of PR 3, point 5: the folder WSL opens in is escaped too.
    #[test]
    fn a_semicolon_is_escaped_in_every_argument_windows_terminal_reads() {
        let dir = Path::new(r"D:\a;b");
        let c = command(&term(TerminalHost::Wt, Shell::Wsl, Some("Ubuntu;x")), dir);
        assert_eq!(
            c.args,
            [
                "-d",
                r"D:\a\;b",
                "wsl.exe",
                "-d",
                r"Ubuntu\;x",
                "--cd",
                r"D:\a\;b"
            ]
        );
        let c = command(&term(TerminalHost::Console, Shell::Wsl, None), dir);
        assert_eq!(
            c.args,
            ["wsl.exe", "--cd", r"D:\a;b"],
            "the console reads it as it is"
        );
    }

    #[test]
    fn a_home_folder_on_a_server_is_the_shell_s_own() {
        // (review-qa's C8: `cd '/~/www'` named a folder that is not there)
        assert_eq!(remote_folder("/~"), "~");
        assert_eq!(remote_folder("/~/"), "~");
        assert_eq!(remote_folder("/~/www"), "~/'www'");
        assert_eq!(remote_folder("/~/l'été"), r"~/'l'\''été'");
        assert_eq!(remote_folder("/var/www"), "'/var/www'");
        assert_eq!(remote_folder("/~x"), "'/~x'");
        // (never what the shell would run: `$(…)` stays inside the quotes)
        assert_eq!(remote_folder("/~/$(rm)"), "~/'$(rm)'");
    }

    #[test]
    fn ctrl_alt_t_on_a_server_is_ssh_in_its_folder() {
        let mut ssh = Ssh {
            host: "vps-prod.exemple.fr".into(),
            port: 22,
            user: "deploy".into(),
            key: None,
            dir: "/var/www/l'été".into(),
            bastion: None,
        };
        let c = ssh_command(TerminalHost::Wt, &ssh, Path::new(r"D:\Projets"));
        assert_eq!(c.program, "wt.exe");
        assert_eq!(
            c.args,
            [
                "-d",
                r"D:\Projets",
                "ssh.exe",
                "-t",
                "-l",
                "deploy",
                "--",
                "vps-prod.exemple.fr",
                r"cd '/var/www/l'\''été' && exec $SHELL -l"
            ]
        );
        ssh.port = 2222;
        ssh.user.clear();
        ssh.key = Some(r"C:\Users\moi\.ssh\id_ed25519".into());
        ssh.dir = "/srv/a;b".into();
        let c = ssh_command(TerminalHost::Console, &ssh, Path::new(""));
        assert_eq!(c.program, "conhost.exe");
        assert_eq!(
            c.args,
            [
                "ssh.exe",
                "-t",
                "-p",
                "2222",
                "-i",
                r"C:\Users\moi\.ssh\id_ed25519",
                "--",
                "vps-prod.exemple.fr",
                "cd '/srv/a;b' && exec $SHELL -l"
            ]
        );
        // (Windows Terminal: its `;` escaped, no `-d` without a local folder)
        let c = ssh_command(TerminalHost::Wt, &ssh, Path::new(""));
        assert_eq!(c.args[0], "ssh.exe");
        assert_eq!(c.args.last().unwrap(), r"cd '/srv/a\;b' && exec $SHELL -l");
    }

    fn hop(user: &str, host: &str, port: u16, auth: SftpAuth, key: &str) -> Hop {
        Hop {
            id: None,
            name: "Bastion prod".into(),
            host: host.into(),
            port,
            user: user.into(),
            auth,
            key: key.into(),
            remember: false,
        }
    }

    /// What `ssh_command` adds for `bastion`, between `-t` and `--`.
    fn through(host: TerminalHost, bastion: Hop) -> Vec<OsString> {
        let ssh = Ssh {
            host: "srv-interne.exemple.lan".into(),
            port: 22,
            user: String::new(),
            key: None,
            dir: "/srv".into(),
            bastion: Some(bastion),
        };
        let c = ssh_command(host, &ssh, Path::new(""));
        let at = c.args.iter().position(|a| a == "-t").unwrap();
        let end = c.args.iter().position(|a| a == "--").unwrap();
        c.args[at + 1..end].to_vec()
    }

    #[test]
    fn a_bastion_with_the_agent_or_a_password_is_a_jump() {
        for auth in [SftpAuth::Agent, SftpAuth::Password] {
            let jump = |user, host, port| {
                // (a key path left from another way of signing in is not used)
                through(TerminalHost::Console, hop(user, host, port, auth, "~/old"))
            };
            assert_eq!(
                jump("alice", "bastion.exemple.fr", 22),
                ["-J", "alice@bastion.exemple.fr"]
            );
            assert_eq!(
                jump("alice", "bastion.exemple.fr", 2222),
                ["-J", "alice@bastion.exemple.fr:2222"]
            );
            assert_eq!(
                jump("alice", "2001:db8::1", 2222),
                ["-J", "alice@[2001:db8::1]:2222"]
            );
            assert_eq!(
                jump("", "bastion.exemple.fr", 22),
                ["-J", "bastion.exemple.fr"]
            );
        }
        // « Clé » without a path: no key
        let keyless = hop("alice", "bastion.exemple.fr", 22, SftpAuth::Key, "");
        assert_eq!(
            through(TerminalHost::Console, keyless),
            ["-J", "alice@bastion.exemple.fr"]
        );
    }

    #[test]
    fn a_bastion_with_a_key_is_a_proxy_command_in_one_argument() {
        let keyed = |user, key| hop(user, "bastion.exemple.fr", 22, SftpAuth::Key, key);
        assert_eq!(
            through(
                TerminalHost::Console,
                keyed("alice", r"C:\Users\moi\.ssh\id bastion")
            ),
            [
                "-o",
                r#"ProxyCommand=ssh.exe -i "C:\Users\moi\.ssh\id bastion" -l alice -W [%h]:%p -- bastion.exemple.fr"#
            ]
        );
        // `~` stays, no user: no `-l`; a `$` without `{` is itself
        assert_eq!(
            through(TerminalHost::Console, keyed("", "~/.ssh/id_$bastion")),
            [
                "-o",
                r#"ProxyCommand=ssh.exe -i "~/.ssh/id_$bastion" -W [%h]:%p -- bastion.exemple.fr"#
            ]
        );
    }

    /// `-p` would win over the `Port` that `~/.ssh/config` gives a bastion saved by its alias:
    /// 22 is not written, as with `-J`.
    #[test]
    fn a_bastion_s_port_is_told_only_when_it_is_not_22() {
        let keyed = |user, host, port| {
            let hop = hop(user, host, port, SftpAuth::Key, "~/.ssh/id_bastion");
            through(TerminalHost::Console, hop)
        };
        assert_eq!(
            keyed("", "rebond", 22),
            [
                "-o",
                r#"ProxyCommand=ssh.exe -i "~/.ssh/id_bastion" -W [%h]:%p -- rebond"#
            ]
        );
        assert_eq!(
            keyed("alice", "2001:db8::1", 2222),
            [
                "-o",
                r#"ProxyCommand=ssh.exe -i "~/.ssh/id_bastion" -l alice -p 2222 -W [%h]:%p -- 2001:db8::1"#
            ]
        );
    }

    /// Windows Terminal puts an argument with a space between quotes, the quotes it holds left
    /// as they are: they are written `\"` for the program that reads them.
    #[test]
    fn windows_terminal_gets_each_quote_and_semicolon_escaped() {
        let keyed = hop(
            "alice",
            "bastion.exemple.fr",
            22,
            SftpAuth::Key,
            r"C:\a;b\id bastion",
        );
        assert_eq!(
            through(TerminalHost::Wt, keyed),
            [
                "-o",
                r#"ProxyCommand=ssh.exe -i \"C:\a\;b\id bastion\" -l alice -W [%h]:%p -- bastion.exemple.fr"#
            ]
        );
    }

    /// Without a bastion too: a server's folder may hold a quote, which would end Windows
    /// Terminal's own quotes.
    #[test]
    fn a_quote_in_a_server_s_folder_reaches_ssh() {
        let ssh = Ssh {
            host: "vps-prod.exemple.fr".into(),
            port: 22,
            user: String::new(),
            key: None,
            dir: r#"/srv/a\"b"#.into(),
            bastion: None,
        };
        let last = |host| ssh_command(host, &ssh, Path::new("")).args.pop().unwrap();
        assert_eq!(
            last(TerminalHost::Wt),
            r#"cd '/srv/a\\\"b' && exec $SHELL -l"#
        );
        assert_eq!(
            last(TerminalHost::Console),
            r#"cd '/srv/a\"b' && exec $SHELL -l"#,
            "the console is given it as it is"
        );
    }

    /// `ssh` reads `-i`'s path as the file's name, then expands `%` and `${…}` in it: no way
    /// of writing them gives the file back.
    #[test]
    fn a_bastion_key_ssh_cannot_be_told_is_said_so() {
        for key in [
            "~/100%h",
            "~/100%%",
            "~/${HOME}/id",
            "C:\\a\"b",
            "C:\\a\nb",
            "C:\\a\u{7f}",
            "C:\\clés\\",
        ] {
            let keyed = hop("alice", "bastion.exemple.fr", 22, SftpAuth::Key, key);
            assert_eq!(
                writable(keyed).map_err(|a| a.text()),
                Err(
                    "Le terminal ne peut pas utiliser la clé du bastion Bastion prod : son \
                     chemin contient un caractère que ssh ne lit pas."
                        .into()
                ),
                "{key:?}"
            );
        }
        // without « Clé », the path is not written
        let agent = hop("alice", "bastion.exemple.fr", 22, SftpAuth::Agent, "100%");
        assert_eq!(writable(agent.clone()), Ok(agent));
    }

    #[test]
    fn each_terminal_has_its_command() {
        let dir = Path::new(r"D:\Mes projets");
        let c = command(&term(TerminalHost::Wt, Shell::Pwsh, None), dir);
        assert_eq!(c.program, "wt.exe");
        assert_eq!(c.args, ["-d", r"D:\Mes projets", "pwsh.exe"]);
        let c = command(&term(TerminalHost::Console, Shell::Cmd, None), dir);
        assert_eq!(c.program, "conhost.exe");
        assert_eq!(c.args, ["cmd.exe"]);
        let c = command(
            &term(TerminalHost::Console, Shell::Wsl, Some("Ubuntu")),
            dir,
        );
        assert_eq!(
            c.args,
            ["wsl.exe", "-d", "Ubuntu", "--cd", r"D:\Mes projets"]
        );
        let c = command(
            &term(TerminalHost::Wt, Shell::Powershell, None),
            Path::new(r"D:\a;b"),
        );
        assert_eq!(c.args, ["-d", r"D:\a\;b", "powershell.exe"]);
    }

    fn term(host: TerminalHost, shell: Shell, distro: Option<&str>) -> Terminal {
        Terminal {
            host,
            shell,
            distro: distro.map(Into::into),
        }
    }

    #[test]
    fn the_default_is_windows_terminal_and_powershell_7_when_there() {
        let all = Installed {
            wt: true,
            pwsh: true,
            distros: vec![],
        };
        assert_eq!(
            all.default_terminal(),
            term(TerminalHost::Wt, Shell::Pwsh, None)
        );
        assert_eq!(
            Installed::default().default_terminal(),
            term(TerminalHost::Console, Shell::Powershell, None)
        );
    }

    #[test]
    fn the_terminal_chosen_opens_when_it_is_there() {
        let pc = Installed {
            wt: true,
            pwsh: false,
            distros: vec!["Ubuntu".into()],
        };
        let chosen = term(TerminalHost::Wt, Shell::Wsl, Some("ubuntu"));
        assert_eq!(pc.resolve(&chosen), (chosen.clone(), false));
        let cmd = term(TerminalHost::Console, Shell::Cmd, None);
        assert_eq!(pc.resolve(&cmd), (cmd.clone(), false));
    }

    #[test]
    fn what_is_missing_is_named_as_the_lists_name_it() {
        let pc = Installed {
            wt: false,
            pwsh: false,
            distros: vec![],
        };
        assert_eq!(
            pc.missing(&term(TerminalHost::Wt, Shell::Pwsh, None)),
            ["Terminal Windows", "PowerShell 7"]
        );
        assert_eq!(
            pc.missing(&term(TerminalHost::Console, Shell::Wsl, Some("Debian"))),
            ["Debian (WSL)"]
        );
        assert!(
            pc.missing(&term(TerminalHost::Console, Shell::Cmd, None))
                .is_empty()
        );
    }

    #[test]
    fn a_missing_part_opens_the_default_that_is_there() {
        let pc = Installed {
            wt: false,
            pwsh: true,
            distros: vec![],
        };
        // (decision 3's example: no Windows Terminal, PowerShell 7 in the console)
        assert_eq!(
            pc.resolve(&term(TerminalHost::Wt, Shell::Pwsh, None)),
            (term(TerminalHost::Console, Shell::Pwsh, None), true)
        );
        assert_eq!(
            pc.resolve(&term(TerminalHost::Console, Shell::Wsl, Some("Debian"))),
            (term(TerminalHost::Console, Shell::Pwsh, None), true)
        );
    }
}
