// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/clipboard.rs at 00303a5, adapted for Hold.

//! Explorer's file clipboard: `CF_HDROP` and "Preferred DropEffect" (copy or cut), so that
//! Explorer and other programs paste what Hold copies, and Hold pastes what they copy; and
//! plain text, for Ctrl Shift C. Reduced for Hold: no pictures or text pasted as files
//! (lot 8), no files that live only in another program.
//!
//! Every call opens the clipboard, which another program may hold a moment: call them on
//! the clipboard thread (`sta::run_clipboard`), never on the window's, with its window as
//! `owner`.

use std::path::PathBuf;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::w;

use crate::ops::fileops::Transfer;
use crate::wide::wide;

const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_MOVE: u32 = 2;
const DROPEFFECT_LINK: u32 = 4;

/// The clipboard, open until dropped.
pub(crate) struct Guard;
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: closes the clipboard this thread opened in `open`.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-closeclipboard
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub(crate) fn open(owner: HWND) -> anyhow::Result<Guard> {
    // The clipboard can be briefly locked by another program: tried a few times.
    for _ in 0..10 {
        // SAFETY: `owner` is a window of this thread (or null); closed by `Guard`.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-openclipboard
        if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
            return Ok(Guard);
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    anyhow::bail!("the clipboard is held by another program")
}

/// A movable global block holding `bytes`, for `SetClipboardData` (which then owns it).
pub(crate) unsafe fn alloc(bytes: &[u8]) -> anyhow::Result<HGLOBAL> {
    // SAFETY: a fresh block of `bytes.len()` bytes, locked while it is written.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-globalalloc
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(h));
            anyhow::bail!("GlobalLock failed");
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(h);
        Ok(h)
    }
}

/// Puts `bytes` on the open clipboard under `format`; the block is freed if Windows refuses.
unsafe fn put(format: u32, bytes: &[u8]) -> anyhow::Result<()> {
    // SAFETY: the clipboard is open (callers hold a `Guard`); on success the system owns
    // the block, on failure it is still ours to free.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setclipboarddata
    unsafe {
        let h = alloc(bytes)?;
        if let Err(e) = SetClipboardData(format, Some(HANDLE(h.0))) {
            let _ = GlobalFree(Some(h));
            return Err(e.into());
        }
    }
    Ok(())
}

/// Empties the clipboard (after a cut is pasted, as Explorer does).
pub fn clear(owner: HWND) -> anyhow::Result<()> {
    let _g = open(owner)?;
    // SAFETY: the clipboard is open.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-emptyclipboard
    unsafe { EmptyClipboard()? };
    Ok(())
}

/// Changes every time the clipboard's content changes.
pub fn sequence() -> u32 {
    // SAFETY: no arguments, reads a number.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber
    unsafe { GetClipboardSequenceNumber() }
}

