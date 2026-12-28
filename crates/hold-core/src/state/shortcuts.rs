//! The toolbar's shortcuts in the state: what each button does here or why it cannot, a program
//! run, the list changed, and the window that adds one ([`crate::shortcuts`]).

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::palette::listed;
use super::{CommandJob, CommandKind, Core, Effects};
use crate::icons::own_key;
use crate::keymap::Action;
use crate::path;
use crate::remote::RemoteLocation;
use crate::shortcuts::{
    self, Give, Here, Program, Shortcut, ShortcutEdit, Word, is_launchable, program_file, why,
};

/// The toolbar as the view draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutsView {
    /// The bar is shown (`shortcutBar`).
    pub shown: bool,
    /// Its buttons say their names (`shortcutNames`).
    pub names: bool,
    /// Which list this is: an intent that names another one does nothing.
    pub rev: u32,
    /// The buttons, left to right.
    pub items: Vec<ShortcutView>,
    /// The window open over the panes, if any.
    pub window: Option<ShortcutWindow>,
}

/// What an entry of the toolbar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutKind {
    /// A function of Hold.
    Function,
    /// A program.
    Program,
    /// A line between two groups.
    Separator,
}

/// A button of the toolbar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    /// Its place in the written list, which intents name.
    pub at: usize,
    /// What it is.
    pub kind: ShortcutKind,
    /// Its name; empty for a separator.
    pub name: String,
    /// What it will do (« Ouvre le dossier du volet actif »).
    pub does: String,
    /// Why it can do nothing here; empty when it can.
    pub off: String,
    /// The function it runs, which the view runs as its key would.
    pub action: Option<Action>,
    /// The program is no longer there.
    pub missing: bool,
    /// The key of the program's icon; `None` until it is known.
    pub icon: Option<String>,
}

/// The window open over the panes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ShortcutWindow {
    /// « Ajouter un raccourci », « Modifier le raccourci ».
    Form {
        /// Its number.
        id: u64,
        /// The program changed; `None` for a new shortcut.
        at: Option<usize>,
        /// Where a new one goes; `None`: at the end.
        before: Option<usize>,
        /// The program to start from, when it opened on one.
        program: Option<Program>,
        /// Every function, for a new shortcut.
        functions: Vec<ShortcutFunction>,
    },
    /// « … est introuvable ».
    Missing {
        /// Its number.
        id: u64,
        /// The program's place.
        at: usize,
        /// Its name.
        name: String,
        /// Its path, as written.
        program: String,
    },
}

/// A function the window offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutFunction {
    /// What it runs.
    pub action: Action,
    /// Its name.
    pub label: String,
    /// Its category's title.
    pub category: String,
    /// It is on the bar already.
    pub there: bool,
}

/// What the window says of the program being written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutPreview {
    /// The command as it would run now; empty when it cannot.
    pub command: String,
    /// Why it cannot run now; empty when it can.
    pub off: String,
    /// It can be kept: a program by its full path.
    pub valid: bool,
}

/// Which programs to look for, off the window's thread and the state's lock; the answer comes
/// back through [`Core::on_shortcut_check`] with `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutCheckJob {
    /// Given back with the answer.
    pub check: u64,
    /// The programs' files.
    pub files: Vec<PathBuf>,
}

/// The window open, as the state keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Open {
    Form {
        at: Option<usize>,
        before: Option<usize>,
        program: Option<Program>,
    },
    Missing {
        at: usize,
    },
}

/// The toolbar's part of the state.
#[derive(Debug, Default)]
pub(crate) struct Toolbar {
    /// The settings' `shortcuts`, as written.
    pub(crate) written: serde_json::Value,
    /// `shortcutBar`.
    pub(crate) shown: bool,
    /// `shortcutNames`.
    pub(crate) names: bool,
    /// The entries read, with their places.
    items: Vec<(usize, Shortcut)>,
    rev: u32,
    open: Option<(u64, Open)>,
    check: u64,
    /// The programs looked for: the key of their icon, or `None` when they are not there.
    files: HashMap<PathBuf, Option<String>>,
}

impl Toolbar {
    pub(super) fn new(written: serde_json::Value, shown: bool, names: bool) -> Self {
        let mut bar = Self {
            shown,
            names,
            ..Self::default()
        };
        bar.set(written);
        bar
    }

