//! The bytes of `check-file-name`, the SFTP extension (draft-ietf-secsh-filexfer-extensions)
//! that has the server hash a file's first bytes: what lets an upload resume (spec,
//! « Garanties et cas limites »). OpenSSH's `sftp-server` does not have it; russh-sftp sends
//! its bytes through `extended()`.

use sha2::{Digest, Sha256};

/// The extension's name: the file named by its path.
pub const CHECK_FILE: &str = "check-file-name";

/// The request for the SHA-256 of the first `length` bytes of `path`, in one block. `length`
/// is never 0 here: 0 asks the server for the whole file.
pub fn check_file_request(path: &str, length: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(path.len() + 40);
    put_string(&mut out, path.as_bytes());
    put_string(&mut out, b"sha256");
    out.extend_from_slice(&0u64.to_be_bytes());
    out.extend_from_slice(&length.to_be_bytes());
    // block size 0: one hash for the whole range
    out.extend_from_slice(&0u32.to_be_bytes());
    out
}

/// The hash in the server's answer, when it used SHA-256 and sent one hash of 32 bytes.
pub fn check_file_reply(data: &[u8]) -> Option<[u8; 32]> {
    let (alg, rest) = take_string(data)?;
    if alg != b"sha256" {
        return None;
    }
    rest.try_into().ok()
}

/// The SHA-256 of nothing: what `check-file` would say of a file's first 0 bytes.
pub fn empty_hash() -> [u8; 32] {
    Sha256::digest([]).into()
}

fn put_string(out: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
}

fn take_string(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = u32::from_be_bytes(data.get(..4)?.try_into().ok()?);
    let len = usize::try_from(len).ok()?;
    let rest = data.get(4..)?;
    Some((rest.get(..len)?, rest.get(len..)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_names_the_path_the_hash_and_the_range() {
        let bytes = check_file_request("/var/a.txt", 1024);
        let mut want = Vec::new();
        want.extend_from_slice(&10u32.to_be_bytes());
        want.extend_from_slice(b"/var/a.txt");
        want.extend_from_slice(&6u32.to_be_bytes());
        want.extend_from_slice(b"sha256");
        want.extend_from_slice(&0u64.to_be_bytes());
        want.extend_from_slice(&1024u64.to_be_bytes());
        want.extend_from_slice(&0u32.to_be_bytes());
        assert_eq!(bytes, want);
    }

    #[test]
    fn a_sha256_reply_gives_its_hash() {
        let hash = [7u8; 32];
        let mut reply = Vec::new();
        put_string(&mut reply, b"sha256");
        reply.extend_from_slice(&hash);
        assert_eq!(check_file_reply(&reply), Some(hash));
    }

    #[test]
    fn another_hash_or_several_blocks_give_nothing() {
        let mut md5 = Vec::new();
        put_string(&mut md5, b"md5");
        md5.extend_from_slice(&[1u8; 16]);
        assert_eq!(check_file_reply(&md5), None);

        let mut two = Vec::new();
        put_string(&mut two, b"sha256");
        two.extend_from_slice(&[1u8; 64]);
        assert_eq!(check_file_reply(&two), None);

        assert_eq!(check_file_reply(&[0, 0]), None);
        assert_eq!(check_file_reply(&[0, 0, 0, 9, b'x']), None);
    }

    #[test]
    fn nothing_hashes_as_sha256_says() {
        let hex: String = empty_hash().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
