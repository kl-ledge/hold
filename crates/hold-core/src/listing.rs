//! Why a folder could not be listed. Kept here, beside the model, so that the state can
//! turn it into the French alert and the listing service can carry it without Windows;
//! `hold-win` gives it from the system's error codes.

/// Why listing a folder stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListError {
    /// The folder does not exist, or no longer.
    NotFound,
    /// Windows refused to list it.
    AccessDenied,
    /// A name Windows does not accept as a folder.
    InvalidName,
    /// The path is a file's: the state opens its folder with the cursor on it.
    NotADirectory,
    /// A drive that is not ready.
    NotReady,
    /// A removable or optical drive with nothing in it.
    NoMedia,
    /// A network path Windows could not reach.
    NetworkPath,
    /// The share's server did not answer the quick question asked before listing.
    ServerSilent,
    /// Another system error, by its code.
    Os(u32),
    /// The listing was abandoned (another folder was asked for).
    Cancelled,
}

/// A tab, as the listing service and the state name it. Stays the same while the tab lives,
/// whatever its place in the tab bar.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct TabId(pub u64);

/// What a folder weighs, its subfolders included, as the size service found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FolderSize {
    /// The bytes of every file found.
    pub bytes: u64,
    /// Some subfolder could not be read: the folder weighs at least `bytes`.
    pub partial: bool,
}
