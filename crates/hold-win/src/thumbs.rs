// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/thumbs.rs at 00303a5, adapted for Hold.

//! Shell icons and thumbnails via `IShellItemImageFactory`, decoded to BGRA pixels, made by
//! a pool of worker threads (each a COM single-threaded apartment), newest requests first.
//! Blocking and COM: only from the pool ([`ThumbPool`]), never on the window's thread nor
//! under the state's lock.
//!
//! Reduced for Hold to the shell's own path: no decoders of Hold's own (camera previews,
//! JPEG blocks, videos, SVG, PSD, design files), no folder previews, no lane for the preview
//! pane, no refresh of kept icons. A type's icon is asked of a stand-in file
//! ([`stand_in`]), so it is made once per type; a thumbnail is kept on disk
//! ([`crate::thumb_disk`]).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crossbeam_channel::{Receiver, Sender};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DIBSECTION, DeleteObject, GetDC,
    GetDIBits, GetObjectW, HBITMAP, HGDIOBJ, ReleaseDC,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
    THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
};
use windows::core::PCWSTR;

use crate::shell::ensure_com;
use crate::thumb_limit;
use crate::wide::{may_name_another, wide};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Straight-alpha BGRA, top-down rows.
#[derive(Clone)]
pub struct Bgra {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes: blue, green, red, alpha.
    pub data: Vec<u8>,
}

/// What picture is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The icon.
    Icon,
    /// The real thumbnail if the shell has one; otherwise the icon.
    Thumbnail,
    /// The real thumbnail, or no picture at all (the preview shows the details then).
    ThumbnailOnly,
}

/// Puts the calling thread into background mode (lowest CPU and I/O priority) or takes it
/// out: the pictures of a folder of thousands of tiles never slow the user down.
pub fn background_mode(on: bool) {
    // SAFETY: the pseudo-handle of the calling thread needs no closing; both calls only
    // change this thread's priority.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-setthreadpriority
    unsafe {
        let _ = SetThreadPriority(
            GetCurrentThread(),
            if on {
                THREAD_MODE_BACKGROUND_BEGIN
            } else {
                THREAD_MODE_BACKGROUND_END
            },
        );
        if on {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
    }
}

/// Whether the shell has a thumbnail provider for files of this extension (lower case, no
/// dot): one a program registered for the type itself, for its class or for its kind. Read
/// from the registry once for each extension and remembered until Hold ends.
pub fn has_provider(ext: &str) -> bool {
    static KNOWN: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);
    if ext.is_empty()
        || ext.len() > 32
        || !ext
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+' | '~'))
    {
        return false;
    }
    if let Some(&known) = lock(&KNOWN).get_or_insert_with(Default::default).get(ext) {
        return known;
    }
    // (asked outside the lock: two threads may both ask about a new extension, and both get
    // the same answer)
    let found = provider_of(ext).is_some_and(|p| Some(&p) != none_provider().as_ref());
    lock(&KNOWN)
        .get_or_insert_with(Default::default)
        .insert(ext.to_string(), found);
    found
}

/// What the shell answers for an extension nobody registered: a provider that stands for
/// every file there is (should one exist) is no sign that this type has a picture of its own.
fn none_provider() -> Option<String> {
    static NONE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NONE.get_or_init(|| provider_of("hold-no-such-type"))
        .clone()
}

/// The class of the thumbnail provider the shell would use for this extension
/// (`IThumbnailProvider`, or the older `IExtractImage`).
fn provider_of(ext: &str) -> Option<String> {
    use windows::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW};
    let dotted = wide(format!(".{ext}"));
    [
        "{E357FCCD-A995-4576-B01F-234630154E96}",
        "{BB2E617C-0920-11D1-9A0B-00C04FC2D6C1}",
    ]
    .iter()
    .find_map(|interface| {
        let interface = wide(interface);
        let mut buf = [0u16; 64];
        let mut len = buf.len() as u32;
        // SAFETY: both strings end in a zero and `len` is the buffer's size in characters.
        // https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-assocquerystringw
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                ASSOCSTR_SHELLEXTENSION,
                PCWSTR(dotted.as_ptr()),
                PCWSTR(interface.as_ptr()),
                Some(windows::core::PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (hr == windows::Win32::Foundation::S_OK && end > 0)
            .then(|| String::from_utf16_lossy(&buf[..end]).to_uppercase())
    })
}

/// Starts GDI+ once and never shuts it down.
///
/// The shell starts and stops GDI+ around icon extraction. When the last user stops it,
/// `GdiplusShutdown` holds the GDI+ lock while waiting for its helper thread to exit, and a
/// thread exit needs the loader lock. Some third-party thumbnail handlers (Corel's
/// FileInfoProvider.dll) call `GdiplusStartup` from DllMain, i.e. under the loader lock, and
/// then wait for the GDI+ lock: a deadlock that also blocks every new thread of the process.
/// With our own reference held for the whole process lifetime, the shell's shutdown calls
/// only decrement the count and never wait.
pub fn keep_gdiplus_alive() {
    use windows::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let mut token = 0usize;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        // SAFETY: `token` and `input` outlive the call; no output structure is asked for
        // (the background thread stays GDI+'s own). The token is never given back.
        // https://learn.microsoft.com/windows/win32/api/gdiplusinit/nf-gdiplusinit-gdiplusstartup
        let _ = unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) };
    });
}

/// The folder of [`stand_in`]s.
fn stand_in_dir() -> PathBuf {
    std::env::temp_dir().join("hold-icon-types")
}

