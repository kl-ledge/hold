//! Hold's own drop target on its files window (lot 8, decisions 184, 211, 212): what a drag from
//! Explorer, the desktop or a browser brings, told to the page as Tauri's handler told it.
//!
//! Tauri's handler (wry's) takes only files: a drag that holds none, a text or a picture from a
//! browser, is refused without a word, so it cannot be completed from outside. This is its port
//! (wry 0.58, `webview2/drag_drop.rs`), on the same windows (the children of Hold's files
//! window, where WebView2 draws), with the same events in the same shape, plus a drag that brings
//! no file but a text or a picture: it is taken as Ctrl V takes the clipboard. Nothing is
//! registered on any other window; nothing is written in the registry or the shell.

use std::cell::Cell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::rc::{Rc, Weak};

use hold_core::paste::{self, Pasted};
use windows::Win32::Foundation::{
    DRAGDROP_E_INVALIDHWND, HANDLE, HWND, LPARAM, POINT, POINTL, S_OK,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    CoTaskMemFree, DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STREAM_SEEK_SET,
    TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::{
    CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragQueryFileW, HDROP, IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, IsChild};
use windows::core::{BOOL, Ref, implement, w};

use crate::clipboard::{block_bytes, dib_to_rgba, encode_png, png_format};

/// A virtual file read for a drop is given up past this size (a picture from a page is far
/// smaller).
const VIRTUAL_MAX: u64 = 64 << 20;

/// What a drag over Hold's files window does, in the window's client pixels: Tauri's
/// `DragDropEvent`, plus what a drag without files brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropEvent {
    /// A drag comes in: its paths, or none and `content` when it brings a text or a picture.
    Enter {
        /// The files it brings.
        paths: Vec<PathBuf>,
        /// Whether, bringing none, it brings a text or a picture.
        content: bool,
        /// Where the pointer is.
        x: i32,
        /// Where the pointer is.
        y: i32,
    },
    /// It moves.
    Over {
        /// Where the pointer is.
        x: i32,
        /// Where the pointer is.
        y: i32,
    },
    /// It is let go: its paths, or the text or picture it brings (decision 212).
    Drop {
        /// The files it brings.
        paths: Vec<PathBuf>,
        /// What it brings without files, as Ctrl V would write it.
        content: Option<Pasted>,
        /// Where the pointer is.
        x: i32,
        /// Where the pointer is.
        y: i32,
    },
    /// It leaves, or Échap.
    Leave,
}

/// Hold's drop targets on the children of its files window. Revoked when dropped, while those
/// windows still exist. Lives on the window's thread (OLE's).
pub struct DropTargets {
    hwnd: HWND,
    targets: Vec<(HWND, IDropTarget)>,
    // (the only strong reference: OLE may keep a target alive, as wry says)
    _handler: Rc<dyn Fn(DropEvent)>,
}

impl DropTargets {
    /// Puts Hold's target in place of what each child window of `hwnd` had (WebView2's own, or
    /// none), as wry does. Call it on the window's thread, once WebView2 is there, with Tauri's
    /// handler off on that window.
    pub fn register(hwnd: isize, handler: Box<dyn Fn(DropEvent)>) -> Self {
        let hwnd = HWND(hwnd as _);
        let handler: Rc<dyn Fn(DropEvent)> = Rc::from(handler);
        let mut me = DropTargets {
            hwnd,
            targets: Vec::new(),
            _handler: handler.clone(),
        };
        let mut children = Vec::new();
        unsafe extern "system" fn each(child: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: `lparam` is the `children` vector below, alive for the enumeration.
            unsafe { (*(lparam.0 as *mut Vec<HWND>)).push(child) };
            true.into()
        }
        // SAFETY: the callback only pushes into `children`, which outlives the call.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumchildwindows
        let _ = unsafe {
            EnumChildWindows(
                Some(hwnd),
                Some(each),
                LPARAM(&mut children as *mut Vec<HWND> as isize),
            )
        };
        for child in children {
            let target: IDropTarget = Target::new(child, Rc::downgrade(&handler)).into();
            // SAFETY: `child` is a window of this process's files window, on this thread.
            // https://learn.microsoft.com/windows/win32/api/ole2/nf-ole2-registerdragdrop
            if unsafe { RevokeDragDrop(child) } != Err(DRAGDROP_E_INVALIDHWND.into())
                && unsafe { RegisterDragDrop(child, &target) }.is_ok()
            {
                me.targets.push((child, target));
            }
        }
        me
    }

