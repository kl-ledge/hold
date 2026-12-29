//! What hold.exe and a companion program say to each other on the program's stdin and stdout:
//! frames, each a JSON line ([`Header`]) then, when its `bytes` says so, that many raw bytes (a
//! piece of a file). Every request has its own `id`; what answers it, and the pieces and acks of
//! its file, carry the same. Pieces go [`WINDOW`] at most ahead of their acks, both ways, so that
//! neither side holds more than a few in memory and a slow file never stops the others.
//!
//! Never a secret here but those `Connect` carries, the server's and its bastion's, on the pipe between the two programs only:
//! no command line, no file, no log.

use std::io::{self, BufRead, Write};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::connection::SftpAuth;
use hold_core::remote::{Dates, Health, Hop, Refusal, Secret};
use hold_engine::remote::{HopAccess, RemoteError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The wire's version: a program that answers another is not used.
pub const VERSION: u32 = 5;

/// How often a long request says it is still at work ([`Body::Alive`]).
#[cfg(not(test))]
pub const ALIVE_SECONDS: u64 = 15;
#[cfg(test)]
pub const ALIVE_SECONDS: u64 = 1;

/// The most bytes a piece carries.
pub const CHUNK: usize = 256 * 1024;

/// The pieces that go ahead of their acks.
pub const WINDOW: usize = 8;

/// The longest JSON line read: a listing's batch fits well within.
const LINE_MAX: u64 = 64 * 1024 * 1024;

/// One frame's JSON line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Header {
    /// The request it belongs to.
    pub id: u64,
    /// The raw bytes that follow the line.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bytes: u32,
    /// What it says.
    #[serde(flatten)]
    pub body: Body,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // (serde's signature)
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The secret of `Connect`, as the frame carries it to the program: the one place it is
/// written ([`Secret`] has no `Serialize` of its own).
#[allow(clippy::ref_option)] // (serde's signature)
fn exposed<S: serde::Serializer>(secret: &Option<Secret>, out: S) -> Result<S::Ok, S::Error> {
    secret.as_ref().map(Secret::expose).serialize(out)
}

/// The bastion a connection goes through, and what signs in to it. What only hold.exe uses of a
/// [`Hop`] (its identifier, « Retenir ») stays there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireHop {
    name: String,
    host: String,
    port: u16,
    user: String,
    auth: WireAuth,
    key: String,
    /// Written on the pipe only, as the server's.
    #[serde(serialize_with = "exposed")]
    pub secret: Option<Secret>,
    pub trust: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum WireAuth {
    Agent,
    Key,
    Password,
}

impl WireHop {
    pub fn of(access: &HopAccess<'_>) -> Self {
        let hop = access.hop;
        Self {
            name: hop.name.clone(),
            host: hop.host.clone(),
            port: hop.port,
            user: hop.user.clone(),
            auth: match hop.auth {
                SftpAuth::Agent => WireAuth::Agent,
                SftpAuth::Key => WireAuth::Key,
                SftpAuth::Password => WireAuth::Password,
            },
            key: hop.key.clone(),
            secret: access.secret.cloned(),
            trust: access.trust.map(str::to_string),
        }
    }

    pub fn hop(&self) -> Hop {
        Hop {
            id: None,
            name: self.name.clone(),
            host: self.host.clone(),
            port: self.port,
            user: self.user.clone(),
            auth: match self.auth {
                WireAuth::Agent => SftpAuth::Agent,
                WireAuth::Key => SftpAuth::Key,
                WireAuth::Password => SftpAuth::Password,
            },
            key: self.key.clone(),
            remember: false,
        }
    }
}

/// What a frame says: the requests of hold.exe, the pieces and acks of a file both ways, and
/// the companion's answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Body {
    /// The first request: the wire's version.
    Hello {
        version: u32,
    },
    /// Opens a session to `connection` (as `settings.json` writes it, its `id` apart, given as
    /// `connection_id`: the frame's own `id` is the request's).
    Connect {
        connection: Value,
        connection_id: String,
        /// Written on the pipe only: its `Debug` is `•••`, as everywhere (plan, « aucun secret
        /// dans un Debug »).
        #[serde(serialize_with = "exposed")]
        secret: Option<Secret>,
        trust: Option<String>,
        /// The bastion to go through; the connection is never opened without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hop: Option<Box<WireHop>>,
    },
    /// Closes a session; nothing answers.
    Close {
        session: u64,
    },
    List {
        session: u64,
        path: String,
        batch: usize,
    },
    Health {
        session: u64,
    },
    Stat {
        session: u64,
        path: String,
    },
    /// The file comes back in `Data` pieces, then `Moved`.
    Read {
        session: u64,
        path: String,
        from: u64,
    },
    /// The file goes in `Data` pieces, then `End`; `Moved` answers.
    Write {
        session: u64,
        path: String,
        from: u64,
    },
    Rename {
        session: u64,
        from: String,
        to: String,
    },
    /// Shift F5 on the server (S3): `Did` answers; `Cancel` stops a folder's copy.
    Duplicate {
        session: u64,
        from: String,
        to: String,
        dir: bool,
    },
    RefusesTakenNames {
        session: u64,
    },
    /// What the server guarantees in the folder `path`; `Guarantees` answers.
    Conditions {
        session: u64,
        path: String,
    },
    RemoveFile {
        session: u64,
        path: String,
    },
    IsLink {
        session: u64,
        path: String,
    },
    RemoveDir {
        session: u64,
        path: String,
    },
    MakeDir {
        session: u64,
        path: String,
    },
    FreeSpace {
        session: u64,
        path: String,
    },
    CheckFile {
        session: u64,
        path: String,
        length: u64,
    },
    PublishesInPlace {
        session: u64,
    },
    /// Whether a cut read goes on from where it stopped (`Session::reads_resume`); `Answer`.
    ReadsResume {
        session: u64,
    },
    /// What its listed dates are worth (`Session::dates`); `DatesAre` answers.
    Dates {
        session: u64,
    },
    /// The file's own date (`Session::file_date`); `Dated` answers.
    FileDate {
        session: u64,
        path: String,
    },
    /// What is at the file `path` and its ETag; `Tagged` answers.
    Tag {
        session: u64,
        path: String,
    },
    /// The file goes in `Data` pieces, then `End`, written over `path` in one go (only while
    /// its ETag is `if_match`, when given); `Moved` answers.
    PutOver {
        session: u64,
        path: String,
        if_match: Option<String>,
    },
    /// The file goes in `Data` pieces, then `End`, written at `path` under `when` and kept
    /// under `key` if cut, going on from byte `from` (`Session::put_resumable`); `Moved`
    /// answers.
    PutResumable {
        session: u64,
        path: String,
        when: WirePutWhen,
        key: String,
        from: u64,
    },
    /// How many bytes of `path` a cut upload of `key` left to go on from; `Space` answers
    /// (`None`: nothing).
    Resumable {
        session: u64,
        path: String,
        key: String,
    },

    /// A piece of a file: `bytes` follow.
    Data,
    /// The last piece was sent.
    End,
    /// A piece was taken.
    Ack,
    /// The person stopped it, or the side that takes the file cannot go on.
    Cancel,
    /// A long request still at work on the service (a copy there, a rename): sent every
    /// [`ALIVE_SECONDS`], so that the side that waits does not take it for gone.
    Alive,

    /// The answer to `Hello`.
    Hi {
        version: u32,
    },
    /// A connection's step, as the kind words it.
    Step {
        text: String,
    },
    Connected {
        session: u64,
    },
    Refused {
        refusal: Refusal,
    },
    Batch {
        entries: Vec<WireEntry>,
    },
    Listed {
        result: Result<usize, WireListError>,
    },
    Healthy {
        health: Health,
    },
    Stamped {
        result: Result<Option<WireStamp>, WireError>,
    },
    /// The bytes a `Read` or a `Write` moved.
    Moved {
        result: Result<u64, WireError>,
    },
    Did {
        result: Result<(), WireError>,
    },
    Answer {
        result: Result<bool, WireError>,
    },
    Space {
        space: Option<u64>,
    },
    /// The answer to `Conditions`.
    Guarantees {
        if_match: bool,
        versions: bool,
    },
    /// A SHA-256, in hexadecimal.
    Sum {
        sum: Option<String>,
    },
    /// The answer to `Tag`.
    Tagged {
        result: Result<Option<WireTag>, WireError>,
    },
    /// The answer to `Dates`.
    DatesAre {
        dates: Dates,
    },
    /// The answer to `FileDate`.
    Dated {
        result: Result<Option<i64>, WireError>,
    },
    /// A request this program does not know.
    Unknown,
}

