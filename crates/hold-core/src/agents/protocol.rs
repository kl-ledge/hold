//! The messages between Hold and its agents, and their framing: one JSON value per line.
//!
//! A connection opens with [`Hello`], answered by [`Welcome`]; then each [`Request`] travels
//! in a [`Frame`] and its [`Reply`] in another with the same number. Every path on this wire
//! is a Windows path.

use std::io::{self, BufRead, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::multi_rename::RenameMask;
use crate::ops::{Failure, LeftOut, OpId, Tested};
use crate::search::Advanced;
use crate::sort::SortSpec;
use crate::state::AgentOpState;
use crate::tags::TagColor;

/// The version of these messages.
pub const PROTOCOL: u32 = 4;

/// The longest frame, in bytes: one JSON line, its `\n` included.
pub const MAX_FRAME: usize = 8 * 1024 * 1024;

/// The first message of a connection: who calls, and in which version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    /// The caller's [`PROTOCOL`].
    pub protocol: u32,
    /// The caller's name.
    pub client: String,
}

/// Hold's answer to [`Hello`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Welcome {
    /// Requests are awaited.
    Ready {
        /// Hold's [`PROTOCOL`].
        protocol: u32,
    },
    /// No request will be answered.
    Refused {
        /// Hold's [`PROTOCOL`].
        protocol: u32,
        /// Why, in French.
        message: String,
    },
    /// This Hold was started for an agent, serves none and ends in a moment.
    NotServing {
        /// Why.
        why: NotServing,
    },
}

/// Why a Hold started for an agent serves none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotServing {
    /// `agents` is off in the settings.
    Off,
    /// The settings file cannot be used, or there is no folder for it: whether agents may connect is
    /// not known.
    Settings,
    /// It was started with an administrator's rights.
    Elevated,
    /// It was started where the person has no desktop to see it on.
    NoDesktop,
}

/// A numbered message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame<T> {
    /// The request's number; its reply carries it too, and replies come in any order.
    pub id: u64,
    /// The message.
    pub body: T,
}

/// What becomes of a name that is taken where an agent copies, moves or extracts. An agent cannot
/// ask for a replacement: only the person answers one, in Hold.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OnClash {
    /// The person is asked, in Hold.
    #[default]
    Ask,
    /// The item is left where it is.
    Skip,
    /// It takes a free name: `rapport (2).pdf`.
    KeepBoth,
}

/// The new names a [`Request::RenameMany`] gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NewNames {
    /// One by one.
    Given(Vec<Renaming>),
    /// By Ctrl M's rule, for the entries of these names; its counter goes in their order.
    Rule {
        /// The entries.
        names: Vec<String>,
        /// The rule.
        mask: RenameMask,
    },
}

/// An entry's name, and its new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Renaming {
    /// Its name now.
    pub from: String,
    /// Its new name.
    pub to: String,
}

/// What a lookup is about: only the tool that started it follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LookupKind {
    /// [`Request::Compare`].
    Compare,
    /// [`Request::Duplicates`].
    Duplicates,
    /// [`Request::Sync`].
    Sync,
}

/// What a synchronisation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncMode {
    /// What the right lacks, or has older, is copied to it.
    Update,
    /// The same, both ways.
    Both,
    /// As [`Update`](Self::Update), and what only the right has goes to its recycle bin.
    Mirror,
}

/// Why a synchronisation leaves an item as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AsideWhy {
    /// The right is newer.
    NewerRight,
    /// Only the right has it.
    OnlyRight,
    /// Other sizes, and no date to tell which is newer.
    Size,
    /// The same size and date, other bytes.
    Contents,
    /// A file on one side, a folder on the other.
    FileAndFolder,
    /// A link.
    Link,
    /// It could not be read.
    Unreadable,
    /// It is only online, or holds what is: a copy would download it.
    Online,
    /// The recycle bin does not take it, or may not keep it.
    NoBin,
    /// The name of a folder above it differs by its case, on a disk where that is another folder.
    OtherCase,
}

/// An item a synchronisation leaves as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aside {
    /// Its path under the two folders.
    pub path: String,
    /// A folder, on a side at least.
    pub is_dir: bool,
    /// Why.
    pub why: AsideWhy,
}