    /// How many windows took Hold's target.
    pub fn count(&self) -> usize {
        self.targets.len()
    }
}

impl Drop for DropTargets {
    fn drop(&mut self) {
        for (child, _) in self.targets.drain(..) {
            // (a window WebView2 destroyed already: its handle may be another window's now)
            // SAFETY: only a child still under the files window is revoked.
            if unsafe { IsChild(self.hwnd, child) }.as_bool() {
                let _ = unsafe { RevokeDragDrop(child) };
            }
        }
    }
}

#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    listener: Weak<dyn Fn(DropEvent)>,
    effect: Cell<DROPEFFECT>,
    valid: Cell<bool>,
}

impl Target {
    fn new(hwnd: HWND, listener: Weak<dyn Fn(DropEvent)>) -> Self {
        Target {
            hwnd,
            listener,
            effect: Cell::new(DROPEFFECT_NONE),
            valid: Cell::new(false),
        }
    }

    fn emit(&self, event: DropEvent) {
        if let Some(listener) = self.listener.upgrade() {
            listener(event);
        }
    }

    /// `pt` (screen pixels) in the window's client pixels.
    fn client(&self, pt: &POINTL) -> (i32, i32) {
        let mut p = POINT { x: pt.x, y: pt.y };
        // SAFETY: converts a point for this window; nothing else is touched.
        let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
        (p.x, p.y)
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let (x, y) = self.client(pt);
        let (paths, content) = match data.as_ref() {
            Some(data) => match paths_of(data) {
                Some(paths) => (paths, false),
                None => (Vec::new(), has_content(data)),
            },
            None => (Vec::new(), false),
        };
        let valid = !paths.is_empty() || content;
        // (what a drag brought, for the smoke's logs: no name nor text, only what kind)
        crate::trace::line(&format!(
            "drop: a drag comes in, {} paths, content {content}",
            paths.len()
        ));
        self.valid.set(valid);
        let chosen = if valid {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        self.effect.set(chosen);
        // SAFETY: OLE gives a valid out pointer.
        unsafe { *effect = chosen };
        if valid {
            self.emit(DropEvent::Enter {
                paths,
                content,
                x,
                y,
            });
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        if self.valid.get() {
            let (x, y) = self.client(pt);
            self.emit(DropEvent::Over { x, y });
        }
        // SAFETY: OLE gives a valid out pointer.
        unsafe { *effect = self.effect.get() };
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        if self.valid.replace(false) {
            self.emit(DropEvent::Leave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        // What the drop did, which DoDragDrop gives back to the source: a copy, Hold doing the
        // rest itself (a text written as Ctrl V writes it, files copied or moved by its own
        // queue). Left as it came, it stayed the source's offer (« Copy, Move »), and a source
        // told Move may delete what it gave: a browser its text, Explorer its files.
        let valid = self.valid.replace(false) && data.as_ref().is_some();
        let done = if valid {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        // SAFETY: OLE gives a valid out pointer.
        unsafe { *effect = done };
        if !valid {
            return Ok(());
        }
        let (x, y) = self.client(pt);
        let Some(data) = data.as_ref() else {
            return Ok(());
        };
        let (paths, content) = match paths_of(data) {
            Some(paths) => (paths, None),
            None => (Vec::new(), content_of(data)),
        };
        self.emit(DropEvent::Drop {
            paths,
            content,
            x,
            y,
        });
        Ok(())
    }
}

fn format(cf: u32, tymed: i32, lindex: i32) -> FORMATETC {
    FORMATETC {
        cfFormat: cf as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex,
        tymed: tymed as u32,
    }
}

/// The paths a drag brings: its `CF_HDROP`, else its shell items that have a path (Explorer
/// gives no `CF_HDROP` for a path of 260 characters or more). `None` when it brings none.
pub fn paths_of(data: &IDataObject) -> Option<Vec<PathBuf>> {
    // SAFETY: reads the drag's data; the medium is released as COM says (`ReleaseStgMedium`,
    // which heeds `pUnkForRelease`) once its names are copied, at the entry as at the drop.
    // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-dragqueryfilew
    unsafe {
        if let Ok(mut medium) = data.GetData(&format(CF_HDROP.0 as u32, TYMED_HGLOBAL.0, -1)) {
            let hdrop = HDROP(medium.u.hGlobal.0 as _);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                paths.push(OsString::from_wide(&buf[..len]).into());
            }
            ReleaseStgMedium(&mut medium);
            return (!paths.is_empty()).then_some(paths);
        }
        let items: IShellItemArray = SHCreateShellItemArrayFromDataObject(data).ok()?;
        let mut paths = Vec::new();
        for i in 0..items.GetCount().unwrap_or(0) {
            let Ok(item) = items.GetItemAt(i) else {
                continue;
            };
            // (a virtual item has no path)
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            paths.push(OsString::from_wide(name.as_wide()).into());
            CoTaskMemFree(Some(name.0 as _));
        }
        (!paths.is_empty()).then_some(paths)
    }
}

fn file_descriptor_format() -> u32 {
    // SAFETY: the format's name is a static string.
    unsafe { RegisterClipboardFormatW(w!("FileGroupDescriptorW")) }
}

fn file_contents_format() -> u32 {
    // SAFETY: the format's name is a static string.
    unsafe { RegisterClipboardFormatW(w!("FileContents")) }
}

/// What the first virtual file of a drag is (`FileGroupDescriptorW`), by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Virtual {
    /// A picture (a browser's): written as a PNG.
    Picture,
    /// A link's shortcut, which a browser puts beside a dragged link: left aside, the link's
    /// text counts.
    Link,
    /// Any other file (an attachment of a mail, a file of a zip): Hold writes no virtual file,
    /// the drag is refused as before (decision 149).
    Other,
}

/// The kind of the drag's virtual file, read from its descriptor (a block of 596 bytes in
/// memory: readable from the entry on); `None` without one. Several are [`Virtual::Other`].
fn virtual_kind(data: &IDataObject) -> Option<Virtual> {
    let group = bytes(data, file_descriptor_format(), -1, false)?;
    // (FILEGROUPDESCRIPTORW: the count, then descriptors of 592 bytes, the name at 72)
    let count = u32::from_le_bytes(group.get(..4)?.try_into().ok()?);
    if count == 0 {
        return None;
    }
    // (several, a mail's attachments: Hold would write only one, the others lost without a word)
    if count > 1 {
        return Some(Virtual::Other);
    }
    let name: Vec<u16> = group
        .get(4 + 72..4 + 72 + 520)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&u| u != 0)
        .collect();
    let name = String::from_utf16_lossy(&name).to_lowercase();
    let is = |exts: &[&str]| exts.iter().any(|ext| name.ends_with(ext));
    Some(if is(&[".png", ".jpg", ".jpeg", ".jfif"]) {
        Virtual::Picture
    } else if is(&[".url"]) {
        Virtual::Link
    } else {
        Virtual::Other
    })
}

/// Whether a drag without files brings something [`content_of`] writes: a picture as a virtual
/// file, else a text, a PNG or a bitmap. A virtual file that is neither a picture nor a link
/// refuses the drag: nothing would be written of it. Reads only the virtual file's descriptor.
pub fn has_content(data: &IDataObject) -> bool {
    match virtual_kind(data) {
        Some(Virtual::Picture) => return true,
        Some(Virtual::Other) => return false,
        Some(Virtual::Link) | None => {}
    }
    [
        (CF_UNICODETEXT.0 as u32, TYMED_HGLOBAL.0),
        (png_format(), TYMED_HGLOBAL.0),
        (CF_DIBV5.0 as u32, TYMED_HGLOBAL.0),
        (CF_DIB.0 as u32, TYMED_HGLOBAL.0),
    ]
    .into_iter()
    // (S_FALSE, a success, says it is not there)
    // SAFETY: asks only whether a format is there.
    .any(|(cf, tymed)| unsafe { data.QueryGetData(&format(cf, tymed, -1)) } == S_OK)
}

/// The bytes of a format given in memory (or, for `stream`, as a stream too).
fn bytes(data: &IDataObject, cf: u32, lindex: i32, stream: bool) -> Option<Vec<u8>> {
    let tymed = if stream {
        TYMED_HGLOBAL.0 | TYMED_ISTREAM.0
    } else {
        TYMED_HGLOBAL.0
    };
    // SAFETY: the medium is the drag's to give and ours to release, once copied.
    // https://learn.microsoft.com/windows/win32/api/objidl/nf-objidl-idataobject-getdata
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&format(cf, tymed, lindex)).ok()?;
        let out = if medium.tymed == TYMED_ISTREAM.0 as u32 {
            read_stream(&medium)
        } else if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            Some(block_bytes(HANDLE(medium.u.hGlobal.0)))
        } else {
            None
        };
        ReleaseStgMedium(&mut medium);
        out
    }
}