/// An entry of a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
    pub attrs: u32,
    pub link: bool,
}

impl From<&Entry> for WireEntry {
    fn from(e: &Entry) -> Self {
        Self {
            name: e.name.to_string(),
            dir: e.kind == EntryKind::Dir,
            size: e.size,
            modified: e.modified_ms,
            attrs: e.attrs,
            link: e.link,
        }
    }
}

impl From<WireEntry> for Entry {
    fn from(w: WireEntry) -> Self {
        let kind = if w.dir {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        let mut e = Entry::new(&w.name, kind, w.size, w.modified, w.attrs);
        e.link = w.link;
        e
    }
}

/// What is at a path (never an `id`: a server has no file numbers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireStamp {
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
}

impl From<Stamp> for WireStamp {
    fn from(s: Stamp) -> Self {
        Self {
            dir: s.dir,
            size: s.size,
            modified: s.modified_ms,
        }
    }
}

/// When a [`Body::PutResumable`] may write (`hold_engine::remote::PutWhen`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WirePutWhen {
    Absent,
    Etag(String),
    Anything,
}

impl From<&hold_engine::remote::PutWhen> for WirePutWhen {
    fn from(w: &hold_engine::remote::PutWhen) -> Self {
        use hold_engine::remote::PutWhen;
        match w {
            PutWhen::Absent => Self::Absent,
            PutWhen::Etag(e) => Self::Etag(e.clone()),
            PutWhen::Anything => Self::Anything,
        }
    }
}