    /// Another list: the intents and the window of the one before are of no use any more.
    fn set(&mut self, written: serde_json::Value) {
        self.items = shortcuts::read(&written).0;
        self.written = written;
        self.rev = self.rev.wrapping_add(1);
        self.open = None;
    }

    fn at(&self, at: usize) -> Option<&Shortcut> {
        self.items.iter().find(|(i, _)| *i == at).map(|(_, s)| s)
    }

    fn program(&self, at: usize) -> Option<&Program> {
        match self.at(at)? {
            Shortcut::Program(p) => Some(p),
            _ => None,
        }
    }
}

/// What a program does, for its tooltip.
fn does(give: Give, marked: u64) -> String {
    match give {
        Give::None => "Programme, ouvert seul".into(),
        Give::Folder => "Ouvre le dossier du volet actif".into(),
        Give::Marked if marked > 1 => {
            format!(
                "Ouvre les {} éléments marqués",
                crate::messages::count_fr(marked)
            )
        }
        Give::Marked if marked == 1 => "Ouvre l’élément marqué".into(),
        Give::Marked => "Ouvre l’élément sous le curseur".into(),
        Give::Both => "Ouvre les dossiers des deux volets".into(),
        Give::Own => "Programme, avec votre ligne".into(),
    }
}

impl Core {
    /// The programs to look for ([`Effects::shortcut_check`]), if there are some.
    pub(super) fn check_shortcuts(&mut self, fx: &mut Effects) {
        let mut files: Vec<PathBuf> = (self.toolbar.items.iter())
            .filter_map(|(_, s)| match s {
                Shortcut::Program(p) => self.shortcut_file(p),
                _ => None,
            })
            .collect();
        files.sort();
        files.dedup();
        if files.is_empty() {
            return;
        }
        self.toolbar.check += 1;
        fx.shortcut_check = Some(ShortcutCheckJob {
            check: self.toolbar.check,
            files,
        });
    }

    /// What a check found: each program's size and last write, `None` when it is not there. A
    /// late answer (another check asked since) is dropped.
    pub fn on_shortcut_check(&mut self, check: u64, found: Vec<(PathBuf, Option<(u64, i64)>)>) {
        if self.toolbar.check != check {
            return;
        }
        self.toolbar.files = found
            .into_iter()
            .map(|(file, of)| {
                let key = of.map(|(size, at)| own_key(&file, size, at).to_string());
                (file, key)
            })
            .collect();
        // (« … est introuvable » asks nothing once the program is back)
        if let Some((_, Open::Missing { at })) = self.toolbar.open
            && (self.toolbar.program(at)).is_none_or(|p| !self.shortcut_missing(p))
        {
            self.toolbar.open = None;
        }
    }

    /// The icons the bar shows and their files, for the icon service.
    pub fn shortcut_icons(&self) -> Vec<(String, PathBuf)> {
        (self.toolbar.files.iter())
            .filter_map(|(file, key)| Some((key.clone()?, file.clone())))
            .collect()
    }

    /// Another list.
    pub(super) fn set_shortcuts(&mut self, written: serde_json::Value, fx: &mut Effects) {
        self.toolbar.set(written);
        self.check_shortcuts(fx);
    }

    fn shortcut_file(&self, p: &Program) -> Option<PathBuf> {
        program_file(&self.env.vars.expand(&p.program))
    }

    fn shortcut_missing(&self, p: &Program) -> bool {
        self.shortcut_file(p)
            .is_some_and(|f| matches!(self.toolbar.files.get(&f), Some(None)))
    }

