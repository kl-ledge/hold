//! TLS of the remote sources that speak it (S3 with PR 10, FTPS with PR 12; choice 6, ADR 0008):
//! `rustls` on `ring`, each certificate checked by `rustls-platform-verifier` (Windows' own
//! store on Windows: name, dates, authority), wrapped so that a refusal says why and gives the
//! certificate's SHA-256 fingerprint, and so that the one certificate the person trusted, by
//! the fingerprint noted in the connection (`trustedCert`), is accepted (spec, « Certificats
//! TLS (FTPS, S3) », decision 10).
//!
//! Windows names one reason; the certificate itself says the others (its dates, its names,
//! whether it signed itself), read here so that every reason is said (design-ux).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use hold_core::remote::certificate::{self, BadCertificate, CertReason};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use sha2::{Digest, Sha256};

/// What the check of a connection's certificate found, read once the handshake failed.
///
/// It holds the refusal of the last handshake only: each handshake starts it empty, and
/// reading it empties it, so a configuration used again (a connection opened again, the
/// connections of the files) never shows an older refusal in place of what failed now.
#[derive(Debug, Clone, Default)]
pub struct Check {
    refused: Arc<Mutex<Option<BadCertificate>>>,
    reached: Arc<AtomicBool>,
}

impl Check {
    /// The certificate the last handshake refused, if it did; once.
    pub fn refused(&self) -> Option<BadCertificate> {
        self.refused.lock().ok().and_then(|mut g| g.take())
    }

    /// A handshake of this configuration got as far as the server's certificate: the server
    /// took the TLS it was asked for (explicit FTPS: `AUTH TLS` was taken). A session taken up
    /// shows no certificate: this says a full handshake, the first of a new configuration.
    pub fn reached(&self) -> bool {
        self.reached.load(Ordering::SeqCst)
    }

    fn note(&self, bad: Option<BadCertificate>) {
        self.reached.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = self.refused.lock() {
            *slot = bad;
        }
    }
}

/// The TLS settings of a connection that trusts `trusted` (its `trustedCert`), with what its
/// check will find.
///
/// # Errors
///
/// The platform's store could not be read (« Windows a refusé ce certificat » has nothing to
/// say then): the message of `rustls`.
pub fn config(trusted: Option<&str>) -> Result<(ClientConfig, Check), String> {
    config_of(trusted, rustls::DEFAULT_VERSIONS)
}

/// [`config`] in TLS 1.2 only, for FTPS: an FTPS server wants each connection of the files to
/// take up the TLS session of its control connection (proftpd and vsftpd by default).
/// `rustls` takes up a TLS 1.2 session as often as asked, but uses each TLS 1.3 ticket once,
/// and proftpd gives two per control connection: its third connection of the files was refused
/// (« client did not reuse TLS session, rejecting data connection », tests/ftp.rs).
///
/// # Errors
///
/// As [`config`].
pub fn config_tls12(trusted: Option<&str>) -> Result<(ClientConfig, Check), String> {
    config_of(trusted, &[&rustls::version::TLS12])
}