impl From<WirePutWhen> for hold_engine::remote::PutWhen {
    fn from(w: WirePutWhen) -> Self {
        match w {
            WirePutWhen::Absent => Self::Absent,
            WirePutWhen::Etag(e) => Self::Etag(e),
            WirePutWhen::Anything => Self::Anything,
        }
    }
}

/// What is at a file and its ETag, read together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireTag {
    pub stamp: WireStamp,
    pub etag: String,
}

impl From<WireStamp> for Stamp {
    fn from(w: WireStamp) -> Self {
        Self {
            dir: w.dir,
            size: w.size,
            modified_ms: w.modified,
            id: None,
        }
    }
}

/// Why a listing stopped. A remote source never gives an archive's fault: one would come back
/// as a system error without a code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WireListError {
    NotFound,
    AccessDenied,
    Account,
    InvalidName,
    NotADirectory,
    NotReady,
    NoMedia,
    NetworkPath,
    ServerSilent,
    Os(u32),
    Cancelled,
}

impl From<ListError> for WireListError {
    fn from(e: ListError) -> Self {
        match e {
            ListError::NotFound => Self::NotFound,
            ListError::AccessDenied => Self::AccessDenied,
            ListError::Account => Self::Account,
            ListError::InvalidName => Self::InvalidName,
            ListError::NotADirectory => Self::NotADirectory,
            ListError::NotReady => Self::NotReady,
            ListError::NoMedia => Self::NoMedia,
            ListError::NetworkPath => Self::NetworkPath,
            ListError::ServerSilent => Self::ServerSilent,
            ListError::Os(code) => Self::Os(code),
            ListError::Archive(_) => Self::Os(0),
            ListError::Cancelled => Self::Cancelled,
        }
    }
}