/// To [`Request::Sync`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReply {
    /// The lookup's number.
    pub id: u64,
    /// The comparison goes on: nothing is asked yet.
    pub running: bool,
    /// How many files and folders were read, both sides.
    pub seen: u64,
    /// The operation the person is asked to allow; `None` when nothing is to be done.
    pub asked: Option<OpId>,
    /// The files copied to the right, and to the left.
    pub to_right: u64,
    /// See [`to_right`](Self::to_right).
    pub to_left: u64,
    /// The bytes copied.
    pub bytes: u64,
    /// How many files are replaced.
    pub replaced: u64,
    /// Of them, those that no recycle bin takes.
    pub erased: u64,
    /// How many items go to the recycle bin.
    pub to_bin: u64,
    /// What is left as it is, the first of them.
    pub aside: Vec<Aside>,
    /// How many there are.
    pub aside_total: u64,
    /// The links on both sides, not entered.
    pub links: u64,
    /// The folders too deep to be entered.
    pub too_deep: u64,
    /// The files only online whose contents were not compared.
    pub online_only: u64,
    /// The contents were compared, not the sizes and the dates alone.
    pub contents: bool,
}

/// What an agent asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Request {
    /// The drives and the panes: [`Reply::Status`].
    Status,
    /// A part of a folder's sorted list: [`Reply::Folder`].
    ListFolder {
        /// The folder.
        path: String,
        /// How many entries to skip.
        offset: u32,
        /// How many entries at most.
        limit: u32,
        /// The order of the whole list.
        sort: SortSpec,
    },
    /// Names, through the index: [`Reply::Names`].
    SearchNames {
        /// The words and wildcards, as typed in Ctrl F.
        text: String,
        /// Only under this folder.
        under: Option<String>,
        /// Hidden and system entries too.
        hidden: bool,
        /// How many results at most.
        max: u32,
    },
    /// An advanced search, as Alt F7's: [`Reply::Files`].
    SearchFiles {
        /// What is searched.
        rule: Advanced,
        /// How many results at most.
        max: u32,
        /// The time given, in seconds.
        timeout_s: u32,
    },
    /// What takes room in a folder: [`Reply::Sizes`].
    FolderSizes {
        /// The folder.
        path: String,
        /// How many levels of entries are given, 1 to 3.
        depth: u32,
        /// How many entries at most.
        max: u32,
        /// The time given, in seconds.
        timeout_s: u32,
    },
    /// Compare two folders: a lookup, [`Reply::Compared`]. It goes on after its reply when it is
    /// not over: [`Request::Lookup`] follows it.
    Compare {
        /// The left folder.
        left: String,
        /// The right folder.
        right: String,
        /// The subfolders too.
        subfolders: bool,
        /// Read the files that nothing else tells apart.
        contents: bool,
        /// Files of the same size are equal, whatever their dates.
        ignore_date: bool,
        /// How many differences at most.
        max: u32,
        /// How many seconds to wait for its end, 60 at most.
        wait_s: u32,
    },
    /// Compare two folders, then ask the person to allow what makes them alike: a lookup,
    /// [`Reply::Sync`]. The question comes with the reply that says the comparison over.
    Sync {
        /// The left folder.
        left: String,
        /// The right folder.
        right: String,
        /// What is done.
        mode: SyncMode,
        /// Read the files that nothing else tells apart.
        contents: bool,
        /// How many of the items left as they are to give at most.
        max: u32,
        /// How many seconds to wait for its end, 60 at most.
        wait_s: u32,
    },
    /// Search the files with the same content under a folder: a lookup, [`Reply::Duplicates`].
    Duplicates {
        /// The folder.
        path: String,
        /// The smallest size of a file, in bytes.
        min: u64,
        /// How many groups at most.
        max: u32,
        /// How many seconds to wait for its end, 60 at most.
        wait_s: u32,
    },
    /// Where a lookup of this agent stands, and more of what it found.
    Lookup {
        /// Its number.
        id: u64,
        /// What it is about.
        about: LookupKind,
        /// How many differences or groups to skip.
        offset: u32,
        /// How many at most.
        max: u32,
        /// How many seconds to wait for its end, 60 at most.
        wait_s: u32,
    },
    /// Stop a lookup of this agent, and forget it: [`Reply::Done`].
    StopLookup {
        /// Its number.
        id: u64,
        /// What it is about.
        about: LookupKind,
    },
    /// Show `path` in Hold's window: [`Reply::Done`].
    Show {
        /// A folder or a file.
        path: String,
    },
    /// Copy to a folder that is there: [`Reply::Started`]. The sources are on the disk, or in one
    /// folder of one archive.
    Copy {
        /// The files and folders.
        sources: Vec<String>,
        /// Where they go.
        folder: String,
        /// The names taken there.
        on_conflict: OnClash,
    },
    /// Move to a folder that is there: [`Reply::Started`].
    Move {
        /// The files and folders.
        sources: Vec<String>,
        /// Where they go.
        folder: String,
        /// The names taken there.
        on_conflict: OnClash,
    },
    /// Give a file or a folder a name free in its folder: [`Reply::Started`].
    Rename {
        /// The file or the folder.
        path: String,
        /// Its new name.
        name: String,
    },
    /// Give entries of one folder new names, all of them or none: [`Reply::Started`], or
    /// [`Reply::NewNames`] to a preview.
    RenameMany {
        /// The folder.
        folder: String,
        /// The new names.
        names: NewNames,
        /// Only say what the names would be.
        preview: bool,
    },
    /// Make a folder, with those above it that are missing: [`Reply::Started`].
    CreateFolder {
        /// The folder.
        path: String,
    },
    /// Make an archive, under a free name when its own is taken: [`Reply::Started`].
    Compress {
        /// The files and folders.
        sources: Vec<String>,
        /// The archive, whose extension says the format.
        archive: String,
    },
    /// Extract whole archives to a folder that is there: [`Reply::Started`].
    Extract {
        /// The archives.
        archives: Vec<String>,
        /// Where what they hold goes.
        folder: String,
        /// The names taken there.
        on_conflict: OnClash,
    },
    /// Read a whole archive and compare it with what was packed: [`Reply::Started`]. One at a time:
    /// the answer is about it alone.
    TestArchive {
        /// The archive.
        archive: String,
    },
    /// The names of the colours, and what is tagged: [`Reply::Tags`].
    Tags {
        /// Among these, when there are some.
        paths: Vec<String>,
        /// Only this folder and what is in it.
        under: Option<String>,
        /// Only with one of these colours, when there are some.
        colors: Vec<TagColor>,
        /// How many to skip.
        offset: u32,
        /// How many at most.
        max: u32,
    },
    /// Add colours to items, and take others off: [`Reply::TagsChanged`].
    ChangeTags {
        /// The files and folders.
        paths: Vec<String>,
        /// The colours they get.
        add: Vec<TagColor>,
        /// The colours they lose.
        remove: Vec<TagColor>,
    },
    /// To the recycle bin, all or nothing: [`Reply::Started`].
    Recycle {
        /// The files and folders.
        paths: Vec<String>,
    },
    /// Ask the person to let these be deleted for good: [`Reply::Started`].
    DeletePermanently {
        /// The files and folders.
        paths: Vec<String>,
    },
    /// Where an operation of this agent stands: [`Reply::Operation`].
    Operation {
        /// Its number.
        id: OpId,
        /// How many seconds to wait for its end or for a question to the person, 60 at most.
        wait_s: u32,
    },
    /// Stop an operation of this agent: [`Reply::Done`].
    Cancel {
        /// Its number.
        id: OpId,
    },
    /// Undo an operation of this agent, by another: [`Reply::Started`].
    Undo {
        /// Its number.
        id: OpId,
    },
    /// Show in Hold's window what an operation of this agent made, or its folder:
    /// [`Reply::Done`].
    ShowOperation {
        /// Its number.
        id: OpId,
    },
}

