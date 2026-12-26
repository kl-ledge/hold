// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/dnd.rs at 00303a5, adapted for Hold.

//! Dragging files out of Hold, to Explorer, the desktop, a mail or any program that takes files,
//! or back into Hold (lot 8, PR 14): the shell's own data object and drag picture, through
//! `SHDoDragDrop` (decision 27). Nothing is written in the registry or the shell: the drag lives
//! in memory while it lasts.
//!
//! The front asks for a drag once the pointer has gone 4 px from an entry already selected,
//! the button still held (decision 144). Reduced for Hold: no copy-only marks, no deferred data
//! object for an archive's files, no drag picture left behind to hide.

use std::path::{Path, PathBuf};

use hold_core::dnd::{DragKeys, DragNext, DropEffect, drag_next};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, S_OK,
};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource, IDropSource_Impl,
    OleInitialize, OleUninitialize,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_RBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardState, SetKeyboardState, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
    VK_MENU, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IShellFolder, SHCreateDataObject, SHDoDragDrop, SHGetDesktopFolder, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowThreadProcessId, SM_SWAPBUTTON,
};
use windows::core::PCWSTR;
use windows_core::{BOOL, HRESULT, implement};

use crate::trace::trace;
use crate::wide::wide;

struct Pidl(*mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: an id list the shell allocated for us, freed once.
            // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cotaskmemfree
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
        }
    }
}

fn parse(path: &Path) -> anyhow::Result<Pidl> {
    let w = wide(path);
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `w` is NUL-terminated UTF-16 that outlives the call; the list is ours to free.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shparsedisplayname
    unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None)? };
    anyhow::ensure!(!pidl.is_null(), "no id list for {}", path.display());
    Ok(Pidl(pidl))
}

/// The shell's data object for `items`, as Explorer gives it for a drag: the file list
/// (`CF_HDROP`) and the shell's own formats. Call it on a single-threaded apartment.
///
/// Items of one folder (a pane's) bind that folder once and parse each by its name inside it:
/// parsing each whole path from the desktop took 1.5 ms an item, 30 s for 20,000 files
/// (rustyfiles issue 674). Items of several folders (search results) are given by their whole
/// paths, from the desktop.
///
/// # Errors
///
/// No item, or one the shell does not know.
pub fn data_object(items: &[PathBuf]) -> anyhow::Result<IDataObject> {
    anyhow::ensure!(!items.is_empty(), "no items");
    let parent = items[0].parent();
    let one_folder = parent.is_some() && items.iter().all(|p| p.parent() == parent);
    if let (true, Some(parent)) = (one_folder, parent) {
        let folder = parse(parent)?;
        // SAFETY: `folder` is a valid absolute id list for the call; the desktop folder and
        // the folder bound are released when dropped.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shgetdesktopfolder
        // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellfolder-bindtoobject
        let bound: IShellFolder =
            unsafe { SHGetDesktopFolder().and_then(|d| d.BindToObject(folder.0, None))? };
        let mut children = Vec::with_capacity(items.len());
        for p in items {
            let name = wide(p.file_name().unwrap_or_default());
            let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; the child list
            // is ours to free (`Pidl`).
            // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellfolder-parsedisplayname
            let parsed = unsafe {
                bound.ParseDisplayName(
                    HWND::default(),
                    None,
                    PCWSTR(name.as_ptr()),
                    None,
                    &mut child,
                    std::ptr::null_mut(),
                )
            };
            parsed?;
            anyhow::ensure!(!child.is_null(), "no id list for {}", p.display());
            children.push(Pidl(child));
        }
        let relative: Vec<*const ITEMIDLIST> = children.iter().map(|c| c.0.cast_const()).collect();
        // SAFETY: `folder` and the children are valid for the call; the object copies them.
        // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shcreatedataobject
        return Ok(unsafe {
            SHCreateDataObject(Some(folder.0.cast_const()), Some(&relative), None)?
        });
    }
    let whole: Vec<Pidl> = items
        .iter()
        .map(|p| parse(p))
        .collect::<anyhow::Result<_>>()?;
    let lists: Vec<*const ITEMIDLIST> = whole.iter().map(|w| w.0.cast_const()).collect();
    // (the desktop given as the folder, its empty id list: with no folder at all the object
    // has no file list, `CF_HDROP`)
    let desktop = ITEMIDLIST::default();
    // SAFETY: absolute id lists, relative to the desktop's empty one, valid for the call.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shcreatedataobject
    Ok(unsafe { SHCreateDataObject(Some(&raw const desktop), Some(&lists), None)? })
}