impl From<WireListError> for ListError {
    fn from(e: WireListError) -> Self {
        match e {
            WireListError::NotFound => Self::NotFound,
            WireListError::AccessDenied => Self::AccessDenied,
            WireListError::Account => Self::Account,
            WireListError::InvalidName => Self::InvalidName,
            WireListError::NotADirectory => Self::NotADirectory,
            WireListError::NotReady => Self::NotReady,
            WireListError::NoMedia => Self::NoMedia,
            WireListError::NetworkPath => Self::NetworkPath,
            WireListError::ServerSilent => Self::ServerSilent,
            WireListError::Os(code) => Self::Os(code),
            WireListError::Cancelled => Self::Cancelled,
        }
    }
}

/// Why an operation on a server's file did not happen ([`RemoteError`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WireError {
    NotFound,
    Exists,
    Denied(String),
    Lost,
    Cancelled,
    Changed,
    Unsupported,
    Local(String),
    Other(String),
}

impl From<RemoteError> for WireError {
    fn from(e: RemoteError) -> Self {
        match e {
            RemoteError::NotFound => Self::NotFound,
            RemoteError::Exists => Self::Exists,
            RemoteError::Denied(why) => Self::Denied(why),
            RemoteError::Lost => Self::Lost,
            RemoteError::Cancelled => Self::Cancelled,
            RemoteError::Changed => Self::Changed,
            RemoteError::Unsupported => Self::Unsupported,
            RemoteError::Local(why) => Self::Local(why),
            RemoteError::Other(why) => Self::Other(why),
        }
    }
}

impl From<WireError> for RemoteError {
    fn from(e: WireError) -> Self {
        match e {
            WireError::NotFound => Self::NotFound,
            WireError::Exists => Self::Exists,
            WireError::Denied(why) => Self::Denied(why),
            WireError::Lost => Self::Lost,
            WireError::Cancelled => Self::Cancelled,
            WireError::Changed => Self::Changed,
            WireError::Unsupported => Self::Unsupported,
            WireError::Local(why) => Self::Local(why),
            WireError::Other(why) => Self::Other(why),
        }
    }
}