/// What Hold answers to a [`Request`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Reply {
    /// To [`Request::Status`].
    Status(StatusReply),
    /// To [`Request::ListFolder`].
    Folder(FolderReply),
    /// To [`Request::SearchNames`].
    Names(NamesReply),
    /// To [`Request::SearchFiles`].
    Files(FilesReply),
    /// To [`Request::FolderSizes`].
    Sizes(SizesReply),
    /// To [`Request::Compare`].
    Compared(ComparedReply),
    /// To [`Request::Sync`], and to [`Request::Lookup`] about one.
    Sync(Box<SyncReply>),
    /// To [`Request::Duplicates`].
    Duplicates(DuplicatesReply),
    /// To a preview of [`Request::RenameMany`]: every entry given, in its order.
    NewNames {
        /// The names.
        lines: Vec<NewName>,
    },
    /// An operation was started, or waits for the person ([`Request::DeletePermanently`]).
    Started {
        /// Its number.
        id: OpId,
        /// It will be possible to undo it.
        undoable: bool,
    },
    /// To [`Request::Operation`].
    Operation(OperationReply),
    /// To [`Request::Tags`].
    Tags {
        /// The name of each colour, in the menu's order.
        names: Vec<(TagColor, String)>,
        /// Those asked for.
        items: Vec<TaggedItem>,
        /// How many there are.
        total: u32,
    },
    /// To [`Request::ChangeTags`].
    TagsChanged {
        /// How many items changed.
        changed: u32,
        /// The items given that had a colour, changed or not, as they were: the others had none.
        before: Vec<TaggedItem>,
    },
    /// To a request that returns nothing.
    Done,
    /// The request was not carried out.
    Failed {
        /// Why, in French.
        message: String,
    },
}

