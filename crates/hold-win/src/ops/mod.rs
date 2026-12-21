//! The file operations, taken from rustyfiles' engine (`rf-win`): copy and move
//! ([`fastcopy`]), what every operation shares and the shell's engine for what Hold's own
//! leaves to it ([`fileops`]), the guard of the shell's engine when no shell runs
//! ([`engine_guard`]), and the parallel delete ([`fastdelete`]).
//!
//! Everything here blocks: call it from a worker thread, never the window's.

pub mod engine_guard;
pub mod fastcopy;
pub mod fastdelete;
pub mod fileops;