fn config_of(
    trusted: Option<&str>,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> Result<(ClientConfig, Check), String> {
    let provider = provider();
    let (verifier, check) = Verifier::new(provider.clone(), trusted)?;
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok((config, check))
}

/// `ring`'s provider (choice 6, ADR 0008). rustls 0.23.48 deprecates it for lacking a
/// post-quantum key exchange, which `aws-lc-rs` has and wants CMake and NASM to build; the
/// SDK's own client on `ring` is the same.
#[allow(deprecated)]
fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The platform's verifier, and the fingerprint the person trusted.
#[derive(Debug)]
struct Verifier {
    inner: Arc<dyn ServerCertVerifier>,
    trusted: Option<String>,
    check: Check,
}

impl Verifier {
    fn new(
        provider: Arc<rustls::crypto::CryptoProvider>,
        trusted: Option<&str>,
    ) -> Result<(Self, Check), String> {
        let inner = rustls_platform_verifier::Verifier::new(provider).map_err(|e| e.to_string())?;
        let check = Check::default();
        let verifier = Self {
            inner: Arc::new(inner),
            trusted: trusted.map(str::to_string),
            check: check.clone(),
        };
        Ok((verifier, check))
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        // (this handshake's own finding only)
        self.check.note(None);
        let refusal = match self.inner.verify_server_cert(
            end_entity,
            intermediates,
            server_name,
            ocsp_response,
            now,
        ) {
            Ok(v) => return Ok(v),
            Err(Error::InvalidCertificate(e)) => e,
            Err(other) => return Err(other),
        };
        let digest: [u8; 32] = Sha256::digest(end_entity.as_ref()).into();
        if let Some(trusted) = &self.trusted
            && certificate::is_fingerprint(trusted, &digest)
        {
            // (the handshake's signature is still checked against its key, below)
            return Ok(ServerCertVerified::assertion());
        }
        let bad = describe(
            end_entity.as_ref(),
            &server_name.to_str(),
            now.as_secs(),
            &refusal,
            &digest,
            self.trusted.is_some(),
        );
        self.check.note(Some(bad));
        Err(Error::InvalidCertificate(refusal))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

/// The certificate `der` refused for `host` at `now` (seconds) with the platform's `refusal`.
fn describe(
    der: &[u8],
    host: &str,
    now: u64,
    refusal: &CertificateError,
    digest: &[u8; 32],
    trusted_another: bool,
) -> BadCertificate {
    let read = Cert::read(der);
    let names = read.as_ref().map(Cert::names).unwrap_or_default();
    let (from, to) = read
        .as_ref()
        .map(|c| (c.not_before, c.not_after))
        .unwrap_or_default();
    let mut reasons = Vec::new();
    let wrong_name = CertReason::WrongName {
        issued_for: names.clone(),
        expected: host.to_string(),
    };
    match refusal {
        CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
            reasons.push(wrong_name.clone());
        }
        CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
            reasons.push(CertReason::Expired { on: day(to) });
        }
        CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
            reasons.push(CertReason::NotYetValid { from: day(from) });
        }
        CertificateError::UnknownIssuer => {
            reasons.push(if read.as_ref().is_some_and(|c| c.issuer == c.subject) {
                CertReason::SelfSigned
            } else {
                CertReason::UnknownAuthority
            })
        }
        CertificateError::Revoked => reasons.push(CertReason::Revoked),
        other => {
            // (Windows' words are the inner error's: the platform verifier puts them in an
            // `OtherError`, which the outer one would show as `Other(OtherError("…"))`)
            let said = match other {
                CertificateError::Other(inner) => inner.to_string(),
                other => other.to_string(),
            };
            let self_signed = read.as_ref().is_some_and(|c| c.issuer == c.subject);
            if self_signed {
                reasons.push(CertReason::SelfSigned);
            }
            // (a certificate that signed itself as an authority: what Windows calls an
            // unknown root, above, and `webpki` a CA used as an end entity, which says no
            // more than « signé par le serveur lui-même »; any other refusal is said too)
            if !(self_signed && said.contains("CaUsedAsEndEntity")) {
                reasons.push(windows_said(&said));
            }
        }
    }
    // what Windows did not say, read in the certificate itself
    if let Some(c) = &read {
        let now = i64::try_from(now).unwrap_or(i64::MAX);
        if c.not_after != 0 && now > c.not_after {
            reasons.push(CertReason::Expired { on: day(to) });
        }
        if c.not_before != 0 && now < c.not_before {
            reasons.push(CertReason::NotYetValid { from: day(from) });
        }
        // (an address in figures against the certificate's addresses, a name against its
        // names; a certificate that names nothing but its common name is left to Windows)
        let wrong = match address(host) {
            Some(ip) => !(c.dns.is_empty() && c.ips.is_empty()) && !c.ips.contains(&ip),
            None => {
                !(c.dns.is_empty() && c.ips.is_empty())
                    && !c.dns.iter().any(|n| matches_name(n, host))
            }
        };
        if wrong {
            reasons.push(wrong_name);
        }
    }
    reasons.sort();
    reasons.dedup();
    BadCertificate {
        host: host.to_string(),
        names,
        valid_from: day(from),
        valid_to: day(to),
        fingerprint: certificate::fingerprint(digest),
        reasons,
        trust_changed: trusted_another,
    }
}

/// `host` when it is an address in figures: `192.0.2.10`, `2001:db8::10` or `[2001:db8::10]`.
fn address(host: &str) -> Option<std::net::IpAddr> {
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse().ok()
}

