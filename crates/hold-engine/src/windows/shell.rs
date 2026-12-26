//! Windows' clipboard and right-click menu, on the shell's own threads (`hold_win::sta`): the
//! clipboard's thread for Ctrl C, X, V, the menu thread for the menus and the properties.
//! The services' threads wait for them here; neither the window's thread nor the state's
//! lock ever does.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use hold_core::ctxmenu::{HoldAction, extras_for};
use hold_core::paste::{Clipped, PasteKind};
use hold_core::state::{MenuChoice, MenuJob, MenuTarget, PropertiesJob};
use hold_win::clipboard;
use hold_win::ctxmenu::{self, MenuOutcome, ShellTarget};
use hold_win::ops::fileops::{Transfer, dialog_owner};
use hold_win::sta::{self, HWND};

use crate::clip::ClipSource;
use crate::menu::MenuSource;

/// How long a clipboard job may take on the clipboard's thread before its answer is given
/// up (another program holding the clipboard): the job still ends there.
pub const CLIP_WAIT: Duration = Duration::from_secs(5);

/// How long a menu waits for the menu thread to take it (spec: « Un menu qui n'est pas prêt en
/// 2 s »): a menu thread held by a slow extension is left for a new one after
/// [`sta::MENU_STUCK_AFTER`]; a menu not taken by then is dropped, so that it never opens
/// late, out of place.
pub const MENU_WAIT: Duration = Duration::from_secs(2);

/// Windows' clipboard.
pub struct WinClip;

/// Runs `f` on the clipboard's thread with its window, and waits for its answer at most
/// [`CLIP_WAIT`].
fn on_clipboard<R: Send + 'static>(f: impl FnOnce(HWND) -> R + Send + 'static) -> Option<R> {
    let (tx, rx) = mpsc::sync_channel(1);
    sta::run_clipboard(move |owner| {
        let _ = tx.send(f(owner));
    });
    rx.recv_timeout(CLIP_WAIT).ok()
}

fn answered(r: Option<anyhow::Result<()>>) -> Result<(), String> {
    match r {
        Some(Ok(())) => Ok(()),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("the clipboard did not answer".into()),
    }
}

impl ClipSource for WinClip {
    fn set_files(&self, paths: &[PathBuf], cut: bool) -> Result<(), String> {
        let paths = paths.to_vec();
        let kind = if cut { Transfer::Move } else { Transfer::Copy };
        answered(on_clipboard(move |owner| {
            clipboard::set_files(owner, &paths, kind)
        }))
    }

    fn set_text(&self, text: &str) -> Result<(), String> {
        let text = text.to_string();
        answered(on_clipboard(move |owner| clipboard::set_text(owner, &text)))
    }

    fn files(&self) -> Option<(Vec<(PathBuf, bool)>, bool)> {
        let (paths, kind) = on_clipboard(clipboard::get_files)?.ok()??;
        // (on the clipboard service's thread: a slow drive holds only the paste)
        let items = paths
            .into_iter()
            .map(|p| {
                let dir = std::fs::metadata(&p).is_ok_and(|m| m.is_dir());
                (p, dir)
            })
            .collect();
        Some((items, kind == Transfer::Move))
    }

    fn clear(&self) -> Result<(), String> {
        answered(on_clipboard(clipboard::clear))
    }

    fn content(&self) -> Result<Clipped, String> {
        match on_clipboard(clipboard::get_content) {
            Some(Ok(clipped)) => Ok(clipped),
            Some(Err(e)) => Err(e.to_string()),
            None => Err("the clipboard did not answer".into()),
        }
    }

    fn paste_kind(&self) -> PasteKind {
        clipboard::paste_kind()
    }
}

/// Windows' right-click menu and properties.
pub struct WinMenu;

/// `None` when there is nothing for the shell ([`MenuTarget::Own`]).
fn shell_target(target: &MenuTarget) -> Option<ShellTarget> {
    Some(match target {
        MenuTarget::Items(paths) => ShellTarget::Items(paths.clone()),
        MenuTarget::One(path) => ShellTarget::One(path.clone()),
        MenuTarget::Background(dir) => ShellTarget::Background(dir.clone()),
        MenuTarget::Own => return None,
    })
}

