//! A connection chosen in the drives' window (sources distantes, PR 4): it opens in the pane,
//! at its start folder (spec, « Lecteurs et connexions »).

use crate::listing::TabId;
use crate::remote::connection::ConnectionSettings;
use crate::remote::kind::is_offered;
use crate::remote::{Connection, ConnectionId, RemoteLocation};

use super::{Core, Effects};

/// Where connection `c` opens: its start folder (decision 64). SFTP and FTP without one open
/// at `/`; S3 at its bucket, or at the list of the buckets; SMB at its share. The start folder
/// is written as the path of the address, `/` separated (`var/www` is `/var/www`).
pub fn start_path(c: &Connection) -> String {
    let start = c.start.trim().trim_matches(['/', '\\']);
    match &c.settings {
        ConnectionSettings::Smb { share, .. } => {
            let share = share.trim_end_matches('\\');
            if start.is_empty() {
                share.to_string()
            } else {
                format!(r"{share}\{}", start.replace('/', r"\"))
            }
        }
        ConnectionSettings::S3 { bucket, .. } if start.is_empty() && !bucket.is_empty() => {
            format!("/{bucket}")
        }
        _ => format!("/{start}"),
    }
}

impl Core {
    /// A connection of the drives' window, by its digit, a click or Entrée: it opens in the
    /// pane whose active tab is `tab`, at its start folder ([`start_path`]); a locked tab opens
    /// it in a new tab, as a drive does. Nothing for a connection gone or of a kind not offered.
    pub fn connection_open(&mut self, tab: TabId, id: ConnectionId) -> Effects {
        let Some(c) = self.connection(id) else {
            return Effects::default();
        };
        if !is_offered(self.env.offered, c.kind()) {
            return Effects::default();
        }
        let path = start_path(c);
        let at = RemoteLocation {
            kind: c.kind(),
            connection: id,
            path: path.clone(),
        };
        // (SMB has no such path: its share is a UNC path)
        let text = match at.to_path() {
            Some(p) => p.to_string_lossy().into_owned(),
            None => path,
        };
        self.navigate(tab, &text)
    }
}
