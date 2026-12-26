//! A video's or a sound's format, read from its first bytes (decision 168): every container
//! Windows knows, those the WebView does not read too; the view asks it whether it reads
//! the type (`canPlayType`).

use crate::format::NBSP;
use crate::messages::dimensions_fact;

/// A video or a sound, by its container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Media {
    /// Its MIME type, as the view asks the WebView with it.
    pub mime: &'static str,
    /// A video (shown in a `<video>`); `false`: a sound.
    pub video: bool,
}

/// The container of a video or a sound, told by how it starts; `None` for anything else.
pub(super) fn media(head: &[u8]) -> Option<Media> {
    let (video, sound) = (
        |mime| Some(Media { mime, video: true }),
        |mime| Some(Media { mime, video: false }),
    );
    if head.get(4..8) == Some(b"ftyp") {
        return iso(head.get(8..12)?);
    }
    if head.starts_with(b"\x1a\x45\xdf\xa3") {
        // (the EBML header, with its document's type, comes first)
        let start = &head[..head.len().min(64)];
        let has = |word: &[u8]| start.windows(word.len()).any(|w| w == word);
        return if has(b"webm") {
            video("video/webm")
        } else if has(b"matroska") {
            video("video/x-matroska")
        } else {
            None
        };
    }
    if head.starts_with(b"RIFF") {
        return match head.get(8..12)? {
            b"WAVE" => sound("audio/wav"),
            b"AVI " => video("video/x-msvideo"),
            _ => None,
        };
    }
    if head.starts_with(ASF) {
        return video("video/x-ms-asf");
    }
    if head.starts_with(b"OggS") {
        let start = &head[..head.len().min(64)];
        let theora = start.windows(6).any(|w| w == b"theora");
        return if theora {
            video("video/ogg")
        } else {
            sound("audio/ogg")
        };
    }
    if head.starts_with(b"fLaC") {
        return sound("audio/flac");
    }
    if is_id3(head) {
        return sound("audio/mpeg");
    }
    frame(head)
}

/// The first bytes of an ASF file (WMV, WMA): its header object's GUID.
const ASF: &[u8] = b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c";

/// An ID3v2 tag's header: `ID3`, a version of 2 to 4, a revision, flags, then a size in four bytes of
/// seven bits each. (A text that begins with the letters is no tag.)
fn is_id3(head: &[u8]) -> bool {
    match head.get(..10) {
        Some([b'I', b'D', b'3', version, revision, _, size @ ..]) => {
            (2..=4).contains(version) && *revision != 0xFF && size.iter().all(|b| *b < 0x80)
        }
        _ => false,
    }
}

/// An ISO file (`ftyp`) by its major brand: only the brands of videos and sounds are. Other ISO files
/// are pictures (HEIF, AVIF, a Canon RAW's `crx `, JPEG 2000) or what nobody plays.
fn iso(brand: &[u8]) -> Option<Media> {
    let (mime, video) = match brand {
        b"M4A " | b"M4B " | b"M4P " => ("audio/mp4", false),
        b"qt  " => ("video/quicktime", true),
        [b'3', b'g', ..] => ("video/3gpp", true),
        b"isom" | b"iso2" | b"iso3" | b"iso4" | b"iso5" | b"iso6" | b"mp41" | b"mp42" | b"mp71"
        | b"avc1" | b"dash" | b"M4V " | b"M4VH" | b"M4VP" | b"f4v " | b"f4p " | b"mmp4"
        | b"MSNV" | b"NDAS" | b"XAVC" => ("video/mp4", true),
        _ => return None,
    };
    Some(Media { mime, video })
}

/// An MP3's or an AAC's first frame, with no tag before it: its header's fields must all be
/// valid, which few other files' first bytes are.
fn frame(head: &[u8]) -> Option<Media> {
    let &[0xff, b1, b2, ..] = head else {
        return None;
    };
    if b1 & 0xe0 != 0xe0 {
        return None;
    }
    let (version, layer) = ((b1 >> 3) & 3, (b1 >> 1) & 3);
    if layer == 0 {
        // (ADTS: MPEG-4 or MPEG-2 AAC, a layer of 0)
        let rate = (b2 >> 2) & 0xf;
        return (version & 2 == 2 && rate < 13).then_some(Media {
            mime: "audio/aac",
            video: false,
        });
    }
    let (bitrate, rate) = (b2 >> 4, (b2 >> 2) & 3);
    // (layer I is all but gone, and its header is a UTF-16 text's mark: FF FE)
    let valid = version != 1 && layer != 3 && bitrate != 0 && bitrate != 0xf && rate != 3;
    valid.then_some(Media {
        mime: "audio/mpeg",
        video: false,
    })
}