/// « chaîne incomplète (os error -2146762487) », as the platform's verifier words a code of
/// Windows it does not name: the message, and the code as Windows gives it (`0x800B0109`).
fn windows_said(text: &str) -> CertReason {
    let text = text
        .strip_prefix("invalid peer certificate: ")
        .unwrap_or(text)
        .trim();
    if let Some(at) = text.rfind("(os error ")
        && let Some(code) = text[at + 10..]
            .trim_end_matches(')')
            .trim()
            .parse::<i32>()
            .ok()
    {
        return CertReason::Other {
            message: text[..at].trim().to_string(),
            code: Some(code as u32),
        };
    }
    CertReason::Other {
        message: text.to_string(),
        code: None,
    }
}

/// Whether the certificate's name `pattern` (`*.exemple.fr` too, one label) is `host`.
fn matches_name(pattern: &str, host: &str) -> bool {
    let (pattern, host) = (pattern.to_ascii_lowercase(), host.to_ascii_lowercase());
    let host = host.trim_end_matches('.');
    match pattern.strip_prefix("*.") {
        Some(rest) => host
            .split_once('.')
            .is_some_and(|(label, tail)| !label.is_empty() && tail == rest),
        None => pattern == host,
    }
}

/// `12/11/2026`, the day of `secs` (UTC); « ? » when the certificate did not say.
fn day(secs: i64) -> String {
    if secs == 0 {
        return "?".to_string();
    }
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil(days);
    format!("{d:02}/{m:02}/{y}")
}

/// The calendar day of `days` since 1970-01-01 (H. Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Days since 1970-01-01 of a calendar day.
fn days_of(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// What Hold reads in a certificate (X.509, DER): only what the window says.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cert<'a> {
    issuer: &'a [u8],
    subject: &'a [u8],
    /// Seconds since 1970; 0 when unread.
    not_before: i64,
    not_after: i64,
    /// Its common name.
    cn: Option<String>,
    /// Its names (`subjectAltName`, `dNSName`).
    dns: Vec<String>,
    /// Its addresses (`subjectAltName`, `iPAddress`).
    ips: Vec<std::net::IpAddr>,
}

impl<'a> Cert<'a> {
    fn read(der: &'a [u8]) -> Option<Self> {
        let (cert, _) = tlv(der, 0x30)?;
        let (tbs, _) = tlv(cert, 0x30)?;
        let mut rest = tbs;
        // version [0], optional
        if rest.first() == Some(&0xA0) {
            rest = any(rest)?.1;
        }
        let (_serial, r) = any(rest)?;
        let (_algorithm, r) = any(r)?;
        let (issuer, r) = tlv(r, 0x30)?;
        let (validity, r) = tlv(r, 0x30)?;
        let (subject, r) = tlv(r, 0x30)?;
        let (_key, mut r) = any(r)?;
        let (before, v) = time(validity)?;
        let (after, _) = time(v)?;
        let mut cert = Cert {
            issuer,
            subject,
            not_before: before,
            not_after: after,
            cn: common_name(subject),
            dns: Vec::new(),
            ips: Vec::new(),
        };
        // the optional parts: unique ids [1] [2], extensions [3]
        while let Some((tag, body, next)) = any_tagged(r) {
            if tag == 0xA3 {
                (cert.dns, cert.ips) = alt_names(body).unwrap_or_default();
            }
            r = next;
        }
        Some(cert)
    }

    /// Its names (maquette certificat-ip): its host names then its addresses, each in its
    /// order; its common name only when it names neither.
    fn names(&self) -> Vec<String> {
        if self.dns.is_empty() && self.ips.is_empty() {
            return self.cn.iter().cloned().collect();
        }
        let ips = self.ips.iter().map(std::net::IpAddr::to_string);
        self.dns.iter().cloned().chain(ips).collect()
    }
}

/// The next element of `data`, which must have `tag`: its content, and what follows it.
fn tlv(data: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (t, body, rest) = any_tagged(data)?;
    (t == tag).then_some((body, rest))
}

fn any(data: &[u8]) -> Option<(&[u8], &[u8])> {
    any_tagged(data).map(|(_, b, r)| (b, r))
}