/// A local stand-in whose icon is a type's: an empty folder, or an empty file with the
/// extension, made by the worker that asks for its icon. One per type, so that a type's
/// icon is made once whatever the files. Pure.
pub fn stand_in(is_dir: bool, ext: &str) -> PathBuf {
    // (an extension a Windows name cannot hold is left out: the plain file's icon)
    let fits = !ext.is_empty()
        && ext.len() <= 32
        && !ext
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*. "#.contains(c));
    stand_in_dir().join(match (is_dir, fits) {
        (true, _) => "folder".to_string(),
        (false, true) => format!("item.{ext}"),
        (false, false) => "item".to_string(),
    })
}

/// Has the shell make one icon, alone, before any other is asked in this process; who asks
/// meanwhile waits for it.
///
/// The shell sets its icons up at a process's first one. Asked by several threads at once then, it
/// refused some of them (`E_PENDING`, 0x8000000A: measured in 24 starts of 25 with four threads,
/// never once an icon had been made), and those types showed no icon.
fn wake_icons() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let plain = stand_in(false, "");
    let path = plain.clone();
    alone_first(&ONCE, thumb_limit::LIMIT, &plain, move || {
        let _ = std::fs::create_dir_all(stand_in_dir());
        if !path.exists() {
            let _ = std::fs::write(&path, b"");
        }
        let _ = shell_image(&path, (16, 16), Kind::Icon);
    });
}

/// Runs `job` (`path`'s shell call) at the first call with `once`; the calls made meanwhile wait
/// for it, but none longer than `wait`: past it they all go on without it.
fn alone_first(
    once: &std::sync::Once,
    wait: std::time::Duration,
    path: &Path,
    job: impl FnOnce() + Send + 'static,
) {
    once.call_once(|| {
        let _ = thumb_limit::run_within(wait, path, job);
    });
}

/// The picture of `path`, fitted in a box of `bounds` pixels (width, height) with its shape
/// kept. Blocking: from a worker.
///
/// # Errors
///
/// When the shell has no picture, or did not answer in time ([`thumb_limit`]); for a path with
/// a name that ends in a dot or a space, whose picture would be another file's
/// ([`may_name_another`]).
pub fn get_image(
    path: &Path,
    bounds: (u32, u32),
    kind: Kind,
) -> Result<Bgra, windows::core::Error> {
    if may_name_another(path) {
        return Err(windows::Win32::Foundation::E_INVALIDARG.into());
    }
    if path.starts_with(stand_in_dir()) && !path.exists() {
        let _ = std::fs::create_dir_all(stand_in_dir());
        let _ = if path.file_name().is_some_and(|n| n == "folder") {
            std::fs::create_dir(path)
        } else {
            std::fs::write(path, b"")
        };
    }
    keep_gdiplus_alive();
    wake_icons();
    // A type's icon is drawn from a stand-in in %TEMP%: quick, on the caller's thread.
    if path.starts_with(stand_in_dir()) {
        ensure_com();
        return shell_image(path, bounds, kind);
    }
    // A file's picture may wait on what it points at: a provider that never answers, a
    // shortcut or a program on a share that does not answer. It must not hold a worker for
    // good: the shell call is made on a thread of its own (a COM apartment of its own), with a
    // time limit, and a root that gave two calls that never came back is left alone (see
    // `thumb_limit`).
    let p = path.to_path_buf();
    thumb_limit::run(path, move || shell_image(&p, bounds, kind))
        .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_ABORT.into()))
}

/// The shell's picture for `path`: blocking, so only from a worker thread, a COM apartment
/// (see [`get_image`]).
fn shell_image(path: &Path, bounds: (u32, u32), kind: Kind) -> Result<Bgra, windows::core::Error> {
    // (the shell fits a thumbnail in a square: asked at the box's longer side, it is brought
    // into the box below)
    let size = bounds.0.max(bounds.1);
    let w = wide(path);
    // SAFETY: `w` is a NUL-terminated UTF-16 path that outlives the call; COM is initialised
    // on this thread (above).
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-shcreateitemfromparsingname
    let factory: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None)? };
    let sz = SIZE {
        cx: size as i32,
        cy: size as i32,
    };
    // A small icon asked at a size it has no image for (24 px: 16 px at 150 %) is stretched by
    // the shell itself, with a dark rim around its edges; it is asked at the next size icons
    // are drawn at and brought down here with a proper filter. A big one (a tile's 72 px) is
    // asked at its size: the shell brings its biggest image down to it.
    let icon_px = icon_ask(size);
    let icon_sz = SIZE {
        cx: icon_px as i32,
        cy: icon_px as i32,
    };
    // SAFETY: `factory` is a live shell item; the bitmap it hands over is the caller's, and is
    // deleted below once read.
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-ishellitemimagefactory-getimage
    let hbmp = unsafe {
        match kind {
            Kind::Icon => factory.GetImage(icon_sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?,
            Kind::Thumbnail | Kind::ThumbnailOnly => match factory.GetImage(
                sz,
                SIIGBF(SIIGBF_THUMBNAILONLY.0 | SIIGBF_RESIZETOFIT.0 | SIIGBF_BIGGERSIZEOK.0),
            ) {
                Ok(h) => h,
                Err(e) if kind == Kind::ThumbnailOnly => return Err(e),
                Err(_) => factory.GetImage(icon_sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)?,
            },
        }
    };
    let r = hbitmap_to_bgra(hbmp);
    // SAFETY: the bitmap GetImage handed over, deleted once.
    // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-deleteobject
    unsafe {
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
    }
    r.map(|b| fit_to(b, bounds))
}

/// The sizes icons come in (Windows' image lists and the usual .ico sizes): an icon asked
/// at another size is asked at the next one up.
const ICON_STEPS: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// Past this size, an icon is asked of the shell at its own size: every icon of Windows has
/// an image as big or bigger (256 px), which the shell brings down.
const BIG_ICON: u32 = 48;

/// The icon size to ask the shell for, for a picture `size` px big: the next step for a small
/// one ([`icon_step`]), its own size for a big one.
fn icon_ask(size: u32) -> u32 {
    if size > BIG_ICON {
        size
    } else {
        icon_step(size)
    }
}