/// Whether a lower-case extension is a video's or a sound's: in an archive, the one hint at
/// what a file is before it is unpacked (decision 171).
pub fn is_media_ext(ext: &str) -> bool {
    matches!(
        ext,
        "mp4"
            | "m4v"
            | "mov"
            | "qt"
            | "3gp"
            | "3g2"
            | "webm"
            | "mkv"
            | "mka"
            | "avi"
            | "wmv"
            | "asf"
            | "wma"
            | "mp3"
            | "m4a"
            | "m4b"
            | "aac"
            | "wav"
            | "ogg"
            | "oga"
            | "ogv"
            | "opus"
            | "flac"
    )
}

/// What Windows tells of a video or a sound (its property store, decision 169), as it gives
/// it; all of it may be missing: then the details have none of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaFacts {
    /// Its length, in 100 ns.
    pub duration: Option<u64>,
    /// A video's width and height, in pixels.
    pub size: Option<(u32, u32)>,
    /// A video's codec: Media Foundation's subtype, `{34363248-0000-0010-8000-00AA00389B71}`.
    pub video_codec: Option<String>,
    /// A sound's codec, the same way (`{00001610-…}` for AAC).
    pub audio_codec: Option<String>,
    /// How many channels the sound has.
    pub channels: Option<u32>,
    /// Its sample rate, in Hz.
    pub sample_rate: Option<u32>,
    /// A sound's bitrate, in bits per second.
    pub bitrate: Option<u32>,
}

/// A codec's name from its Media Foundation subtype; `None` when it is not one Hold names.
fn codec_name(subtype: &str, video: bool) -> Option<String> {
    let upper = subtype.to_ascii_uppercase();
    let named = match upper.as_str() {
        "{A7FB87AF-2D02-42FB-A4D4-05CD93843BDD}" => Some("E-AC-3"),
        "{E06D802C-DB46-11CF-B4D1-00805F6CBBEA}" => Some("AC-3"),
        "{E06D8026-DB46-11CF-B4D1-00805F6CBBEA}" => Some("MPEG-2"),
        _ => None,
    };
    if let Some(name) = named {
        return Some(name.into());
    }
    // (the others: a FourCC or a WAVE tag, then Media Foundation's base)
    let tag = upper
        .strip_prefix('{')?
        .strip_suffix("-0000-0010-8000-00AA00389B71}")?;
    let tag = u32::from_str_radix(tag, 16)
        .ok()
        .filter(|_| tag.len() == 8)?;
    if video {
        let fourcc = tag.to_le_bytes();
        let name = match &fourcc {
            b"H264" | b"h264" | b"AVC1" | b"avc1" => "H.264",
            b"HEVC" | b"H265" | b"hvc1" | b"hev1" => "HEVC (H.265)",
            b"VP80" => "VP8",
            b"VP90" => "VP9",
            b"AV01" => "AV1",
            b"MP4V" | b"M4S2" | b"MP4S" => "MPEG-4",
            b"WMV1" | b"WMV2" | b"WMV3" => "WMV",
            b"WVC1" => "VC-1",
            b"MJPG" => "Motion JPEG",
            _ if fourcc.iter().all(u8::is_ascii_alphanumeric) => {
                return Some(String::from_utf8_lossy(&fourcc).into_owned());
            }
            _ => return None,
        };
        return Some(name.into());
    }
    let name = match tag {
        0x0001 | 0x0003 => "PCM",
        0x0050 => "MPEG",
        0x0055 => "MP3",
        0x1610 | 0x1600 => "AAC",
        0x0161..=0x0163 => "WMA",
        0x2000 => "AC-3",
        0x2001 => "DTS",
        0xF1AC => "FLAC",
        0x704F => "Opus",
        0x6C61 => "ALAC",
        _ => return None,
    };
    Some(name.into())
}

