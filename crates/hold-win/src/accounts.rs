//! Connecting Windows to a server with another account than the session's, as Explorer does: the
//! connection is Windows' own, used by every share of that server. Those Hold opened are listed
//! here and closed with it; those of others (a mapped drive, Explorer) are never touched.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use hold_core::ops::view::AccountConflict;
use hold_core::state::ConnectError;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::WNet::{
    CONNECT_TEMPORARY, NET_CONNECT_FLAGS, NETRESOURCEW, RESOURCETYPE_ANY, WNetAddConnection2W,
    WNetCancelConnection2W, WNetGetConnectionW,
};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_ENTERPRISE, CRED_TYPE_DOMAIN_PASSWORD, CREDENTIALW, CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::wide::wide;

/// How long closing Hold waits for its connections to close.
const CLOSE_WITHIN: Duration = Duration::from_secs(2);

/// A connection Hold opened.
struct Opened {
    /// The server, in lower case.
    server: String,
    /// What was connected: the share, or `\\server\IPC$`; or the drive letter given to the share
    /// (`Z:`), which closing removes for the session (decision 28).
    remote: String,
    /// The account.
    user: String,
}

/// The connections Hold opened.
static OPENED: Mutex<Vec<Opened>> = Mutex::new(Vec::new());

fn opened() -> MutexGuard<'static, Vec<Opened>> {
    OPENED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A secret as Windows reads it, wiped when it goes.