/// A SHA-256 in hexadecimal.
pub fn hex(sum: &[u8; 32]) -> String {
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

/// A SHA-256 read from hexadecimal; `None` when it is not one.
pub fn unhex(text: &str) -> Option<[u8; 32]> {
    let mut sum = [0u8; 32];
    if text.len() != 64 {
        return None;
    }
    for (i, b) in sum.iter_mut().enumerate() {
        *b = u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(sum)
}

/// Writes one frame: its line, then `bytes` (at most [`CHUNK`]).
///
/// # Errors
///
/// The pipe is closed.
pub fn send(out: &mut dyn Write, id: u64, body: &Body, bytes: &[u8]) -> io::Result<()> {
    let header = Header {
        id,
        bytes: u32::try_from(bytes.len()).map_err(io::Error::other)?,
        body: body.clone(),
    };
    let mut line = serde_json::to_vec(&header).map_err(io::Error::other)?;
    line.push(b'\n');
    out.write_all(&line)?;
    out.write_all(bytes)?;
    out.flush()
}

/// Reads one frame; `None` at the end of the pipe.
///
/// # Errors
///
/// The pipe broke, or what came is no frame (a line too long, a piece too big, not JSON).
pub fn receive(input: &mut dyn BufRead) -> io::Result<Option<(Header, Vec<u8>)>> {
    let mut line = Vec::new();
    let read = io::Read::take(&mut *input, LINE_MAX).read_until(b'\n', &mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a frame's line is cut or too long",
        ));
    }
    let header: Header = serde_json::from_slice(&line).map_err(io::Error::other)?;
    let size = header.bytes as usize;
    if size > CHUNK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a piece is too big",
        ));
    }
    let mut bytes = vec![0u8; size];
    input.read_exact(&mut bytes)?;
    Ok(Some((header, bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_a_line_then_its_bytes() {
        let mut pipe = Vec::new();
        send(&mut pipe, 7, &Body::Data, b"abc\ndef").unwrap();
        send(&mut pipe, 8, &Body::Close { session: 2 }, &[]).unwrap();
        assert!(pipe.starts_with(br#"{"id":7,"bytes":7,"op":"data"}"#));
        let mut input = io::Cursor::new(pipe);
        let (h, b) = receive(&mut input).unwrap().unwrap();
        assert_eq!(
            (h.id, h.body, b.as_slice()),
            (7, Body::Data, &b"abc\ndef"[..])
        );
        let (h, b) = receive(&mut input).unwrap().unwrap();
        assert_eq!((h.id, h.body, b.len()), (8, Body::Close { session: 2 }, 0));
        assert!(receive(&mut input).unwrap().is_none());
    }

    /// A request whose body has an id of its own (the connection's) keeps the frame's.
    #[test]
    fn a_connection_s_id_is_not_the_frame_s() {
        let connect = Body::Connect {
            connection: serde_json::json!({ "kind": "s3", "name": "aws-perso" }),
            connection_id: "c3".into(),
            secret: None,
            trust: None,
            hop: None,
        };
        let mut pipe = Vec::new();
        send(&mut pipe, 9, &connect, &[]).unwrap();
        let (h, _) = receive(&mut io::Cursor::new(pipe)).unwrap().unwrap();
        assert_eq!((h.id, h.body), (9, connect));
    }

    /// The secret of `Connect` crosses the pipe, and never shows in a `Debug` (review-qa, m4).
    #[test]
    fn a_connection_s_secret_crosses_but_never_shows() {
        let connect = Body::Connect {
            connection: serde_json::json!({ "kind": "s3", "name": "aws-perso" }),
            connection_id: "c3".into(),
            secret: Some(Secret::new("cle-secrete-7Xq")),
            trust: None,
            hop: None,
        };
        assert!(!format!("{connect:?}").contains("cle-secrete-7Xq"));
        assert!(format!("{connect:?}").contains("•••"));
        let mut pipe = Vec::new();
        send(&mut pipe, 9, &connect, &[]).unwrap();
        let (h, _) = receive(&mut io::Cursor::new(pipe)).unwrap().unwrap();
        let Body::Connect { secret, .. } = h.body else {
            panic!("a connection");
        };
        assert_eq!(secret.as_ref().map(Secret::expose), Some("cle-secrete-7Xq"));
    }

    #[test]
    fn a_piece_too_big_or_a_cut_line_is_no_frame() {
        let line = format!("{{\"id\":1,\"bytes\":{},\"op\":\"data\"}}\n", CHUNK + 1);
        assert!(receive(&mut io::Cursor::new(line.into_bytes())).is_err());
        assert!(receive(&mut io::Cursor::new(b"{\"id\":1,\"op\":\"end\"}".to_vec())).is_err());
    }

    #[test]
    fn the_answers_keep_what_they_carry() {
        let bodies = [
            Body::Refused {
                refusal: Refusal::Refused { why: "non".into() },
            },
            Body::Listed {
                result: Err(WireListError::Os(5)),
            },
            Body::Moved {
                result: Err(WireError::Denied("Access Denied".into())),
            },
            Body::Stamped {
                result: Ok(Some(WireStamp {
                    dir: false,
                    size: 3,
                    modified: 9,
                })),
            },
        ];
        for body in bodies {
            let mut pipe = Vec::new();
            send(&mut pipe, 1, &body, &[]).unwrap();
            let (h, _) = receive(&mut io::Cursor::new(pipe)).unwrap().unwrap();
            assert_eq!(h.body, body);
        }
        let sum = [0xab; 32];
        assert_eq!(unhex(&hex(&sum)), Some(sum));
        assert_eq!(unhex("zz"), None);
    }

    #[test]
    fn an_entry_crosses_whole() {
        let mut e = Entry::new("photo.JPG", EntryKind::File, 12, 34, 0);
        e.link = true;
        assert_eq!(Entry::from(WireEntry::from(&e)), e);
    }
}
