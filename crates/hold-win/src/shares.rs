// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/network.rs at 00303a5, adapted for Hold.

//! The shares of a server typed alone (`\\nas`), which `FindFirstFileExW` cannot list, and the
//! Linux distributions of `\\wsl.localhost`, which is no real server.
//!
//! Reduced for Hold: no printers, no sign-in window (a later pull request asks for an account), no
//! network shortcuts. The hidden shares (`C$`) are listed with the hidden attribute: Ctrl H shows them.

use std::path::Path;

use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::ListError;
use windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use windows::Win32::Storage::FileSystem::{
    NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_SPECIAL,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::wide::{from_wide, wide};

const MAX_PREFERRED_LENGTH: u32 = u32::MAX;
const ERROR_MORE_DATA: u32 = 234;
/// The bits of a share's type that say what it is; the others say how (special, temporary).
const TYPE_MASK: u32 = 0xFF;

/// What `dir`, the server `server` alone, holds, as folders. May block on a slow server: off the
/// window's thread. The server is asked first whether it answers, as for a share's folder.
pub(crate) fn list(
    dir: &Path,
    server: &str,
    on_step: &mut dyn FnMut(&'static str),
) -> Result<Vec<Entry>, ListError> {
    if hold_core::path::is_wsl(dir) {
        let found = distributions();
        return Ok(found.iter().map(|name| folder(name, false)).collect());
    }
    if let Some(s) = crate::netprobe::server_of(dir) {
        on_step(hold_core::listing::STEP_PROBE);
        if !crate::netprobe::answers(&s) {
            return Err(ListError::ServerSilent);
        }
    }
    on_step(hold_core::listing::STEP_SHARES);
    shares(server)
}

fn folder(name: &str, hidden: bool) -> Entry {
    let bits = attrs::DIRECTORY | if hidden { attrs::HIDDEN } else { 0 };
    Entry::new(name, EntryKind::Dir, 0, 0, bits)
}

/// Whether a share of type `ty` named `name` is a folder, and then whether it is a hidden one;
/// `None` for a printer, a device, `IPC$`.
fn hidden_folder(ty: u32, name: &str) -> Option<bool> {
    (ty & TYPE_MASK == STYPE_DISKTREE.0 && !name.is_empty())
        .then(|| ty & STYPE_SPECIAL.0 != 0 || name.ends_with('$'))
}

/// Whether the error `code` of a server is about the account itself, whatever the folder:
/// ERROR_INVALID_PASSWORD, ERROR_SESSION_CREDENTIAL_CONFLICT, ERROR_NOT_AUTHENTICATED,
/// ERROR_LOGON_FAILURE, ERROR_ACCOUNT_RESTRICTION, ERROR_ACCOUNT_DISABLED,
/// ERROR_LOGON_TYPE_NOT_GRANTED, ERROR_BAD_USERNAME.
pub(crate) fn wants_account(code: u32) -> bool {
    matches!(code, 86 | 1219 | 1244 | 1326 | 1327 | 1331 | 1385 | 2202)
}

/// Why a server did not give its shares.
fn failure(code: u32) -> ListError {
    match code {
        // ERROR_ACCESS_DENIED
        5 => ListError::Account,
        code if wants_account(code) => ListError::Account,
        // ERROR_BAD_NETPATH, ERROR_NETNAME_DELETED, ERROR_BAD_NET_NAME, ERROR_NETWORK_UNREACHABLE,
        // RPC_S_SERVER_UNAVAILABLE, NERR_InvalidComputer
        53 | 64 | 67 | 1231 | 1722 | 2351 => ListError::NetworkPath,
        code => ListError::Os(code),
    }
}

fn shares(server: &str) -> Result<Vec<Entry>, ListError> {
    let server = wide(format!(r"\\{server}"));
    let mut out = Vec::new();
    let mut resume = 0u32;
    loop {
        let mut buf: *mut u8 = std::ptr::null_mut();
        let (mut read, mut total) = (0u32, 0u32);
        // SAFETY: `server` is NUL-terminated UTF-16 that outlives the call; the out values are
        // live; at level 1 Windows allocates `buf`, freed below.
        // https://learn.microsoft.com/windows/win32/api/lmshare/nf-lmshare-netshareenum
        let code = unsafe {
            NetShareEnum(
                PCWSTR(server.as_ptr()),
                1,
                &mut buf,
                MAX_PREFERRED_LENGTH,
                &mut read,
                &mut total,
                Some(&mut resume),
            )
        };
        let good = code == 0 || code == ERROR_MORE_DATA;
        if !buf.is_null() {
            if good {
                // SAFETY: at level 1 a successful call gives `read` SHARE_INFO_1 at `buf`, aligned
                // by the allocator of NetApiBuffer; read before the buffer is freed.
                let items = unsafe {
                    std::slice::from_raw_parts(buf.cast::<SHARE_INFO_1>(), read as usize)
                };
                for item in items {
                    if item.shi1_netname.is_null() {
                        continue;
                    }
                    // SAFETY: a NUL-terminated string of the same buffer, still allocated.
                    let name = unsafe { item.shi1_netname.to_string() }.unwrap_or_default();
                    if let Some(hidden) = hidden_folder(item.shi1_type.0, &name) {
                        out.push(folder(&name, hidden));
                    }
                }
            }
            // SAFETY: frees once the buffer the call allocated; nothing borrows it any more.
            // https://learn.microsoft.com/windows/win32/api/lmapibuf/nf-lmapibuf-netapibufferfree
            unsafe { NetApiBufferFree(Some(buf.cast_const().cast())) };
        }
        if !good {
            return Err(failure(code));
        }
        // (a server that says "more" without giving any would be asked for ever)
        if code != ERROR_MORE_DATA || read == 0 {
            return Ok(out);
        }
    }
}

/// Where Windows keeps the user's Linux distributions, a key each.
const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";

/// The names of the user's Linux distributions, read from the registry: none is started.
pub fn distributions() -> Vec<String> {
    let path = wide(LXSS);
    let mut key = HKEY::default();
    // SAFETY: `path` is NUL-terminated UTF-16 that outlives the call; `key` is a live HKEY.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regopenkeyexw
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if opened.is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for at in 0.. {
        // (a key's name has 255 characters at most)
        let mut name = [0u16; 256];
        let mut len = name.len() as u32;
        // SAFETY: `key` is open; `name` is writable for `len` characters, which `len` says.
        // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regenumkeyexw
        let next = unsafe {
            RegEnumKeyExW(
                key,
                at,
                Some(PWSTR(name.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if next.is_err() {
            break;
        }
        out.extend(distribution(key, &name));
    }
    // SAFETY: closes the key opened above, once.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regclosekey
    let _ = unsafe { RegCloseKey(key) };
    out
}

/// The `DistributionName` of the key `name` (NUL-terminated UTF-16) of `key`.
fn distribution(key: HKEY, name: &[u16; 256]) -> Option<String> {
    let value = wide("DistributionName");
    let mut text = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&text) as u32;
    // SAFETY: `name` and `value` are NUL-terminated UTF-16 that outlive the call; `text` is
    // writable for `bytes` bytes; the flag has Windows give a NUL-terminated string.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let read = unsafe {
        RegGetValueW(
            key,
            PCWSTR(name.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    read.is_ok()
        .then(|| from_wide(&text))
        .filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_are_listed_and_the_special_ones_are_hidden() {
        const SPECIAL: u32 = 0x8000_0000;
        assert_eq!(hidden_folder(0, "photos"), Some(false));
        assert_eq!(hidden_folder(0, "caché$"), Some(true));
        assert_eq!(hidden_folder(SPECIAL, "C$"), Some(true));
        assert_eq!(hidden_folder(1, "imprimante"), None);
        assert_eq!(hidden_folder(SPECIAL | 3, "IPC$"), None);
        assert_eq!(hidden_folder(0, ""), None);
    }

    #[test]
    fn a_refusal_and_a_silence_are_told_apart() {
        assert_eq!(failure(5), ListError::Account);
        assert_eq!(failure(1326), ListError::Account);
        assert_eq!(failure(53), ListError::NetworkPath);
        assert_eq!(failure(87), ListError::Os(87));
    }

    /// This PC's own shares, through the listing itself: `C$` is there, as a hidden folder.
    #[test]
    fn this_pc_lists_its_shares() {
        let mut seen = Vec::new();
        let listed =
            crate::listing::list_dir(Path::new(r"\\localhost"), 100, &|| false, &mut |b| {
                seen.extend(b)
            });
        match listed {
            Ok(n) => {
                assert_eq!(n, seen.len());
                assert!(seen.iter().all(Entry::is_dir));
                assert!(seen.iter().all(|e| !e.name.ends_with('$') || e.is_hidden()));
                eprintln!("{:?}", seen.iter().map(|e| &*e.name).collect::<Vec<_>>());
            }
            // (the Server service may be off)
            Err(e) => eprintln!("NOT RUN: \\\\localhost gives {e:?}"),
        }
    }

    /// `\\wsl.localhost` lists what the registry names; none on a PC without WSL.
    #[test]
    fn wsl_lists_its_distributions() {
        let mut seen = Vec::new();
        let n = crate::listing::list_dir(Path::new(r"\\wsl.localhost"), 100, &|| false, &mut |b| {
            seen.extend(b)
        });
        assert_eq!(n, Ok(distributions().len()));
        eprintln!("{:?}", seen.iter().map(|e| &*e.name).collect::<Vec<_>>());
    }
}