/// The name an entry would take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewName {
    /// Its name now.
    pub from: String,
    /// The name it would take.
    pub to: String,
    /// Why it would not, in French.
    pub refusal: Option<String>,
}

/// A file or a folder and its colours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaggedItem {
    /// The full path.
    pub path: String,
    /// Its colours, in the menu's order.
    pub tags: Vec<TagColor>,
    /// It is not on the disk any more, or cannot be looked at.
    pub gone: bool,
}

/// A file or a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// The full path.
    pub path: String,
    /// The last part of the path.
    pub name: String,
    /// Whether it is a folder.
    pub is_dir: bool,
    /// In bytes; `None` for a folder and for a result of the index.
    pub size: Option<u64>,
    /// Last write, in Unix milliseconds; `None` when not known, as for a result of the index.
    pub modified_ms: Option<i64>,
    /// Hidden or of the system; `None` for a result of the index, and from a Hold that does not
    /// say (0.9.3 and older).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
}

/// A part of a folder's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderReply {
    /// The entries asked for.
    pub items: Vec<Item>,
    /// How many entries the folder has.
    pub total: u32,
}

/// What a search of names found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamesReply {
    /// The results.
    pub items: Vec<Item>,
    /// There are more results than [`items`](Self::items).
    pub truncated: bool,
    /// The drives the index does not cover, so not searched.
    pub not_indexed: Vec<String>,
}

/// What an advanced search found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesReply {
    /// The results.
    pub items: Vec<Item>,
    /// The search stopped at the number of results asked for.
    pub truncated: bool,
    /// The search stopped at the time given.
    pub timed_out: bool,
    /// Something could not be read: results may be missing.
    pub unread: bool,
}

/// What a folder weighs, and its biggest entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SizesReply {
    /// In bytes, everything below counted.
    pub total: u64,
    /// How many files are below.
    pub files: u64,
    /// The entries, the biggest first.
    pub items: Vec<SizedItem>,
    /// How many entries there are, those not given included.
    pub items_total: u32,
    /// The measure stopped at the time given: the sizes are what it had found.
    pub timed_out: bool,
    /// The folders that could not be read, counted for nothing.
    pub unreadable: u32,
    /// The files that are only online: counted, though they take no room here.
    pub online_only: u32,
}

/// An entry measured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SizedItem {
    /// The full path.
    pub path: String,
    /// Whether it is a folder.
    pub is_dir: bool,
    /// In bytes, everything below counted.
    pub size: u64,
    /// How many files are below; 1 for a file.
    pub files: u32,
    /// It was measured to its end.
    pub whole: bool,
}

/// What tells the two sides of a name apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    /// Only the left has it.
    OnlyLeft,
    /// Only the right has it.
    OnlyRight,
    /// The left is newer.
    NewerLeft,
    /// The right is newer.
    NewerRight,
    /// Other sizes, and no date to tell which is newer.
    Size,
    /// The same size and date, other bytes.
    Contents,
    /// A file on one side, a folder on the other.
    FileAndFolder,
    /// A link on one side only.
    OneLink,
    /// It could not be read.
    Unreadable,
}

/// A name that differs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Difference {
    /// Its path under the two folders.
    pub path: String,
    /// A folder, on the side that has it.
    pub is_dir: bool,
    /// What differs.
    pub kind: DiffKind,
}

/// What a comparison found, so far or in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparedReply {
    /// The lookup's number.
    pub id: u64,
    /// It goes on: what is here is what it had found.
    pub running: bool,
    /// How many files and folders were read, both sides.
    pub seen: u64,
    /// How many files are the same.
    pub equal: u64,
    /// How many differences of each kind.
    pub counts: Vec<(DiffKind, u64)>,
    /// Those asked for, in the order they were found.
    pub items: Vec<Difference>,
    /// How many can be asked for.
    pub items_total: u32,
    /// The files only online whose contents were not compared, in neither count.
    pub online_only: u64,
    /// The folders too deep to be entered.
    pub too_deep: u64,
    /// The bytes compared so far, of each side.
    pub read: u64,
    /// The links on both sides, not entered.
    pub links: u64,
    /// The contents were compared, not the sizes and the dates alone.
    pub contents: bool,
}

