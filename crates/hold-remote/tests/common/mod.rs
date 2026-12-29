//! What the tests that run their own SSH servers share: the test server ([`sshd`]) and the
//! process's home folder.
//!
//! Every test binary that declares `mod common;` compiles all of it and uses its own part.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

pub mod sshd;

/// The tests' own home folder, one per process, set once before any server or connection:
/// no `~/.ssh/config`, no keys, no SSH agent, and a `known_hosts` of its own.
pub fn home() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("hold-remote-ssh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        // SAFETY: done once, inside this `OnceLock`'s initialisation: every test waits here
        // (it starts a server before it connects) before it reads the environment, and
        // libtest read its own before.
        unsafe {
            std::env::set_var("HOME", &home);
            // (what `home_dir` reads on Windows)
            std::env::set_var("USERPROFILE", &home);
            std::env::remove_var("SSH_AUTH_SOCK");
        }
        home
    })
    .clone()
}

/// The process's `known_hosts`, held while it is read or written: by a connection, or by the
/// test itself. Not reentrant.
pub fn known_hosts() -> (PathBuf, MutexGuard<'static, ()>) {
    static LOCK: Mutex<()> = Mutex::new(());
    let path = home().join(".ssh").join("known_hosts");
    (path, LOCK.lock().unwrap_or_else(PoisonError::into_inner))
}