/// The next size icons come in, for a picture `size` px big.
fn icon_step(size: u32) -> u32 {
    ICON_STEPS
        .iter()
        .copied()
        .find(|&s| s >= size)
        .unwrap_or(size)
}

/// A picture that came out bigger than its box of `bounds` pixels (width, height), made to
/// fit in it with its shape kept; any other is handed back as it is. Every pixel of the result is the weighted mean of all the
/// pixels it stands for, the colours weighted by their alpha (a transparent pixel's colour is
/// black, and it would darken the picture's edge otherwise).
fn fit_to(b: Bgra, bounds: (u32, u32)) -> Bgra {
    let (bw, bh) = bounds;
    if bw == 0
        || bh == 0
        || (b.width <= bw && b.height <= bh)
        || b.data.len() != (b.width as usize) * (b.height as usize) * 4
    {
        return b;
    }
    // the side that meets its edge of the box first sets the scale: width × bw / b.width
    // against height × bh / b.height, compared without dividing
    let (num, den) = if u64::from(bw) * u64::from(b.height) <= u64::from(bh) * u64::from(b.width) {
        (u64::from(bw), u64::from(b.width))
    } else {
        (u64::from(bh), u64::from(b.height))
    };
    let side = |v: u32| ((u64::from(v) * num + den / 2) / den).max(1) as u32;
    let (w, h) = (side(b.width).min(bw), side(b.height).min(bh));
    let mut data = b.data;
    for p in data.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a != 255 {
            p[0] = ((u32::from(p[0]) * a + 127) / 255) as u8;
            p[1] = ((u32::from(p[1]) * a + 127) / 255) as u8;
            p[2] = ((u32::from(p[2]) * a + 127) / 255) as u8;
        }
    }
    let Some(src) = image::RgbaImage::from_raw(b.width, b.height, data) else {
        return Bgra {
            width: 0,
            height: 0,
            data: Vec::new(),
        };
    };
    let mut data =
        image::imageops::resize(&src, w, h, image::imageops::FilterType::CatmullRom).into_raw();
    unpremultiply(&mut data);
    Bgra {
        width: w,
        height: h,
        data,
    }
}

/// Premultiplied colours back to straight ones.
fn unpremultiply(data: &mut [u8]) {
    for p in data.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a != 0 && a != 255 {
            p[0] = ((u32::from(p[0]) * 255 + a / 2) / a).min(255) as u8;
            p[1] = ((u32::from(p[1]) * 255 + a / 2) / a).min(255) as u8;
            p[2] = ((u32::from(p[2]) * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

/// The longest side a bitmap of the shell's may have: a provider of another program that
/// hands over a giant one is refused.
const MAX_SIDE: u32 = 4096;

/// A bitmap's width, height (a bottom-up one has a negative height) and bytes as 32-bit
/// pixels; `None` for an empty, negative or giant one.
fn dib_size(width: i32, height: i32) -> Option<(u32, u32, usize)> {
    let w = u32::try_from(width)
        .ok()
        .filter(|&w| w > 0 && w <= MAX_SIDE)?;
    let h = height.unsigned_abs();
    if h == 0 || h > MAX_SIDE {
        return None;
    }
    let bytes = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    Some((w, h, bytes))
}

fn hbitmap_to_bgra(hbmp: HBITMAP) -> Result<Bgra, windows::core::Error> {
    let failed = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
    let mut ds = DIBSECTION::default();
    // SAFETY: `ds` is a DIBSECTION of the size given, written by the call.
    // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getobjectw
    let n = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<DIBSECTION>() as i32,
            Some((&raw mut ds).cast()),
        )
    };
    let bm = ds.dsBm;
    if (n as usize) < std::mem::size_of::<BITMAP>() || bm.bmBits.is_null() || bm.bmBitsPixel != 32 {
        return Err(failed());
    }
    let (w, h, bytes) = dib_size(bm.bmWidth, bm.bmHeight).ok_or_else(failed)?;
    // Let GDI hand the rows over top-down: the DIB's own row order can't be trusted (for
    // EXIF-rotated photos the shell returns a top-down section that GetObject reports as
    // bottom-up, which turned those thumbnails upside down).
    let mut data = vec![0u8; bytes];
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the screen's DC, released below; `data` holds `h` rows of `w` 32-bit pixels,
    // the format `bmi` asks for.
    // https://learn.microsoft.com/windows/win32/api/wingdi/nf-wingdi-getdibits
    let lines = unsafe {
        let dc = GetDC(None);
        let lines = GetDIBits(
            dc,
            hbmp,
            0,
            h,
            Some(data.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        lines
    };
    if lines as u32 != h {
        return Err(failed());
    }
    if data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        // Opaque thumbnails often come with alpha = 0.
        for p in data.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
    } else {
        // Shell bitmaps are premultiplied.
        unpremultiply(&mut data);
    }
    Ok(Bgra {
        width: w,
        height: h,
        data,
    })
}

/// Extensions whose icon differs per file: they must not be kept by extension. A type that
/// says so in the registry is one too.
pub fn has_unique_icon(ext: &str) -> bool {
    matches!(
        ext,
        "exe"
            | "lnk"
            | "ico"
            | "url"
            | "cur"
            | "ani"
            | "scr"
            | "cpl"
            | "msc"
            | "appref-ms"
            | "website"
            | "cdr"
    ) || registered_per_file_icon(ext)
}

/// Whether a type's registered `DefaultIcon` is `%1` (the file itself holds its icon, as an
/// .exe does), or a program registered an icon handler for it (`ShellEx\IconHandler`, asked
/// for each file). Read once for each extension and kept until Hold ends.
fn registered_per_file_icon(ext: &str) -> bool {
    static KNOWN: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);
    if ext.is_empty()
        || ext.len() > 32
        || !ext
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+' | '~'))
    {
        return false;
    }
    if let Some(&known) = lock(&KNOWN).get_or_insert_with(Default::default).get(ext) {
        return known;
    }
    // (asked outside the lock, as `has_provider` does)
    let found = icon_registration(ext);
    lock(&KNOWN)
        .get_or_insert_with(Default::default)
        .insert(ext.to_string(), found);
    found
}

/// Whether the text of a `DefaultIcon` value says that the icon is in the file itself: `%1`,
/// with or without quotes or an icon index.
fn is_file_icon_value(text: &str) -> bool {
    let t = text.trim().trim_matches('"');
    let t = t.strip_prefix('@').unwrap_or(t);
    t == "%1"
        || t.strip_prefix("%1,").is_some_and(|i| {
            i.trim()
                .trim_start_matches('-')
                .chars()
                .all(|c| c.is_ascii_digit())
        })
}

fn icon_registration(ext: &str) -> bool {
    use windows::Win32::UI::Shell::{
        ASSOCF_NONE, ASSOCSTR, ASSOCSTR_DEFAULTICON, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW,
    };
    let dotted = wide(format!(".{ext}"));
    let query = |what: ASSOCSTR, extra: Option<&[u16]>| -> Option<String> {
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let extra = extra.map_or(PCWSTR::null(), |e| PCWSTR(e.as_ptr()));
        // SAFETY: the strings end in a zero and `len` is the buffer's size in characters.
        // https://learn.microsoft.com/windows/win32/api/shlwapi/nf-shlwapi-assocquerystringw
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                what,
                PCWSTR(dotted.as_ptr()),
                extra,
                Some(windows::core::PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        };
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        (hr == windows::Win32::Foundation::S_OK && end > 0)
            .then(|| String::from_utf16_lossy(&buf[..end]))
    };
    if query(ASSOCSTR_DEFAULTICON, None).is_some_and(|v| is_file_icon_value(&v)) {
        return true;
    }
    // IExtractIconW: the handler a program registered to give each file its icon
    query(
        ASSOCSTR_SHELLEXTENSION,
        Some(&wide("{000214FA-0000-0000-C000-000000000046}")),
    )
    .is_some()
}

/// Reads what the registry says of type `ext`'s pictures into the caches of
/// [`has_unique_icon`] and [`has_provider`]. Called by the listing's worker for each new
/// type, so that [`WindowsKinds`], asked under the state's lock, only reads the caches.
pub fn learn_type(ext: &str) {
    has_unique_icon(ext);
    has_provider(ext);
    is_registered(ext);
}

/// Whether Windows knows the type: `HKEY_CLASSES_ROOT\.ext` exists. A type it does not know
/// has the generic icon. Read once for each extension and kept until Hold ends.
pub fn is_registered(ext: &str) -> bool {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW,
    };
    static KNOWN: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);
    if ext.is_empty() {
        return true;
    }
    if let Some(&known) = lock(&KNOWN).get_or_insert_with(Default::default).get(ext) {
        return known;
    }
    let dotted = wide(format!(".{ext}"));
    let mut key = HKEY::default();
    // SAFETY: `dotted` ends in a zero; the key opened is closed at once.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-regopenkeyexw
    let found = unsafe {
        let opened = RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(dotted.as_ptr()),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
        .is_ok();
        if opened {
            let _ = RegCloseKey(key);
        }
        opened
    };
    lock(&KNOWN)
        .get_or_insert_with(Default::default)
        .insert(ext.to_string(), found);
    found
}