/// Drags `items` out of the window `owner` (its `HWND` as a number), and returns once they are
/// dropped or the drag is given up: what the place dropped on did with them, or `None` when
/// nothing was done (Échap, a program that refuses them, or a button already up again).
///
/// The drag runs on a thread of its own, an OLE apartment joined to the window's input, so that
/// it can take the mouse while the button is still down. Call it off the window's thread: the
/// window must keep handling its messages meanwhile.
///
/// # Errors
///
/// A data object the shell would not make, or a drag thread that did not start.
pub fn drag_out(owner: isize, items: Vec<PathBuf>) -> anyhow::Result<Option<DropEffect>> {
    std::thread::Builder::new()
        .name("hold-drag".into())
        .spawn(move || drag_here(HWND(owner as *mut _), &items))?
        .join()
        .map_err(|_| anyhow::anyhow!("the drag thread panicked"))?
}

/// The drag loop, on the calling thread (made an OLE apartment for the drag).
fn drag_here(owner: HWND, items: &[PathBuf]) -> anyhow::Result<Option<DropEffect>> {
    // SAFETY: initialises OLE on this thread, which `SHDoDragDrop` needs; balanced below on
    // the same thread when it worked.
    // https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-oleinitialize
    let ole = unsafe { OleInitialize(None) }.is_ok();
    let dragged = data_object(items).map(|data| drag_data(owner, &data));
    if ole {
        // SAFETY: balances the `OleInitialize` above, on the same thread, the data object
        // released already.
        // https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-oleuninitialize
        unsafe { OleUninitialize() };
    }
    dragged?
}

/// Whether the primary or the secondary button is held now.
fn button_down() -> bool {
    // SAFETY: reads the asynchronous state of two keys; no memory is handed over.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate
    let down = |vk: u16| (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0;
    down(VK_LBUTTON.0) || down(VK_RBUTTON.0)
}

fn drag_data(owner: HWND, data: &IDataObject) -> anyhow::Result<Option<DropEffect>> {
    // (a very short drag: the button is up again, there is nothing to drag any more)
    if !button_down() {
        trace!("drag: not begun, the button was up again");
        return Ok(None);
    }
    // SAFETY: plain thread ids; joining input queues changes no memory of ours, and the join is
    // undone below on every path.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-attachthreadinput
    let (me, ui) = unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(owner, None)) };
    // SAFETY: as above.
    let attached = ui != 0 && ui != me && unsafe { AttachThreadInput(me, ui, true) }.as_bool();
    buttons_into_key_state();
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    // SAFETY: reads the asynchronous state of one key, for nothing but to clear its « pressed
    // since » bit: an Échap pressed before the drag must not cancel it at the loop's first
    // question.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate
    let _ = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) };
    let source: IDropSource = Source.into();
    // SAFETY: `data` is a live data object of this apartment and `source` a live drop source;
    // the call returns once the drag ends.
    // https://learn.microsoft.com/windows/win32/api/shlobj_core/nf-shlobj_core-shdodragdrop
    let done = unsafe { SHDoDragDrop(Some(owner), data, &source, allowed) };
    if attached {
        // SAFETY: undoes the join above, between the same threads.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-attachthreadinput
        let _ = unsafe { AttachThreadInput(me, ui, false) };
    }
    Ok(effect_of(done?))
}

