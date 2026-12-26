//! Where a remote folder is: the kind, the connection by its identifier, and the path on the
//! server. The state, the favourites, the history, the session, the tabs and the queue name a
//! remote source by this, never by the connection's name (spec, « Adresses, noms et
//! identifiants »); the address is only how it is written for the person ([`super::address`]).

use std::path::{Path, PathBuf};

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

    /// Its path in a tab, the history and the session: `<sftp c1>/var/www`, by the
    /// connection's identifier and never its name, as `<résultats 3>` is the results' path
    /// (decision 162). `None` for SMB, whose folders keep their UNC paths.
    pub fn to_path(&self) -> Option<PathBuf> {
        let scheme = self.kind.scheme()?;
        Some(PathBuf::from(format!(
            "<{scheme} {}>{}",
            self.connection, self.path
        )))
    }

    /// The location whose path `path` is ([`to_path`](Self::to_path)); `None` for any other.
    pub fn from_path(path: &Path) -> Option<Self> {
        let text = path.to_str()?.strip_prefix('<')?;
        let (head, rest) = text.split_once('>')?;
        let (scheme, id) = head.split_once(' ')?;
        let (kind, false) = RemoteKind::from_scheme(scheme)? else {
            return None;
        };
        let connection = ConnectionId::parse(id)?;
        rest.starts_with('/').then(|| Self {
            kind,
            connection,
            path: rest.to_string(),
        })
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

    #[test]
    fn a_remote_folder_has_a_path_by_its_connection_s_id() {
        let at = RemoteLocation {
            kind: RemoteKind::Sftp,
            connection: ConnectionId::Saved(1),
            path: "/var/www/Noël été".into(),
        };
        let path = at.to_path().unwrap();
        assert_eq!(path, PathBuf::from("<sftp c1>/var/www/Noël été"));
        assert_eq!(RemoteLocation::from_path(&path), Some(at.clone()));
        let typed = RemoteLocation {
            kind: RemoteKind::S3,
            connection: ConnectionId::Typed(2),
            path: "/".into(),
        };
        assert_eq!(
            RemoteLocation::from_path(&typed.to_path().unwrap()),
            Some(typed)
        );
        let smb = RemoteLocation {
            kind: RemoteKind::Smb,
            ..at
        };
        assert_eq!(smb.to_path(), None, "SMB keeps its UNC paths");
        for other in [
            r"D:\Projets",
            "<résultats 3>",
            "<ftps c1>/x",
            "<sftp vps>/x",
            "<sftp c1>x",
            "sftp://vps/x",
        ] {
            assert_eq!(RemoteLocation::from_path(Path::new(other)), None, "{other}");
        }
    }
}
