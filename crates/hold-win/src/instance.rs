// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth crates/berth-shell/src/instance.rs at 65e65f7, adapted for Hold.

//! A Hold that is closing, as a Hold that starts sees it.
//!
//! The single-instance lock (`tauri-plugin-single-instance`) stays held until the process ends,
//! which an operation that has to stop can put off for a minute, the window hidden. A Hold
//! started meanwhile would find the lock, hand its folder to the closing one and end: nothing
//! would open. So the closing Hold announces its exit with a named event, which Windows deletes
//! when the process ends, and a Hold that starts waits for that event to go before taking the
//! lock.
//!
//! The lock itself is never taken nor released here, only looked at ([`presence`]), for
//! `hold-mcp` to say why no Hold answers.

use std::io;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE,
};
use windows::core::{HRESULT, HSTRING};

/// How often a starting Hold looks whether the quitting one is gone.
const POLL: Duration = Duration::from_millis(50);

/// The name of the exit event of the Hold running under `identifier`, in this session.
fn event_name(identifier: &str) -> String {
    format!("Local\\{identifier}-quitting")
}

/// The exit event, kept open while it lives.
struct ExitMark(HANDLE);

// SAFETY: an event handle may be used and closed from any thread.
unsafe impl Send for ExitMark {}
// SAFETY: the handle is never changed after creation.
unsafe impl Sync for ExitMark {}

impl ExitMark {
    fn create(name: &str) -> io::Result<ExitMark> {
        // SAFETY: no security attributes; the name is a valid, NUL-terminated HSTRING.
        let handle = unsafe { CreateEventW(None, true, false, &HSTRING::from(name)) }?;
        Ok(ExitMark(handle))
    }
}

impl Drop for ExitMark {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `create` and is closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Whether a process holds the exit event `name` open.
fn marked(name: &str) -> bool {
    // SAFETY: the name is a valid, NUL-terminated HSTRING; the handle is closed at once, so
    // that this process does not keep the event alive.
    let opened = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) };
    exists_after(closed(opened))
}

/// The name of the mutex the Hold running under `identifier` holds in this session, as
/// `tauri-plugin-single-instance` 2.5 makes it (`platform_impl/windows.rs`).
fn lock_name(identifier: &str) -> String {
    format!("{identifier}-sim")
}

/// Whether a process has the mutex `name`.
fn locked(name: &str) -> bool {
    // SAFETY: the name is a valid, NUL-terminated HSTRING; the mutex is not waited for, so not
    // taken, and its handle is closed at once: a Hold that starts meanwhile would else find it.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-openmutexw
    let opened = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) };
    exists_after(closed(opened))
}

/// Closes a handle opened only to know that its object exists.
fn closed(opened: windows::core::Result<HANDLE>) -> Result<(), HRESULT> {
    opened
        .map(|handle| {
            // SAFETY: the handle was just opened by the caller, and is closed once.
            let _ = unsafe { CloseHandle(handle) };
        })
        .map_err(|e| e.code())
}

/// Whether the object exists, given what opening it gave: access denied means it does,
/// held by an elevated Hold.
fn exists_after(opened: Result<(), HRESULT>) -> bool {
    opened.is_ok() || opened == Err(E_ACCESSDENIED)
}

/// Announces that this Hold, running under `identifier`, is quitting, until the process
/// ends: Windows closes the event's handle then. Call it first in the exit. Safe to repeat.
///
/// # Errors
/// Fails when the event cannot be created; a Hold started during the exit may then be lost
/// as before.
pub fn announce_exit(identifier: &str) -> io::Result<()> {
    static MARK: OnceLock<ExitMark> = OnceLock::new();
    if MARK.get().is_none() {
        let _ = MARK.set(ExitMark::create(&event_name(identifier))?);
    }
    Ok(())
}

/// A Hold, as another program sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// None runs.
    Absent,
    /// One runs, or starts.
    Running,
    /// One runs, and announced its exit.
    Closing,
}

/// Whether a Hold runs under `identifier` in this session.
pub fn presence(identifier: &str) -> Presence {
    if marked(&event_name(identifier)) {
        Presence::Closing
    } else if locked(&lock_name(identifier)) {
        Presence::Running
    } else {
        Presence::Absent
    }
}

