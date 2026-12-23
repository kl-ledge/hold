//! An image's format and size, read from its first bytes.

/// The MIME type of an image the view can draw, told by how it starts.
pub(super) fn mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if is_bmp(head) {
        Some("image/bmp")
    } else if head.starts_with(b"\0\0\x01\0") && head.get(4..6).is_some_and(|n| n != b"\0\0") {
        Some("image/x-icon")
    } else {
        None
    }
}

/// Whether a lower-case extension is an image only the shell's thumbnail can show.
pub(super) fn is_shell_ext(ext: &str) -> bool {
    matches!(
        ext,
        "heic" | "heif" | "hif" | "avif" | "jxl" | "tif" | "tiff" | "psd" | "psb"
            // camera raw
            | "arw" | "cr2" | "cr3" | "crw" | "dng" | "nef" | "nrw" | "orf" | "pef" | "raf"
            | "raw" | "rw2" | "sr2" | "srf" | "srw"
    )
}

/// The width and height of a PNG, JPEG, GIF, WebP, BMP or ICO, in pixels; `None` for
/// anything else, or when `head` stops before them.
pub fn image_size(head: &[u8]) -> Option<(u32, u32)> {
    match mime(head)? {
        "image/png" => {
            (head.get(12..16)? == b"IHDR").then_some(())?;
            Some((
                u32::from_be_bytes(bytes(head, 16)?),
                u32::from_be_bytes(bytes(head, 20)?),
            ))
        }
        "image/jpeg" => jpeg(head),
        "image/gif" => Some((le16(head, 6)?, le16(head, 8)?)),
        "image/webp" => webp(head),
        "image/bmp" => bmp(head),
        "image/x-icon" => ico(head),
        _ => None,
    }
}

/// `BM` alone starts many a text: the reserved bytes and the header's size must agree.
fn is_bmp(head: &[u8]) -> bool {
    head.starts_with(b"BM")
        && head.get(6..10) == Some(&[0; 4])
        && bytes(head, 14)
            .map(u32::from_le_bytes)
            .is_some_and(|header| matches!(header, 12 | 40 | 52 | 56 | 64 | 108 | 124))
}

/// The `N` bytes at `at`, if `head` goes that far.
fn bytes<const N: usize>(head: &[u8], at: usize) -> Option<[u8; N]> {
    head.get(at..)?.first_chunk().copied()
}

fn le16(head: &[u8], at: usize) -> Option<u32> {
    bytes(head, at).map(|b| u16::from_le_bytes(b).into())
}

fn le24(head: &[u8], at: usize) -> Option<u32> {
    bytes(head, at).map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]))
}

/// The size in the first frame header: the segments before it are stepped over, the EXIF
/// thumbnail with them.
fn jpeg(head: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at| bytes(head, at).map(u16::from_be_bytes);
    let mut at = 2;
    loop {
        (*head.get(at)? == 0xff).then_some(())?;
        let marker = *head.get(at + 1)?;
        match marker {
            // a fill byte
            0xff => at += 1,
            // markers without a length
            0x01 | 0xd0..=0xd8 => at += 2,
            // the picture or its end, and no frame before
            0xd9 | 0xda => return None,
            // a frame header (C4, C8 and CC are tables and an extension)
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                return Some((be16(at + 7)?.into(), be16(at + 5)?.into()));
            }
            _ => {
                let length = be16(at + 2)?;
                (length >= 2).then_some(())?;
                at += 2 + usize::from(length);
            }
        }
    }
}

/// The first chunk of a WebP: lossy, lossless or extended.
fn webp(head: &[u8]) -> Option<(u32, u32)> {
    match head.get(12..16)? {
        b"VP8 " => {
            (head.get(23..26)? == b"\x9d\x01\x2a").then_some(())?;
            Some((le16(head, 26)? & 0x3fff, le16(head, 28)? & 0x3fff))
        }
        b"VP8L" => {
            (*head.get(20)? == 0x2f).then_some(())?;
            let bits = u32::from_le_bytes(bytes(head, 21)?);
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8X" => Some((le24(head, 24)? + 1, le24(head, 27)? + 1)),
        _ => None,
    }
}

/// A negative height stands for rows stored from the top.
fn bmp(head: &[u8]) -> Option<(u32, u32)> {
    if u32::from_le_bytes(bytes(head, 14)?) == 12 {
        return Some((le16(head, 18)?, le16(head, 20)?));
    }
    let signed = |at| {
        bytes(head, at)
            .map(i32::from_le_bytes)
            .map(i32::unsigned_abs)
    };
    Some((signed(18)?, signed(22)?))
}

/// The largest of an icon's pictures; a side of 0 stands for 256.
fn ico(head: &[u8]) -> Option<(u32, u32)> {
    let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
    let (entries, _) = head.get(6..)?.as_chunks::<16>();
    entries
        .iter()
        .take(le16(head, 4)? as usize)
        .map(|entry| (side(entry[0]), side(entry[1])))
        .max_by_key(|(w, h)| w * h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLES: [(&[u8], (u32, u32)); 9] = [
        // PNG
        (
            b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x20\0\0\0\x11\xdc",
            (8192, 4572),
        ),
        // JPEG: an APP0 segment, a fill byte, then a progressive frame
        (
            b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc2\0\x11\x08\x01\x02\x03\x04",
            (772, 258),
        ),
        // GIF
        (b"GIF89a\x40\x01\xf0\0", (320, 240)),
        // WebP, lossy
        (
            b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x40\x01\xf0\0",
            (320, 240),
        ),
        // WebP, lossless
        (
            b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\x3f\xc1\x3b\0",
            (320, 240),
        ),
        // WebP, extended
        (
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x3f\x01\0\xef\0\0",
            (320, 240),
        ),
        // BMP, stored top-down
        (
            b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x40\x01\0\0\x10\xff\xff\xff",
            (320, 240),
        ),
        // BMP, the old OS/2 header
        (
            b"BM\0\0\0\0\0\0\0\0\x1a\0\0\0\x0c\0\0\0\x40\x01\xf0\0",
            (320, 240),
        ),
        // ICO: the largest of its pictures, 0 standing for 256
        (
            b"\0\0\x01\0\x02\0\x10\x10\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0",
            (256, 256),
        ),
    ];

    #[test]
    fn sizes_of_each_format() {
        for (head, size) in SAMPLES {
            assert_eq!(image_size(head), Some(size), "{head:?}");
        }
    }

    #[test]
    fn a_cut_or_broken_head_has_no_size() {
        for (head, _) in SAMPLES {
            for len in 0..head.len() {
                // never a panic, wherever the head stops
                // (the ICO may still know its first picture)
                let _ = image_size(&head[..len]);
            }
            assert_eq!(image_size(&head[..8]), None, "{head:?}");
        }
        assert_eq!(image_size(b""), None);
        assert_eq!(image_size(b"bonjour"), None);
        assert_eq!(image_size(b"\xff\xd8\xff\xe0\0\0"), None, "a length of 0");
        assert_eq!(image_size(b"\xff\xd8\xff\xda\0\x02"), None, "no frame");
        assert_eq!(image_size(b"\xff\xd8\xff\xe0\xff\xff"), None);
        assert_eq!(image_size(b"\0\0\x01\0\0\0\0\0\0\0"), None, "no picture");
    }
}
