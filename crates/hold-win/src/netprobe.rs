// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/netprobe.rs at 00303a5, adapted for Hold.

//! Whether the server behind a network folder answers at all, asked quickly before the folder is read.
//!
//! A share on a server that is asleep, switched off or gone keeps a listing waiting for Windows' own SMB timeout: about 21 s
//! (measured upstream against an address nobody answers), up to a minute elsewhere. A TCP connection to the server's SMB port
//! answers or not within a couple of seconds, so the folder says "the server does not answer" at once instead.
//!
//! Only plain servers are asked: `\\wsl$`, `\\wsl.localhost`, `\\tsclient` (redirectors, not TCP servers), WebDAV names
//! (`\\host@SSL\...`) and the local machine go straight to the listing. A name that does not resolve goes to the listing too:
//! Windows then gives its own error. A network drive that is not an SMB share (WinFsp, WebDAV, NFS) is never asked, and a name
//! lookup still running at the limit is not an answer of "silent".
//!
//! Reduced for Hold: no router detection (it guards file operations, a later lot) and no `sysstatus`.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How long the whole question (name lookup and connection) may take.
pub const ASK_FOR: Duration = Duration::from_secs(2);
/// How long an answer is kept: a silent server briefly (a refresh soon asks again), one that answered longer.
const KEEP_SILENT: Duration = Duration::from_secs(5);
const KEEP_ANSWERED: Duration = Duration::from_secs(60);
/// SMB, and NetBIOS session service for old servers.
const PORTS: [u16; 2] = [445, 139];

static SEEN: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);

/// The server of a UNC path (`\\server\share\...`, `\\?\UNC\server\share\...`) or of a network drive letter, when it is one to ask.
pub fn server_of(p: &Path) -> Option<String> {
    let s = p.to_string_lossy();
    let unc = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        rest.to_string()
    } else if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        drive_target(s.get(4..)?)?
    } else if let Some(rest) = s.strip_prefix(r"\\") {
        rest.to_string()
    } else {
        drive_target(&s)?
    };
    let server = unc.split(['\\', '/']).next()?.to_string();
    worth_asking(&server).then_some(server)
}

fn worth_asking(server: &str) -> bool {
    let low = server.to_ascii_lowercase();
    !(low.is_empty()
        || low.contains('@')
        || matches!(
            low.as_str(),
            "wsl$" | "wsl.localhost" | "tsclient" | "localhost" | "127.0.0.1" | "::1" | "." | "?"
        ))
}

/// `X:...` on a network drive: the `server\share` it is connected to (without the leading backslashes).
fn drive_target(s: &str) -> Option<String> {
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::core::{PCWSTR, PWSTR};
    let b = s.as_bytes();
    if b.len() < 2 || b[1] != b':' || !b[0].is_ascii_alphabetic() {
        return None;
    }
    // (only a share of the SMB redirector has a server to ask: a WinFsp, WebDAV or NFS drive is listed straight away)
    if crate::drives::kind_of(b[0] as char) != crate::drives::DriveKind::Network
        || !smb_drive(b[0] as char)
    {
        return None;
    }
    let local = crate::wide::wide(format!("{}:", b[0] as char));
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `local` is NUL-terminated UTF-16; `buf` is writable for `len` characters, and `len` says so.
    // https://learn.microsoft.com/windows/win32/api/winnetwk/nf-winnetwk-wnetgetconnectionw
    let r = unsafe {
        WNetGetConnectionW(
            PCWSTR(local.as_ptr()),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if r.0 != 0 {
        return None;
    }
    crate::wide::from_wide(&buf)
        .strip_prefix(r"\\")
        .map(str::to_string)
}

/// Whether the drive letter is a share of Windows' SMB redirector (read from the object namespace: nothing goes over the network).
fn smb_drive(letter: char) -> bool {
    use windows::Win32::Storage::FileSystem::QueryDosDeviceW;
    use windows::core::PCWSTR;
    let name = crate::wide::wide(format!("{letter}:"));
    let mut buf = vec![0u16; 1024];
    // SAFETY: `name` is NUL-terminated UTF-16; the slice tells the call how much it may write.
    // https://learn.microsoft.com/windows/win32/api/fileapi/nf-fileapi-querydosdevicew
    let n = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut buf)) } as usize;
    // (not readable: asked as before, the lookup's own rule still protects a made-up name)
    n == 0 || smb_device(&crate::wide::from_wide(&buf[..n.min(buf.len())]))
}