/// The whole of a stream medium, up to [`VIRTUAL_MAX`].
///
/// # Safety
///
/// `medium` holds a stream.
unsafe fn read_stream(medium: &STGMEDIUM) -> Option<Vec<u8>> {
    // SAFETY: as the caller promises.
    unsafe {
        let stream = (*medium.u.pstm).as_ref()?;
        let _ = stream.Seek(0, STREAM_SEEK_SET, None);
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 << 10];
        loop {
            let mut read = 0u32;
            let hr = stream.Read(buf.as_mut_ptr().cast(), buf.len() as u32, Some(&mut read));
            if hr.is_err() || read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
            if out.len() as u64 > VIRTUAL_MAX {
                return None;
            }
        }
        Some(out)
    }
}

/// The picture of the drag's first virtual file (a picture dragged from Chrome or Edge), as a
/// PNG: its own bytes when they are a PNG, else decoded (JPEG) and encoded.
fn virtual_picture(data: &IDataObject) -> Option<Vec<u8>> {
    let file = bytes(data, file_contents_format(), 0, true)?;
    to_png(&file)
}

/// A PNG's bytes as they are; a JPEG decoded and encoded as a PNG.
pub fn to_png(file: &[u8]) -> Option<Vec<u8>> {
    if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(file.to_vec());
    }
    let picture = image::load_from_memory(file).ok()?.to_rgba8();
    encode_png(picture.width(), picture.height(), picture.as_raw())
}