/// The drag's source, which Windows' loop asks whether to go on, drop or stop.
///
/// The shell's own source cancels on the Échap its loop hears, and the loop hears only the keys
/// of the drag's thread: the page has the keyboard, so Échap went to the page and the drag went
/// on until the button was let go, which dropped (the smoke's « Échap during a drag », run
/// 51921184632). This one also reads Échap from the keyboard's state, whichever window has it.
#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        // SAFETY: reads the asynchronous state of one key; no memory is handed over. The high
        // bit: down now; the low bit: pressed since the last call (a press and release between
        // two of the loop's questions).
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate
        let state = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } as u16;
        let held = state & 0x8001 != 0;
        let button = keys.0 & (MK_LBUTTON.0 | MK_RBUTTON.0) != 0;
        match drag_next(escape.as_bool(), held, button) {
            DragNext::Go => S_OK,
            DragNext::Drop => DRAGDROP_S_DROP,
            DragNext::Cancel => {
                trace!(
                    "drag: Échap, heard by the loop {}, read from the keyboard {held}",
                    escape.as_bool()
                );
                DRAGDROP_S_CANCEL
            }
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// What the place dropped on did, from the effect Windows returns.
fn effect_of(effect: DROPEFFECT) -> Option<DropEffect> {
    if effect.0 & DROPEFFECT_MOVE.0 != 0 {
        Some(DropEffect::Move)
    } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
        Some(DropEffect::Copy)
    } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
        Some(DropEffect::Link)
    } else {
        None
    }
}

/// Writes the mouse buttons and Ctrl, Shift and Alt, as they are held right now, into this
/// thread's key state.
///
/// Windows' drag loop reads the buttons from the key state of the calling thread's input
/// queue, and that state is reset when the thread joins the window's input: a loop that finds
/// no button down drops at once, where the drag began (rustyfiles issue 1067, « roughly 1 out
/// of every 5 attempts »).
fn buttons_into_key_state() {
    let mut state = [0u8; 256];
    // SAFETY: `state` is the 256 bytes the call fills.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getkeyboardstate
    if unsafe { GetKeyboardState(&mut state) }.is_err() {
        return;
    }
    // SAFETY: reads a system metric; no memory is handed over.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmetrics
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    for vk in [
        VK_LBUTTON.0,
        VK_RBUTTON.0,
        VK_CONTROL.0,
        VK_SHIFT.0,
        VK_MENU.0,
    ] {
        let physical = i32::from(physical_button(vk, swapped));
        // SAFETY: reads the asynchronous state of one key.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate
        let held = (unsafe { GetAsyncKeyState(physical) } as u16 & 0x8000) != 0;
        let i = usize::from(vk);
        state[i] = (state[i] & !0x80) | if held { 0x80 } else { 0 };
    }
    // SAFETY: `state` is the 256 bytes the call reads.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setkeyboardstate
    let _ = unsafe { SetKeyboardState(&state) };
}

/// Ctrl, Shift, Alt and the secondary button, as they are held right now (decision 158). The
/// page asks at each step of a drag over Hold: while Windows drags, the page's events do not
/// carry them.
pub fn drag_keys() -> DragKeys {
    // SAFETY: reads a system metric; no memory is handed over.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getsystemmetrics
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    // SAFETY: reads the asynchronous state of one key; no memory is handed over.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getasynckeystate
    let held = |vk: u16| (unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000) != 0;
    DragKeys {
        ctrl: held(VK_CONTROL.0),
        shift: held(VK_SHIFT.0),
        alt: held(VK_MENU.0),
        right: held(physical_button(VK_RBUTTON.0, swapped)),
    }
}