/// Files with the same content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    /// The size of each.
    pub size: u64,
    /// What removing all of them but one would free, those to be left apart.
    pub wasted: u64,
    /// The first copies, the oldest first.
    pub copies: Vec<DuplicateCopy>,
    /// How many copies there are.
    pub copies_total: u32,
}

/// One of the files with the same content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateCopy {
    /// The full path.
    pub path: String,
    /// Last write, in Unix milliseconds.
    pub modified_ms: i64,
    /// Other names of this very file, on the disk: removing one frees nothing.
    pub links: u32,
    /// A file of Windows or of a program: to be left.
    pub protected: bool,
}

/// What a search of duplicates found, once it is over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicatesReply {
    /// The lookup's number.
    pub id: u64,
    /// It goes on: there is no group yet.
    pub running: bool,
    /// How many files the folder has, as far as it was walked.
    pub files: u64,
    /// The bytes read, and to read; 0 while the folder is walked.
    pub read: (u64, u64),
    /// What all the groups would free.
    pub wasted: u64,
    /// The groups asked for, the biggest waste first.
    pub groups: Vec<DuplicateGroup>,
    /// How many can be asked for.
    pub groups_total: u32,
    /// How many there are.
    pub groups_found: u32,
    /// The files that could not be compared.
    pub skipped: u32,
    /// The folders that could not be read.
    pub unreadable: u32,
    /// The files only online, never read.
    pub online_only: u32,
}

/// An operation of an agent, as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationReply {
    /// Its number.
    pub id: OpId,
    /// Where it stands.
    pub state: AgentOpState,
    /// 0 to 100.
    pub percent: u8,
    /// It can be undone; before its end, will be.
    pub undoable: bool,
    /// All it did was undone.
    pub undone: bool,
    /// The first items not done, 1 000 at most; what is about the whole operation has no name.
    pub errors: Vec<Failure>,
    /// How many items were not done.
    pub errors_total: u32,
    /// The paths of the first items it made, 1 000 at most, once it is over.
    pub results: Vec<String>,
    /// How many items it made.
    pub results_total: u32,
    /// What it left out without an error, once it is over.
    pub left_out: Box<LeftOut>,
    /// What a test of archives read, once it is over.
    pub tested: Option<Tested>,
}

/// The drives and what the window shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusReply {
    /// The drives.
    pub drives: Vec<DriveInfo>,
    /// The panes' shown tabs.
    pub panes: Vec<PaneInfo>,
}

/// A drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveInfo {
    /// Its root.
    pub root: String,
    /// Free bytes; `None` when not known.
    pub free: Option<u64>,
    /// Size in bytes; `None` when not known.
    pub total: Option<u64>,
    /// Whether the name index covers it.
    pub indexed: bool,
}

/// What a pane shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneInfo {
    /// The folder shown.
    pub folder: String,
    /// Whether the keyboard is in this pane.
    pub active: bool,
    /// The paths of the first marked entries, in the list's order, 1 000 at most.
    pub marked: Vec<String>,
    /// How many entries are marked.
    pub marked_total: u32,
}

/// Writes `f` as one line. A message longer than [`MAX_FRAME`] is `InvalidData`, and nothing
/// of it is written.
pub fn write_frame<T: Serialize>(w: &mut impl Write, f: &T) -> io::Result<()> {
    // (JSON escapes the control characters: the only `\n` is the one added here)
    let mut line = serde_json::to_vec(f).map_err(invalid)?;
    line.push(b'\n');
    if line.len() > MAX_FRAME {
        return Err(invalid("frame too long"));
    }
    w.write_all(&line)?;
    w.flush()
}

