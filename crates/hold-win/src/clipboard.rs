// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/clipboard.rs at 00303a5, adapted for Hold.

//! Explorer's file clipboard: `CF_HDROP` and "Preferred DropEffect" (copy or cut), so that
//! Explorer and other programs paste what Hold copies, and Hold pastes what they copy; plain
//! text, for Ctrl Shift C; and, for a Ctrl V without files (lot 8), the text or the picture
//! there, read only (a bitmap is encoded as a PNG), which Hold writes as a new file. Reduced
//! for Hold: no files that live only in another program, no picture put on the clipboard.
//!
//! Every call opens the clipboard, which another program may hold a moment: call them on
//! the clipboard thread (`sta::run_clipboard`), never on the window's, with its window as
//! `owner`.

use std::path::PathBuf;

use hold_core::paste::{self, Clipped, PasteKind};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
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

/// What Paste would bring into a folder: files, else a text, else a picture (« Coller »,
/// « Coller le texte », « Coller l'image »), or nothing. Cheap: asks about formats, nothing is
/// opened (a text made of spaces only still counts as a text here; the paste reads it).
pub fn paste_kind() -> PasteKind {
    let has = |f: u32| {
        // SAFETY: asks about a format, nothing is opened.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-isclipboardformatavailable
        unsafe { IsClipboardFormatAvailable(f).is_ok() }
    };
    let picture = [png_format(), CF_DIBV5.0 as u32, CF_DIB.0 as u32]
        .into_iter()
        .any(|f| f != 0 && has(f));
    PasteKind::of(has_files(), has(CF_UNICODETEXT.0 as u32), picture)
}

/// The registered "PNG" format, which browsers and image programs put a picture in.
pub(crate) fn png_format() -> u32 {
    // SAFETY: the format's name is a static string.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerclipboardformatw
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

/// The bytes of a clipboard block, read while the clipboard is open.
///
/// # Safety
///
/// The clipboard is open and `h` is a memory block it gave for one of its formats.
pub(crate) unsafe fn block_bytes(h: HANDLE) -> Vec<u8> {
    // SAFETY: as the caller promises; the block is locked while it is copied.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-globallock
    unsafe {
        let hg = HGLOBAL(h.0);
        let n = GlobalSize(hg);
        let p = GlobalLock(hg) as *const u8;
        if p.is_null() {
            return Vec::new();
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(hg);
        v
    }
}

/// What a Ctrl V without files writes: the clipboard's text, unless made of spaces only, else
/// its PNG, else its bitmap (`CF_DIBV5`, then `CF_DIB`) encoded as a PNG, in that order
/// ([`paste::pick`], decision 25: Word and Excel put a picture of what was copied beside its
/// text, and cells pasted into a folder are wanted as text). Without any: whether the clipboard
/// is empty or holds formats Hold does not write. Nothing is written to the clipboard.
///
/// Call it on the clipboard thread (`sta::run_clipboard`): `GetClipboardData` can wait for the
/// program that copied (delayed rendering).
pub fn get_content(owner: HWND) -> anyhow::Result<Clipped> {
    let _g = open(owner)?;
    let data = |format: u32| -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open (`_g`); the block it gives stays its own and is only
        // copied, while it is open.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getclipboarddata
        unsafe {
            if format == 0 || IsClipboardFormatAvailable(format).is_err() {
                return None;
            }
            let h = GetClipboardData(format).ok()?;
            Some(block_bytes(h))
        }
    };
    let text = || {
        let b = data(CF_UNICODETEXT.0 as u32)?;
        let units: Vec<u16> = (b.as_chunks::<2>().0.iter())
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    };
    let png = || data(png_format());
    let bitmap = || {
        [CF_DIBV5.0 as u32, CF_DIB.0 as u32]
            .into_iter()
            .find_map(|f| dib_to_rgba(&data(f)?))
            .and_then(|(w, h, rgba)| encode_png(w, h, &rgba))
    };
    if let Some(content) = paste::pick(text, png, bitmap) {
        return Ok(Clipped::Content(content));
    }
    // SAFETY: counts the formats there; nothing is read.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-countclipboardformats
    let formats = unsafe { CountClipboardFormats() };
    Ok(match formats {
        0 => Clipped::Empty,
        _ => Clipped::Unknown,
    })
}

/// A clipboard bitmap (a `CF_DIB` / `CF_DIBV5` block: the info header, then the pixels) as
/// RGBA, top row first. Handles 24 and 32 bits (what programs put there), bottom-up or
/// top-down; `None` for anything else or a block that is too short. A 32-bit bitmap whose alpha
/// is zero everywhere has no real alpha (most programs leave it so): it is made opaque, or the
/// picture would come out invisible.
pub fn dib_to_rgba(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let u32_at = |i: usize| {
        dib.get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let size = u32_at(0)? as usize;
    let width = u32_at(4)? as i32;
    let height = u32_at(8)? as i32;
    let bits = dib.get(14..16).map(|b| u16::from_le_bytes([b[0], b[1]]))? as usize;
    let compression = u32_at(16)?;
    let colors_used = u32_at(32)? as usize;
    if size < 40
        || width <= 0
        || height == 0
        || !matches!(bits, 24 | 32)
        || !matches!(compression, 0 | 3)
    {
        return None;
    }
    let (w, h, top_down) = (width as usize, height.unsigned_abs() as usize, height < 0);
    if w.checked_mul(h)? > (1 << 28) {
        return None;
    }
    // (a plain 40-byte header with bit fields carries its three masks after it; a V4/V5 header
    // holds them inside)
    let masks = if compression == 3 && size == 40 {
        12
    } else {
        0
    };
    let start = size
        .checked_add(masks)?
        .checked_add(colors_used.min(256) * 4)?;
    let stride = (w * bits).div_ceil(32) * 4;
    let px = dib.get(start..start.checked_add(stride.checked_mul(h)?)?)?;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let src = if top_down { row } else { h - 1 - row };
        let line = &px[src * stride..src * stride + stride];
        if bits == 32 {
            rgba.extend(
                line[..w * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0], p[3]]),
            );
        } else {
            rgba.extend(
                line[..w * 3]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .flat_map(|p| [p[2], p[1], p[0], 255]),
            );
        }
    }
    if bits == 32 && rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        rgba.as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
    }
    Some((w as u32, h as u32, rgba))
}