/// What Windows says of a type's pictures, for the rows' icon keys (`hold_core::icons`):
/// read from the caches the listing filled ([`learn_type`]).
pub struct WindowsKinds;

impl hold_core::icons::IconKinds for WindowsKinds {
    fn own_icon(&self, ext: &str) -> bool {
        has_unique_icon(ext)
    }

    fn thumbnail(&self, ext: &str) -> bool {
        has_provider(ext)
    }

    fn known(&self, ext: &str) -> bool {
        is_registered(ext)
    }
}

/// A picture as PNG bytes (straight alpha), for the `hold-icon` protocol.
pub fn png(b: &Bgra) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    if b.data.len() != b.width as usize * b.height as usize * 4 {
        return None;
    }
    let rgba: Vec<u8> = b
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, b.width, b.height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// A picture to make.
pub struct Request {
    /// The asker's number for it, handed back in its [`Response`].
    pub key: u64,
    /// The file, or a [`stand_in`] for a type's icon.
    pub path: PathBuf,
    /// The box it fits in, in pixels: width and height.
    pub bounds: (u32, u32),
    /// Icon or thumbnail.
    pub kind: Kind,
    /// When it was handed to the pool (see `take_next`).
    queued: std::time::Instant,
}

impl Request {
    /// A request, made now.
    pub fn new(key: u64, path: PathBuf, bounds: (u32, u32), kind: Kind) -> Self {
        Self {
            key,
            path,
            bounds,
            kind,
            queued: std::time::Instant::now(),
        }
    }
}

/// What came of a request.
pub struct Response {
    /// The request's number.
    pub key: u64,
    /// The picture, or `None` when the shell had none.
    pub image: Option<Arc<Bgra>>,
    /// The request was dropped before it was made (a backlog too long, a navigation): not a
    /// failure; it may be asked again.
    pub dropped: bool,
}