/// The physical button to ask `GetAsyncKeyState` about for the key `vk` of the key state: with
/// the buttons swapped in Windows' mouse settings, the primary button is the physical right one
/// (rustyfiles issue 1159).
fn physical_button(vk: u16, swapped: bool) -> u16 {
    match vk {
        _ if !swapped => vk,
        v if v == VK_LBUTTON.0 => VK_RBUTTON.0,
        v if v == VK_RBUTTON.0 => VK_LBUTTON.0,
        _ => vk,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::{CF_HDROP, ReleaseStgMedium};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    use super::*;
    use crate::shell::Apartment;

    /// A folder of the test's own under the temporary folder, with `names` in it; by its long
    /// name, as the shell gives it back: the temporary folder may be named in 8.3 form
    /// (`C:\Users\RUNNER~1\…` on the CI's runner).
    fn scratch(tag: &str, names: &[&str]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hold-dnd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for n in names {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        long_name(&d)
    }

    /// The long form of `path`, which exists.
    fn long_name(path: &std::path::Path) -> PathBuf {
        let short = crate::wide::wide(path);
        let mut buf = vec![0u16; 1024];
        // SAFETY: test only: `short` is NUL-terminated UTF-16; the slice says how much may be
        // written.
        // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-getlongpathnamew
        let n = unsafe {
            windows::Win32::Storage::FileSystem::GetLongPathNameW(
                PCWSTR(short.as_ptr()),
                Some(&mut buf),
            )
        } as usize;
        assert!(n > 0 && n < buf.len(), "a long name for {}", path.display());
        PathBuf::from(String::from_utf16_lossy(&buf[..n]))
    }

    /// The paths the data object gives in `CF_HDROP`, as a program that takes the drop reads it.
    fn dropped_paths(data: &IDataObject) -> Vec<PathBuf> {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        // SAFETY: test only: the medium is released below; the HDROP is read within its life.
        unsafe {
            let mut medium = data.GetData(&format).expect("CF_HDROP");
            let hdrop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut out = Vec::new();
            for i in 0..count {
                let mut buf = vec![0u16; 1024];
                let len = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
            }
            ReleaseStgMedium(&mut medium);
            out
        }
    }

    #[test]
    fn the_files_of_one_folder_are_given_as_explorer_gives_them() {
        let _com = Apartment::enter();
        let d = scratch("one", &["a.txt", "b é.txt"]);
        let items = vec![d.join("a.txt"), d.join("b é.txt")];
        let data = data_object(&items).expect("a data object");
        assert_eq!(dropped_paths(&data), items);
        drop(data);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn files_named_in_8_3_form_are_given_by_their_long_names() {
        // (the CI's case: its temporary folder is `C:\Users\RUNNER~1\…`; the shell gives the
        // long names, as Explorer does, and Hold keeps what the shell gives)
        let _com = Apartment::enter();
        let d = scratch("short", &["un fichier long.txt"]);
        let Some(short) = crate::open::short_path(&d.join("un fichier long.txt")) else {
            eprintln!("no 8.3 names on this volume: the case is not tried");
            std::fs::remove_dir_all(&d).unwrap();
            return;
        };
        assert_ne!(short, d.join("un fichier long.txt"), "an 8.3 name");
        let data = data_object(std::slice::from_ref(&short)).expect("a data object");
        assert_eq!(dropped_paths(&data), [d.join("un fichier long.txt")]);
        drop(data);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn files_of_several_folders_are_given_whole() {
        let _com = Apartment::enter();
        let one = scratch("several-1", &["a.txt"]);
        let two = scratch("several-2", &["b.txt"]);
        let items = vec![one.join("a.txt"), two.join("b.txt")];
        let data = data_object(&items).expect("a data object");
        assert_eq!(dropped_paths(&data), items);
        drop(data);
        std::fs::remove_dir_all(&one).unwrap();
        std::fs::remove_dir_all(&two).unwrap();
    }

    #[test]
    fn nothing_or_a_file_that_is_not_there_makes_no_data_object() {
        let _com = Apartment::enter();
        assert!(data_object(&[]).is_err());
        let d = scratch("missing", &[]);
        assert!(data_object(&[d.join("absent.txt")]).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn with_no_button_held_no_drag_begins() {
        // (no real click in the tests: the button is up, so the drag gives up before Windows'
        // loop, and returns at once)
        if button_down() {
            eprintln!("a mouse button is held: the case is not tried");
            return;
        }
        let d = scratch("up", &["a.txt"]);
        let got = drag_out(0, vec![d.join("a.txt")]).expect("no error");
        assert_eq!(got, None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_the_target_did_is_read_from_the_effect() {
        assert_eq!(effect_of(DROPEFFECT(0)), None);
        assert_eq!(effect_of(DROPEFFECT_COPY), Some(DropEffect::Copy));
        assert_eq!(effect_of(DROPEFFECT_MOVE), Some(DropEffect::Move));
        assert_eq!(effect_of(DROPEFFECT_LINK), Some(DropEffect::Link));
    }

    #[test]
    fn with_the_buttons_swapped_the_primary_button_is_read_from_the_right_one() {
        let (l, r, ctrl) = (VK_LBUTTON.0, VK_RBUTTON.0, VK_CONTROL.0);
        assert_eq!(physical_button(l, false), l);
        assert_eq!(physical_button(r, false), r);
        assert_eq!(physical_button(l, true), r);
        assert_eq!(physical_button(r, true), l);
        assert_eq!(physical_button(ctrl, true), ctrl, "keys are not swapped");
    }
}
