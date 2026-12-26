//! What Windows tells of a video or a sound, from the shell's property store (decision 169):
//! its length, its size, its codecs, its channels, its rate, its bitrate. The view writes them
//! (`hold_core::preview::media_facts`); a format Windows does not know tells nothing.

use std::path::Path;

use hold_core::preview::MediaFacts;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_Audio_ChannelCount, PKEY_Audio_EncodingBitrate, PKEY_Audio_Format, PKEY_Audio_SampleRate,
    PKEY_Media_Duration, PKEY_Video_Compression, PKEY_Video_FrameHeight, PKEY_Video_FrameWidth,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PropVariantClear, PropVariantToStringAlloc, PropVariantToUInt32,
    PropVariantToUInt64,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName,
};
use windows::core::PCWSTR;

use crate::thumb_limit;
use crate::wide::may_name_another;
use crate::wide::wide;

/// What Windows tells of the video or the sound `path`: nothing when it knows none of it, or
/// does not answer in time (a share that is gone, a handler that hangs: the call is made on a
/// thread of its own, with the thumbnails' time limit, [`thumb_limit`]).
pub fn media_facts(path: &Path) -> MediaFacts {
    // (a name ending in a dot or a space would be another file's to the shell)
    if may_name_another(path) {
        return MediaFacts::default();
    }
    let p = path.to_path_buf();
    thumb_limit::run(path, move || read(&p)).unwrap_or_default()
}

/// Reads the store; on a thread in a COM apartment.
fn read(path: &Path) -> MediaFacts {
    let w = wide(path);
    // SAFETY: `w` is a NUL-terminated UTF-16 path that outlives the call; the caller's thread is
    // in a COM apartment (`thumb_limit::run`).
    // https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-shgetpropertystorefromparsingname
    let store: windows::core::Result<IPropertyStore> =
        unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(w.as_ptr()), None, GPS_DEFAULT) };
    let Ok(store) = store else {
        return MediaFacts::default();
    };
    let width = number(&store, &PKEY_Video_FrameWidth);
    let height = number(&store, &PKEY_Video_FrameHeight);
    MediaFacts {
        duration: value(&store, &PKEY_Media_Duration, |v| {
            // SAFETY: `v` is a live PROPVARIANT the store filled.
            // https://learn.microsoft.com/windows/win32/api/propvarutil/nf-propvarutil-propvarianttouint64
            unsafe { PropVariantToUInt64(v) }.ok()
        })
        .filter(|&d| d > 0),
        size: width.zip(height),
        video_codec: text(&store, &PKEY_Video_Compression),
        audio_codec: text(&store, &PKEY_Audio_Format),
        channels: number(&store, &PKEY_Audio_ChannelCount),
        sample_rate: number(&store, &PKEY_Audio_SampleRate),
        bitrate: number(&store, &PKEY_Audio_EncodingBitrate),
    }
}

/// The value of `key`, read by `read`; `None` when the store has none, or not of that kind.
fn value<T>(
    store: &IPropertyStore,
    key: &PROPERTYKEY,
    read: impl FnOnce(&PROPVARIANT) -> Option<T>,
) -> Option<T> {
    // SAFETY: `store` is a live property store; `key` outlives the call.
    // https://learn.microsoft.com/windows/win32/api/propsys/nf-propsys-ipropertystore-getvalue
    let mut v = unsafe { store.GetValue(key) }.ok()?;
    let found = read(&v);
    // SAFETY: `v` is the store's PROPVARIANT, ours to free, freed once.
    // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-propvariantclear
    let _ = unsafe { PropVariantClear(&mut v) };
    found
}

fn number(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<u32> {
    value(store, key, |v| {
        // SAFETY: `v` is a live PROPVARIANT the store filled.
        // https://learn.microsoft.com/windows/win32/api/propvarutil/nf-propvarutil-propvarianttouint32
        unsafe { PropVariantToUInt32(v) }.ok()
    })
    // (Windows says 0 for what it does not know: an empty property, a file it cannot read)
    .filter(|&n| n > 0)
}

fn text(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    value(store, key, |v| {
        // SAFETY: `v` is a live PROPVARIANT the store filled; the string handed over is ours,
        // freed below once copied.
        // https://learn.microsoft.com/windows/win32/api/propvarutil/nf-propvarutil-propvarianttostringalloc
        let p = unsafe { PropVariantToStringAlloc(v) }.ok()?;
        // SAFETY: `p` is a NUL-terminated string from the call above.
        let s = unsafe { p.to_string() }.ok();
        // SAFETY: `p` was allocated by COM for us, and is freed once.
        // https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cotaskmemfree
        unsafe { CoTaskMemFree(Some(p.0 as _)) };
        s.filter(|s| !s.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own under %TEMP%, removed when it ends.
    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("hold-props-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A PCM WAV of `secs` seconds of silence, 16 bits, `channels` at `rate` Hz.
    pub(crate) fn wav(secs: u32, channels: u16, rate: u32) -> Vec<u8> {
        let block = u32::from(channels) * 2;
        let data = secs * rate * block;
        let mut w = Vec::new();
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&channels.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * block).to_le_bytes());
        w.extend_from_slice(&(block as u16).to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data.to_le_bytes());
        w.resize(w.len() + data as usize, 0);
        w
    }

    #[test]
    fn a_wav_tells_its_length_channels_and_rate() {
        let dir = Dir::new("wav");
        let path = dir.0.join("son.wav");
        std::fs::write(&path, wav(3, 2, 44_100)).unwrap();
        let facts = media_facts(&path);
        let secs = facts.duration.map(|d| d / 10_000_000);
        assert_eq!(secs, Some(3), "{facts:?}");
        assert_eq!(facts.channels, Some(2), "{facts:?}");
        assert_eq!(facts.sample_rate, Some(44_100), "{facts:?}");
        assert_eq!(facts.size, None, "a sound has no size");
        let words = hold_core::preview::media_facts(&facts, false);
        assert_eq!(
            words[0],
            ["Durée".to_string(), "0:03".to_string()],
            "{words:?}"
        );
        let sound = &words.iter().find(|f| f[0] == "Son").expect("a Son fact")[1];
        assert!(sound.contains("stéréo, 44,1"), "{sound}");
    }

    #[test]
    fn a_file_windows_does_not_know_tells_nothing() {
        let dir = Dir::new("rien");
        let path = dir.0.join("rien.bin");
        std::fs::write(&path, b"pas une video").unwrap();
        assert_eq!(media_facts(&path), MediaFacts::default());
        assert_eq!(
            media_facts(&dir.0.join("absent.mp4")),
            MediaFacts::default()
        );
        assert_eq!(
            media_facts(&dir.0.join("point.mp4.")),
            MediaFacts::default()
        );
    }
}
