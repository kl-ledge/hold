// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/shell.rs at 00303a5, adapted for Hold.

//! COM for the shell's threads. Reduced for Hold to `ensure_com`: the shell's pictures are
//! asked from threads of their own (`thumbs`), each a single-threaded apartment, as the
//! shell's objects want.

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
};

/// Makes the calling thread a single-threaded apartment (STA). Idempotent: a thread already
/// initialised keeps its apartment, and the error is ignored. Never balanced: the threads
/// that call it live as long as Hold.
pub fn ensure_com() {
    // SAFETY: initialises COM on the calling thread; a second call on the same thread only
    // returns S_FALSE or RPC_E_CHANGED_MODE, which changes nothing.
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}
