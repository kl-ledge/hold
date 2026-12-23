//! What an archive operation can fail with. The French text of each is in [`crate::messages`].

use std::error::Error as StdError;
use std::io;
use std::path::Path;

use crate::{Failure, messages};

/// Why reading or writing an archive stopped. `Display` gives the text a person sees.
///
/// No variant ever holds a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    /// The archive is encrypted and no password was given.
    PasswordNeeded,
    /// A password was given but it does not decrypt the archive.
    PasswordWrong,
    /// Damaged data, something that is no archive, or a part of a set that is missing. The
    /// detail is the member's name, when one is to blame.
    Damaged(Option<String>),
    /// A format or a feature Hold does not handle, named in French when it is known.
    Unsupported(Option<String>),
    /// A member's name would leave the destination.
    DangerousName,
    /// More data than announced, or than the caller allows.
    TooBig,
    /// The caller's `cancelled` answered yes.
    Cancelled,
    /// None of the files to pack could be read: each, and why. No archive was made.
    NothingPacked(Vec<Failure>),
    /// Windows' own message, after the path it is about when that is known.
    Io(String),
}

/// What this crate's functions return.
pub type Result<T> = std::result::Result<T, ArchiveError>;

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&messages::text(self))
    }
}

impl StdError for ArchiveError {}

impl ArchiveError {
    /// Names the member a [`Damaged`](Self::Damaged) is about, when nothing did yet.
    pub(crate) fn in_member(self, name: &str) -> Self {
        match self {
            Self::Damaged(None) => Self::Damaged(Some(name.to_string())),
            e => e,
        }
    }
}

/// The decoders report damaged data as an `io::Error` too: only an error the system gave is
/// [`Io`](ArchiveError::Io). It may be wrapped in a decoder's own error, as may one of ours.
impl From<io::Error> for ArchiveError {
    fn from(e: io::Error) -> Self {
        let mut unsupported = false;
        let mut next: Option<&(dyn StdError + 'static)> = Some(&e);
        while let Some(at) = next {
            if let Some(own) = at.downcast_ref::<ArchiveError>() {
                return own.clone();
            }
            next = match at.downcast_ref::<io::Error>() {
                Some(io) => {
                    if io.raw_os_error().is_some() {
                        return Self::Io(messages::os_text(io));
                    }
                    // (out of memory: a dictionary over the limit given to the decoder)
                    unsupported |= matches!(
                        io.kind(),
                        io::ErrorKind::Unsupported | io::ErrorKind::OutOfMemory
                    );
                    // (its `source` would skip the error it wraps)
                    io.get_ref().map(|inner| inner as _)
                }
                None => at.source(),
            };
        }
        if unsupported {
            Self::Unsupported(None)
        } else {
            Self::Damaged(None)
        }
    }
}

impl From<zip::result::ZipError> for ArchiveError {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError as E;
        match e {
            E::Io(e) => e.into(),
            E::InvalidPassword => Self::PasswordWrong,
            E::UnsupportedArchive(m) if m == E::PASSWORD_REQUIRED => Self::PasswordNeeded,
            E::UnsupportedArchive(_) | E::CompressionMethodNotSupported(_) => {
                Self::Unsupported(None)
            }
            _ => Self::Damaged(None),
        }
    }
}

impl From<sevenz_rust2::Error> for ArchiveError {
    fn from(e: sevenz_rust2::Error) -> Self {
        use sevenz_rust2::Error as E;
        match e {
            E::Io(e, _) | E::FileOpen(e, _) => e.into(),
            E::PasswordRequired => Self::PasswordNeeded,
            E::MaybeBadPassword(_) => Self::PasswordWrong,
            E::UnsupportedVersion { .. }
            | E::ExternalUnsupported
            | E::UnsupportedCompressionMethod(_)
            | E::MaxMemLimited { .. }
            | E::Unsupported(_) => Self::Unsupported(None),
            _ => Self::Damaged(None),
        }
    }
}

/// Runs `read`, which decodes data someone else made: a panic of a decoder is a damaged archive.
pub(crate) fn guarded<T>(read: impl FnOnce() -> Result<T>) -> Result<T> {
    // (what a panic leaves half changed is dropped with `read`, or is behind a lock that says so)
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read))
        .unwrap_or(Err(ArchiveError::Damaged(None)))
}

/// Puts the path a call was about before the system's message.
pub(crate) trait At<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T>;
}

impl<T> At<T> for io::Result<T> {
    fn at(self, path: impl AsRef<Path>) -> Result<T> {
        self.map_err(|e| match ArchiveError::from(e) {
            ArchiveError::Io(text) => ArchiveError::Io(messages::at_path(path.as_ref(), &text)),
            e => e,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Access denied", as the system would give it.
    fn denied() -> io::Error {
        io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 })
    }

    #[test]
    fn only_the_system_s_errors_are_io() {
        let text = messages::os_text(&denied());
        assert_eq!(ArchiveError::from(denied()), ArchiveError::Io(text.clone()));
        let wrapped = io::Error::other(denied());
        assert_eq!(ArchiveError::from(wrapped), ArchiveError::Io(text.clone()));
        let at = Err::<(), _>(denied()).at("a.zip").unwrap_err();
        assert_eq!(at, ArchiveError::Io(format!("a.zip : {text}")));
        for (e, want) in [
            (
                io::Error::from(io::ErrorKind::UnexpectedEof),
                ArchiveError::Damaged(None),
            ),
            (
                io::Error::other("english words of a decoder"),
                ArchiveError::Damaged(None),
            ),
            (
                io::Error::from(io::ErrorKind::Unsupported),
                ArchiveError::Unsupported(None),
            ),
            (
                io::Error::other(ArchiveError::Cancelled),
                ArchiveError::Cancelled,
            ),
        ] {
            assert_eq!(ArchiveError::from(e), want);
        }
    }
}