/// What a menu's outcome is for the state.
fn choice_of(outcome: MenuOutcome) -> MenuChoice {
    match outcome {
        MenuOutcome::Custom(id) => {
            HoldAction::from_id(id).map_or(MenuChoice::Done, MenuChoice::Hold)
        }
        MenuOutcome::NewFolder => MenuChoice::NewFolder,
        MenuOutcome::Rename => MenuChoice::Hold(HoldAction::Rename),
        MenuOutcome::Invoked(_) | MenuOutcome::Dismissed => MenuChoice::Done,
    }
}

/// A menu job's state, between the service's thread and the menu thread.
const WAITING: u8 = 0;
const TAKEN: u8 = 1;
const DROPPED: u8 = 2;

impl MenuSource for WinMenu {
    fn show(&self, job: &MenuJob) -> MenuChoice {
        let target = shell_target(&job.target);
        let mut extras = extras_for(job.menu_for);
        // (lot 8: « Étiquette ▸ », « Regrouper par ▸ », or their rows alone)
        extras.extend(job.more.iter().cloned());
        let at = job.at.unwrap_or_else(ctxmenu::cursor_pos);
        let window = dialog_owner();
        let state = Arc::new(AtomicU8::new(WAITING));
        let taken = state.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        sta::run_menu(move |owner| {
            if taken
                .compare_exchange(WAITING, TAKEN, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return;
            }
            let window = (window != 0).then_some(HWND(window as *mut _));
            let _ = tx.send(match &target {
                Some(target) => ctxmenu::show(owner, window, target, at, false, &extras),
                None => ctxmenu::show_own(owner, window, at, &extras),
            });
        });
        let asked = Instant::now();
        while state.load(Ordering::SeqCst) == WAITING {
            if asked.elapsed() >= MENU_WAIT
                && state
                    .compare_exchange(WAITING, DROPPED, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                hold_win::trace::line(&format!(
                    "menus: the menu thread did not take a menu in {} s; dropped",
                    MENU_WAIT.as_secs()
                ));
                return MenuChoice::Done;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // taken: open as long as the person keeps it open
        match rx.recv() {
            Ok(Ok(outcome)) => choice_of(outcome),
            Ok(Err(e)) => {
                hold_win::trace::line(&format!("menus: {e}"));
                MenuChoice::Done
            }
            Err(_) => MenuChoice::Done,
        }
    }

    fn properties(&self, job: &PropertiesJob) {
        let Some(target) = shell_target(&job.target) else {
            return;
        };
        let at = ctxmenu::cursor_pos();
        sta::run_menu(move |owner| {
            if let Err(e) = ctxmenu::invoke_verb(owner, &target, "properties", at) {
                hold_win::trace::line(&format!("properties: {e}"));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_s_rows_come_back_as_their_actions() {
        assert_eq!(
            choice_of(MenuOutcome::Custom(HoldAction::Copy.id())),
            MenuChoice::Hold(HoldAction::Copy)
        );
        assert_eq!(choice_of(MenuOutcome::Custom(0)), MenuChoice::Done);
        assert_eq!(choice_of(MenuOutcome::NewFolder), MenuChoice::NewFolder);
        assert_eq!(
            choice_of(MenuOutcome::Invoked("properties".into())),
            MenuChoice::Done
        );
        assert_eq!(choice_of(MenuOutcome::Dismissed), MenuChoice::Done);
    }

    #[test]
    fn the_targets_are_the_shell_s() {
        let p = PathBuf::from(r"C:\x");
        assert!(matches!(
            shell_target(&MenuTarget::Background(p.clone())),
            Some(ShellTarget::Background(d)) if d == p
        ));
        assert!(matches!(
            shell_target(&MenuTarget::One(p.clone())),
            Some(ShellTarget::One(d)) if d == p
        ));
        assert!(shell_target(&MenuTarget::Own).is_none());
    }
}
