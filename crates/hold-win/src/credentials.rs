//! The secrets of the remote connections in Windows' Credential Manager (choice 4 of the
//! remote sources, decision 23): `CredWriteW`, `CredReadW`, `CredDeleteW`, type
//! `CRED_TYPE_GENERIC`, persistence `CRED_PERSIST_LOCAL_MACHINE` (the secret stays on this PC,
//! it does not follow a roaming profile). Targets `Hold/<id>/password`, `Hold/<id>/secret-key`,
//! `Hold/<id>/passphrase` ([`SecretSlot::target`](hold_core::remote::SecretSlot::target)). Hold
//! reads only its own targets. Nothing goes to the registry.
//!
//! The blob is the secret in UTF-16 (little-endian, without its NUL), as Windows keeps its
//! own (decision 43). Every buffer that held a secret is wiped before it is freed. The
//! credential's `Comment` is the server it was kept for (not a secret): read for another
//! server, the secret is removed and absent, never sent (decision 159).

use std::sync::{Mutex, MutexGuard, PoisonError};

use hold_core::remote::{Secret, SecretStore, StoreError};
use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_ENTERPRISE, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE, CRED_TYPE_DOMAIN_PASSWORD, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
    CredReadW, CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::wide::wide;

/// Why a secret over `CRED_MAX_CREDENTIAL_BLOB_SIZE` (2 560 bytes, 1 280 UTF-16 units) is not
/// kept, as the end of the alert line.
const TOO_LONG: &str = "il est trop long pour Windows (1 280 caractères au plus)";

/// How many times a credential is removed before Hold says that Windows still keeps it.
const REMOVALS: usize = 10;

/// Why a credential that Windows keeps giving back is not forgotten, as the end of the alert line.
const STILL_KEPT: &str = "Windows le garde encore après l'avoir supprimé";

/// Held for each call that reads, writes or removes a credential. When several run at the same
/// time, even on different targets, Windows can answer that a write or a removal is done and
/// lose it: a kept password is not found, a forgotten one comes back. Reads count too: with
/// only the changes one at a time, a removed secret still came back.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub(crate) fn one_at_a_time() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows' Credential Manager, for Hold's targets.
#[derive(Debug, Default, Clone, Copy)]
pub struct CredentialStore;

/// UTF-16 units of a secret, wiped when they go.
struct Units(Vec<u16>);

impl Drop for Units {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// What Windows answered, in its words and its code.
fn answer(e: &windows::core::Error) -> StoreError {
    let words = e.message();
    let words = words.trim().trim_end_matches('.');
    StoreError::windows(&format!("{words} ({})", e.code().0 & 0xFFFF))
}

/// Whether `e` says there is no such target.
fn not_found(e: &windows::core::Error) -> bool {
    e.code() == ERROR_NOT_FOUND.to_hresult()
}

/// Removes `target`, again until Windows says there is no such target: [`ONE_AT_A_TIME`] covers
/// Hold's own calls only, and another program's at the same time can undo a removal.
fn remove(target: &str, kind: CRED_TYPE) -> Result<(), StoreError> {
    let name = wide(target);
    let _alone = one_at_a_time();
    for _ in 0..REMOVALS {
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-creddeletew
        match unsafe { CredDeleteW(PCWSTR(name.as_ptr()), kind, None) } {
            Ok(()) => {}
            Err(e) if not_found(&e) => return Ok(()),
            Err(e) => return Err(answer(&e)),
        }
    }
    Err(StoreError(STILL_KEPT.to_string()))
}

impl SecretStore for CredentialStore {
    fn put(&self, target: &str, server: &str, secret: &Secret) -> Result<(), StoreError> {
        let units = Units(secret.expose().encode_utf16().collect());
        let bytes = units.0.len() * 2;
        if bytes > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(StoreError(TOO_LONG.to_string()));
        }
        let mut name = wide(target);
        let mut comment = wide(server);
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            Comment: PWSTR(comment.as_mut_ptr()),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: bytes as u32,
            CredentialBlob: units.0.as_ptr().cast_mut().cast(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR::null(),
        };
        let _alone = one_at_a_time();
        // SAFETY: `credential` and the buffers it points at (`name`, `comment`, `units`) outlive the call,
        // which only reads them; the blob's size is within `units`.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credwritew
        unsafe { CredWriteW(&credential, 0) }.map_err(|e| answer(&e))
    }

