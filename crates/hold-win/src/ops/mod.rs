//! The file operations, taken from rustyfiles' engine (`rf-win`): copy and move
//! ([`fastcopy`]), what every operation shares and the shell's engine for what Hold's own
//! leaves to it ([`fileops`]), the guard of the shell's engine when no shell runs
//! ([`engine_guard`]), the parallel delete ([`fastdelete`]), the Recycle Bin in one rename
//! per item ([`fastrecycle`]), what a bin holds read once for a Recycle's checks ([`bin_reads`])
//! and the restore from it ([`recycle`]), and the extra data a disk cannot keep ([`streams`]).
//!
//! Everything here blocks: call it from a worker thread, never the window's.

pub(crate) mod bin_reads;
pub mod engine_guard;
pub mod fastcopy;
pub mod fastdelete;
pub mod fastrecycle;
pub mod fileops;
pub mod journal;
pub mod recycle;
mod staging;
pub mod streams;

#[cfg(test)]
mod quiet_tests;