/// `rgba` (`w` × `h` pixels, top row first) as the bytes of a PNG file; `None` when the sizes
/// do not match or the encoder refuses.
pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::{ExtendedColorType, ImageEncoder};
    let pixels = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if w == 0 || h == 0 || rgba.len() != pixels {
        return None;
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, w, h, ExtendedColorType::Rgba8)
        .ok()?;
    Some(png)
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

/// The bitmaps read off the clipboard and their PNG, without the clipboard: nothing here reads
/// or writes Windows' clipboard.
#[cfg(test)]
mod dib_tests {
    // From rustyfiles crates/rf-win/src/clipboard.rs at 00303a5 (`dib_tests`), with the PNG's.
    use super::*;

    fn header(w: i32, h: i32, bits: u16) -> Vec<u8> {
        let mut v = vec![0u8; 40];
        v[0..4].copy_from_slice(&40u32.to_le_bytes());
        v[4..8].copy_from_slice(&w.to_le_bytes());
        v[8..12].copy_from_slice(&h.to_le_bytes());
        v[12..14].copy_from_slice(&1u16.to_le_bytes());
        v[14..16].copy_from_slice(&bits.to_le_bytes());
        v
    }

    #[test]
    fn a_bottom_up_24_bit_bitmap_comes_out_top_row_first_with_its_row_padding() {
        // 1 pixel wide, 2 high: each row is 3 bytes + 1 of padding. The bottom row (blue) is
        // stored first.
        let mut d = header(1, 2, 24);
        d.extend_from_slice(&[255, 0, 0, 0]);
        d.extend_from_slice(&[0, 0, 255, 0]);
        let (w, h, rgba) = dib_to_rgba(&d).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(rgba, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn a_top_down_32_bit_bitmap_keeps_its_alpha_or_becomes_opaque_when_it_has_none() {
        let mut d = header(2, -1, 32);
        d.extend_from_slice(&[1, 2, 3, 128, 4, 5, 6, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().2, vec![3, 2, 1, 128, 6, 5, 4, 0]);
        let mut d = header(2, -1, 32);
        d.extend_from_slice(&[1, 2, 3, 0, 4, 5, 6, 0]);
        assert_eq!(dib_to_rgba(&d).unwrap().2, vec![3, 2, 1, 255, 6, 5, 4, 255]);
    }

    #[test]
    fn a_short_or_unsupported_block_is_none() {
        let mut d = header(2, 2, 32);
        d.extend_from_slice(&[0; 8]);
        assert!(dib_to_rgba(&d).is_none());
        assert!(dib_to_rgba(&header(2, 2, 8)).is_none());
        assert!(dib_to_rgba(&[0; 10]).is_none());
    }

    #[test]
    fn a_bitmap_encoded_as_png_reads_back_the_same() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 128, //
            0, 0, 255, 255, 10, 20, 30, 0,
        ];
        let png = encode_png(2, 2, &rgba).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let back = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(back.dimensions(), (2, 2));
        assert_eq!(back.into_raw(), rgba);
        // sizes that do not match the pixels: nothing
        assert!(encode_png(3, 2, &rgba).is_none());
        assert!(encode_png(0, 0, &[]).is_none());
    }
}
