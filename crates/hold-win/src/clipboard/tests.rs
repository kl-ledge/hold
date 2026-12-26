// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/clipboard.rs at 00303a5 (its tests), adapted for Hold.

//! The clipboard against the real one, on the owner's PC too: each test that writes it
//! keeps what was there and puts it back ([`Kept`]), one test at a time.

use super::*;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use windows::Win32::System::DataExchange::EnumClipboardFormats;

/// The tests that write the clipboard take turns.
static CLIPBOARD_TESTS: Mutex<()> = Mutex::new(());

/// Runs `f` on the clipboard thread with its window, and waits for its answer.
fn on_clipboard<R: Send + 'static>(f: impl FnOnce(HWND) -> R + Send + 'static) -> R {
    let (tx, rx) = std::sync::mpsc::channel();
    crate::sta::run_clipboard(move |owner| {
        let _ = tx.send(f(owner));
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("the clipboard thread answers")
}

/// What the clipboard held before a test: each format whose data is a memory block, as
/// bytes (the system's pictures as handles are made again from their DIB form). Put back
/// when dropped.
struct Kept(Vec<(u32, Vec<u8>)>);

/// Formats whose data is a GDI or metafile handle, not a memory block.
fn is_handle_format(f: u32) -> bool {
    // CF_BITMAP, CF_METAFILEPICT, CF_PALETTE, CF_ENHMETAFILE, CF_OWNERDISPLAY,
    // CF_DSPBITMAP, CF_DSPMETAFILEPICT, CF_DSPENHMETAFILE, and the private GDI range
    matches!(f, 2 | 3 | 9 | 14 | 0x80 | 0x82 | 0x83 | 0x8E) || (0x300..=0x3FF).contains(&f)
}

impl Kept {
    fn take() -> Self {
        Kept(on_clipboard(|owner| {
            let Ok(_g) = open(owner) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            let mut f = 0;
            loop {
                // SAFETY: the clipboard is open; each block is locked, copied and
                // unlocked while it stays open.
                // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-enumclipboardformats
                unsafe {
                    f = EnumClipboardFormats(f);
                    if f == 0 {
                        break;
                    }
                    if is_handle_format(f) {
                        continue;
                    }
                    let Ok(h) = GetClipboardData(f) else { continue };
                    let hg = HGLOBAL(h.0);
                    let n = GlobalSize(hg);
                    let p = GlobalLock(hg) as *const u8;
                    if p.is_null() {
                        continue;
                    }
                    out.push((f, std::slice::from_raw_parts(p, n).to_vec()));
                    let _ = GlobalUnlock(hg);
                }
            }
            out
        }))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let kept = std::mem::take(&mut self.0);
        on_clipboard(move |owner| {
            let Ok(_g) = open(owner) else { return };
            // SAFETY: the clipboard is open.
            unsafe {
                let _ = EmptyClipboard();
                for (f, bytes) in &kept {
                    let _ = put(*f, bytes);
                }
            }
        });
    }
}

/// A folder of the test's own, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let b = std::env::temp_dir().join(format!("hold-clip-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&b);
        std::fs::create_dir_all(&b).unwrap();
        Scratch(b)
    }

    fn file(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, name).unwrap();
        p
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The raw "Preferred DropEffect" on the clipboard.
fn drop_effect(owner: HWND) -> Option<u32> {
    let _g = open(owner).ok()?;
    // SAFETY: the clipboard is open; its block is read while locked.
    unsafe {
        let h = GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))).ok()?;
        let hg = HGLOBAL(h.0);
        let p = GlobalLock(hg) as *const u32;
        if p.is_null() {
            return None;
        }
        let v = p.read_unaligned();
        let _ = GlobalUnlock(hg);
        Some(v)
    }
}

/// The Unicode text on the clipboard.
fn text(owner: HWND) -> Option<String> {
    let _g = open(owner).ok()?;
    // SAFETY: the clipboard is open; its block is read while locked.
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let hg = HGLOBAL(h.0);
        let n = GlobalSize(hg) / 2;
        let p = GlobalLock(hg) as *const u16;
        if p.is_null() {
            return None;
        }
        let s = crate::wide::from_wide(std::slice::from_raw_parts(p, n));
        let _ = GlobalUnlock(hg);
        Some(s)
    }
}

#[test]
fn clipboard_round_trip_copy_and_cut() {
    let _turn = crate::ops::fileops::lock(&CLIPBOARD_TESTS);
    let scratch = Scratch::new("trip");
    let files = vec![scratch.file("rapport.pdf"), scratch.file("été 2026.txt")];
    let _kept = Kept::take();

    let given = files.clone();
    let (read, effect) = on_clipboard(move |owner| {
        set_files(owner, &given, Transfer::Copy).unwrap();
        (get_files(owner).unwrap(), drop_effect(owner))
    });
    assert!(has_files() && paste_kind() == PasteKind::Files);
    assert_eq!(read, Some((files.clone(), Transfer::Copy)));
    assert_eq!(
        effect,
        Some(DROPEFFECT_COPY | DROPEFFECT_LINK),
        "as Explorer's copy"
    );

    let given = files.clone();
    let (read, effect) = on_clipboard(move |owner| {
        set_files(owner, &given, Transfer::Move).unwrap();
        (get_files(owner).unwrap(), drop_effect(owner))
    });
    assert_eq!(
        read,
        Some((files, Transfer::Move)),
        "a cut is read back as a move"
    );
    assert_eq!(effect, Some(DROPEFFECT_MOVE));

    let before = sequence();
    on_clipboard(|owner| clear(owner).unwrap());
    assert_ne!(sequence(), before, "the clipboard changed");
    assert!(!has_files() && paste_kind() == PasteKind::Nothing);
    assert_eq!(on_clipboard(|owner| get_files(owner).unwrap()), None);
}

#[test]
fn clipboard_text_paths_crlf() {
    let _turn = crate::ops::fileops::lock(&CLIPBOARD_TESTS);
    let _kept = Kept::take();
    let read = on_clipboard(|owner| {
        set_text(owner, "D:\\Projets\\été\nD:\\Projets\\b.txt").unwrap();
        text(owner)
    });
    assert_eq!(
        read.as_deref(),
        Some("D:\\Projets\\été\r\nD:\\Projets\\b.txt")
    );
    assert!(!has_files(), "text is not files");
    assert_eq!(crlf("a\r\nb\nc\rd"), "a\r\nb\r\nc\r\nd");
    assert_eq!(crlf("seul"), "seul");
}

#[test]
fn item_list_names_the_folder_then_each_item() {
    let scratch = Scratch::new("cida");
    let (a, b) = (scratch.file("a.txt"), scratch.file("b.txt"));
    let cida = shell_id_list(&[a.clone(), b]).expect("two files of one folder");
    let u = |i: usize| u32::from_le_bytes(cida[i..i + 4].try_into().unwrap());
    assert_eq!(u(0), 2);
    assert_eq!(
        u(4) as usize,
        16,
        "the folder's list follows the three offsets"
    );
    assert!(u(8) > u(4) && u(12) > u(8) && (u(12) as usize) < cida.len());
    // files of different folders cannot share a list
    let elsewhere = scratch
        .0
        .parent()
        .unwrap_or(Path::new("C:\\"))
        .join("x.txt");
    assert!(shell_id_list(&[a, elsewhere]).is_none());
}
