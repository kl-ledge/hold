//! What the hub needs from the app: snapshots sent to the windows, files opened by the
//! shell or in the editor, the command line's folders and programs, the Settings window and
//! the terminal (lot 6), quitting, and the log.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use hold_core::look::Worn;
use hold_core::messages::OpenFailure;
use hold_core::ops::OpId;
use hold_core::settings::{Terminal, UiScale};
use hold_core::snapshot::Snapshot;
use hold_core::state::{AccountJob, AgentRowState, AgentsView, ConnectError, LetterJob};
use hold_core::terminal::Installed;
use hold_engine::hub::Outside;
use hold_win::open::{OpenError, open_document, open_with_default};
use tauri::{AppHandle, Emitter, Manager, Theme};

use crate::settings_window::SETTINGS;
use crate::window::{self, MAIN, follow_theme};

/// Event carrying a [`Snapshot`], sent to the window after each change.
pub const SNAPSHOT_EVENT: &str = "hold://snapshot";

/// The app, as the hub sees it.
pub struct TauriOut {
    app: AppHandle,
    /// `HOLD_TRACE=1`: the log also goes to this file (a release build has no console).
    log_file: Option<Mutex<File>>,
    /// The theme the windows wear, as last published.
    worn: Mutex<Option<Worn>>,
    /// The scale each window (files, Settings) was zoomed to; `None` while it is not open.
    zoomed: Mutex<[Option<UiScale>; 2]>,
    /// The agents' operations that wait for the person, as last published.
    asking: Mutex<HashSet<OpId>>,
}

/// Whether one of the agents asks the person something it did not in `asking`, which becomes what
/// they ask now.
fn asks_anew(asking: &mut HashSet<OpId>, agents: Option<&AgentsView>) -> bool {
    let ops = agents.iter().flat_map(|v| &v.agents).flat_map(|a| &a.ops);
    let now: HashSet<OpId> = ops
        .filter(|op| matches!(op.state, AgentRowState::Approval | AgentRowState::Asking))
        .map(|op| op.id)
        .collect();
    let anew = !now.is_subset(asking);
    *asking = now;
    anew
}

/// WebView2's zoom factor for « Taille de l'interface »: the whole page, title bar included,
/// on top of Windows' own scale. The views scale nothing themselves.
pub(crate) fn zoom_of(scale: UiScale) -> f64 {
    f64::from(scale.percent()) / 100.0
}

/// The window theme for `worn`: `None` follows Windows.
pub(crate) fn theme_of(worn: Worn) -> Option<Theme> {
    match worn {
        Worn::Auto => None,
        Worn::Light => Some(Theme::Light),
        Worn::Dark => Some(Theme::Dark),
    }
}

impl TauriOut {
    /// The app's side of the hub; with `trace_file`, the log is also appended there.
    pub fn new(app: AppHandle, trace_file: Option<PathBuf>) -> Self {
        let log_file = trace_file.and_then(|path| {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .ok()
                .map(Mutex::new)
        });
        Self {
            app,
            log_file,
            worn: Mutex::new(None),
            zoomed: Mutex::new([None, None]),
            asking: Mutex::default(),
        }
    }

    /// The theme the windows wear now (`None`: Windows').
    fn theme(&self) -> Option<Theme> {
        let worn = *self
            .worn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        worn.and_then(theme_of)
    }

    /// The theme Hold wears changed: the windows' frames and backgrounds follow it.
    /// Taken as worn only once the files window wore it: the first snapshots come before
    /// that window is made, and a theme taken as worn then would never reach its frame.
    fn wear(&self, worn: Worn) {
        let mut last = self
            .worn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *last == Some(worn) {
            return;
        }
        let mut main_wore = false;
        for label in [MAIN, SETTINGS] {
            if let Some(window) = self.app.get_webview_window(label) {
                let _ = window.set_theme(theme_of(worn));
                let now = theme_of(worn)
                    .or_else(|| window.theme().ok())
                    .unwrap_or(Theme::Dark);
                follow_theme(&window, now);
                main_wore |= label == MAIN;
            }
        }
        if main_wore {
            *last = Some(worn);
        }
    }
}

impl TauriOut {
    /// « Taille de l'interface » changed, or a window opened: each open window is zoomed to
    /// it, once. A window closed is zoomed again when it opens.
    fn zoom(&self, scale: UiScale) {
        let mut zoomed = self
            .zoomed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (label, last) in [MAIN, SETTINGS].into_iter().zip(zoomed.iter_mut()) {
            match self.app.get_webview_window(label) {
                None => *last = None,
                Some(_) if *last == Some(scale) => {}
                Some(window) => match window.set_zoom(zoom_of(scale)) {
                    Ok(()) => {
                        *last = Some(scale);
                        let min = match label {
                            MAIN => crate::window::MIN_SIZE,
                            _ => crate::settings_window::MIN_SIZE,
                        };
                        crate::window::follow_scale(&window, min, zoom_of(scale));
                    }
                    Err(e) => self.log(&format!("zoom {label}: {e}")),
                },
            }
        }
    }
}