/// Whether a drive letter's device (`\Device\LanmanRedirector\;Z:0000000000012345\nas\media`) is the SMB redirector's.
fn smb_device(target: &str) -> bool {
    target
        .to_ascii_lowercase()
        .starts_with(r"\device\lanmanredirector")
}

/// Whether `server` answers on its SMB port within [`ASK_FOR`] (kept for a while, see [`KEEP_SILENT`]).
/// Blocks up to [`ASK_FOR`]: never on the window's thread.
pub fn answers(server: &str) -> bool {
    answers_by(server, tcp)
}

/// One connection attempt: whether `addr` takes it within `limit`.
type Connect = fn(SocketAddr, Duration) -> bool;

fn tcp(addr: SocketAddr, limit: Duration) -> bool {
    TcpStream::connect_timeout(&addr, limit).is_ok()
}

fn seen() -> std::sync::MutexGuard<'static, Option<HashMap<String, (Instant, bool)>>> {
    SEEN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// [`answers`] with the connection attempt given: the tests stand in for a server that never answers, because no real address
/// is sure to stay silent (a VPN or proxy on a TUN adapter takes every connection itself, at once).
fn answers_by(server: &str, connect: Connect) -> bool {
    let key = server.to_ascii_lowercase();
    if let Some((at, ok)) = seen().as_ref().and_then(|m| m.get(&key).copied())
        && at.elapsed() < if ok { KEEP_ANSWERED } else { KEEP_SILENT }
    {
        return ok;
    }
    let ok = ask(server, connect);
    seen()
        .get_or_insert_with(HashMap::new)
        .insert(key, (Instant::now(), ok));
    ok
}

/// The question itself, on a thread of its own so a name lookup that hangs cannot hold the caller past [`ASK_FOR`].
fn ask(server: &str, connect: Connect) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    let host = server.to_string();
    let started = Instant::now();
    // (set once the name is known to be a machine's: only then can "no answer in time" mean a silent server)
    let named = std::sync::Arc::new(AtomicBool::new(false));
    let named_there = named.clone();
    std::thread::spawn(move || {
        let addrs: Vec<_> = match (host.as_str(), PORTS[0]).to_socket_addrs() {
            Ok(a) => a.collect(),
            // not a name this lookup knows: the listing goes ahead and Windows says what is wrong
            Err(_) => {
                let _ = tx.send(true);
                return;
            }
        };
        named_there.store(true, Ordering::Relaxed);
        let candidates: Vec<SocketAddr> = PORTS
            .iter()
            .flat_map(|&port| addrs.iter().map(move |a| SocketAddr::new(a.ip(), port)))
            .collect();
        let _ = tx.send(any_answers(
            candidates,
            ASK_FOR.saturating_sub(started.elapsed()),
            connect,
        ));
    });
    // The limit passed. With the name still being looked up nothing is known about any server: Windows takes seconds to give up
    // on a name no machine has, and that is what a cloud drive's made-up server name is. The listing goes ahead.
    rx.recv_timeout(ASK_FOR + Duration::from_millis(200))
        .unwrap_or_else(|_| !named.load(Ordering::Relaxed))
}