/// The next element of `data`: its tag (one byte: X.509 needs no more), content, what follows.
fn any_tagged(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let len = if first < 0x80 {
        usize::from(first)
    } else {
        let n = usize::from(first & 0x7F);
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let len = rest[..n]
            .iter()
            .fold(0usize, |a, b| (a << 8) | usize::from(*b));
        rest = &rest[n..];
        len
    };
    (rest.len() >= len).then(|| (tag, &rest[..len], &rest[len..]))
}

/// A `UTCTime` (`261112235959Z`) or `GeneralizedTime` (`20261112235959Z`), in seconds.
fn time(data: &[u8]) -> Option<(i64, &[u8])> {
    let (tag, body, rest) = any_tagged(data)?;
    let text = std::str::from_utf8(body).ok()?;
    let digits = |s: &str| s.parse::<i64>().ok();
    let (y, tail) = match tag {
        0x17 => {
            let yy = digits(text.get(0..2)?)?;
            (if yy < 50 { 2000 + yy } else { 1900 + yy }, text.get(2..)?)
        }
        0x18 => (digits(text.get(0..4)?)?, text.get(4..)?),
        _ => return None,
    };
    let m = u32::try_from(digits(tail.get(0..2)?)?).ok()?;
    let d = u32::try_from(digits(tail.get(2..4)?)?).ok()?;
    let h = digits(tail.get(4..6)?)?;
    let mi = digits(tail.get(6..8)?)?;
    let s = digits(tail.get(8..10)?).unwrap_or(0);
    Some((days_of(y, m, d) * 86_400 + h * 3600 + mi * 60 + s, rest))
}

/// The common name (2.5.4.3) of a `Name`.
fn common_name(mut name: &[u8]) -> Option<String> {
    const CN: &[u8] = &[0x55, 0x04, 0x03];
    while let Some((set, rest)) = tlv(name, 0x31) {
        let mut attrs = set;
        while let Some((attr, next)) = tlv(attrs, 0x30) {
            if let Some((oid, value)) = tlv(attr, 0x06)
                && oid == CN
                && let Some((_, text, _)) = any_tagged(value)
            {
                return std::str::from_utf8(text).ok().map(str::to_string);
            }
            attrs = next;
        }
        name = rest;
    }
    None
}