/// Reads the next line; `None` at the end. A line longer than [`MAX_FRAME`] or that is not a
/// `T` is `InvalidData`, one cut before its `\n` is `UnexpectedEof`.
pub fn read_frame<T: DeserializeOwned>(r: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    r.take(MAX_FRAME as u64).read_until(b'\n', &mut line)?;
    if line.is_empty() {
        Ok(None)
    } else if line.ends_with(b"\n") {
        serde_json::from_slice(&line).map(Some).map_err(invalid)
    } else if line.len() == MAX_FRAME {
        Err(invalid("frame too long"))
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use std::fmt::Debug;
    use std::io::{self, BufReader};

    use super::*;
    use crate::search::{ContentRule, DateRule, Places, SizeRule};
    use crate::sort::{SortDir, SortKey, SortSpec};

    fn written<T: Serialize>(message: &T) -> Vec<u8> {
        let mut wire = Vec::new();
        write_frame(&mut wire, message).unwrap();
        wire
    }

    /// Writes every message on one wire, one line each, and reads them all back.
    fn survive<T: Serialize + DeserializeOwned + PartialEq + Debug>(bodies: Vec<T>) {
        let frames: Vec<Frame<T>> = bodies
            .into_iter()
            .zip(1..)
            .map(|(body, id)| Frame { id, body })
            .collect();
        let wire: Vec<u8> = frames.iter().flat_map(written).collect();
        let mut reader = wire.as_slice();
        for frame in &frames {
            assert_eq!(
                read_frame::<Frame<T>>(&mut reader).unwrap().as_ref(),
                Some(frame)
            );
        }
        assert_eq!(read_frame::<Frame<T>>(&mut reader).unwrap(), None);
    }

    fn item() -> Item {
        Item {
            path: r"C:\Docs\été.txt".into(),
            name: "été.txt".into(),
            is_dir: false,
            size: Some(u64::MAX),
            modified_ms: Some(-1),
            hidden: Some(true),
        }
    }

    fn indexed_item() -> Item {
        Item {
            path: r"\\server\share\dir".into(),
            name: "dir".into(),
            is_dir: true,
            size: None,
            modified_ms: None,
            hidden: None,
        }
    }

    /// An item of a Hold that does not say what is hidden is read, and `None` is not written: an
    /// older `hold-mcp` sees what it knows.
    #[test]
    fn an_older_side_is_understood() {
        let old = r#"{"path":"C:\\a","name":"a","isDir":false,"size":1,"modifiedMs":null}"#;
        let item: Item = serde_json::from_str(old).unwrap();
        assert_eq!(item.hidden, None);
        let json = serde_json::to_value(indexed_item()).unwrap();
        assert_eq!(json.get("hidden"), None);
    }

    fn rule() -> Advanced {
        Advanced {
            content: Some(ContentRule {
                text: "a \"b\"".into(),
                case: true,
                whole_words: false,
                regex: true,
            }),
            size: Some(SizeRule::Over(1024)),
            modified: Some(DateRule::Since {
                ms: 1_700_000_000_000,
            }),
            ..Advanced::named("*.rs", Places::folders(r"C:\a; D:\b"))
        }
    }

    #[test]
    fn each_message_survives_the_wire() {
        survive(vec![Hello {
            protocol: PROTOCOL,
            client: "hold-mcp 0.7.0".into(),
        }]);
        survive(vec![
            Welcome::Ready { protocol: PROTOCOL },
            Welcome::Refused {
                protocol: PROTOCOL,
                message: "Version inconnue".into(),
            },
        ]);
        survive(vec![
            Request::Status,
            Request::ListFolder {
                path: r"C:\Docs".into(),
                offset: 200,
                limit: 100,
                sort: SortSpec {
                    key: SortKey::Modified,
                    dir: SortDir::Desc,
                },
            },
            Request::SearchNames {
                text: "rapport".into(),
                under: Some(r"C:\Docs".into()),
                hidden: true,
                max: 50,
            },
            Request::SearchNames {
                text: "rapport".into(),
                under: None,
                hidden: false,
                max: 50,
            },
            Request::SearchFiles {
                rule: rule(),
                max: 10,
                timeout_s: 30,
            },
            Request::Compare {
                left: r"C:\a".into(),
                right: r"C:\b".into(),
                subfolders: true,
                contents: true,
                ignore_date: false,
                max: 200,
                wait_s: 30,
            },
            Request::Sync {
                left: r"C:\a".into(),
                right: r"C:\b".into(),
                mode: SyncMode::Mirror,
                contents: true,
                max: 200,
                wait_s: 30,
            },
            Request::Duplicates {
                path: r"C:\a".into(),
                min: 1 << 40,
                max: 50,
                wait_s: 30,
            },
            Request::Lookup {
                id: 3,
                about: LookupKind::Compare,
                offset: 200,
                max: 200,
                wait_s: 0,
            },
            Request::StopLookup {
                id: 3,
                about: LookupKind::Duplicates,
            },
            Request::FolderSizes {
                path: r"C:\Docs".into(),
                depth: 2,
                max: 20,
                timeout_s: 30,
            },
            Request::Show {
                path: r"C:\Docs\été.txt".into(),
            },
        ]);
        let some = || vec![r"C:\a".to_string(), r"C:\b".to_string()];
        let (folder, id) = (r"D:\x".to_string(), OpId(7));
        survive(vec![
            Request::Copy {
                sources: some(),
                folder: folder.clone(),
                on_conflict: OnClash::KeepBoth,
            },
            Request::Move {
                sources: some(),
                folder: folder.clone(),
                on_conflict: OnClash::Skip,
            },
            Request::Rename {
                path: r"C:\a".into(),
                name: "b".into(),
            },
            Request::RenameMany {
                folder: folder.clone(),
                names: NewNames::Given(vec![Renaming {
                    from: "a".into(),
                    to: "b".into(),
                }]),
                preview: true,
            },
            Request::RenameMany {
                folder: folder.clone(),
                names: NewNames::Rule {
                    names: vec!["a".into()],
                    mask: RenameMask::default(),
                },
                preview: false,
            },
            Request::CreateFolder {
                path: folder.clone(),
            },
            Request::Compress {
                sources: some(),
                archive: r"D:\x.zip".into(),
            },
            Request::Extract {
                archives: some(),
                folder,
                on_conflict: OnClash::Ask,
            },
            Request::TestArchive {
                archive: r"C:\a.zip".into(),
            },
            Request::Tags {
                paths: some(),
                under: Some(r"C:\a".into()),
                colors: vec![TagColor::Red],
                offset: 1,
                max: 2,
            },
            Request::ChangeTags {
                paths: some(),
                add: vec![TagColor::Red],
                remove: vec![TagColor::Blue],
            },
            Request::Recycle { paths: some() },
            Request::DeletePermanently { paths: some() },
            Request::Operation { id, wait_s: 60 },
            Request::Cancel { id },
            Request::Undo { id },
            Request::ShowOperation { id },
        ]);
        survive(vec![
            Reply::Status(StatusReply {
                drives: vec![DriveInfo {
                    root: r"C:\".into(),
                    free: Some(1),
                    total: None,
                    indexed: true,
                }],
                panes: vec![PaneInfo {
                    folder: r"C:\Docs".into(),
                    active: true,
                    marked: vec![r"C:\Docs\été.txt".into()],
                    marked_total: 1,
                }],
            }),
            Reply::Folder(FolderReply {
                items: vec![item(), indexed_item()],
                total: 2,
            }),
            Reply::Names(NamesReply {
                items: vec![indexed_item()],
                truncated: true,
                not_indexed: vec![r"D:\".into()],
            }),
            Reply::Files(FilesReply {
                items: vec![item()],
                truncated: false,
                timed_out: true,
                unread: true,
            }),
            Reply::Sizes(SizesReply {
                total: 12,
                files: 3,
                items: vec![SizedItem {
                    path: r"C:\Docs\gros".into(),
                    is_dir: true,
                    size: 10,
                    files: 2,
                    whole: false,
                }],
                items_total: 4,
                timed_out: true,
                unreadable: 1,
                online_only: 1,
            }),
            Reply::Sync(Box::new(SyncReply {
                id: 3,
                asked: Some(OpId(4)),
                erased: 1,
                aside: vec![Aside {
                    path: r"b\c".into(),
                    is_dir: true,
                    why: AsideWhy::NoBin,
                }],
                ..SyncReply::default()
            })),
            Reply::Compared(ComparedReply {
                id: 3,
                running: true,
                seen: 9,
                equal: 2,
                counts: vec![(DiffKind::OnlyLeft, 1)],
                items: vec![Difference {
                    path: r"sous\été.txt".into(),
                    is_dir: false,
                    kind: DiffKind::OnlyLeft,
                }],
                items_total: 1,
                online_only: 1,
                too_deep: 1,
                read: 5,
                links: 1,
                contents: true,
            }),
            Reply::Duplicates(DuplicatesReply {
                id: 4,
                running: false,
                files: 9,
                read: (5, 10),
                wasted: 5,
                groups: vec![DuplicateGroup {
                    size: 5,
                    wasted: 5,
                    copies: vec![DuplicateCopy {
                        path: r"C:\a\b.txt".into(),
                        modified_ms: 1,
                        links: 1,
                        protected: true,
                    }],
                    copies_total: 2,
                }],
                groups_total: 1,
                groups_found: 2,
                skipped: 1,
                unreadable: 1,
                online_only: 1,
            }),
            Reply::Tags {
                names: vec![(TagColor::Red, "À relire".into())],
                items: vec![TaggedItem {
                    path: r"C:\a".into(),
                    tags: vec![TagColor::Red],
                    gone: true,
                }],
                total: 3,
            },
            Reply::TagsChanged {
                changed: 2,
                before: Vec::new(),
            },
            Reply::NewNames {
                lines: vec![NewName {
                    from: "a".into(),
                    to: "b?".into(),
                    refusal: Some("Non.".into()),
                }],
            },
            Reply::Started {
                id: OpId(7),
                undoable: true,
            },
            Reply::Operation(OperationReply {
                id: OpId(7),
                state: AgentOpState::Failed,
                percent: 50,
                undoable: true,
                undone: false,
                errors: vec![Failure {
                    name: "a.txt".into(),
                    message: "Accès refusé.".into(),
                    check: None,
                }],
                errors_total: 1,
                results: vec![r"D:\x\b.txt".into()],
                results_total: 1,
                left_out: Box::new(LeftOut {
                    links: 1,
                    links_named: vec!["lien".into()],
                    skipped: 2,
                    no_streams: Some("2 fichiers".into()),
                }),
                tested: Some(Tested {
                    files: 3,
                    unverified: true,
                    open_ended: false,
                    unread: 1,
                }),
            }),
            Reply::Done,
            Reply::Failed {
                message: "Dossier introuvable".into(),
            },
        ]);
    }

    #[test]
    fn the_wire_is_camel_case_and_tagged_by_kind() {
        let wire = written(&Frame {
            id: 7,
            body: Request::SearchFiles {
                rule: rule(),
                max: 10,
                timeout_s: 30,
            },
        });
        let json: serde_json::Value = serde_json::from_slice(&wire).unwrap();
        assert_eq!(json["id"], 7);
        assert_eq!(json["body"]["kind"], "searchFiles");
        assert_eq!(json["body"]["timeoutS"], 30);

        let wire = written(&Reply::Files(FilesReply {
            items: vec![item()],
            truncated: false,
            timed_out: true,
            unread: false,
        }));
        let json: serde_json::Value = serde_json::from_slice(&wire).unwrap();
        assert_eq!(json["kind"], "files");
        assert_eq!(json["timedOut"], true);
        assert_eq!(json["items"][0]["isDir"], false);
        assert_eq!(json["items"][0]["modifiedMs"], -1);
    }

    /// A word this side does not know is no request: nothing guesses that a replacement was meant.
    #[test]
    fn an_agent_has_no_word_to_replace() {
        let ask = |rule: &str| {
            let line = format!(
                "{{\"kind\":\"copy\",\"sources\":[],\"folder\":\"\",\"onConflict\":\"{rule}\"}}\n"
            );
            read_frame::<Request>(&mut line.as_bytes())
        };
        assert!(ask("keepBoth").unwrap().is_some());
        assert!(ask("replace").is_err());
    }

    #[test]
    fn a_name_with_a_newline_and_quotes_stays_one_line() {
        let show = Request::Show {
            path: "C:\\a\n\"b\"\r\n.txt".into(),
        };
        let wire = written(&show);
        assert_eq!(wire.iter().filter(|&&b| b == b'\n').count(), 1);
        assert_eq!(wire.last(), Some(&b'\n'));
        assert_eq!(read_frame(&mut wire.as_slice()).unwrap(), Some(show));
    }

    #[test]
    fn a_frame_of_the_longest_length_passes() {
        // (the two quotes and the `\n` make up the rest)
        let longest = "a".repeat(MAX_FRAME - 3);
        let wire = written(&longest);
        assert_eq!(wire.len(), MAX_FRAME);
        assert_eq!(read_frame(&mut wire.as_slice()).unwrap(), Some(longest));
    }

    #[test]
    fn a_frame_too_long_is_refused() {
        let mut wire = vec![b'a'; MAX_FRAME];
        wire.push(b'\n');
        let mut reader = wire.as_slice();
        let error = read_frame::<String>(&mut reader).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(reader.len(), 1, "nothing is read past the longest frame");

        // a line that never ends is not read for ever
        let mut endless = BufReader::new(io::repeat(b'a'));
        let error = read_frame::<String>(&mut endless).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        let mut wire = Vec::new();
        let error = write_frame(&mut wire, &"a".repeat(MAX_FRAME - 2)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(wire.is_empty(), "nothing of a refused frame is written");
    }

    #[test]
    fn the_end_is_none() {
        assert_eq!(read_frame::<Request>(&mut io::empty()).unwrap(), None);
    }

    #[test]
    fn a_cut_frame_is_an_error() {
        let wire = written(&Request::Status);
        for cut in [1, wire.len() - 1] {
            let error = read_frame::<Request>(&mut &wire[..cut]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof, "cut at {cut}");
        }
    }

    #[test]
    fn a_whole_line_that_is_no_message_is_invalid() {
        for line in [&b"{\n"[..], b"{\"kind\":\"format\"}\n", b"\n"] {
            let error = read_frame::<Request>(&mut &line[..]).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }
}
