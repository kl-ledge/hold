//! Everything in Hold that talks to Windows: listing folders, walking them for their size,
//! drives and their disks, the network probe, copying and moving files, opening a file,
//! launching a program or the editor, a file's first bytes, a PDF's pages, environment
//! variables, the local time zone, the window's frame, the shell's icons, thumbnails and the details
//! of a video or a sound, and what
//! the archive crate asks Windows, the mark of the web and the processes that live; and for the
//! name index, folders listed with their file ids, the change journal, the idle time, and letting
//! go of a drive about to be ejected; a Hold that closes, for the one that starts; the pipe its
//! agents reach it through, and Hold started for them by the
//! desktop.
//!
//! All of Hold's `unsafe` lives here, each block with a `// SAFETY:` comment and a link to
//! the API's documentation on Microsoft Learn. The crate is empty on other platforms, so
//! that the workspace still formats and resolves on Linux.

#![cfg(windows)]
#![warn(missing_docs)]

pub mod accounts;
pub mod archive_sys;
pub mod clipboard;
pub mod credentials;
pub mod ctxmenu;
pub mod desktop;
pub mod dirsize;
pub mod disk;
pub mod dnd;
pub mod drives;
pub mod drop_target;
pub mod env;
pub mod exact;
pub mod extpin;
pub mod idle;
pub mod index_dir;
pub mod instance;
pub mod known_folders;
pub mod launch;
pub mod links;
pub mod listing;
pub mod menu_theme;
pub mod netprobe;
pub mod open;
pub mod ops;
pub mod osver;
pub mod pdf;
pub mod pipe;
pub mod process;
pub mod props;
pub mod read;
pub mod removal;
pub mod session;
pub mod shares;
pub mod shell;
pub mod sta;
pub mod stat;
pub mod terminal;
pub mod thumb_disk;
pub mod thumb_limit;
pub mod thumbs;
pub mod time;
pub mod trace;
pub mod usn;
pub mod watch;
pub mod wide;
pub mod window;
pub mod zone;