/// The `dNSName`s and `iPAddress`es (IPv4 in 4 bytes, IPv6 in 16) of the `subjectAltName`
/// (2.5.29.17) among the extensions `[3]`.
fn alt_names(extensions: &[u8]) -> Option<(Vec<String>, Vec<std::net::IpAddr>)> {
    const SAN: &[u8] = &[0x55, 0x1D, 0x11];
    let (mut list, _) = tlv(extensions, 0x30)?;
    while let Some((ext, next)) = tlv(list, 0x30) {
        let (oid, mut rest) = tlv(ext, 0x06)?;
        if oid == SAN {
            // (critical, a BOOLEAN, may come first)
            if rest.first() == Some(&0x01) {
                rest = any(rest)?.1;
            }
            let (octets, _) = tlv(rest, 0x04)?;
            let (mut names, _) = tlv(octets, 0x30)?;
            let (mut dns, mut ips) = (Vec::new(), Vec::new());
            while let Some((tag, body, more)) = any_tagged(names) {
                match tag {
                    0x82 => {
                        if let Ok(name) = std::str::from_utf8(body) {
                            dns.push(name.to_string());
                        }
                    }
                    0x87 => {
                        if let Ok(v4) = <[u8; 4]>::try_from(body) {
                            ips.push(std::net::IpAddr::from(v4));
                        } else if let Ok(v6) = <[u8; 16]>::try_from(body) {
                            ips.push(std::net::IpAddr::from(v6));
                        }
                    }
                    _ => {}
                }
                names = more;
            }
            return Some((dns, ips));
        }
        list = next;
    }
    Some((Vec::new(), Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Self-signed for `minio.maison.lan` and `*.maison.lan`, valid from 13/08/2026 to
    /// 12/11/2026 (openssl, its key thrown away: only the certificate is here).
    const SELF_SIGNED: &[u8] = include_bytes!("../tests/data/selfsigned.der");

    fn secs(y: i64, m: u32, d: u32) -> u64 {
        (days_of(y, m, d) * 86_400) as u64
    }

    #[test]
    fn a_certificate_s_dates_and_names_are_read() {
        let c = Cert::read(SELF_SIGNED).unwrap();
        assert_eq!(day(c.not_before), "13/08/2026");
        assert_eq!(day(c.not_after), "12/11/2026");
        assert_eq!(c.issuer, c.subject);
        assert_eq!(c.cn.as_deref(), Some("minio.maison.lan"));
        assert_eq!(c.names(), ["minio.maison.lan", "*.maison.lan"]);
        assert_eq!(Cert::read(b"pas un certificat"), None);
    }

    #[test]
    fn every_reason_is_found_and_the_fingerprint_given() {
        let digest: [u8; 32] = Sha256::digest(SELF_SIGNED).into();
        let bad = describe(
            SELF_SIGNED,
            "nas.ailleurs.fr",
            secs(2027, 1, 5),
            &CertificateError::UnknownIssuer,
            &digest,
            false,
        );
        assert_eq!(
            bad.reasons,
            [
                CertReason::WrongName {
                    issued_for: vec!["minio.maison.lan".into(), "*.maison.lan".into()],
                    expected: "nas.ailleurs.fr".into()
                },
                CertReason::Expired {
                    on: "12/11/2026".into()
                },
                CertReason::SelfSigned,
            ]
        );
        assert_eq!(bad.valid(), "du 13/08/2026 au 12/11/2026");
        assert_eq!(bad.fingerprint, certificate::fingerprint(&digest));
        // within its dates, for one of its names: only what Windows said
        let ok = describe(
            SELF_SIGNED,
            "s3.maison.lan",
            secs(2026, 9, 1),
            &CertificateError::UnknownIssuer,
            &digest,
            true,
        );
        assert_eq!(ok.reasons, [CertReason::SelfSigned]);
        assert!(ok.trust_changed);
        // signed by itself as an authority (`webpki`): no more than signed by itself
        let as_ca = describe(
            SELF_SIGNED,
            "s3.maison.lan",
            secs(2026, 9, 1),
            &other_error("CaUsedAsEndEntity"),
            &digest,
            false,
        );
        assert_eq!(as_ca.reasons, [CertReason::SelfSigned]);
    }

    /// Self-signed for `srv.exemple.lan`, `192.0.2.10` and `2001:db8::10`, valid from
    /// 28/12/2026 to 25/12/2036 (openssl, its key thrown away).
    const ADDRESSES: &[u8] = include_bytes!("../tests/data/adresses.der");

    #[test]
    fn a_certificate_s_addresses_are_read() {
        let c = Cert::read(ADDRESSES).unwrap();
        assert_eq!(c.dns, ["srv.exemple.lan"]);
        let v4: std::net::IpAddr = "192.0.2.10".parse().unwrap();
        let v6: std::net::IpAddr = "2001:db8::10".parse().unwrap();
        assert_eq!(c.ips, [v4, v6]);
        // host names, then addresses (maquette certificat-ip)
        assert_eq!(c.names(), ["srv.exemple.lan", "192.0.2.10", "2001:db8::10"]);
        assert!(Cert::read(SELF_SIGNED).unwrap().ips.is_empty());
        assert_eq!(address("[2001:db8::10]"), Some(v6));
        assert_eq!(address("srv.exemple.lan"), None);
    }

    /// An address in figures is matched against the certificate's addresses: Windows gives
    /// one reason only, the name is read here.
    #[test]
    fn an_address_in_figures_not_in_the_certificate_is_its_name_at_fault() {
        let digest: [u8; 32] = Sha256::digest(ADDRESSES).into();
        let reasons = |host: &str| {
            describe(
                ADDRESSES,
                host,
                secs(2027, 6, 1),
                &CertificateError::UnknownIssuer,
                &digest,
                false,
            )
            .reasons
        };
        for there in [
            "192.0.2.10",
            "2001:db8::10",
            "[2001:db8::10]",
            "srv.exemple.lan",
        ] {
            assert_eq!(reasons(there), [CertReason::SelfSigned], "{there}");
        }
        for absent in ["192.0.2.99", "2001:db8::99", "[2001:db8::99]"] {
            assert_eq!(
                reasons(absent),
                [
                    CertReason::WrongName {
                        issued_for: vec![
                            "srv.exemple.lan".into(),
                            "192.0.2.10".into(),
                            "2001:db8::10".into()
                        ],
                        expected: absent.into()
                    },
                    CertReason::SelfSigned,
                ],
                "{absent}"
            );
        }
        // the window, from the certificate itself (maquette certificat-ip)
        let bad = describe(
            ADDRESSES,
            "192.0.2.99",
            secs(2027, 6, 1),
            &CertificateError::UnknownIssuer,
            &digest,
            false,
        );
        assert_eq!(bad.title(), "Le certificat de 192.0.2.99 n'est pas valide");
        assert_eq!(bad.name(), "srv.exemple.lan, 192.0.2.10, 2001:db8::10");
        assert!(bad
            .text(certificate::CertFor::Ftp)
            .starts_with("Le certificat est émis pour srv.exemple.lan, 192.0.2.10 et 2001:db8::10, pas pour 192.0.2.99. "));
        // a certificate with names and no address is not one for an address
        let digest: [u8; 32] = Sha256::digest(SELF_SIGNED).into();
        let bad = describe(
            SELF_SIGNED,
            "192.0.2.10",
            secs(2026, 9, 1),
            &CertificateError::UnknownIssuer,
            &digest,
            false,
        );
        assert!(
            matches!(bad.reasons[0], CertReason::WrongName { .. }),
            "{:?}",
            bad.reasons
        );
    }

    /// Self-signed for the address `192.0.2.20` only (its common name `ip.exemple.lan`), valid
    /// from 28/12/2026 to 25/12/2036 (openssl, its key thrown away).
    const ADDRESS_ONLY: &[u8] = include_bytes!("../tests/data/adresse-seule.der");

    /// A certificate that names addresses only is not one for a name, its common name
    /// included (a name given, the common name no longer counts).
    #[test]
    fn a_name_against_a_certificate_of_addresses_only_is_at_fault() {
        let digest: [u8; 32] = Sha256::digest(ADDRESS_ONLY).into();
        let reasons = |host: &str| {
            describe(
                ADDRESS_ONLY,
                host,
                secs(2027, 6, 1),
                &CertificateError::UnknownIssuer,
                &digest,
                false,
            )
            .reasons
        };
        assert_eq!(reasons("192.0.2.20"), [CertReason::SelfSigned]);
        for name in ["ip.exemple.lan", "srv.exemple.lan"] {
            assert_eq!(
                reasons(name),
                [
                    CertReason::WrongName {
                        // (a subjectAltName there: its common name is not one of its names)
                        issued_for: vec!["192.0.2.20".into()],
                        expected: name.into()
                    },
                    CertReason::SelfSigned,
                ],
                "{name}"
            );
        }
    }

    /// Self-signed with no name at all, neither `subjectAltName` nor common name (its subject
    /// `O=Essai`), valid from 28/12/2026 to 25/12/2036 (openssl, its key thrown away).
    const NO_NAME: &[u8] = include_bytes!("../tests/data/sans-nom.der");

    /// Its dates read, no name: Windows says the name is wrong, and the window says what it is
    /// not for (the owner's words, 07:34Z).
    #[test]
    fn a_certificate_with_its_dates_and_no_name_read_says_what_it_is_not_for() {
        let digest: [u8; 32] = Sha256::digest(NO_NAME).into();
        let bad = describe(
            NO_NAME,
            "192.0.2.99",
            secs(2027, 6, 1),
            &CertificateError::NotValidForName,
            &digest,
            false,
        );
        assert!(bad.names.is_empty());
        assert_eq!(bad.valid(), "du 28/12/2026 au 25/12/2036");
        assert_eq!(bad.name(), "Noms illisibles");
        assert!(bad.name_at_fault());
        assert_eq!(bad.title(), "Le certificat de 192.0.2.99 n'est pas valide");
        assert!(
            bad.text(certificate::CertFor::Ftp)
                .starts_with("Le certificat n'est pas émis pour 192.0.2.99. ")
        );
    }

    /// A refusal as the platform's verifier gives a code of Windows it does not name: its
    /// words in an `OtherError`.
    fn other_error(words: &str) -> CertificateError {
        let words: Box<dyn std::error::Error + Send + Sync> = Box::from(words.to_string());
        CertificateError::Other(rustls::OtherError(Arc::from(words)))
    }

    #[test]
    fn what_windows_said_of_a_certificate_signed_by_itself_is_kept() {
        let digest: [u8; 32] = Sha256::digest(SELF_SIGNED).into();
        let bad = describe(
            SELF_SIGNED,
            "s3.maison.lan",
            secs(2026, 9, 1),
            &other_error("Chaîne incomplète. (os error -2146762487)"),
            &digest,
            false,
        );
        assert_eq!(
            bad.reasons,
            [
                CertReason::SelfSigned,
                CertReason::Other {
                    message: "Chaîne incomplète.".into(),
                    code: Some(0x800B_0109)
                }
            ]
        );
    }

    /// Another certificate signed by itself, for `autre.exemple.lan` (its key thrown away).
    const OTHER: &[u8] = include_bytes!("../tests/data/autre.der");

    #[test]
    fn a_refusal_is_read_once_and_never_outlives_its_handshake() {
        let name = ServerName::try_from("minio.maison.lan").unwrap();
        let within = UnixTime::since_unix_epoch(std::time::Duration::from_secs(secs(2026, 9, 1)));
        let digest: [u8; 32] = Sha256::digest(SELF_SIGNED).into();
        let trusted = certificate::fingerprint(&digest);
        let (v, check) = Verifier::new(provider(), Some(&trusted)).unwrap();
        let verify = |der: &[u8]| {
            v.verify_server_cert(&CertificateDer::from(der.to_vec()), &[], &name, &[], within)
                .is_ok()
        };
        // another certificate than the one trusted: refused, read once
        assert!(!verify(OTHER));
        assert!(check.refused().is_some_and(|bad| bad.trust_changed));
        assert_eq!(check.refused(), None);
        // refused and not read, then a handshake on the same settings that passes: the old
        // refusal is not said in its place
        assert!(!verify(OTHER));
        assert!(verify(SELF_SIGNED));
        assert_eq!(check.refused(), None);
    }

    #[test]
    fn a_code_windows_does_not_name_is_said_with_its_code() {
        assert_eq!(
            windows_said("invalid peer certificate: Chaîne incomplète. (os error -2146762487)"),
            CertReason::Other {
                message: "Chaîne incomplète.".into(),
                code: Some(0x800B_0109)
            }
        );
        assert_eq!(
            windows_said("autre"),
            CertReason::Other {
                message: "autre".into(),
                code: None
            }
        );
    }

    #[test]
    fn a_wildcard_is_one_label() {
        assert!(matches_name("*.maison.lan", "s3.maison.lan"));
        assert!(!matches_name("*.maison.lan", "a.b.maison.lan"));
        assert!(!matches_name("*.maison.lan", "maison.lan"));
        assert!(matches_name("MINIO.maison.lan", "minio.maison.lan."));
    }

    #[test]
    fn the_days_go_both_ways() {
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 11, 12), (2049, 12, 31)] {
            assert_eq!(civil(days_of(y, m, d)), (y, m, d));
        }
    }

    #[test]
    fn a_platform_check_refuses_a_self_signed_certificate_and_takes_its_trusted_one() {
        let name = ServerName::try_from("minio.maison.lan").unwrap();
        let cert = CertificateDer::from(SELF_SIGNED.to_vec());
        let within = UnixTime::since_unix_epoch(std::time::Duration::from_secs(secs(2026, 9, 1)));
        let digest: [u8; 32] = Sha256::digest(SELF_SIGNED).into();
        let verify = |trusted: Option<&str>| {
            let provider = provider();
            let (v, check) = Verifier::new(provider, trusted).unwrap();
            let r = v.verify_server_cert(&cert, &[], &name, &[], within);
            (r.is_ok(), check.refused())
        };
        let (ok, bad) = verify(None);
        assert!(!ok);
        let bad = bad.unwrap();
        assert_eq!(bad.reasons, [CertReason::SelfSigned]);
        assert!(!bad.trust_changed);
        assert_eq!(
            verify(Some(&certificate::fingerprint(&digest))),
            (true, None)
        );
        // another certificate trusted: refused, and said as a changed trust
        let (ok, bad) = verify(Some(&certificate::fingerprint(&[0; 32])));
        assert!(!ok && bad.unwrap().trust_changed);
        assert!(config(None).is_ok());
    }
}
