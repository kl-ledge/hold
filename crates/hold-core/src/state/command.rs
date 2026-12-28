//! The command line's intents: a line run, Tab's names, the history, and what the workers
//! say back about a line (a folder found or not, a program that did not launch).

use std::path::{Path, PathBuf};

use super::intents::Step;
use super::{CommandJob, CommandKind, Core, Effects};
use crate::command::{self, Command};
use crate::keymap::Action;
use crate::listing::TabId;
use crate::messages;
use crate::path;
use crate::settings::COMMAND_HISTORY;

impl Core {
    /// Enter in the command line, in the active pane: `cd`, a drive, a folder or a program
    /// (see [`crate::command`]); an empty line opens the entry under the cursor. A line not
    /// empty goes first in the history, unless it is the one there already. Folders are
    /// looked for and programs launched by the workers ([`CommandJob`]): nothing here
    /// touches the disk.
    pub fn run_command(&mut self, text: &str) -> Effects {
        let line = text.trim();
        if line.is_empty() {
            return self.act(Action::Open, 1, 1);
        }
        self.begin();
        if self.command_history.first().map(String::as_str) != Some(line) {
            self.command_history.insert(0, line.to_string());
            self.command_history.truncate(COMMAND_HISTORY);
        }
        let mut fx = Effects::default();
        let (p, t) = self.active();
        let at = self.tab(p, t);
        // (a results tab: where its prompt says)
        let cwd = at
            .results_folder()
            .unwrap_or_else(|| at.path().to_path_buf());
        let tab = at.id;
        let vars = self.env.vars.clone();
        // (a program cannot start inside an archive: it starts beside it; nor in results)
        let dir = at
            .results_disk_folder()
            .unwrap_or_else(|| self.disk_folder(p, t));
        let job = |kind| CommandJob {
            tab,
            dir: dir.clone(),
            kind,
        };
        // a server's folder: only `cd`, inside it; nothing is ever launched on this PC from it
        // (spec, « La ligne de commande ne comprend que cd sur une source distante »)
        if let Some(at) = crate::remote::RemoteLocation::from_path(&cwd) {
            match command::parse(line) {
                Command::Empty | Command::Stay => {}
                Command::Drive(letter) => fx.merge(self.navigate(tab, &format!("{letter}:"))),
                Command::Cd(typed) => {
                    let typed = vars.expand(&typed);
                    let target = match remote_cd(&at.path, &typed) {
                        Some(path) => crate::remote::RemoteLocation { path, ..at }
                            .to_path()
                            .map(|p| p.to_string_lossy().into_owned()),
                        // (an address, a drive or a share: as the path line reads it)
                        None => Some(typed),
                    };
                    if let Some(target) = target {
                        fx.merge(self.navigate(tab, &target));
                    }
                }
                _ => {
                    let name = self
                        .any_connection(at.connection)
                        .map_or_else(|| at.connection.to_string(), |c| c.name.clone());
                    self.say(p, t, &crate::remote::kind::refusal::command_line(&name));
                }
            }
            return fx;
        }
        match command::parse(line) {
            Command::Empty | Command::Stay => {}
            Command::MakeDir(name) => self.make_dir(&name, &mut fx),
            Command::Drive(letter) => fx.merge(self.navigate(tab, &format!("{letter}:"))),
            Command::Cd(typed) => match command::resolve(&cwd, &vars.expand(&typed)) {
                Some(dir) if path::same(&dir, &cwd) => {}
                Some(dir) => fx.commands.push(job(CommandKind::Cd(dir))),
                None => self.tab_mut(p, t).alert = Some(messages::folder_not_found(&typed)),
            },
            Command::Path(typed) => {
                let program = vars.expand(&typed);
                match command::resolve(&cwd, &program) {
                    Some(dir) if path::same(&dir, &cwd) => {}
                    Some(folder) => {
                        fx.commands
                            .push(job(CommandKind::FolderOrLaunch { folder, program }));
                    }
                    None => fx.commands.push(job(CommandKind::Launch {
                        program,
                        args: String::new(),
                    })),
                }
            }
            Command::Launch { program, args } => fx.commands.push(job(CommandKind::Launch {
                program: vars.expand(&program),
                args: vars.expand(&args),
            })),
        }
        fx
    }

    /// Tab in the command line: the lines `text` completes to, with the names of the active
    /// tab's list in its order (see [`crate::command::complete`]).
    pub fn complete(&self, text: &str) -> Vec<String> {
        let (p, t) = self.active();
        let list = &self.tab(p, t).list;
        command::complete(
            text,
            list.order
                .iter()
                .filter_map(|&i| list.entries.get(i as usize))
                .map(|e| &*e.name),
        )
    }

    /// The commands run, the most recent first: the « COMMANDES » list.
    pub fn command_history(&self) -> Vec<String> {
        self.command_history.clone()
    }

    /// The folder of a `cd`, or of a path typed alone, is one: tab `tab` becomes the active
    /// one and goes there (a locked tab opens it in a new tab).
    pub fn on_command_folder(&mut self, tab: TabId, dir: PathBuf) -> Effects {
        let mut fx = Effects::default();
        // a pane hidden since the line ran: the answer is dropped, it never becomes active
        let Some((p, t)) = self.locate(tab).filter(|&(p, _)| p < self.shown()) else {
            return fx;
        };
        self.focus(p, t, &mut fx);
        self.begin();
        if !path::same(&dir, self.tab(p, t).path()) {
            self.go(p, t, Step::To(dir), &mut fx);
        }
        self.follow_preview(&mut fx);
        fx
    }

    /// The folder of a `cd` is not there: « Dossier introuvable : … » in tab `tab`.
    pub fn on_folder_missing(&mut self, tab: TabId, dir: &Path) {
        if let Some((p, t)) = self.locate(tab) {
            self.tab_mut(p, t).alert = Some(messages::folder_not_found(&dir.to_string_lossy()));
        }
    }

    /// Windows did not launch `program`: « Impossible de lancer « … » : » and its message,
    /// in tab `tab`.
    pub fn on_launch_failed(&mut self, tab: TabId, program: &str, message: &str) {
        if let Some((p, t)) = self.locate(tab) {
            self.tab_mut(p, t).alert = Some(messages::launch_failed(program, message));
        }
    }
}

/// The folder `cd typed` goes to from the server's folder `from` (`/var/www`): absolute when it
/// starts with `/`, else relative; `.` and `..` taken, never above the root. `None` when `typed`
/// is not a server's path but an address (`sftp://…`), a drive or a share, which the path line
/// reads.
fn remote_cd(from: &str, typed: &str) -> Option<String> {
    let typed = typed.trim().trim_matches('"');
    if typed.contains("://") || typed.starts_with("\\\\") || typed.as_bytes().get(1) == Some(&b':')
    {
        return None;
    }
    let mut parts: Vec<&str> = if typed.starts_with(['/', '\\']) {
        Vec::new()
    } else {
        from.split('/').filter(|s| !s.is_empty()).collect()
    };
    for part in typed.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    Some(format!("/{}", parts.join("/")))
}