/// What a drop without files writes (decision 212): a picture dragged from a browser as a
/// virtual file first (Chrome and Edge put its address beside it as a text), then as Ctrl V
/// takes the clipboard: the text, unless made of spaces only, then a PNG, then a bitmap.
/// Nothing beside a virtual file that is neither a picture nor a link ([`has_content`]).
pub fn content_of(data: &IDataObject) -> Option<Pasted> {
    match virtual_kind(data) {
        Some(Virtual::Other) => return None,
        Some(Virtual::Picture) => {
            if let Some(png) = virtual_picture(data).filter(|b| !b.is_empty()) {
                return Some(Pasted::Png(png.into()));
            }
        }
        Some(Virtual::Link) | None => {}
    }
    let text = || {
        let b = bytes(data, CF_UNICODETEXT.0 as u32, -1, false)?;
        let units: Vec<u16> = (b.as_chunks::<2>().0.iter())
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    };
    let png = || bytes(data, png_format(), -1, false);
    let bitmap = || {
        [CF_DIBV5.0 as u32, CF_DIB.0 as u32]
            .into_iter()
            .find_map(|f| dib_to_rgba(&bytes(data, f, -1, false)?))
            .and_then(|(w, h, rgba)| encode_png(w, h, &rgba))
    };
    paste::pick(text, png, bitmap)
}

#[cfg(test)]
mod tests {
    use std::mem::ManuallyDrop;

    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::Com::STGMEDIUM_0;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::Win32::UI::Shell::SHCreateDataObject;

    use super::*;

