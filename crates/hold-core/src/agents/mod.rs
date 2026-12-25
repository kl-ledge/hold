//! What agents ask Hold and what it answers: the messages ([`protocol`]) a small MCP program
//! and Hold exchange over a named pipe. Pure data; the pipe and the service are elsewhere.

pub mod protocol;

/// The exit code of `hold.exe --background` when `agents` is off in the settings: it would run for
/// nothing.
pub const EXIT_AGENTS_OFF: i32 = 3;

/// The exit code of `hold.exe --background` when the settings file cannot be used: whether agents
/// may connect is not known. The file is left as it is, for the person's next start to say it.
pub const EXIT_SETTINGS_UNUSABLE: i32 = 4;
