//! Where a remote folder is: the kind, the connection by its identifier, and the path on the
//! server. The state, the favourites, the history, the session, the tabs and the queue name a
//! remote source by this, never by the connection's name (spec, « Adresses, noms et
//! identifiants »); the address is only how it is written for the person ([`super::address`]).

use super::{ConnectionId, RemoteKind};

/// A folder or a file on a remote source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RemoteLocation {
    /// The kind of source.
    pub kind: RemoteKind,
    /// The connection.
    pub connection: ConnectionId,
    /// The path on the server, `/` separated, always starting with `/`, taken as typed (no
    /// decoding). S3: always with its bucket first (`/photos-famille/2026/Noël 01.jpg`); `/`
    /// alone is the list of the buckets.
    pub path: String,
}

impl RemoteLocation {
    /// The S3 bucket of the path, `None` at the root of the buckets or for another kind.
    pub fn bucket(&self) -> Option<&str> {
        if self.kind != RemoteKind::S3 {
            return None;
        }
        let first = self.path.trim_start_matches('/').split('/').next()?;
        (!first.is_empty()).then_some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s3_carries_its_bucket() {
        let at = |path: &str| RemoteLocation {
            kind: RemoteKind::S3,
            connection: ConnectionId::Saved(1),
            path: path.into(),
        };
        assert_eq!(
            at("/photos-famille/2026/Noël 01.jpg").bucket(),
            Some("photos-famille")
        );
        assert_eq!(at("/photos-famille/").bucket(), Some("photos-famille"));
        assert_eq!(at("/").bucket(), None);
        let sftp = RemoteLocation {
            kind: RemoteKind::Sftp,
            ..at("/var/www")
        };
        assert_eq!(sftp.bucket(), None);
    }
}