/// Whether any of `candidates` takes a TCP connection within `limit`, all tried at once: an address that never answers (a
/// link-local IPv6 address the server does not listen on, given first by the name lookup) waits out its time without holding up
/// the others.
fn any_answers(candidates: Vec<SocketAddr>, limit: Duration, connect: Connect) -> bool {
    if candidates.is_empty() || limit.is_zero() {
        return false;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let n = candidates.len();
    for a in candidates {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(connect(a, limit));
        });
    }
    drop(tx);
    let until = Instant::now() + limit;
    for _ in 0..n {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_taken_from_unc_paths_and_redirectors_are_left_alone() {
        assert_eq!(
            server_of(Path::new(r"\\nas\media\films")),
            Some("nas".into())
        );
        assert_eq!(
            server_of(Path::new(r"\\?\UNC\192.168.1.20\share")),
            Some("192.168.1.20".into())
        );
        assert_eq!(server_of(Path::new(r"\\wsl$\Ubuntu\home")), None);
        assert_eq!(server_of(Path::new(r"\\wsl.localhost\Ubuntu")), None);
        assert_eq!(server_of(Path::new(r"\\tsclient\C")), None);
        assert_eq!(
            server_of(Path::new(r"\\files.example.com@SSL\DavWWWRoot")),
            None
        );
        assert_eq!(server_of(Path::new(r"\\localhost\c$")), None);
        assert_eq!(server_of(Path::new(r"\\?\C:\Windows")), None);
        assert_eq!(server_of(Path::new(r"C:\Windows")), None);
    }

    #[test]
    fn only_a_drive_of_the_smb_redirector_has_a_server_to_ask() {
        assert!(smb_device(
            r"\Device\LanmanRedirector\;Z:0000000000012345\nas\media"
        ));
        assert!(!smb_device(r"\Device\WinFsp.Mup\;X:\Filen\Filen"));
        assert!(!smb_device(
            r"\Device\WebDavRedirector\;W:0000000000012345\files.example.com@SSL\DavWWWRoot"
        ));
        assert!(!smb_device(r"\Device\HarddiskVolume3"));
        // this machine's system drive is a disk, not a share
        assert!(!smb_drive('C'));
    }

    /// A server that never answers: the attempt waits out its whole time. Stood in for rather than reached, because a VPN or
    /// proxy on a TUN adapter answers every address itself.
    fn silent(_: SocketAddr, limit: Duration) -> bool {
        std::thread::sleep(limit);
        false
    }

    /// The silent stand-in for 10.255.255.1, a real connection for everything else.
    fn silent_or_tcp(a: SocketAddr, limit: Duration) -> bool {
        if a.ip() == std::net::Ipv4Addr::new(10, 255, 255, 1) {
            silent(a, limit)
        } else {
            tcp(a, limit)
        }
    }

    /// An address that never answers does not hide one that does: every address is tried at once.
    #[test]
    fn an_address_that_never_answers_does_not_hide_one_that_does() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let silent_addr: SocketAddr = format!("10.255.255.1:{port}").parse().unwrap();
        let open: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let t = Instant::now();
        assert!(any_answers(
            vec![silent_addr, open],
            Duration::from_millis(1500),
            silent_or_tcp
        ));
        assert!(
            t.elapsed() < Duration::from_millis(1000),
            "took {:?}",
            t.elapsed()
        );
        drop(listener);
        assert!(!any_answers(
            vec![silent_addr],
            Duration::from_millis(300),
            silent_or_tcp
        ));
    }

    #[test]
    fn a_name_no_machine_has_is_not_a_silent_server() {
        // (a cloud drive's made-up server name: Windows needs longer than the limit to give up on it, and the folder must be listed)
        let t = Instant::now();
        assert!(answers("hold-no-such-machine-zq7"));
        assert!(
            t.elapsed() < ASK_FOR + Duration::from_millis(800),
            "took {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn a_server_nobody_answers_is_told_within_the_limit() {
        // (a documentation address, TEST-NET-1, with the silent stand-in: see [`silent`])
        let t = Instant::now();
        assert!(!answers_by("192.0.2.9", silent));
        assert!(
            t.elapsed() < ASK_FOR + Duration::from_millis(500),
            "took {:?}",
            t.elapsed()
        );
        // the answer is kept: asked again, it comes at once
        let t = Instant::now();
        assert!(!answers_by("192.0.2.9", silent));
        assert!(t.elapsed() < Duration::from_millis(50));
    }
}
