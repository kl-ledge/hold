//! The environment a test gives a Hold that the desktop starts for it (`tests/background.rs`): the
//! desktop passes its own, so the test writes its variables beside its copy of `hold.exe`. In a debug
//! build alone.

use std::process::Command;

/// The file, one `NAME=value` a line; a name without a value is taken out.
const FILE: &str = "hold-test.env";
/// Set in the Hold started again.
const DONE: &str = "HOLD_TEST_ENV_READ";

/// With such a file beside this program, starts it again with the variables of the file, and says so:
/// this one has nothing left to do.
pub fn start_again() -> bool {
    if std::env::var_os(DONE).is_some() {
        return false;
    }
    let Ok(me) = std::env::current_exe() else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(me.with_file_name(FILE)) else {
        return false;
    };
    let mut again = Command::new(me);
    again.args(std::env::args_os().skip(1)).env(DONE, "1");
    for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
        match value {
            "" => again.env_remove(name),
            value => again.env(name, value),
        };
    }
    again.spawn().is_ok()
}
