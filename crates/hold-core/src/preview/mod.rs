//! What a preview shows of a file: which kind of content it is, its text once decoded, the
//! size of an image and the name of its type. Pure: the engine reads the bytes.

mod fiche;
mod image;
mod media;
mod text;

pub use fiche::type_name;
pub use image::image_size;
pub use media::{Media, MediaFacts, is_media_ext, media_facts};
pub use text::{Encoding, Text, decode, decode_as, forced, truncated_line};
pub(crate) use text::{UTF8_BOM, UTF16_BE_BOM, UTF16_LE_BOM, utf8, windows_1252};

use crate::entry::{EntryKind, split_name_and_ext};

/// How much of a text file is shown.
pub const TEXT_MAX: u64 = 2 << 20;
/// The most of an image of a server (SFTP, FTP, S3) the previews read; past it, its details.
/// (A text of a server is read as far as [`TEXT_MAX`], as one of the disk.)
pub const REMOTE_IMAGE_MAX: u64 = 16 << 20;
/// Above this size, the view does not draw an image itself.
pub const IMAGE_MAX_BYTES: u64 = 64 << 20;
/// Above this many pixels, the view does not draw an image itself.
pub const IMAGE_MAX_PIXELS: u64 = 50_000_000;

/// The most the quick view decodes of a file of an archive; past it, only its details show. Up to
/// that size it is kept in memory.
pub const MEMBER_QUICK_MAX: u64 = 64 << 20;
/// The same, for the viewer.
pub const MEMBER_VIEWER_MAX: u64 = 512 << 20;
/// The most of a video or a sound of an archive that is unpacked to be played, in either view
/// (decision 171); past it, « Trop gros pour l’aperçu dans une archive (2,1 Go). ».
pub const MEMBER_MEDIA_MAX: u64 = 512 << 20;

/// Whether a video or a sound shows its player (decisions 167 and 168). The view has one since
/// lot 8, PR 17 (decisions 185 to 189); `false` would show their details only, as before.
pub const SHOW_MEDIA: bool = true;

/// How a file's content is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text and code.
    Text,
    /// An image the view draws itself, with its MIME type.
    Image(&'static str),
    /// An image shown as the shell's thumbnail: a format the view cannot draw, or too big.
    ShellImage,
    /// A PDF.
    Pdf,
    /// A video or a sound (decision 168), whether the WebView reads it or not.
    Media(Media),
    /// Anything else: only its details are shown.
    Other,
}

/// What a file is, from its name, its size and `head`, its first 64 KiB. The content
/// decides, the extension only for SVG and shell images.
pub fn kind_of(name: &str, size: u64, head: &[u8]) -> Kind {
    if let Some(mime) = image::mime(head) {
        let pixels = image_size(head).map_or(0, |(w, h)| u64::from(w) * u64::from(h));
        return drawn(mime, size, pixels);
    }
    if head.starts_with(b"%PDF-") {
        return Kind::Pdf;
    }
    if let Some(found) = media::media(head) {
        return Kind::Media(found);
    }
    let ext = split_name_and_ext(name, EntryKind::File).1.to_lowercase();
    if image::is_shell_ext(&ext) {
        Kind::ShellImage
    } else if !text::is_text(head) {
        Kind::Other
    } else if ext == "svg" {
        drawn("image/svg+xml", size, 0)
    } else {
        Kind::Text
    }
}