    fn get(&self, target: &str, server: &str) -> Result<Option<Secret>, StoreError> {
        let name = wide(target);
        let mut read: *mut CREDENTIALW = std::ptr::null_mut();
        let alone = one_at_a_time();
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; `read` receives a
        // buffer Windows allocates, freed by `CredFree` below.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credreadw
        let found = unsafe { CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut read) };
        drop(alone);
        match found {
            Ok(()) => {}
            Err(e) if not_found(&e) => return Ok(None),
            Err(e) => return Err(answer(&e)),
        }
        // SAFETY: on success `read` points at a CREDENTIALW Windows filled, whose blob is
        // `CredentialBlobSize` bytes; it is read, then wiped and freed once.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credfree
        unsafe {
            let c = &*read;
            let kept_for = match c.Comment.is_null() {
                true => String::new(),
                false => c.Comment.to_string().unwrap_or_default(),
            };
            let size = c.CredentialBlobSize as usize;
            let blob: &mut [u8] = match c.CredentialBlob.is_null() {
                true => &mut [],
                false => std::slice::from_raw_parts_mut(c.CredentialBlob, size),
            };
            let units = Units(
                blob.as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u16::from_le_bytes(*b))
                    .collect(),
            );
            blob.fill(0);
            CredFree(read.cast());
            if kept_for != server {
                drop(units);
                self.delete(target)?;
                return Ok(None);
            }
            let text = String::from_utf16(&units.0)
                .map_err(|_| StoreError("Windows a rendu un secret illisible".to_string()))?;
            Ok(Some(Secret::new(text)))
        }
    }

    fn holds(&self, target: &str, server: &str) -> Result<bool, StoreError> {
        let name = wide(target);
        let mut read: *mut CREDENTIALW = std::ptr::null_mut();
        let alone = one_at_a_time();
        // SAFETY: as in `get`: `name` outlives the call, `read` is freed by `CredFree` below.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credreadw
        let found = unsafe { CredReadW(PCWSTR(name.as_ptr()), CRED_TYPE_GENERIC, None, &mut read) };
        drop(alone);
        match found {
            Ok(()) => {}
            Err(e) if not_found(&e) => return Ok(false),
            Err(e) => return Err(answer(&e)),
        }
        // SAFETY: on success `read` points at a CREDENTIALW Windows filled; only its `Comment`
        // is read. The blob is not read: it is wiped in place, then the buffer is freed once.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credfree
        unsafe {
            let c = &*read;
            let kept_for = match c.Comment.is_null() {
                true => String::new(),
                false => c.Comment.to_string().unwrap_or_default(),
            };
            if !c.CredentialBlob.is_null() {
                std::ptr::write_bytes(c.CredentialBlob, 0, c.CredentialBlobSize as usize);
            }
            CredFree(read.cast());
            Ok(kept_for == server)
        }
    }

    fn delete(&self, target: &str) -> Result<(), StoreError> {
        remove(target, CRED_TYPE_GENERIC)
    }

    fn forget_server(&self, server: &str) -> Result<(), StoreError> {
        remove(server, CRED_TYPE_DOMAIN_PASSWORD)
    }

    fn keep_server(&self, server: &str, user: &str, secret: &Secret) -> Result<(), StoreError> {
        let units = Units(secret.expose().encode_utf16().collect());
        let bytes = units.0.len() * 2;
        if bytes > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err(StoreError(TOO_LONG.to_string()));
        }
        let mut target = wide(server);
        let mut name = wide(crate::accounts::full_user(server, user));
        // (as Explorer's « Mémoriser » and the account window write it: it follows the profile)
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_DOMAIN_PASSWORD,
            TargetName: PWSTR(target.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: bytes as u32,
            CredentialBlob: units.0.as_ptr().cast_mut().cast(),
            Persist: CRED_PERSIST_ENTERPRISE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(name.as_mut_ptr()),
        };
        let _alone = one_at_a_time();
        // SAFETY: `credential` and the buffers it points at (`target`, `name`, `units`) outlive
        // the call, which only reads them; the blob's size is within `units`.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credwritew
        unsafe { CredWriteW(&credential, 0) }.map_err(|e| answer(&e))
    }

    fn server_user(&self, server: &str) -> Result<Option<String>, StoreError> {
        let name = wide(server);
        let mut read: *mut CREDENTIALW = std::ptr::null_mut();
        let alone = one_at_a_time();
        // SAFETY: `name` is NUL-terminated UTF-16 that outlives the call; `read` receives a
        // buffer Windows allocates, freed by `CredFree` below.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credreadw
        let found = unsafe {
            CredReadW(
                PCWSTR(name.as_ptr()),
                CRED_TYPE_DOMAIN_PASSWORD,
                None,
                &mut read,
            )
        };
        drop(alone);
        match found {
            Ok(()) => {}
            Err(e) if not_found(&e) => return Ok(None),
            Err(e) => return Err(answer(&e)),
        }
        // SAFETY: on success `read` points at a CREDENTIALW Windows filled (its blob, for this
        // type, is never given to a process); its user is read, then it is freed once.
        // https://learn.microsoft.com/windows/win32/api/wincred/nf-wincred-credfree
        unsafe {
            let c = &*read;
            let user = match c.UserName.is_null() {
                true => None,
                false => c.UserName.to_string().ok(),
            };
            CredFree(read.cast());
            Ok(user.filter(|u| !u.is_empty()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A test target, `Hold/test-<random>/…`, removed when the test ends, failed or not.
    struct TestTarget(String);

    impl TestTarget {
        fn new(what: &str) -> Self {
            // (two tests in parallel can read the same clock tick: the counter keeps their
            // targets apart, or one test's secret is read, or removed, by the other)
            static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(format!(
                "Hold/test-{:x}-{}-{n}/{what}",
                nanos,
                std::process::id()
            ))
        }
    }

    impl Drop for TestTarget {
        fn drop(&mut self) {
            let _ = CredentialStore.delete(&self.0);
        }
    }

    #[test]
    fn writes_reads_and_deletes_a_test_target() {
        let target = TestTarget::new("password");
        let store = CredentialStore;
        assert_eq!(store.get(&target.0, SERVER).unwrap(), None);
        let secret = Secret::new("pâté-Zq9 🔑");
        store.put(&target.0, SERVER, &secret).unwrap();
        assert_eq!(
            store.get(&target.0, SERVER).unwrap().unwrap().expose(),
            "pâté-Zq9 🔑"
        );
        store.put(&target.0, SERVER, &Secret::new("autre")).unwrap();
        assert_eq!(
            store.get(&target.0, SERVER).unwrap().unwrap().expose(),
            "autre"
        );
        store.delete(&target.0).unwrap();
        assert_eq!(store.get(&target.0, SERVER).unwrap(), None);
        // deleting what is not there is not an error
        store.delete(&target.0).unwrap();
    }

    const SERVER: &str = "sftp://deploy@vps-test:22";

    #[test]
    fn a_secret_kept_for_another_server_is_removed_not_given() {
        let target = TestTarget::new("password");
        let store = CredentialStore;
        store
            .put(&target.0, SERVER, &Secret::new("hunter2"))
            .unwrap();
        // asked only whether it is there, it stays: for its own server, not for another
        assert!(store.holds(&target.0, SERVER).unwrap());
        assert!(!store.holds(&target.0, "sftp://root@other:22").unwrap());
        assert!(store.holds(&target.0, SERVER).unwrap());
        assert_eq!(store.get(&target.0, "sftp://root@other:22").unwrap(), None);
        // removed: even its own server no longer finds it
        assert!(!store.holds(&target.0, SERVER).unwrap());
        assert_eq!(store.get(&target.0, SERVER).unwrap(), None);
    }

    #[test]
    fn a_secret_too_long_is_refused_without_writing() {
        let target = TestTarget::new("passphrase");
        let long = Secret::new("x".repeat(CRED_MAX_CREDENTIAL_BLOB_SIZE as usize));
        let e = CredentialStore.put(&target.0, SERVER, &long).unwrap_err();
        assert_eq!(e.0, TOO_LONG);
        assert_eq!(CredentialStore.get(&target.0, SERVER).unwrap(), None);
        assert_eq!(
            CRED_MAX_CREDENTIAL_BLOB_SIZE / 2,
            1280,
            "the limit the text gives"
        );
        // 1 280 units are kept
        let most = Secret::new("x".repeat(1280));
        CredentialStore.put(&target.0, SERVER, &most).unwrap();
        let kept = CredentialStore.get(&target.0, SERVER).unwrap().unwrap();
        assert_eq!(kept.expose().len(), 1280);
    }

    #[test]
    fn a_server_at_the_longest_hold_writes_is_kept() {
        let target = TestTarget::new("secret-key");
        let server = format!("s3://{}", "é".repeat(hold_core::remote::SERVER_MAX - 5));
        assert_eq!(server.encode_utf16().count(), hold_core::remote::SERVER_MAX);
        CredentialStore
            .put(&target.0, &server, &Secret::new("k"))
            .unwrap();
        let kept = CredentialStore.get(&target.0, &server).unwrap().unwrap();
        assert_eq!(kept.expose(), "k");
    }

    /// The user Windows keeps for the SMB server `server`, if it keeps one.
    fn server_user(server: &str) -> Option<String> {
        CredentialStore.server_user(server).unwrap()
    }

    /// The SMB server's password (« Retenir », decision 17): written for its user, found under
    /// the server's name, forgotten by « Oublier aussi… », twice without error.
    #[test]
    fn keeps_and_forgets_a_server_s_password() {
        let target = TestTarget::new("x");
        let server = target.0.replace(['/', '-'], "").to_lowercase();
        let store = CredentialStore;
        assert_eq!(server_user(&server), None);
        store
            .keep_server(&server, "moi", &Secret::new("pâté-Zq9"))
            .unwrap();
        assert_eq!(server_user(&server), Some(format!(r"{server}\moi")));
        store
            .keep_server(&server, r"DOMAINE\toi", &Secret::new("autre"))
            .unwrap();
        assert_eq!(server_user(&server).as_deref(), Some(r"DOMAINE\toi"));
        store.forget_server(&server).unwrap();
        assert_eq!(server_user(&server), None);
        store.forget_server(&server).unwrap();
    }
}