/// What [`wait_for_exit`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousExit {
    /// No Hold was quitting.
    None,
    /// A Hold was quitting, and is gone.
    Ended,
    /// A Hold is still quitting after the longest wait.
    StillRunning,
}

/// Waits, at most `longest`, for a Hold running under `identifier` that announced its exit
/// to end. Call before the single-instance lock is taken.
pub fn wait_for_exit(identifier: &str, longest: Duration) -> PreviousExit {
    let name = event_name(identifier);
    let polls = u32::try_from(longest.as_millis() / POLL.as_millis()).unwrap_or(u32::MAX);
    wait_until(polls, || !marked(&name), || thread::sleep(POLL))
}

/// Asks `done` up to `polls` times after the first, with a `pause` before each; says
/// whether there was anything to wait for and whether it came. Pure.
fn wait_until(polls: u32, mut done: impl FnMut() -> bool, mut pause: impl FnMut()) -> PreviousExit {
    if done() {
        return PreviousExit::None;
    }
    for _ in 0..polls {
        pause();
        if done() {
            return PreviousExit::Ended;
        }
    }
    PreviousExit::StillRunning
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;

    use super::*;

    #[test]
    fn nothing_to_wait_for_without_a_closing_hold() {
        let pauses = Cell::new(0);
        assert_eq!(
            wait_until(10, || true, || pauses.set(pauses.get() + 1)),
            PreviousExit::None
        );
        assert_eq!(pauses.get(), 0);
    }

    #[test]
    fn waits_until_the_quitting_berth_ends() {
        let asked = Cell::new(0);
        let pauses = Cell::new(0);
        let done = || {
            asked.set(asked.get() + 1);
            asked.get() == 4
        };
        assert_eq!(
            wait_until(10, done, || pauses.set(pauses.get() + 1)),
            PreviousExit::Ended
        );
        assert_eq!(pauses.get(), 3);
    }

    #[test]
    fn gives_up_after_the_longest_wait() {
        let pauses = Cell::new(0);
        assert_eq!(
            wait_until(5, || false, || pauses.set(pauses.get() + 1)),
            PreviousExit::StillRunning
        );
        assert_eq!(pauses.get(), 5);
    }

    #[test]
    fn an_announced_exit_is_seen_and_waited_for() {
        let identifier = format!("hold-test-announce-{}", std::process::id());
        announce_exit(&identifier).expect("announced");
        announce_exit(&identifier).expect("announced again");
        assert!(marked(&event_name(&identifier)));
        assert_eq!(
            wait_for_exit(&identifier, Duration::ZERO),
            PreviousExit::StillRunning
        );
    }

    #[test]
    fn a_hold_is_seen_from_its_lock_to_its_end() {
        use windows::Win32::System::Threading::CreateMutexW;
        let identifier = format!("hold-test-presence-{}", std::process::id());
        assert_eq!(presence(&identifier), Presence::Absent);
        let name = HSTRING::from(format!("{identifier}-sim"));
        // SAFETY: no security attributes; the name is a valid, NUL-terminated HSTRING.
        let lock = unsafe { CreateMutexW(None, true, &name) }.expect("the lock");
        assert_eq!(presence(&identifier), Presence::Running);
        // (looking at it does not keep it)
        assert_eq!(presence(&identifier), Presence::Running);
        let mark = ExitMark::create(&event_name(&identifier)).expect("announced");
        assert_eq!(presence(&identifier), Presence::Closing);
        drop(mark);
        // SAFETY: opened above, closed once.
        unsafe { CloseHandle(lock) }.expect("closed");
        assert_eq!(presence(&identifier), Presence::Absent);
    }

    #[test]
    fn an_event_this_hold_may_not_open_still_counts() {
        // Held by an elevated Hold while this one is not: it exists.
        assert!(exists_after(Err(E_ACCESSDENIED)));
        assert!(!exists_after(Err(ERROR_FILE_NOT_FOUND.to_hresult())));
        assert!(exists_after(Ok(())));
    }

    #[test]
    fn the_exit_event_lives_as_long_as_its_handle() {
        let name = event_name(&format!("hold-test-{}", std::process::id()));
        assert!(!marked(&name));
        let mark = ExitMark::create(&name).expect("event created");
        assert!(marked(&name));
        drop(mark);
        assert!(!marked(&name));
    }
}