/// An image the view can read, unless it is too big for it.
fn drawn(mime: &'static str, size: u64, pixels: u64) -> Kind {
    if size > IMAGE_MAX_BYTES || pixels > IMAGE_MAX_PIXELS {
        Kind::ShellImage
    } else {
        Kind::Image(mime)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0";

    fn kind(name: &str, head: &[u8]) -> Kind {
        kind_of(name, head.len() as u64, head)
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut head = PNG.to_vec();
        head[16..20].copy_from_slice(&width.to_be_bytes());
        head[20..24].copy_from_slice(&height.to_be_bytes());
        head
    }

    #[test]
    fn content_beats_extension() {
        assert_eq!(kind("note.txt", PNG), Kind::Image("image/png"));
        assert_eq!(kind("photo.png", b"bonjour"), Kind::Text);
        assert_eq!(
            kind("a.bin", b"\xff\xd8\xff\xe0"),
            Kind::Image("image/jpeg")
        );
        assert_eq!(kind("a", b"GIF89a\x01\0\x01\0"), Kind::Image("image/gif"));
        assert_eq!(kind("a", b"GIF87a\x01\0\x01\0"), Kind::Image("image/gif"));
        assert_eq!(
            kind("a", b"RIFF\0\0\0\0WEBPVP8 "),
            Kind::Image("image/webp")
        );
        assert_eq!(
            kind("a", b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0"),
            Kind::Image("image/bmp")
        );
        assert_eq!(
            kind("a", b"\0\0\x01\0\x01\0\x10\x10\0\0"),
            Kind::Image("image/x-icon")
        );
        assert_eq!(kind("a.txt", b"%PDF-1.7\n"), Kind::Pdf);
        assert_eq!(kind("a.pdf", b"bonjour"), Kind::Text);
        assert_eq!(
            kind("notes.txt", b"BMW et Citroen, deux marques"),
            Kind::Text,
            "two letters are not a bitmap"
        );
    }

    #[test]
    fn videos_and_sounds_by_their_content() {
        let wav = Kind::Media(Media {
            mime: "audio/wav",
            video: false,
        });
        assert_eq!(kind("a", b"RIFF\0\0\0\0WAVEfmt "), wav);
        assert_eq!(
            kind("notes.txt", b"RIFF\0\0\0\0WAVEfmt "),
            wav,
            "the content decides"
        );
        let mp4 = b"\0\0\0\x20ftypisom\0\0\x02\0";
        let video = Kind::Media(Media {
            mime: "video/mp4",
            video: true,
        });
        assert_eq!(kind("film.bin", mp4), video);
        assert_eq!(
            kind_of("film.mp4", 40 << 30, mp4),
            video,
            "no size is too big"
        );
        assert_eq!(
            kind("film.mp4", b"bonjour"),
            Kind::Text,
            "nor the extension"
        );
        assert_eq!(
            kind("a.heic", b"\0\0\0\x20ftypheic\0\0\0\0"),
            Kind::ShellImage
        );
        // (review of PR 16, B1: a Canon RAW is an ISO file too, and keeps its picture)
        let cr3 = b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom";
        assert_eq!(kind_of("IMG_0001.CR3", 30 << 20, cr3), Kind::ShellImage);
        // (and m1: a text that begins with the letters of a tag stays a text)
        let notes = "ID3 : les balises à vérifier\r\n".as_bytes();
        assert_eq!(kind("notes.txt", notes), Kind::Text);
    }

    #[test]
    fn nul_byte_is_not_text() {
        assert_eq!(kind("a.txt", b"ab\0cd"), Kind::Other);
        assert_eq!(kind("a.txt", b"\xff\xfea\0b\0"), Kind::Text, "UTF-16 LE");
        assert_eq!(kind("a.txt", b"\xfe\xff\0a\0b"), Kind::Text, "UTF-16 BE");
        assert_eq!(kind("a.txt", b""), Kind::Text);
    }

    #[test]
    fn svg_is_an_image_html_is_text() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>";
        assert_eq!(kind("logo.SVG", svg), Kind::Image("image/svg+xml"));
        assert_eq!(kind("page.html", b"<!DOCTYPE html>"), Kind::Text);
        assert_eq!(kind("lisez.md", b"# Titre"), Kind::Text);
        assert_eq!(kind("faux.svg", b"\0\x01"), Kind::Other);
        assert_eq!(
            kind_of("logo.svg", IMAGE_MAX_BYTES + 1, svg),
            Kind::ShellImage
        );
    }

    #[test]
    fn over_50_megapixels_is_shell_image() {
        let at = png(10_000, 5_000);
        assert_eq!(kind("a.png", &at), Kind::Image("image/png"), "50 Mpx fits");
        assert_eq!(kind("a.png", &png(10_000, 5_001)), Kind::ShellImage);
        assert_eq!(kind("a.png", &png(u32::MAX, u32::MAX)), Kind::ShellImage);
        assert_eq!(
            kind_of("a.png", IMAGE_MAX_BYTES, PNG),
            Kind::Image("image/png")
        );
        assert_eq!(kind_of("a.png", IMAGE_MAX_BYTES + 1, PNG), Kind::ShellImage);
        assert_eq!(
            kind("a.jpg", b"\xff\xd8\xff\xe0\xff\xff"),
            Kind::Image("image/jpeg"),
            "an unknown size does not send it to the shell"
        );
    }

    #[test]
    fn heic_tiff_raw_psd_are_shell_images() {
        for name in [
            "a.heic", "a.HEIF", "a.tif", "a.tiff", "a.cr2", "a.nef", "a.arw", "a.dng", "a.psd",
        ] {
            assert_eq!(kind(name, b"II*\0\x08\0\0\0"), Kind::ShellImage, "{name}");
        }
        assert_eq!(
            kind("tif", b"\0\0"),
            Kind::Other,
            "a name, not an extension"
        );
    }

    #[test]
    fn type_names() {
        assert_eq!(type_name("photo.png", false), "Image PNG");
        assert_eq!(type_name("IMG_1.HEIC", false), "Image HEIC");
        assert_eq!(type_name("logo.svg", false), "Image SVG");
        assert_eq!(type_name("film.mkv", false), "Fichier MKV");
        assert_eq!(type_name("LICENSE", false), "Fichier");
        assert_eq!(type_name(".gitignore", false), "Fichier");
        assert_eq!(type_name("dossier.png", true), "Dossier");
    }
}