impl TauriOut {
    /// An agent asks something new: the files window calls the person ([`window::call`]). It never
    /// takes the front itself.
    fn call(&self, agents: Option<&AgentsView>) {
        let mut asking = self
            .asking
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if asks_anew(&mut asking, agents) {
            window::call(&self.app);
        }
    }
}

impl Outside for TauriOut {
    fn publish(&self, snapshot: &Snapshot) {
        self.wear(snapshot.theme.theme);
        self.zoom(snapshot.theme.ui_scale);
        if let Err(e) = self.app.emit(SNAPSHOT_EVENT, snapshot) {
            self.log(&format!("publish: {e}"));
        }
        self.call(snapshot.agents.as_ref());
    }

    fn open_settings(&self) {
        // (the window is made off the hub's thread, and never on the window's)
        let app = self.app.clone();
        let theme = self.theme();
        let _ = std::thread::Builder::new()
            .name("hold-settings-window".into())
            .spawn(move || {
                if let Err(e) = crate::settings_window::open(&app, theme) {
                    eprintln!("settings window: {e}");
                }
            });
    }

    fn agents_changed(&self) {
        crate::agents::changed(&self.app);
    }

    fn terminal(
        &self,
        terminal: &Terminal,
        dir: &Path,
        ssh: Option<&hold_core::terminal::Ssh>,
    ) -> Result<(), String> {
        hold_win::terminal::open(terminal, dir, ssh).map_err(|e| e.message)
    }

    fn terminals(&self) -> Installed {
        hold_win::terminal::installed()
    }

    fn windows_accent(&self) -> Option<(String, String)> {
        hold_win::terminal::windows_accent()
    }

    fn open(&self, path: &Path, from_archive: bool) -> Result<(), OpenFailure> {
        let open = match from_archive {
            true => open_document,
            false => open_with_default,
        };
        open(path).map_err(|e| match e {
            OpenError::Program => OpenFailure::Program,
            OpenError::NoAssociation => OpenFailure::NoAssociation,
            OpenError::Os { code, message } if message.is_empty() => {
                OpenFailure::Os(format!("erreur {code}"))
            }
            OpenError::Os { message, .. } => OpenFailure::Os(message),
        })
    }

    fn is_dir(&self, path: &Path) -> bool {
        hold_win::launch::is_folder(path)
    }

    fn launch(&self, program: &str, args: &str, dir: &Path) -> Result<(), String> {
        let program = hold_win::launch::program_in(program, dir);
        hold_win::launch::launch(&program, args, dir).map_err(|e| e.message)
    }

    fn edit(&self, editor: Option<&str>, file: &Path) -> Result<(), String> {
        hold_win::launch::edit(editor, file).map_err(|e| e.message)
    }

    fn connect(&self, job: &AccountJob) -> Result<bool, ConnectError> {
        hold_win::accounts::connect(
            &job.address,
            &job.server,
            &job.user,
            (!job.stored).then(|| job.password.expose()),
            job.remember,
        )
    }

    fn map_letter(&self, job: &LetterJob) -> Result<(), u32> {
        hold_win::accounts::map_letter(&job.share, job.letter)
    }

    fn disconnect(&self) {
        hold_win::accounts::close_all();
    }

    fn close_server(&self, server: &str) {
        hold_win::accounts::close_server(server);
    }

    fn try_share(
        &self,
        share: &Path,
    ) -> Result<(u64, Option<String>), hold_core::listing::ListError> {
        hold_win::accounts::try_share(share)
    }

    fn quit(&self) {
        // Closing the window saves its place and ends the app, as its close button does.
        match self.app.get_webview_window(MAIN) {
            Some(window) => {
                if let Err(e) = window.close() {
                    self.log(&format!("quit: {e}"));
                    self.app.exit(0);
                }
            }
            None => self.app.exit(0),
        }
    }

    fn install_update(&self) {
        crate::update::install_later(&self.app);
    }

    fn log(&self, line: &str) {
        eprintln!("{line}");
        if let Some(file) = &self.log_file {
            let mut file = file
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The taskbar button flashes once per question.
    #[test]
    fn a_question_calls_once() {
        let settings = hold_core::settings::Settings::default();
        let env = hold_core::state::Env::plain();
        let mut core = hold_core::state::Core::new(settings, r"D:\x".into(), env);
        let mut asking = HashSet::new();
        let mut anew =
            |core: &hold_core::state::Core| asks_anew(&mut asking, core.snapshot().agents.as_ref());
        assert!(!anew(&core));
        let agent = core.agent_joined("claude-code");
        assert!(!anew(&core));
        let first = core.agent_ask_delete(agent, Vec::new());
        assert!(anew(&core));
        assert!(!anew(&core), "the same one");
        // another as one goes: as many as before, and still a new one
        let _ = core.agent_cancel(None, first);
        core.agent_ask_delete(agent, Vec::new());
        assert!(anew(&core));
        assert!(!anew(&core));
    }

    #[test]
    fn each_step_of_the_interface_s_size_is_its_zoom_factor() {
        let zooms: Vec<f64> = UiScale::STEPS
            .into_iter()
            .map(|p| zoom_of(UiScale::new(p).unwrap()))
            .collect();
        assert_eq!(zooms, [1.0, 1.25, 1.5, 1.75, 2.0]);
    }
}