struct Secret(Vec<u16>);

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// Connects Windows to `address` (a share, or `server` alone) as `user`. A connection Hold opened
/// to that server before is closed first: Windows takes one account a server. `remember` has
/// Windows keep the password for the server; the answer says whether that went as asked. Blocks
/// for as long as the server takes: off the window's thread.
///
/// # Errors
///
/// Why Windows did not connect; nothing is remembered then.
pub fn connect(
    address: &Path,
    server: &str,
    user: &str,
    password: &str,
    remember: bool,
) -> Result<bool, ConnectError> {
    let key = server.to_lowercase();
    close(|s| s == key);
    // (the list of shares is read through `IPC$`)
    let remote = match hold_core::path::server(address) {
        Some(_) => format!(r"\\{server}\IPC$"),
        None => address.to_string_lossy().into_owned(),
    };
    let secret = Secret(wide(password));
    let (mut to, name) = (wide(&remote), wide(user));
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_ANY,
        lpRemoteName: PWSTR(to.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: `resource` and the NUL-terminated UTF-16 strings outlive the call, which writes to
    // none of them. Without CONNECT_INTERACTIVE no window of Windows opens.
    // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetaddconnection2w
    let code = unsafe {
        WNetAddConnection2W(
            &resource,
            PCWSTR(secret.0.as_ptr()),
            PCWSTR(name.as_ptr()),
            CONNECT_TEMPORARY,
        )
    };
    if code.0 != 0 {
        return Err(match failure(code.0) {
            ConnectError::Conflict(_) => ConnectError::Conflict(conflict(&key)),
            other => other,
        });
    }
    opened().push(Opened {
        server: key,
        remote,
        user: user.to_string(),
    });
    Ok(!remember || keep(server, user, &secret))
}

/// Gives `share` (`\\nas\photos`) the drive letter `letter` for the session only
/// (`CONNECT_TEMPORARY`, never `CONNECT_UPDATE_PROFILE`: decision 28), with the account Windows
/// already uses for its server; closing Hold removes it. A letter already given to that share
/// (by Explorer, or before) is left as it is. Blocks for as long as the server takes: off the
/// window's thread.
///
/// # Errors
///
/// Windows' error code: the letter taken by another drive (`ERROR_ALREADY_ASSIGNED`, 85), the
/// server refusing…
pub fn map_letter(share: &Path, letter: char) -> Result<(), u32> {
    let drive = format!("{}:", letter.to_ascii_uppercase());
    let remote = share.to_string_lossy().into_owned();
    if remote_of(&drive).is_some_and(|r| r.eq_ignore_ascii_case(&remote)) {
        return Ok(());
    }
    let (mut to, mut local) = (wide(&remote), wide(&drive));
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_ANY,
        lpLocalName: PWSTR(local.as_mut_ptr()),
        lpRemoteName: PWSTR(to.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: `resource` and the NUL-terminated UTF-16 strings it points at outlive the call,
    // which writes to none of them. No user or password: the account of the server's connection
    // (or the session's); without CONNECT_INTERACTIVE no window of Windows opens.
    // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetaddconnection2w
    let code = unsafe {
        WNetAddConnection2W(&resource, PCWSTR::null(), PCWSTR::null(), CONNECT_TEMPORARY)
    };
    if code.0 != 0 {
        return Err(code.0);
    }
    let server = (crate::netprobe::server_of(share)).map_or_else(String::new, |s| s.to_lowercase());
    opened().push(Opened {
        server,
        remote: drive,
        user: String::new(),
    });
    Ok(())
}

fn failure(code: u32) -> ConnectError {
    match code {
        // ERROR_ACCESS_DENIED, ERROR_INVALID_PASSWORD, ERROR_LOGON_FAILURE and the accounts that
        // may not sign in (restricted, hours, expired, disabled, type, to change, locked),
        // ERROR_NOT_AUTHENTICATED, ERROR_BAD_USERNAME
        5 | 86 | 1326..=1328 | 1330 | 1331 | 1385 | 1793 | 1907 | 1909 | 1244 | 2202 => {
            ConnectError::Refused
        }
        // ERROR_SESSION_CREDENTIAL_CONFLICT: whose, [`conflict`] says
        1219 => ConnectError::Conflict(AccountConflict::Other { drive: None }),
        code => ConnectError::Os(code),
    }
}

/// Who holds the other account on `server` (in lower case): Hold, when one of its connections
/// still serves (it was not closed), or another program, with the drive on that server if
/// there is one.
fn conflict(server: &str) -> AccountConflict {
    if let Some(o) = opened()
        .iter()
        .find(|o| o.server == server && !o.user.is_empty())
    {
        return AccountConflict::Hold {
            user: o.user.clone(),
        };
    }
    AccountConflict::Other {
        drive: drive_on(server),
    }
}

/// The first drive letter connected to a share of `server` (in lower case): `Z:`.
fn drive_on(server: &str) -> Option<String> {
    let prefix = format!(r"\\{server}\");
    ('A'..='Z')
        .map(|l| format!("{l}:"))
        .find(|drive| remote_of(drive).is_some_and(|r| r.to_lowercase().starts_with(&prefix)))
}

/// What drive `drive` (`Z:`) is connected to (`\\nas\photos`), if it is a network drive.
fn remote_of(drive: &str) -> Option<String> {
    let local = wide(drive);
    let mut buffer = vec![0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: `local` is NUL-terminated UTF-16 and `buffer` holds `len` units; both outlive
    // the call, which writes within `buffer` only.
    // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetgetconnectionw
    let code = unsafe {
        WNetGetConnectionW(
            PCWSTR(local.as_ptr()),
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut len,
        )
    };
    if code.0 != 0 {
        return None;
    }
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

/// The user as Windows keeps it for a server: with a domain, the server itself without one.
pub(crate) fn full_user(server: &str, user: &str) -> String {
    match user.contains(['\\', '@']) {
        true => user.to_string(),
        false => format!(r"{server}\{user}"),
    }
}

/// Has Windows keep the password for `server`, as Explorer's « Mémoriser » does.
fn keep(server: &str, user: &str, secret: &Secret) -> bool {
    let (mut target, mut name) = (wide(server), wide(full_user(server, user)));
    // (its NUL left out)
    let chars = secret.0.len().saturating_sub(1);
    let credential = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_DOMAIN_PASSWORD,
        TargetName: PWSTR(target.as_mut_ptr()),
        Comment: PWSTR::null(),
        LastWritten: FILETIME::default(),
        CredentialBlobSize: (chars * 2) as u32,
        CredentialBlob: secret.0.as_ptr().cast_mut().cast(),
        Persist: CRED_PERSIST_ENTERPRISE,
        AttributeCount: 0,
        Attributes: std::ptr::null_mut(),
        TargetAlias: PWSTR::null(),
        UserName: PWSTR(name.as_mut_ptr()),
    };
    // SAFETY: `credential` and what it points at outlive the call, which only reads them; the
    // blob's size is within its buffer.
    // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credwritew
    unsafe { CredWriteW(&credential, 0) }.is_ok()
}

/// Closes the connections Hold opened to the servers `which` says; one still in use stays, and
/// stays in the list.
fn close(which: impl Fn(&str) -> bool) {
    let (its, others): (Vec<_>, Vec<_>) = std::mem::take(&mut *opened())
        .into_iter()
        .partition(|o| which(&o.server));
    opened().extend(others);
    for o in its {
        let name = wide(&o.remote);
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call.
        // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetcancelconnection2w
        let code =
            unsafe { WNetCancelConnection2W(PCWSTR(name.as_ptr()), NET_CONNECT_FLAGS(0), false) };
        // ERROR_OPEN_FILES, ERROR_DEVICE_IN_USE
        if matches!(code.0, 2401 | 2404) {
            opened().push(o);
        }
    }
}

/// Closes every connection Hold opened, before it exits: a silent server is waited for
/// [`CLOSE_WITHIN`] at most.
pub fn close_all() {
    if opened().is_empty() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        close(|_| true);
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(CLOSE_WITHIN);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_account_and_a_second_one_are_told_apart() {
        assert_eq!(failure(1326), ConnectError::Refused);
        assert!(matches!(failure(1219), ConnectError::Conflict(_)));
        assert_eq!(failure(53), ConnectError::Os(53));
    }

    /// Hold's own connection that still serves is Hold's conflict, with its account; none,
    /// another program's.
    #[test]
    fn a_conflict_names_hold_s_account_or_another_program() {
        let server = "hold-conflict-test-zq7";
        assert_eq!(conflict(server), AccountConflict::Other { drive: None });
        opened().push(Opened {
            server: server.into(),
            remote: format!(r"\\{server}\IPC$"),
            user: r"DEV\autre".into(),
        });
        assert_eq!(
            conflict(server),
            AccountConflict::Hold {
                user: r"DEV\autre".into()
            }
        );
        opened().retain(|o| o.server != server);
    }

    #[test]
    fn a_user_without_a_domain_is_the_server_s() {
        assert_eq!(full_user("nas", "moi"), r"nas\moi");
        assert_eq!(full_user("nas", r"DEV\moi"), r"DEV\moi");
        assert_eq!(full_user("nas", "moi@dev.lan"), "moi@dev.lan");
    }

    /// A server that is not there: an error, no window, nothing kept as open.
    #[test]
    fn no_server_no_connection() {
        let address = Path::new(r"\\hold-no-such-machine-zq7");
        let result = connect(address, "hold-no-such-machine-zq7", "moi", "x", false);
        assert!(matches!(result, Err(ConnectError::Os(_))), "{result:?}");
        // (another test may hold an entry of its own server meanwhile)
        assert!(
            !opened()
                .iter()
                .any(|o| o.server == "hold-no-such-machine-zq7")
        );
        close_all();
    }
}