    /// Tab `t`'s folder as a program of this PC reads it.
    fn folder_given(&self, p: usize, t: usize) -> Result<PathBuf, &'static str> {
        let tab = self.tab(p, t);
        if RemoteLocation::from_path(tab.path()).is_some() || self.on_server(p, t) {
            return Err(why::ON_SERVER);
        }
        if tab.inside() {
            return Err(why::IN_ARCHIVE);
        }
        Ok(tab
            .results_disk_folder()
            .unwrap_or_else(|| tab.path().to_path_buf()))
    }

    /// The other pane's folder.
    fn other_given(&self) -> Result<PathBuf, &'static str> {
        if self.shown() < 2 {
            return Err(why::ONE_PANE);
        }
        let other = 1 - self.active_pane;
        self.folder_given(other, self.panes[other].active)
            .map_err(|_| why::OTHER_PANE)
    }

    /// What a program may be given now.
    fn shortcut_here(&self) -> Here {
        let (p, t) = self.active();
        let folder = self.folder_given(p, t);
        let tab = self.tab(p, t);
        let refused = folder.as_ref().err().copied();
        let refused = refused.or_else(|| self.in_archive(p, t).then_some(why::IN_ARCHIVE));
        let (marked, cursor) = match refused {
            Some(e) => (Err(e), Err(e)),
            None => {
                let marked: Vec<PathBuf> =
                    (self.selection(p, t).into_iter().map(|s| s.path)).collect();
                let cursor = (tab.list.entry_at(tab.cursor.row, tab.up()))
                    .map(|e| path::join(tab.path(), &e.name));
                (
                    (!marked.is_empty()).then_some(marked).ok_or(why::NO_ENTRY),
                    cursor.ok_or(why::NO_ENTRY),
                )
            }
        };
        Here {
            folder,
            other: self.other_given(),
            marked,
            cursor,
        }
    }

    /// Why a program can do nothing here, without looking at each entry marked: a button is
    /// drawn with every snapshot. Running it says the rest.
    fn program_off(&self, program: &Program, marked: u64) -> Option<&'static str> {
        if self.shortcut_file(program).is_none() {
            return Some(why::NOT_FULL);
        }
        if self.shortcut_missing(program) {
            return Some(why::MISSING);
        }
        let (p, t) = self.active();
        let tab = self.tab(p, t);
        let entry = || match self.folder_given(p, t) {
            Err(e) => Some(e),
            Ok(_) => {
                let none = marked == 0 && tab.list.entry_at(tab.cursor.row, tab.up()).is_none();
                none.then_some(why::NO_ENTRY)
            }
        };
        (shortcuts::words(program).into_iter()).find_map(|w| match w {
            Word::Folder => self.folder_given(p, t).err(),
            Word::Other => self.other_given().err(),
            Word::Marked | Word::Cursor => entry(),
        })
    }

    /// The program's file and its arguments as they would be now, or why not.
    fn shortcut_command(&self, program: &Program) -> Result<(PathBuf, String), &'static str> {
        let file = self.shortcut_file(program).ok_or(why::NOT_FULL)?;
        // (the rule on `%` is about the file run: a variable of the path may hide what it is)
        let run = Program {
            program: file.to_string_lossy().into_owned(),
            ..program.clone()
        };
        let vars = &self.env.vars;
        let args = shortcuts::arguments(&run, &self.shortcut_here(), &|t| vars.expand(t))?;
        Ok((file, args))
    }

    /// A click on a program: it is launched, as Windows' Run box would, never as an
    /// administrator. One that is not there opens « … est introuvable »; the alert line says why
    /// another does nothing. A function is the view's to run.
    pub fn shortcut_run(&mut self, rev: u32, at: usize) -> Effects {
        let mut fx = Effects::default();
        if rev != self.toolbar.rev || self.dialog_view().is_some() {
            return fx;
        }
        let Some(program) = self.toolbar.program(at).cloned() else {
            return fx;
        };
        self.palette = false;
        self.begin();
        // (it may have come back, or gone, since)
        self.check_shortcuts(&mut fx);
        if self.shortcut_missing(&program) {
            self.open_shortcut(Open::Missing { at });
            return fx;
        }
        let (p, t) = self.active();
        let (file, args) = match self.shortcut_command(&program) {
            Ok(command) => command,
            Err(reason) => {
                self.say(p, t, &format!("{} : {reason}", program.name));
                return fx;
            }
        };
        // (alone, it starts in its own folder: in the open one, it would keep it from being
        // renamed, and a library lying there could be taken for its own)
        let own = path::parent(&file).unwrap_or_else(|| self.disk_folder(p, t));
        let dir = match program.give {
            Give::None => own,
            _ => self.folder_given(p, t).unwrap_or(own),
        };
        fx.commands.push(CommandJob {
            tab: self.tab(p, t).id,
            dir,
            kind: CommandKind::Launch {
                program: file.to_string_lossy().into_owned(),
                args,
            },
        });
        fx
    }

    /// « Ajouter un raccourci… » (`at` is `None`), on the program at `file` when one was dropped
    /// or right-clicked, before the entry `before`; or « Modifier… » the program `at`.
    pub fn shortcut_form(
        &mut self,
        rev: u32,
        at: Option<usize>,
        before: Option<usize>,
        file: Option<String>,
    ) -> Effects {
        if rev != self.toolbar.rev {
            return Effects::default();
        }
        let program = match (at, file) {
            (Some(at), _) => match self.toolbar.program(at) {
                Some(p) => Some(p.clone()),
                None => return Effects::default(),
            },
            (None, file) => file.map(|file| Program {
                name: program_name(&file),
                program: file,
                give: Give::Marked,
                line: String::new(),
            }),
        };
        self.open_shortcut(Open::Form {
            at,
            before,
            program,
        });
        Effects::default()
    }

    /// « Ajouter aux raccourcis… » on the program at `file`.
    pub(super) fn shortcut_add(&mut self, file: String) -> Effects {
        self.shortcut_form(self.toolbar.rev, None, None, Some(file))
    }

    /// Opens a window of the shortcuts, unless another waits for an answer.
    fn open_shortcut(&mut self, open: Open) {
        let busy = self.advanced.is_some()
            || self.multi_rename.is_some()
            || self.compare.is_some()
            || self.compare_files.is_some()
            || self.link.is_some();
        if busy || self.dialog_view().is_some() || self.viewing() {
            return;
        }
        self.palette = false;
        let id = self.next_window();
        self.toolbar.open = Some((id, open));
    }

    /// Whether a window of the shortcuts is open: the panes' keys are then not theirs.
    pub(super) fn shortcut_open(&self) -> bool {
        self.toolbar.open.is_some()
    }

    /// « Annuler », Échap.
    pub fn shortcut_close(&mut self) -> Effects {
        self.toolbar.open = None;
        Effects::default()
    }

    /// The list changed from the bar or its window, which closes. A program without a name, or
    /// not by its full path, is not kept.
    pub fn shortcut_edit(&mut self, rev: u32, edit: ShortcutEdit) -> Effects {
        let mut fx = Effects::default();
        if rev != self.toolbar.rev {
            return fx;
        }
        let kept = match &edit {
            ShortcutEdit::Add { shortcut, .. } => match shortcut {
                Shortcut::Program(p) => self.shortcut_valid(p).is_ok(),
                Shortcut::Function { function } => listed().any(|(a, ..)| a == *function),
                Shortcut::Separator { .. } => true,
            },
            ShortcutEdit::Set { at, program } => {
                self.toolbar.program(*at).is_some() && self.shortcut_valid(program).is_ok()
            }
            _ => true,
        };
        let mut written = self.toolbar.written.clone();
        if !(written.is_array() || written.is_null()) {
            self.toolbar.open = None;
            let (p, t) = self.active();
            self.say(p, t, why::NOT_A_LIST);
            return fx;
        }
        if kept && shortcuts::edit(&mut written, edit) {
            self.set_shortcuts(written, &mut fx);
        } else if kept {
            self.toolbar.open = None;
        }
        fx
    }

    /// « Icônes et noms » or « Icônes seules ».
    pub fn shortcut_names(&mut self, on: bool) -> Effects {
        self.toolbar.names = on;
        Effects::default()
    }

    fn shortcut_valid(&self, p: &Program) -> Result<(), &'static str> {
        let file = self.shortcut_file(p).ok_or(why::NOT_FULL)?;
        match path::file_name(&file) {
            Some(name) if is_launchable(name) => Ok(()),
            _ => Err(why::NOT_PROGRAM),
        }
    }

    /// The command of the program being written, « avec ce qui est affiché maintenant ».
    pub fn shortcut_preview(&self, program: &Program) -> ShortcutPreview {
        /// As much as the window shows of a long command.
        const SHOWN: usize = 1_000;
        if let Err(off) = self.shortcut_valid(program) {
            return ShortcutPreview {
                command: String::new(),
                off: off.into(),
                valid: false,
            };
        }
        let (command, off) = match self.shortcut_command(program) {
            Ok((file, args)) => {
                let line = format!("\"{}\" {args}", file.to_string_lossy());
                let mut line = line.trim_end().to_string();
                if let Some((cut, _)) = line.char_indices().nth(SHOWN) {
                    line.truncate(cut);
                    line.push('…');
                }
                (line, String::new())
            }
            Err(off) => (String::new(), off.to_string()),
        };
        ShortcutPreview {
            command,
            off,
            valid: true,
        }
    }

    /// The toolbar, for the snapshot.
    pub(crate) fn shortcuts_view(&self) -> ShortcutsView {
        let bar = &self.toolbar;
        ShortcutsView {
            shown: bar.shown,
            names: bar.names,
            rev: bar.rev,
            items: match bar.shown {
                true => self.shortcut_views(|_| true),
                false => Vec::new(),
            },
            window: self.shortcut_window(),
        }
    }

    /// The programs of the bar, which the palette finds too.
    pub(super) fn shortcut_programs(&self) -> Vec<ShortcutView> {
        self.shortcut_views(|s| matches!(s, Shortcut::Program(_)))
    }

    fn shortcut_views(&self, which: fn(&Shortcut) -> bool) -> Vec<ShortcutView> {
        let (p, t) = self.active();
        let mut items = (self.toolbar.items.iter())
            .filter(|(_, s)| which(s))
            .peekable();
        // (counted once, not by button)
        let marked = match items.peek() {
            Some(_) => self.tab(p, t).marked().0,
            None => 0,
        };
        items
            .filter_map(|(at, s)| self.shortcut_view(*at, s, marked))
            .collect()
    }

    fn shortcut_view(&self, at: usize, shortcut: &Shortcut, marked: u64) -> Option<ShortcutView> {
        let blank = ShortcutView {
            at,
            kind: ShortcutKind::Separator,
            name: String::new(),
            does: String::new(),
            off: String::new(),
            action: None,
            missing: false,
            icon: None,
        };
        Some(match shortcut {
            Shortcut::Separator { .. } => blank,
            Shortcut::Function { function } => {
                // (a function Hold no longer lists stays in the file, without a button)
                let (action, label, category) = listed().find(|(a, ..)| a == function)?;
                ShortcutView {
                    kind: ShortcutKind::Function,
                    name: label.into(),
                    does: "Fonction de Hold".into(),
                    off: (self.palette_off(action, category).unwrap_or_default()).into(),
                    action: Some(action),
                    ..blank
                }
            }
            Shortcut::Program(p) => {
                let file = self.shortcut_file(p);
                ShortcutView {
                    kind: ShortcutKind::Program,
                    name: p.name.clone(),
                    does: does(p.give, marked),
                    off: self.program_off(p, marked).unwrap_or_default().into(),
                    missing: self.shortcut_missing(p),
                    icon: file.and_then(|f| self.toolbar.files.get(&f).cloned().flatten()),
                    ..blank
                }
            }
        })
    }

    fn shortcut_window(&self) -> Option<ShortcutWindow> {
        let (id, open) = self.toolbar.open.as_ref()?;
        Some(match open {
            Open::Form {
                at,
                before,
                program,
            } => ShortcutWindow::Form {
                id: *id,
                at: *at,
                before: *before,
                program: program.clone(),
                functions: match at {
                    Some(_) => Vec::new(),
                    // (these act only in the command line or the Copy window, never from the bar)
                    None => listed()
                        .filter(|(action, ..)| {
                            !matches!(action, Action::Queue | Action::Complete | Action::ClearLine)
                        })
                        .map(|(action, label, category)| {
                            ShortcutFunction {
                            action,
                            label: label.into(),
                            category: category.label().into(),
                            there: self.toolbar.items.iter().any(|(_, s)| {
                                matches!(s, Shortcut::Function { function } if *function == action)
                            }),
                        }
                        })
                        .collect(),
                },
            },
            Open::Missing { at } => {
                let p = self.toolbar.program(*at)?;
                ShortcutWindow::Missing {
                    id: *id,
                    at: *at,
                    name: p.name.clone(),
                    program: p.program.clone(),
                }
            }
        })
    }
}

/// A program's name from its file's: `HxD` for `E:\Outils\HxD.exe`.
fn program_name(file: &str) -> String {
    let name = file.rsplit(['\\', '/']).next().unwrap_or_default();
    name.rsplit_once('.').map_or(name, |(stem, _)| stem).into()
}