/// Puts files on the clipboard for copy or cut, as Explorer does. `owner` must be a real
/// window of the calling thread.
pub fn set_files(owner: HWND, paths: &[PathBuf], kind: Transfer) -> anyhow::Result<()> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut bytes = Vec::new();
    // SAFETY: `header` is a plain C struct of that size, read as bytes.
    bytes.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            &header as *const _ as *const u8,
            std::mem::size_of::<DROPFILES>(),
        )
    });
    for p in paths {
        for c in wide(p) {
            bytes.extend_from_slice(&c.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&[0, 0]);
    let effect = match kind {
        // (as Explorer's own copy: copy, and a shortcut is allowed, which "Paste shortcut"
        // asks for)
        Transfer::Copy => DROPEFFECT_COPY | DROPEFFECT_LINK,
        Transfer::Move => DROPEFFECT_MOVE,
    };
    let _g = open(owner)?;
    // SAFETY: the clipboard is open; the formats' names are static strings.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerclipboardformatw
    unsafe {
        EmptyClipboard()?;
        put(CF_HDROP.0 as u32, &bytes)?;
        put(
            RegisterClipboardFormatW(w!("Preferred DropEffect")),
            &effect.to_le_bytes(),
        )?;
        // CorelDRAW needs the shell's single-file Unicode name to enable Paste.
        if kind == Transfer::Copy && paths.len() == 1 {
            let fmt = RegisterClipboardFormatW(w!("FileNameW"));
            // the UTF-16 path, without the header and the list's extra NUL
            let filename = &bytes[std::mem::size_of::<DROPFILES>()..bytes.len() - 2];
            if fmt != 0 {
                let _ = put(fmt, filename);
            }
        }
        // Without the item list Explorer's menus only offer a plain Paste: no "Paste
        // shortcut" on the desktop or in a folder (best effort).
        if let Some(cida) = shell_id_list(paths) {
            let _ = put(RegisterClipboardFormatW(w!("Shell IDList Array")), &cida);
        }
    }
    Ok(())
}

/// Puts `text` on the clipboard as Unicode text, each line ended the Windows way (`\r\n`).
pub fn set_text(owner: HWND, text: &str) -> anyhow::Result<()> {
    let mut units: Vec<u16> = crlf(text).encode_utf16().collect();
    units.push(0);
    let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
    let _g = open(owner)?;
    // SAFETY: the clipboard is open.
    unsafe {
        EmptyClipboard()?;
        put(CF_UNICODETEXT.0 as u32, &bytes)?;
    }
    Ok(())
}

/// `text` with every line break as `\r\n` (a lone `\n` or `\r` included).
fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// The "Shell IDList Array" (CIDA) of `paths`: the folder they share as an absolute item id
/// list, then each item's own id. `None` when they do not share a folder or one of them
/// cannot be named to the shell.
fn shell_id_list(paths: &[PathBuf]) -> Option<Vec<u8>> {
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ILClone, ILFindLastID, ILFree, ILGetSize, ILRemoveLastID, SHParseDisplayName,
    };
    use windows::core::PCWSTR;

    let parent = paths.first()?.parent()?.to_path_buf();
    if paths.iter().any(|p| p.parent() != Some(parent.as_path())) {
        return None;
    }
    /// The bytes of an id list.
    unsafe fn bytes_of(pidl: *const ITEMIDLIST) -> Vec<u8> {
        // SAFETY: `pidl` is a valid id list; `ILGetSize` gives its length in bytes.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-ilgetsize
        unsafe {
            std::slice::from_raw_parts(pidl as *const u8, ILGetSize(Some(pidl)) as usize).to_vec()
        }
    }
    // SAFETY: every id list made here is freed here; the names are NUL-terminated UTF-16
    // that outlive their call.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shparsedisplayname
    unsafe {
        let mut first_item: *mut ITEMIDLIST = std::ptr::null_mut();
        let first = wide(&paths[0]);
        SHParseDisplayName(PCWSTR(first.as_ptr()), None, &mut first_item, 0, None).ok()?;
        if first_item.is_null() {
            return None;
        }
        let mut parts: Vec<Vec<u8>> = Vec::new();
        // the parent: the first item's list without its last id
        let up = ILClone(first_item);
        let mut ok = !up.is_null();
        if ok {
            let _ = ILRemoveLastID(Some(up));
            parts.push(bytes_of(up));
            ILFree(Some(up));
        }
        ILFree(Some(first_item));
        if !ok {
            return None;
        }
        for p in paths {
            let w = wide(p);
            let mut item: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut item, 0, None).is_err()
                || item.is_null()
            {
                ok = false;
                break;
            }
            parts.push(bytes_of(ILFindLastID(item)));
            ILFree(Some(item));
        }
        if !ok {
            return None;
        }
        // CIDA: the count of items, then the offsets of the parent and of each item, then
        // the lists
        let n = paths.len() as u32;
        let head = 4 + 4 * (n + 1);
        let mut out = Vec::new();
        out.extend_from_slice(&n.to_le_bytes());
        let mut at = head;
        for part in &parts {
            out.extend_from_slice(&at.to_le_bytes());
            at += part.len() as u32;
        }
        for part in &parts {
            out.extend_from_slice(part);
        }
        Some(out)
    }
}

/// Whether the clipboard holds files (`CF_HDROP`).
pub fn has_files() -> bool {
    // SAFETY: asks about a format, nothing is opened.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-isclipboardformatavailable
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() }
}

/// Whether Paste can bring something into a folder: files. (A picture or text pasted as a
/// new file is lot 8.)
pub fn can_paste() -> bool {
    has_files()
}

/// Reads the files on the clipboard and what was asked for them (cut → `Move`); `None`
/// without files.
pub fn get_files(owner: HWND) -> anyhow::Result<Option<(Vec<PathBuf>, Transfer)>> {
    if !has_files() {
        return Ok(None);
    }
    let _g = open(owner)?;
    // SAFETY: the clipboard is open; the handles it gives stay its own and are read only
    // while it is open, each locked block unlocked again.
    // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-dragqueryfilew
    unsafe {
        let h = GetClipboardData(CF_HDROP.0 as u32)?;
        let hdrop = HDROP(h.0);
        let n = DragQueryFileW(hdrop, u32::MAX, None);
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let len = DragQueryFileW(hdrop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(hdrop, i, Some(&mut buf));
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
        let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        let mut kind = Transfer::Copy;
        if let Ok(he) = GetClipboardData(fmt) {
            let hg = HGLOBAL(he.0);
            if GlobalSize(hg) >= 4 {
                let p = GlobalLock(hg) as *const u32;
                if !p.is_null() {
                    if p.read_unaligned() & DROPEFFECT_MOVE != 0 {
                        kind = Transfer::Move;
                    }
                    let _ = GlobalUnlock(hg);
                }
            }
        }
        Ok(Some((out, kind)))
    }
}

#[cfg(test)]
mod tests;