/// The picture of a worker's request: a thumbnail from Hold's thumbnail files when they
/// have it ([`crate::thumb_disk`]), else made and, when that cost something, written there
/// for next time. Icons are not kept on disk: a type's is made once per run, a file's own is
/// quick.
fn make_or_read(req: &Request) -> Option<Arc<Bgra>> {
    let make = || {
        get_image(&req.path, req.bounds, req.kind)
            .ok()
            .map(Arc::new)
    };
    if req.kind == Kind::Icon {
        return make();
    }
    let Some((store, key)) = crate::thumb_disk::key_for(&req.path, req.bounds.0, req.bounds.1, 1)
    else {
        return make();
    };
    if let Some(b) = crate::thumb_disk::get_safe(&store, &key) {
        return Some(Arc::new(b));
    }
    let started = std::time::Instant::now();
    let made = make();
    if let Some(b) = &made
        && started.elapsed() >= crate::thumb_disk::MIN_COST
    {
        crate::thumb_disk::put_later(store, key, b.clone());
    }
    made
}

/// Requests made within this long of the newest one belong to the same frame of the same
/// view.
const ONE_FRAME: std::time::Duration = std::time::Duration::from_millis(12);

/// The request to serve next: the newest frame's first. Newest first across frames keeps
/// what was scrolled to ahead of what was scrolled past, but a frame asks for its tiles top to
/// bottom, and taken newest first they would fill a freshly opened folder from the bottom
/// row up.
fn take_next(stack: &mut Vec<Request>, quick_only: bool) -> Option<Request> {
    let i = next_index(stack, |r| r.queued, |r| !quick_only || is_quick(r))?;
    Some(stack.remove(i))
}

/// Whether a request is an icon, which the shell makes quickly, rather than a thumbnail,
/// which a handler a program registered may take seconds to make: icons get a worker of
/// their own and never wait behind slow handlers.
fn is_quick(req: &Request) -> bool {
    req.kind == Kind::Icon
}

/// The index `take_next` serves: the first request the caller may take in the newest frame
/// that holds one, so a worker that takes only quick requests keeps the frame order of the
/// rest.
fn next_index<T>(
    stack: &[T],
    at: impl Fn(&T) -> std::time::Instant,
    may_take: impl Fn(&T) -> bool,
) -> Option<usize> {
    let mut end = stack.len();
    while end > 0 {
        let start = frame_start(&stack[..end], &at)?;
        if let Some(i) = (start..end).find(|&i| may_take(&stack[i])) {
            return Some(i);
        }
        end = start;
    }
    None
}

fn frame_start<T>(stack: &[T], at: impl Fn(&T) -> std::time::Instant) -> Option<usize> {
    let newest = at(stack.last()?);
    let mut i = stack.len() - 1;
    while i > 0 && newest.saturating_duration_since(at(&stack[i - 1])) <= ONE_FRAME {
        i -= 1;
    }
    Some(i)
}

/// Takes out the `n` oldest requests for files (the stack is oldest first), keeping the
/// types' icons ([`stand_in`]).
fn drop_oldest_files(stack: &mut Vec<Request>, n: usize) -> Vec<Request> {
    let mut dropped = Vec::new();
    let mut kept = Vec::with_capacity(stack.len());
    for r in stack.drain(..) {
        if dropped.len() < n && !r.path.starts_with(stand_in_dir()) {
            dropped.push(r);
        } else {
            kept.push(r);
        }
    }
    *stack = kept;
    dropped
}

/// How many requests may wait; past it the oldest half (scrolled away) is dropped.
const BACKLOG: usize = 512;

/// The answer to every request, called on the worker that made it.
type OnDone = Arc<dyn Fn(Response) + Send + Sync>;

/// Worker pool for icons and thumbnails. Newest requests are served first (they belong to
/// what the user is looking at right now). The workers run in background mode (lowest CPU
/// and I/O priority), each a COM single-threaded apartment. One worker more than asked for
/// takes only icons ([`is_quick`]): with every worker held by a slow thumbnail handler, the
/// icons of the same folder still fill in.
pub struct ThumbPool {
    stack: Arc<Mutex<Vec<Request>>>,
    wake: Sender<()>,
    /// Wakes the quick worker alone, so it cannot take the wake a slow request sent the others.
    wake_quick: Sender<()>,
    on_done: OnDone,
}

impl ThumbPool {
    /// `workers` workers and the quick one; `on_done` gets every answer, dropped ones too.
    pub fn new(workers: usize, on_done: impl Fn(Response) + Send + Sync + 'static) -> Self {
        let stack: Arc<Mutex<Vec<Request>>> = Arc::new(Mutex::new(Vec::new()));
        let (wake, rx): (Sender<()>, Receiver<()>) = crossbeam_channel::unbounded();
        let (wake_quick, rx_quick): (Sender<()>, Receiver<()>) = crossbeam_channel::unbounded();
        let on_done: OnDone = Arc::new(on_done);
        keep_gdiplus_alive();
        for i in 0..=workers {
            let quick_only = i == workers;
            let stack = stack.clone();
            let rx = if quick_only {
                rx_quick.clone()
            } else {
                rx.clone()
            };
            let on_done = on_done.clone();
            let _ = std::thread::Builder::new()
                .name(if quick_only {
                    "hold-thumb-quick".to_string()
                } else {
                    format!("hold-thumb-{i}")
                })
                .spawn(move || {
                    background_mode(true);
                    // (the shell calls this worker makes run on threads of their own: they
                    // start in background mode too)
                    thumb_limit::set_background(true);
                    ensure_com();
                    while rx.recv().is_ok() {
                        loop {
                            let req = take_next(&mut lock(&stack), quick_only);
                            let Some(req) = req else { break };
                            let image = make_or_read(&req);
                            on_done(Response {
                                key: req.key,
                                image,
                                dropped: false,
                            });
                        }
                    }
                });
        }
        Self {
            stack,
            wake,
            wake_quick,
            on_done,
        }
    }

