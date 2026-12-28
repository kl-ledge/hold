//! The region of an Amazon bucket, for the S3 form's help: pasted `s3://bucket` under
//! « Amazon S3 », the form asks it to fill « Région » (design-ux's (b'), 2026-12-28).
//!
//! One request without any account, `HEAD /<bucket>` on `s3.amazonaws.com`: Amazon names the
//! bucket's region in `x-amz-bucket-region` even when it refuses (403) or redirects (301), so no
//! key, profile or secret leaves the PC. The path form keeps a bucket with dots under the
//! certificate of `s3.amazonaws.com`. Any failure gives nothing: the form says nothing then.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;

/// Amazon's global endpoint: it answers for a bucket of any region.
const HOST: &str = "s3.amazonaws.com";
/// How long each step may take: the form waits for nothing longer.
const WAIT: Duration = Duration::from_secs(5);
/// The most of the response's head read.
const HEAD_MAX: usize = 16 * 1024;

/// The region of Amazon bucket `bucket`, `None` for a name that is not a bucket's or for any
/// failure. Blocking: call it off the window's thread.
#[must_use]
pub fn bucket_region(bucket: &str) -> Option<String> {
    if !is_bucket_name(bucket) {
        return None;
    }
    let (config, _) = crate::tls::config(None).ok()?;
    let at = (HOST, 443).to_socket_addrs().ok()?.next()?;
    let tcp = TcpStream::connect_timeout(&at, WAIT).ok()?;
    tcp.set_read_timeout(Some(WAIT)).ok()?;
    tcp.set_write_timeout(Some(WAIT)).ok()?;
    let name = rustls::pki_types::ServerName::try_from(HOST).ok()?;
    let connection = rustls::ClientConnection::new(Arc::new(config), name).ok()?;
    let mut tls = rustls::StreamOwned::new(connection, tcp);
    tls.write_all(request(bucket).as_bytes()).ok()?;
    let mut head = Vec::new();
    let mut chunk = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < HEAD_MAX {
        match tls.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => head.extend_from_slice(&chunk[..n]),
        }
    }
    region_of(&String::from_utf8_lossy(&head))
}

/// The request: the bucket in the path, no account.
fn request(bucket: &str) -> String {
    format!(
        "HEAD /{bucket} HTTP/1.1\r\nHost: {HOST}\r\nUser-Agent: Hold\r\nConnection: close\r\n\r\n"
    )
}

/// A bucket's name as Amazon allows it: 3 to 63 lowercase letters, digits, `-` and `.`, a
/// letter or a digit at both ends; nothing else goes into the request.
fn is_bucket_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (3..=63).contains(&bytes.len())
        && (bytes.iter())
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-' || *c == b'.')
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
}

/// The region a response's head names, if it names one as a region is written.
fn region_of(head: &str) -> Option<String> {
    let value = head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("x-amz-bucket-region")
            .then(|| value.trim())
    })?;
    let region = !value.is_empty()
        && value.len() <= 32
        && (value.bytes()).all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
    region.then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bucket_s_name_goes_into_the_request() {
        for ok in ["photos", "my.bucket-2", "abc"] {
            assert!(is_bucket_name(ok), "{ok}");
        }
        for bad in [
            "ab",
            "Photos",
            "a b",
            "-ab",
            "ab.",
            "a/b",
            "a\r\nb",
            &"a".repeat(64),
        ] {
            assert!(!is_bucket_name(bad), "{bad:?}");
        }
        assert!(bucket_region("a/b").is_none(), "refused before any request");
        assert_eq!(
            request("photos"),
            "HEAD /photos HTTP/1.1\r\nHost: s3.amazonaws.com\r\nUser-Agent: Hold\r\n\
             Connection: close\r\n\r\n"
        );
    }

    #[test]
    fn the_region_is_read_from_the_head_of_any_answer() {
        let refused = "HTTP/1.1 403 Forbidden\r\nx-amz-bucket-region: eu-west-3\r\n\
                       Content-Type: application/xml\r\n\r\n";
        assert_eq!(region_of(refused).as_deref(), Some("eu-west-3"));
        let moved = "HTTP/1.1 301 Moved Permanently\r\nX-Amz-Bucket-Region:ap-south-1\r\n\r\n";
        assert_eq!(region_of(moved).as_deref(), Some("ap-south-1"));
        assert_eq!(
            region_of("HTTP/1.1 404 Not Found\r\nServer: AmazonS3\r\n\r\n"),
            None
        );
        assert_eq!(
            region_of("HTTP/1.1 403 x\r\nx-amz-bucket-region: <b>\r\n\r\n"),
            None
        );
        assert_eq!(region_of(""), None);
    }
}