    /// An empty data object of the shell's, that takes formats.
    fn data() -> IDataObject {
        // SAFETY: no item, no inner object: an empty object that takes `SetData`.
        unsafe { SHCreateDataObject(None, None, None) }.expect("a data object")
    }

    /// Puts `bytes` in `data` under format `cf` (item `lindex`), in memory.
    fn put(data: &IDataObject, cf: u32, lindex: i32, bytes: &[u8]) {
        // SAFETY: a fresh block, filled then handed to the object, which releases it.
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)).expect("memory");
            let p = GlobalLock(h) as *mut u8;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            let medium = STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 {
                    hGlobal: HGLOBAL(h.0),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            };
            data.SetData(&format(cf, TYMED_HGLOBAL.0, lindex), &medium, true)
                .expect("set");
        }
    }

    fn text(data: &IDataObject, s: &str) {
        let units: Vec<u8> = (s.encode_utf16().chain([0]))
            .flat_map(u16::to_le_bytes)
            .collect();
        put(data, CF_UNICODETEXT.0 as u32, -1, &units);
    }

    /// A virtual file named `name` holding `file`, as Chrome gives a picture dragged out.
    fn virtual_file(data: &IDataObject, name: &str, file: &[u8]) {
        let mut group = vec![0u8; 4 + 592];
        group[..4].copy_from_slice(&1u32.to_le_bytes());
        for (i, u) in name.encode_utf16().enumerate() {
            group[4 + 72 + i * 2..4 + 72 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
        }
        put(data, file_descriptor_format(), -1, &group);
        put(data, file_contents_format(), 0, file);
    }

    fn png_of(w: u32, h: u32) -> Vec<u8> {
        encode_png(w, h, &vec![200; (w * h * 4) as usize]).expect("a png")
    }

    /// A target of no window, its events kept.
    fn target() -> (IDropTarget, std::rc::Rc<std::cell::RefCell<Vec<DropEvent>>>) {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let kept = seen.clone();
        let listener: std::rc::Rc<dyn Fn(DropEvent)> =
            std::rc::Rc::new(move |e| kept.borrow_mut().push(e));
        // (the listener lives as long as the test: leaked, as the window's lives as long as it)
        let weak = std::rc::Rc::downgrade(&listener);
        std::mem::forget(listener);
        (Target::new(HWND::default(), weak).into(), seen)
    }

    #[test]
    fn a_drop_says_it_copied_never_the_source_s_offer() {
        let (t, seen) = target();
        let d = data();
        text(&d, "bonjour du navigateur");
        let pt = POINTL { x: 0, y: 0 };
        let offer = DROPEFFECT_COPY | windows::Win32::System::Ole::DROPEFFECT_MOVE;
        let mut effect = offer;
        // SAFETY: the target's own calls, with a live data object and out pointer, as OLE makes.
        unsafe {
            t.DragEnter(&d, MODIFIERKEYS_FLAGS(0), pt, &mut effect)
                .expect("enter");
            assert_eq!(effect, DROPEFFECT_COPY, "a copy, at the entry");
            effect = offer;
            t.Drop(&d, MODIFIERKEYS_FLAGS(0), pt, &mut effect)
                .expect("drop");
        }
        assert_eq!(
            effect, DROPEFFECT_COPY,
            "the source is told a copy: it keeps its text"
        );
        assert!(matches!(seen.borrow().last(), Some(DropEvent::Drop { .. })));
        // a drop that brings nothing Hold takes: nothing done
        let empty = data();
        let mut effect = offer;
        // SAFETY: as above.
        unsafe {
            t.DragEnter(&empty, MODIFIERKEYS_FLAGS(0), pt, &mut effect)
                .expect("enter");
            effect = offer;
            t.Drop(&empty, MODIFIERKEYS_FLAGS(0), pt, &mut effect)
                .expect("drop");
        }
        assert_eq!(effect, DROPEFFECT_NONE);
    }

    #[test]
    fn a_text_from_a_browser_is_a_text() {
        let d = data();
        text(&d, "bonjour");
        assert!(paths_of(&d).is_none());
        assert!(has_content(&d));
        assert_eq!(content_of(&d), Some(Pasted::Text("bonjour".into())));
    }

    #[test]
    fn a_picture_from_a_browser_wins_over_its_address() {
        let d = data();
        let png = png_of(3, 2);
        text(&d, "https://exemple.fr/photo.png");
        virtual_file(&d, "photo.png", &png);
        assert_eq!(content_of(&d), Some(Pasted::Png(png.into())));
    }

    #[test]
    fn a_jpeg_from_a_browser_is_written_as_a_png() {
        let d = data();
        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(4, 4, image::Rgb([10, 20, 30]))
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .expect("a jpeg");
        virtual_file(&d, "Photo.JPG", &jpeg);
        let Some(Pasted::Png(png)) = content_of(&d) else {
            panic!("a png");
        };
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn a_virtual_file_that_is_no_picture_is_refused_even_with_a_text() {
        // an attachment of a mail, a file of a zip: nothing of it is written, and its text
        // neither (decision 149 as before)
        for with_text in [false, true] {
            let d = data();
            if with_text {
                text(&d, "note");
            }
            virtual_file(&d, "notes.pdf", b"%PDF");
            assert!(paths_of(&d).is_none());
            assert!(!has_content(&d), "with a text: {with_text}");
            assert_eq!(content_of(&d), None, "with a text: {with_text}");
        }
    }

    #[test]
    fn several_virtual_files_are_refused_even_when_the_first_is_a_picture() {
        let d = data();
        let mut group = vec![0u8; 4 + 2 * 592];
        group[..4].copy_from_slice(&2u32.to_le_bytes());
        for (at, name) in [(4, "photo.png"), (4 + 592, "contrat.pdf")] {
            for (i, u) in name.encode_utf16().enumerate() {
                group[at + 72 + i * 2..at + 72 + i * 2 + 2].copy_from_slice(&u.to_le_bytes());
            }
        }
        put(&d, file_descriptor_format(), -1, &group);
        put(&d, file_contents_format(), 0, &png_of(1, 1));
        assert!(!has_content(&d));
        assert_eq!(content_of(&d), None);
    }

    #[test]
    fn a_link_from_a_browser_is_its_text() {
        let d = data();
        text(&d, "https://exemple.fr/");
        virtual_file(&d, "Exemple.url", b"[InternetShortcut]");
        assert!(has_content(&d));
        assert_eq!(
            content_of(&d),
            Some(Pasted::Text("https://exemple.fr/".into()))
        );
    }

    #[test]
    fn a_picture_as_a_virtual_file_alone_is_content() {
        let d = data();
        virtual_file(&d, "photo.png", &png_of(2, 2));
        assert!(has_content(&d));
    }

    #[test]
    fn a_text_of_spaces_leaves_the_png() {
        let d = data();
        let png = png_of(1, 1);
        text(&d, "  \r\n");
        put(&d, png_format(), -1, &png);
        assert_eq!(content_of(&d), Some(Pasted::Png(png.into())));
    }

    #[test]
    fn files_from_explorer_are_their_paths_read_twice_as_at_the_entry_and_the_drop() {
        // DROPFILES: the offset of the names, a point, two flags (wide names), then the names
        let mut drop = Vec::new();
        drop.extend_from_slice(&20u32.to_le_bytes());
        drop.extend_from_slice(&[0; 8]);
        drop.extend_from_slice(&0i32.to_le_bytes());
        drop.extend_from_slice(&1i32.to_le_bytes());
        for name in [r"C:\x\un.txt", r"C:\x\deux"] {
            drop.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        drop.extend_from_slice(&[0, 0]);
        let d = data();
        put(&d, CF_HDROP.0 as u32, -1, &drop);
        let want = Some(vec![
            PathBuf::from(r"C:\x\un.txt"),
            PathBuf::from(r"C:\x\deux"),
        ]);
        // (the entry reads them, then the drop again: the data object's block stays its own)
        assert_eq!(paths_of(&d), want);
        assert_eq!(paths_of(&d), want);
    }

    #[test]
    fn nothing_hold_writes_is_no_content() {
        let d = data();
        assert!(!has_content(&d));
        assert_eq!(content_of(&d), None);
        assert!(paths_of(&d).is_none());
    }
}