/// A length as the player writes it: `24:31`, `1:42:15`.
fn duration_fr(hundred_ns: u64) -> String {
    let secs = hundred_ns / 10_000_000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// How many channels, in words: `mono`, `stéréo`, `5.1`.
fn channels_fr(channels: u32) -> String {
    match channels {
        1 => "mono".into(),
        2 => "stéréo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} canaux"),
    }
}

/// A rate in kHz, a decimal only when it says something: `44,1 kHz`, `48 kHz`.
fn rate_fr(hz: u32) -> String {
    let tenths = (hz + 50) / 100;
    let value = match tenths % 10 {
        0 => format!("{}", tenths / 10),
        d => format!("{},{d}", tenths / 10),
    };
    format!("{value}{NBSP}kHz")
}

/// The details of a video (`Durée`, `Dimensions`, `Vidéo`, `Son`) or of a sound (`Durée`,
/// `Son`, `Débit`), as the mockup's cards write them; what Windows did not tell is left out.
pub fn media_facts(facts: &MediaFacts, video: bool) -> Vec<[String; 2]> {
    let mut out = Vec::new();
    if let Some(d) = facts.duration {
        out.push(["Durée".into(), duration_fr(d)]);
    }
    if video {
        if let Some((width, height)) = facts.size.filter(|&(w, h)| w > 0 && h > 0) {
            out.push(dimensions_fact(width, height));
        }
        if let Some(name) = facts
            .video_codec
            .as_deref()
            .and_then(|c| codec_name(c, true))
        {
            out.push(["Vidéo".into(), name]);
        }
    }
    let mut sound = Vec::new();
    sound.extend(
        facts
            .audio_codec
            .as_deref()
            .and_then(|c| codec_name(c, false)),
    );
    sound.extend(facts.channels.filter(|&n| n > 0).map(channels_fr));
    if !video {
        sound.extend(facts.sample_rate.filter(|&hz| hz > 0).map(rate_fr));
    }
    if !sound.is_empty() {
        out.push(["Son".into(), sound.join(", ")]);
    }
    if !video && let Some(bps) = facts.bitrate.filter(|&b| b > 0) {
        out.push([
            "Débit".into(),
            format!("{}{NBSP}kbit/s", (bps + 500) / 1000),
        ]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guid(tag: u32) -> Option<String> {
        Some(format!("{{{tag:08X}-0000-0010-8000-00AA00389B71}}"))
    }

    fn fact(label: &str, value: &str) -> [String; 2] {
        [label.into(), value.into()]
    }

    #[test]
    fn a_video_s_details() {
        let facts = MediaFacts {
            duration: Some((3600 + 42 * 60 + 15) * 10_000_000 + 4_000_000),
            size: Some((3840, 2160)),
            video_codec: Some("{43564548-0000-0010-8000-00AA00389B71}".into()),
            audio_codec: Some("{A7FB87AF-2D02-42FB-A4D4-05CD93843BDD}".into()),
            channels: Some(6),
            sample_rate: Some(48_000),
            bitrate: Some(640_000),
        };
        assert_eq!(
            media_facts(&facts, true),
            vec![
                fact("Durée", "1:42:15"),
                fact("Dimensions", "3\u{a0}840 × 2\u{a0}160"),
                fact("Vidéo", "HEVC (H.265)"),
                fact("Son", "E-AC-3, 5.1"),
            ]
        );
    }

    #[test]
    fn a_sound_s_details() {
        let facts = MediaFacts {
            duration: Some((24 * 60 + 31) * 10_000_000),
            audio_codec: guid(0x1610),
            channels: Some(2),
            sample_rate: Some(44_100),
            bitrate: Some(64_000),
            ..MediaFacts::default()
        };
        assert_eq!(
            media_facts(&facts, false),
            vec![
                fact("Durée", "24:31"),
                fact("Son", "AAC, stéréo, 44,1\u{a0}kHz"),
                fact("Débit", "64\u{a0}kbit/s"),
            ]
        );
    }

    #[test]
    fn what_windows_does_not_tell_is_left_out() {
        assert_eq!(
            media_facts(&MediaFacts::default(), true),
            Vec::<[String; 2]>::new()
        );
        assert_eq!(
            media_facts(&MediaFacts::default(), false),
            Vec::<[String; 2]>::new()
        );
        let short = MediaFacts {
            duration: Some(7 * 10_000_000),
            channels: Some(1),
            sample_rate: Some(8_000),
            ..MediaFacts::default()
        };
        assert_eq!(
            media_facts(&short, false),
            vec![fact("Durée", "0:07"), fact("Son", "mono, 8\u{a0}kHz")]
        );
    }

    #[test]
    fn codecs_by_their_subtype() {
        let video = |tag| codec_name(&guid(tag).unwrap(), true);
        assert_eq!(video(u32::from_le_bytes(*b"H264")), Some("H.264".into()));
        assert_eq!(
            video(u32::from_le_bytes(*b"HEVC")),
            Some("HEVC (H.265)".into())
        );
        assert_eq!(video(u32::from_le_bytes(*b"VP90")), Some("VP9".into()));
        assert_eq!(video(u32::from_le_bytes(*b"AV01")), Some("AV1".into()));
        assert_eq!(video(u32::from_le_bytes(*b"WVC1")), Some("VC-1".into()));
        assert_eq!(
            video(u32::from_le_bytes(*b"XVID")),
            Some("XVID".into()),
            "an unknown FourCC"
        );
        let sound = |tag| codec_name(&guid(tag).unwrap(), false);
        assert_eq!(sound(0x0001), Some("PCM".into()));
        assert_eq!(sound(0x0055), Some("MP3".into()));
        assert_eq!(sound(0x1610), Some("AAC".into()));
        assert_eq!(sound(0xF1AC), Some("FLAC".into()));
        assert_eq!(sound(0x704F), Some("Opus".into()));
        assert_eq!(sound(0x0161), Some("WMA".into()));
        assert_eq!(sound(0x2000), Some("AC-3".into()));
        assert_eq!(sound(0x7777), None, "an unknown tag");
        assert_eq!(codec_name("pas un guid", true), None);
        assert_eq!(
            codec_name("{00000000-0000-0010-8000-00AA00389B71}", true),
            None
        );
        let lower = "{34363248-0000-0010-8000-00aa00389b71}";
        assert_eq!(codec_name(lower, true), Some("H.264".into()));
    }

    fn video(mime: &'static str) -> Option<Media> {
        Some(Media { mime, video: true })
    }

    fn sound(mime: &'static str) -> Option<Media> {
        Some(Media { mime, video: false })
    }

    fn ftyp(brand: &[u8; 4]) -> Vec<u8> {
        let mut head = b"\0\0\0\x20ftyp".to_vec();
        head.extend_from_slice(brand);
        head.extend_from_slice(b"\0\0\x02\0isomiso2mp41");
        head
    }

    #[test]
    fn mp4_and_mov_by_their_brand() {
        assert_eq!(media(&ftyp(b"isom")), video("video/mp4"));
        assert_eq!(media(&ftyp(b"mp42")), video("video/mp4"));
        assert_eq!(media(&ftyp(b"M4V ")), video("video/mp4"));
        assert_eq!(media(&ftyp(b"qt  ")), video("video/quicktime"));
        assert_eq!(media(&ftyp(b"M4A ")), sound("audio/mp4"));
        assert_eq!(media(&ftyp(b"M4B ")), sound("audio/mp4"));
        assert_eq!(media(&ftyp(b"3gp5")), video("video/3gpp"));
    }

    #[test]
    fn a_brand_that_is_no_known_video_or_sound_is_not_one() {
        // (a Canon RAW, a JPEG 2000, a brand nobody has)
        for brand in [b"crx ", b"jp2 ", b"zzzz"] {
            let brand_text = String::from_utf8_lossy(brand);
            assert_eq!(media(&ftyp(brand)), None, "{brand_text}");
        }
        for brand in [
            b"isom", b"iso5", b"mp42", b"avc1", b"dash", b"M4V ", b"f4v ", b"MSNV",
        ] {
            let brand_text = String::from_utf8_lossy(brand);
            assert_eq!(media(&ftyp(brand)), video("video/mp4"), "{brand_text}");
        }
    }

    #[test]
    fn only_a_true_id3_header_is_a_tag() {
        assert_eq!(media(b"ID3 : les balises"), None);
        assert_eq!(media(b"ID3\x05\0\0\0\0\0\x23"), None, "no version 5");
        assert_eq!(media(b"ID3\x03\xff\0\0\0\0\x23"), None, "no revision 0xFF");
        assert_eq!(
            media(b"ID3\x03\0\0\0\0\x80\x23"),
            None,
            "a size byte of 7 bits"
        );
        assert_eq!(media(b"ID3\x02\0\0\x7f\x7f\x7f\x7f"), sound("audio/mpeg"));
    }

    #[test]
    fn heif_and_avif_are_pictures_not_videos() {
        for brand in [
            b"heic", b"heix", b"mif1", b"msf1", b"avif", b"avis", b"hevc",
        ] {
            assert_eq!(
                media(&ftyp(brand)),
                None,
                "{}",
                String::from_utf8_lossy(brand)
            );
        }
    }

    #[test]
    fn webm_and_matroska_by_their_doctype() {
        let ebml = |doctype: &[u8]| {
            let mut head = b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84".to_vec();
            head.extend_from_slice(doctype);
            head
        };
        assert_eq!(media(&ebml(b"webm")), video("video/webm"));
        assert_eq!(media(&ebml(b"matroska")), video("video/x-matroska"));
    }

    #[test]
    fn riff_asf_ogg_flac() {
        assert_eq!(media(b"RIFF\0\0\0\0WAVEfmt "), sound("audio/wav"));
        assert_eq!(media(b"RIFF\0\0\0\0AVI LIST"), video("video/x-msvideo"));
        let asf = b"\x30\x26\xb2\x75\x8e\x66\xcf\x11\xa6\xd9\x00\xaa\x00\x62\xce\x6c";
        assert_eq!(media(asf), video("video/x-ms-asf"));
        assert_eq!(
            media(b"OggS\0\x02\0\0\0\0\0\0\0\0\x01\x1e\x01vorbis"),
            sound("audio/ogg")
        );
        assert_eq!(
            media(b"OggS\0\x02\0\0\0\0\0\0\0\0\x13OpusHead"),
            sound("audio/ogg")
        );
        assert_eq!(
            media(b"OggS\0\x02\0\0\0\0\0\0\0\0\x80theora"),
            video("video/ogg")
        );
        assert_eq!(media(b"fLaC\0\0\0\x22"), sound("audio/flac"));
        assert_eq!(media(b"RIFF\0\0\0\0WEBPVP8 "), None, "a picture");
    }

    #[test]
    fn mp3_and_aac() {
        assert_eq!(media(b"ID3\x04\0\0\0\0\0\x23"), sound("audio/mpeg"));
        // MPEG-1 layer III, 128 kbit/s, 44.1 kHz
        assert_eq!(media(b"\xff\xfb\x90\x64\0\0"), sound("audio/mpeg"));
        // MPEG-2 layer III
        assert_eq!(media(b"\xff\xf3\x48\xc4\0\0"), sound("audio/mpeg"));
        // ADTS, MPEG-4 AAC
        assert_eq!(media(b"\xff\xf1\x50\x80\x02\x1f\xfc"), sound("audio/aac"));
    }

    #[test]
    fn what_only_looks_like_a_frame_is_not_one() {
        // a reserved version, an AAC rate past the table, a bad bitrate, a reserved rate
        for head in [
            &b"\xff\xeb\x90\x64"[..],
            b"\xff\xf1\x3c\x80",
            b"\xff\xfb\xf0\x64",
            b"\xff\xfb\x00\x64",
            b"\xff\xfb\x9c\x64",
            b"\xff\xd8\xff\xe0",
            b"\xff\xfea\0b\0",
            b"\xff",
            b"",
            b"ID",
            b"RIFF\0\0\0\0",
            b"\0\0\0\x20ftyp",
            b"bonjour",
        ] {
            assert_eq!(media(head), None, "{head:02x?}");
        }
    }

    #[test]
    fn media_extensions() {
        for ext in [
            "mp4", "m4v", "mov", "webm", "mkv", "avi", "wmv", "mp3", "m4a", "wav", "ogg", "oga",
            "opus", "flac", "aac", "wma", "3gp",
        ] {
            assert!(is_media_ext(ext), "{ext}");
        }
        for ext in ["png", "txt", "zip", "", "mp", "pdf"] {
            assert!(!is_media_ext(ext), "{ext}");
        }
    }
}
