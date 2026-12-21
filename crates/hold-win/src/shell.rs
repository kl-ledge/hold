// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/shell.rs at 00303a5, adapted for Hold.

//! COM for the shell's threads. Reduced for Hold to `ensure_com` and [`Apartment`]: the
//! shell's pictures are asked from threads of their own (`thumbs`), each a single-threaded
//! apartment, as the shell's objects want.

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

/// Makes the calling thread a single-threaded apartment (STA). Idempotent: a thread already
/// initialised keeps its apartment, and the error is ignored. Never balanced, so only for
/// the threads that live as long as Hold: the workers of `thumbs::ThumbPool`, and the
/// caller's own thread for a type's icon. A thread that ends uses [`Apartment`].
pub fn ensure_com() {
    // SAFETY: initialises COM on the calling thread; a second call on the same thread only
    // returns S_FALSE or RPC_E_CHANGED_MODE, which changes nothing.
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
}

/// A single-threaded apartment for a thread that ends (`thumb_limit`'s): COM is
/// initialised while it lives and undone when it is dropped, once the shell's objects are
/// released.
pub struct Apartment {
    joined: bool,
    /// Not `Send`: COM is undone on the thread that initialised it.
    _thread: std::marker::PhantomData<*const ()>,
}

impl Apartment {
    /// Makes the calling thread a single-threaded apartment until the value is dropped.
    pub fn enter() -> Self {
        // SAFETY: initialises COM on the calling thread; balanced in `drop` when it worked
        // (S_OK or S_FALSE), on the same thread: the value is not `Send`.
        // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-coinitializeex
        let joined =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
                .is_ok();
        Self {
            joined,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.joined {
            // SAFETY: balances the `CoInitializeEx` of `enter`, on the same thread.
            // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-couninitialize
            unsafe { CoUninitialize() };
        }
    }
}