    /// Queues a request.
    pub fn request(&self, req: Request) {
        let quick = is_quick(&req);
        let mut s = lock(&self.stack);
        // Bound the backlog: drop the oldest (scrolled-away) requests for files. A type's
        // icon stays, as in `clear`: every row of the type waits for it.
        let dropped: Vec<Request> = if s.len() > BACKLOG {
            drop_oldest_files(&mut s, BACKLOG / 2)
        } else {
            Vec::new()
        };
        s.push(req);
        drop(s);
        for d in dropped {
            (self.on_done)(Response {
                key: d.key,
                image: None,
                dropped: true,
            });
        }
        let _ = self.wake.send(());
        if quick {
            let _ = self.wake_quick.send(());
        }
    }

    /// Drops the queued requests for files (a navigation: they were for the folder left),
    /// each answered as dropped. A type's icon ([`stand_in`]) stays: the next folder wants it
    /// too.
    pub fn clear(&self) {
        let dropped: Vec<Request> = {
            let mut stack = lock(&self.stack);
            let (types, files) = stack
                .drain(..)
                .partition(|r: &Request| r.path.starts_with(stand_in_dir()));
            *stack = types;
            files
        };
        for d in dropped {
            (self.on_done)(Response {
                key: d.key,
                image: None,
                dropped: true,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_newest_frame_is_served_first_and_in_the_order_it_asked() {
        use std::time::Instant;
        let t = Instant::now();
        let ms = |n: u64| t + Duration::from_millis(n);
        // an older frame (0..2 ms), then a newer one (100..103 ms) asked top to bottom
        let stack = [ms(0), ms(1), ms(2), ms(100), ms(101), ms(103)];
        assert_eq!(frame_start(&stack, |x| *x), Some(3));
        assert_eq!(frame_start(&stack[..3], |x| *x), Some(0));
        assert_eq!(frame_start(&[ms(5)], |x| *x), Some(0));
        assert_eq!(frame_start::<Instant>(&[], |x| *x), None);
        // the quick worker takes the first quick request of the newest frame that holds one
        let timed = [
            (ms(0), true),
            (ms(100), false),
            (ms(101), true),
            (ms(102), true),
        ];
        assert_eq!(next_index(&timed, |x| x.0, |x| x.1), Some(2));
        assert_eq!(
            next_index(&timed[..2], |x| x.0, |x| x.1),
            Some(0),
            "an older frame still serves"
        );
        assert_eq!(
            next_index(&timed[1..2], |x| x.0, |x| x.1),
            None,
            "nothing quick is waiting"
        );
    }

    #[test]
    fn a_type_whose_icon_is_in_the_file_has_one_per_file() {
        assert!(is_file_icon_value("%1"));
        assert!(is_file_icon_value("\"%1\""));
        assert!(is_file_icon_value("%1,0"));
        assert!(is_file_icon_value("@%1"));
        assert!(!is_file_icon_value(
            r"%SystemRoot%\system32\imageres.dll,-102"
        ));
        assert!(!is_file_icon_value(r"C:\x\app.exe,1"));
        assert!(!is_file_icon_value(""));
        // a text file has one icon for all
        assert!(!registered_per_file_icon("txt"));
        assert!(!registered_per_file_icon(""));
        assert!(!registered_per_file_icon(r"a\b"));
        assert!(has_unique_icon("exe") && has_unique_icon("lnk"));
        assert!(!has_unique_icon("txt"));
    }

    #[test]
    fn a_stand_in_has_the_type_and_nothing_a_windows_name_cannot_hold() {
        assert!(stand_in(true, "txt").ends_with("hold-icon-types/folder"));
        assert!(stand_in(false, "txt").ends_with("item.txt"));
        assert!(stand_in(false, "").ends_with("item"));
        for odd in ["t:x", "a/b", "x?", "..", "a b", "\u{1}"] {
            assert!(stand_in(false, odd).ends_with("item"), "{odd}");
        }
    }

    #[test]
    fn an_icon_is_asked_at_the_next_size_it_comes_in() {
        assert_eq!(icon_step(16), 16);
        assert_eq!(icon_step(24), 24);
        assert_eq!(icon_step(53), 64);
        assert_eq!(icon_step(144), 256);
        assert_eq!(icon_step(300), 300, "bigger than any step: as asked");
        // a tile's icon (72 px) is asked at its own size, at every scale
        assert_eq!(icon_ask(16), 16);
        assert_eq!(icon_ask(24), 24);
        assert_eq!(icon_ask(20), 20);
        assert_eq!(icon_ask(30), 32, "20 px at 150 %: the next step");
        assert_eq!(icon_ask(72), 72);
        assert_eq!(icon_ask(90), 90, "72 px at 125 %");
        assert_eq!(icon_ask(108), 108, "72 px at 150 %");
    }

    /// A picture bigger than asked for is made to fit, with its colours kept right up to a
    /// transparent edge.
    #[test]
    fn a_picture_bigger_than_asked_is_made_to_fit() {
        let (w, h) = (256u32, 256u32);
        let mut data = vec![0u8; (w * h * 4) as usize];
        for y in 37..219u32 {
            for x in 37..219u32 {
                let i = ((y * w + x) * 4) as usize;
                data[i..i + 4].copy_from_slice(&[40, 200, 250, 255]);
            }
        }
        let b = fit_to(
            Bgra {
                width: w,
                height: h,
                data,
            },
            (168, 168),
        );
        assert_eq!((b.width, b.height, b.data.len()), (168, 168, 168 * 168 * 4));
        let at = |x: u32, y: u32| -> [u8; 4] {
            b.data[((y * 168 + x) * 4) as usize..][..4]
                .try_into()
                .unwrap()
        };
        assert_eq!(
            at(84, 84),
            [40, 200, 250, 255],
            "the middle keeps its colour"
        );
        assert_eq!(at(2, 2)[3], 0, "the frame stays transparent");
        let edge = (0..168)
            .map(|x| at(x, 84))
            .find(|p| p[3] > 20 && p[3] < 235)
            .expect("a part see-through pixel on the edge");
        assert!(
            edge[0].abs_diff(40) <= 12
                && edge[1].abs_diff(200) <= 12
                && edge[2].abs_diff(250) <= 12,
            "{edge:?}"
        );
        let small = fit_to(
            Bgra {
                width: 48,
                height: 48,
                data: vec![7; 48 * 48 * 4],
            },
            (168, 168),
        );
        assert_eq!((small.width, small.height, small.data[0]), (48, 48, 7));
    }

    /// A thumbnail fits the tile's art box (96 × 80 at 150 %: 144 × 120) with its shape
    /// kept, whichever side meets the box first.
    #[test]
    fn a_thumbnail_fits_its_box_and_keeps_its_shape() {
        let fit = |w: u32, h: u32| {
            let b = fit_to(
                Bgra {
                    width: w,
                    height: h,
                    data: vec![9; (w * h * 4) as usize],
                },
                (144, 120),
            );
            (b.width, b.height)
        };
        assert_eq!(fit(300, 400), (90, 120), "portrait: its height");
        assert_eq!(fit(400, 300), (144, 108), "landscape: its width");
        assert_eq!(fit(256, 256), (120, 120), "square: the box's height");
        assert_eq!(fit(1600, 900), (144, 81));
        assert_eq!(fit(100, 60), (100, 60), "smaller: as it is");
    }

    /// A bitmap of the shell's that is empty, of a negative width or giant is refused, and
    /// its bytes never overflow.
    #[test]
    fn a_bitmap_s_size_is_checked_before_its_bytes_are_read() {
        assert_eq!(dib_size(16, 16), Some((16, 16, 1024)));
        assert_eq!(dib_size(96, -80), Some((96, 80, 96 * 80 * 4)), "top-down");
        assert_eq!(dib_size(0, 16), None);
        assert_eq!(dib_size(-16, 16), None, "a negative width");
        assert_eq!(dib_size(16, 0), None);
        assert_eq!(dib_size(i32::MAX, i32::MAX), None, "giant");
        assert_eq!(dib_size(4097, 1), None);
        assert_eq!(dib_size(16, i32::MIN), None);
        assert_eq!(dib_size(4096, 4096), Some((4096, 4096, 4096 * 4096 * 4)));
    }

    #[test]
    fn a_picture_goes_out_as_png() {
        let b = Bgra {
            width: 2,
            height: 1,
            data: vec![10, 20, 30, 255, 0, 0, 255, 128],
        };
        let bytes = png(&b).expect("encoded");
        let back = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(back.into_raw(), vec![30, 20, 10, 255, 255, 0, 0, 128]);
    }

    /// The plan's check: a text file's type icon, 16 × 16, is not empty.
    #[test]
    fn a_text_file_s_icon_is_16_pixels_and_not_empty() {
        let img = get_image(&stand_in(false, "txt"), (16, 16), Kind::Icon).expect("an icon");
        assert_eq!((img.width, img.height), (16, 16));
        assert!(
            img.data.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
            "all transparent"
        );
    }

    /// The shell refuses the `\\?\` form of a name and gives, for the plain one, the picture of
    /// the file without the final dot or space: there is no picture of `a.bmp.` to be had.
    #[test]
    fn a_name_ending_in_a_dot_or_a_space_never_gets_another_file_s_picture() {
        let dir = std::env::temp_dir().join(format!("hold-thumbs-dot-{}", std::process::id()));
        let long = crate::wide::verbatim(&dir);
        let _ = std::fs::remove_dir_all(&long);
        let exe = r"C:\Windows\explorer.exe";
        for name in ["a.exe", "a.exe.", "a.exe ", r"d\b.exe", r"d.\b.exe"] {
            let file = long.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::copy(exe, &file).unwrap();
        }
        let picture = |name: &str| get_image(&dir.join(name), (32, 32), Kind::Icon);
        let got = ["a.exe", r"d\b.exe", "a.exe.", "a.exe ", r"d.\b.exe"]
            .map(|name| (name, picture(name).is_ok()));
        let _ = std::fs::remove_dir_all(&long);
        assert_eq!(
            got.map(|(_, ok)| ok),
            [true, true, false, false, false],
            "{got:?}"
        );
    }

    #[test]
    fn icon_for_exe_and_folder() {
        let exe = PathBuf::from(r"C:\Windows\explorer.exe");
        let img = get_image(&exe, (32, 32), Kind::Icon).unwrap();
        assert!(img.width >= 32 && img.height >= 32);
        assert!(img.data.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
        let dir = get_image(Path::new(r"C:\Windows"), (32, 32), Kind::Icon).unwrap();
        assert!(dir.width > 0);
    }

    #[test]
    fn a_type_windows_knows_is_registered_and_another_is_not() {
        assert!(is_registered("txt"));
        assert!(is_registered("exe"));
        assert!(!is_registered("hold-another-unknown-type"));
    }

    #[test]
    fn a_type_has_a_thumbnail_provider_only_when_one_is_registered_for_it() {
        assert!(has_provider("jpg"), "{:?}", provider_of("jpg"));
        assert!(!has_provider("hold-another-unknown-type"));
        assert!(!has_provider(""));
        assert!(!has_provider(r"a\b"));
    }

    /// What a test pool saw: each answer's number and whether it was dropped.
    fn pool(workers: usize) -> (ThumbPool, Receiver<(u64, bool)>) {
        let (tx, seen) = crossbeam_channel::unbounded();
        let pool = ThumbPool::new(workers, move |r| {
            let _ = tx.send((r.key, r.dropped));
        });
        (pool, seen)
    }

    const WAIT: Duration = Duration::from_secs(30);

    #[test]
    fn every_request_is_answered_and_an_icon_is_made() {
        let (pool, seen) = pool(1);
        pool.request(Request::new(
            7,
            stand_in(false, "txt"),
            (16, 16),
            Kind::Icon,
        ));
        assert_eq!(seen.recv_timeout(WAIT).unwrap(), (7, false));
    }

    /// A navigation drops what was queued for the folder left: every request is still
    /// answered, so no view waits for good.
    #[test]
    fn clear_answers_the_queued_requests_as_dropped() {
        // no worker takes anything: the quick one is the only worker, and these are thumbnails
        let (pool, seen) = pool(0);
        for key in 1..=3 {
            pool.request(Request::new(
                key,
                std::env::temp_dir().join("hold-no-such-file.jpg"),
                (96, 80),
                Kind::Thumbnail,
            ));
        }
        // a type's icon stays queued (a thumbnail of a stand-in: no worker takes it either)
        pool.request(Request::new(
            9,
            stand_in(false, "jpg"),
            (96, 80),
            Kind::Thumbnail,
        ));
        pool.clear();
        let mut answers: Vec<_> = (0..3).map(|_| seen.recv_timeout(WAIT).unwrap()).collect();
        answers.sort_unstable();
        assert_eq!(answers, vec![(1, true), (2, true), (3, true)]);
        assert!(
            seen.recv_timeout(Duration::from_millis(200)).is_err(),
            "the type's stays"
        );
    }

    /// A backlog too long drops the oldest requests for files, never a type's icon.
    #[test]
    fn a_backlog_too_long_keeps_the_types_icons() {
        let (pool, seen) = pool(0);
        // a type's icon first, the oldest of all (a thumbnail of a stand-in: no worker takes it)
        pool.request(Request::new(
            0,
            stand_in(false, "jpg"),
            (96, 80),
            Kind::Thumbnail,
        ));
        let file = std::env::temp_dir().join("hold-no-such-file.jpg");
        for key in 1..=(BACKLOG as u64 + 1) {
            pool.request(Request::new(key, file.clone(), (96, 80), Kind::Thumbnail));
        }
        let mut answers: Vec<_> =
            std::iter::from_fn(|| seen.recv_timeout(Duration::from_millis(200)).ok()).collect();
        answers.sort_unstable();
        assert_eq!(
            answers,
            (1..=(BACKLOG as u64 / 2))
                .map(|k| (k, true))
                .collect::<Vec<_>>(),
            "the oldest files' requests, dropped"
        );
    }

    /// A file's own icon is asked under the time limit too: a shortcut to a share that
    /// does not answer cannot hold a worker.
    #[test]
    fn a_file_s_icon_is_made_under_the_time_limit() {
        let exe = PathBuf::from(r"C:\Windows\explorer.exe");
        // (the first icon of the process is a call of its own)
        wake_icons();
        let calls = thumb_limit::calls_from_this_thread();
        let img = get_image(&exe, (32, 32), Kind::Icon).unwrap();
        assert!(img.width > 0);
        assert_eq!(
            thumb_limit::calls_from_this_thread(),
            calls + 1,
            "the icon was asked on a thread of the time limit's"
        );
        // a type's icon is drawn from its stand-in at once, on the caller's thread
        let _ = get_image(&stand_in(false, "txt"), (16, 16), Kind::Icon).unwrap();
        assert_eq!(thumb_limit::calls_from_this_thread(), calls + 1);
    }

    /// A shell that hangs at the first icon holds the others back for the time limit only.
    #[test]
    fn a_first_icon_that_never_comes_holds_nobody_for_good() {
        let once = std::sync::Once::new();
        let (free, hung) = std::sync::mpsc::channel::<()>();
        let hung = Mutex::new(hung);
        let path = Path::new(r"Z:\hold-test-first-icon");
        let at = std::time::Instant::now();
        std::thread::scope(|s| {
            let job = move || {
                let _ = lock(&hung).recv_timeout(Duration::from_secs(60));
            };
            s.spawn(|| alone_first(&once, Duration::from_millis(100), path, job));
            s.spawn(|| {
                while !once.is_completed() && at.elapsed() < Duration::from_secs(20) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                alone_first(&once, Duration::ZERO, path, || panic!("once only"));
            });
        });
        assert!(at.elapsed() < Duration::from_secs(20), "{:?}", at.elapsed());
        drop(free);
    }

    /// The first icons of a process, asked by four workers at once, all come, and right: Hold's own
    /// start. Each round is a process of its own, for only its first icons could fail.
    #[test]
    fn the_first_icons_of_a_process_all_come() {
        const CHILD: &str = "HOLD_TEST_FIRST_ICONS";
        if std::env::var_os(CHILD).is_none() {
            for round in 0..5 {
                let name = "thumbs::tests::the_first_icons_of_a_process_all_come";
                let ended = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", name, "--nocapture"])
                    .env(CHILD, "1")
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&ended.stderr);
                assert!(ended.status.success(), "round {round}: {said}");
            }
            return;
        }
        let types = ["png", "7z", "docx", "txt", "jpg", "pdf", "zip", "md"];
        let icon = |ext: &str| {
            get_image(&stand_in(false, ext), (16, 16), Kind::Icon)
                .map(|b| b.data)
                .map_err(|e| e.code())
        };
        let start = std::sync::Barrier::new(4);
        let first: Vec<_> = std::thread::scope(|s| {
            let asks: Vec<_> = types
                .chunks(2)
                .map(|some| {
                    let (start, icon) = (&start, &icon);
                    s.spawn(move || {
                        ensure_com();
                        start.wait();
                        some.iter().map(|t| (*t, icon(t))).collect::<Vec<_>>()
                    })
                })
                .collect();
            asks.into_iter().flat_map(|a| a.join().unwrap()).collect()
        });
        for (ext, got) in first {
            assert!(got.is_ok(), "{ext}: {got:?}");
            assert!(got == icon(ext), "{ext}: another picture later");
        }
    }
}
