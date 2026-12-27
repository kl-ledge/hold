//! S3 against a real MinIO (tools/remote-test), what the engine rests on and the double in
//! memory cannot show:
//!
//! ```sh
//! tools/remote-test/up.sh
//! HOLD_REMOTE_TESTS=1 cargo test -p hold-remote -- --ignored
//! ```
//!
//! Buckets, prefixes as folders, the empty marker `photos/` never shown, an object and a prefix
//! of the same name as two rows, pages of 1 000, a creation that never replaces (`If-None-Match`),
//! a rename by conditional copy, a big file in parts, a read resumed by range.

use std::sync::atomic::{AtomicU64, Ordering};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::remote::certificate::CertReason;
use hold_core::remote::connection::{S3Access, S3Service};
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{RemoteError, RemoteSource, Session};
use hold_remote::s3::S3;

/// The S3 service of compose.yaml.
const ENDPOINT: &str = "http://127.0.0.1:9000";

fn secret() -> Secret {
    assert!(
        std::env::var_os("HOLD_REMOTE_TESTS").is_some(),
        "start the servers (tools/remote-test/up.sh) and set HOLD_REMOTE_TESTS=1"
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/remote-test/keys/s3-secret");
    let text = std::fs::read_to_string(path).expect("keys/s3-secret: run up.sh");
    Secret::new(text.trim())
}

fn connection(bucket: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "minio", RemoteKind::S3);
    c.settings = ConnectionSettings::S3 {
        service: S3Service::Compatible,
        endpoint: ENDPOINT.into(),
        region: "us-east-1".into(),
        path_style: true,
        bucket: bucket.into(),
        access: S3Access::Keys,
        profile: String::new(),
        access_key_id: "hold".into(),
    };
    c
}

fn open(bucket: &str) -> std::sync::Arc<dyn Session> {
    S3.connect(&connection(bucket), Some(&secret()), None, &mut |_| {})
        .expect("MinIO opens")
}

/// A bucket of its own for each test (made through the session itself: its root folder).
fn bucket(name: &str) -> (std::sync::Arc<dyn Session>, String) {
    static N: AtomicU64 = AtomicU64::new(0);
    let b = format!(
        "{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    let s = open("");
    make_bucket(&b);
    (s, b)
}

/// Makes `b` with the SDK directly: Hold never makes nor deletes a bucket.
fn make_bucket(b: &str) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let creds =
            aws_sdk_s3::config::Credentials::new("hold", secret().expose(), None, None, "t");
        // (the SDK has no client of its own here: no default HTTPS feature, as in the crate)
        let http = aws_smithy_http_client::Builder::new()
            .tls_provider(aws_smithy_http_client::tls::Provider::Rustls(
                aws_smithy_http_client::tls::rustls_provider::CryptoMode::Ring,
            ))
            .build_https();
        let conf = aws_sdk_s3::config::Builder::new()
            .behavior_version(aws_sdk_s3::config::BehaviorVersion::latest())
            .http_client(http)
            .endpoint_url(ENDPOINT)
            .region(aws_sdk_s3::config::Region::new("us-east-1"))
            .credentials_provider(creds)
            .force_path_style(true)
            .build();
        aws_sdk_s3::Client::from_conf(conf)
            .create_bucket()
            .bucket(b)
            .send()
            .await
            .expect("bucket made");
    });
}

fn list(s: &dyn Session, path: &str) -> Result<Vec<Entry>, ListError> {
    let mut all = Vec::new();
    s.list(path, 300, &|| false, &mut |b| all.extend(b))?;
    all.sort_by(|a, b| {
        (&*a.name, a.kind == EntryKind::File).cmp(&(&*b.name, b.kind == EntryKind::File))
    });
    Ok(all)
}

fn names(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|e| match e.kind {
            EntryKind::Dir => format!("{}/", e.name),
            _ => e.name.to_string(),
        })
        .collect()
}

fn put(s: &dyn Session, path: &str, bytes: &[u8]) -> Result<u64, RemoteError> {
    s.write(path, 0, &mut &bytes[..], &|| false)
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn prefixes_are_folders_and_a_marker_is_not_shown() {
    let (s, b) = bucket("dossiers");
    let root = format!("/{b}");
    s.make_dir(&format!("{root}/vide")).unwrap();
    put(&*s, &format!("{root}/photos/a.jpg"), b"a").unwrap();
    put(&*s, &format!("{root}/.cache"), b"c").unwrap();
    // the empty folder by its marker, the marker itself never a row
    assert_eq!(
        names(&list(&*s, &root).unwrap()),
        [".cache", "photos/", "vide/"]
    );
    assert_eq!(
        names(&list(&*s, &format!("{root}/vide")).unwrap()),
        Vec::<String>::new()
    );
    assert_eq!(
        names(&list(&*s, &format!("{root}/photos")).unwrap()),
        ["a.jpg"]
    );
    assert_eq!(list(&*s, &format!("{root}/rien")), Err(ListError::NotFound));
    let stamp = s.stat(&format!("{root}/photos/a.jpg")).unwrap().unwrap();
    assert!(!stamp.dir && stamp.size == 1);
    assert!(s.stat(&format!("{root}/vide")).unwrap().unwrap().dir);
    assert_eq!(s.stat(&format!("{root}/rien")).unwrap(), None);
    // An object and a prefix of the same name: Amazon lists both, two rows. MinIO keeps both
    // but then lists only the object, even recursively (its namespace cannot hold the two):
    // only the object's upload is checked here, last; the two rows need real S3.
    put(&*s, &format!("{root}/photos"), b"objet").unwrap();
    assert!(names(&list(&*s, &root).unwrap()).contains(&"photos".to_string()));
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn the_root_lists_the_buckets_or_only_the_fixed_one() {
    let (s, b) = bucket("racine");
    assert!(names(&list(&*s, "/").unwrap()).contains(&format!("{b}/")));
    let fixed = open(&b);
    assert_eq!(names(&list(&*fixed, "/").unwrap()), [format!("{b}/")]);
    // another bucket than the fixed one: refused, never read as a key of it
    assert_eq!(list(&*fixed, "/autre"), Err(ListError::AccessDenied));
    let wrong = S3.connect(
        &connection("nexiste-pas-du-tout"),
        Some(&secret()),
        None,
        &mut |_| {},
    );
    assert!(
        matches!(wrong, Err(Refusal::Refused { .. })),
        "{:?}",
        wrong.err()
    );
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_page_of_a_thousand_is_followed_by_the_next() {
    let (s, b) = bucket("pages");
    for i in 0..1205 {
        put(&*s, &format!("/{b}/beaucoup/{i:05}"), b"x").unwrap();
    }
    let mut batches = 0;
    let mut n = 0;
    s.list(&format!("/{b}/beaucoup"), 500, &|| false, &mut |batch| {
        batches += 1;
        n += batch.len();
    })
    .unwrap();
    assert_eq!(n, 1205);
    assert!(batches >= 3, "each page sent as it comes");
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_creation_never_replaces_and_a_rename_never_overwrites() {
    let (s, b) = bucket("ecrire");
    let a = format!("/{b}/a.txt");
    put(&*s, &a, b"un").unwrap();
    assert_eq!(put(&*s, &a, b"deux"), Err(RemoteError::Exists));
    put(&*s, &format!("/{b}/b.txt"), b"b").unwrap();
    assert_eq!(
        s.rename(&a, &format!("/{b}/b.txt")),
        Err(RemoteError::Exists)
    );
    s.rename(&a, &format!("/{b}/c.txt")).unwrap();
    let mut got = Vec::new();
    s.read(&format!("/{b}/c.txt"), 0, &mut got, &|| false)
        .unwrap();
    assert_eq!(got, b"un");
    assert_eq!(s.stat(&a).unwrap(), None, "the old one is gone");
    // a folder does not rename (spec: copy it under the new name)
    s.make_dir(&format!("/{b}/d")).unwrap();
    assert_eq!(
        s.rename(&format!("/{b}/d"), &format!("/{b}/e")),
        Err(RemoteError::Unsupported)
    );
    s.remove_file(&format!("/{b}/c.txt")).unwrap();
    assert_eq!(
        s.remove_file(&format!("/{b}/c.txt")),
        Err(RemoteError::NotFound)
    );
    s.remove_dir(&format!("/{b}/d")).unwrap();
    assert_eq!(s.stat(&format!("/{b}/d")).unwrap(), None);
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_big_file_goes_up_in_parts_and_reads_back_from_a_range() {
    let (s, b) = bucket("gros");
    let big: Vec<u8> = (0..(20 * 1024 * 1024u32))
        .map(|i| (i % 251) as u8)
        .collect();
    let path = format!("/{b}/gros.bin");
    assert_eq!(put(&*s, &path, &big).unwrap(), big.len() as u64);
    assert_eq!(put(&*s, &path, &big), Err(RemoteError::Exists));
    let mut tail = Vec::new();
    let from = 17 * 1024 * 1024;
    s.read(&path, from, &mut tail, &|| false).unwrap();
    assert_eq!(tail, big[from as usize..]);
}

/// The S3 service of compose.yaml over HTTPS, its certificate signed by itself.
const TLS_ENDPOINT: &str = "https://localhost:9443";

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_certificate_signed_by_itself_is_refused_then_taken_once_trusted() {
    let mut c = connection("");
    if let ConnectionSettings::S3 { endpoint, .. } = &mut c.settings {
        *endpoint = TLS_ENDPOINT.into();
    }
    let refused = S3.connect(&c, Some(&secret()), None, &mut |_| {});
    let Err(Refusal::Certificate(bad)) = refused else {
        panic!("{:?}", refused.err());
    };
    assert_eq!(bad.host, "localhost");
    assert_eq!(bad.name, "localhost");
    assert_eq!(bad.reasons, [CertReason::SelfSigned]);
    assert!(!bad.trust_changed);
    assert_eq!(bad.fingerprint.len(), 32 * 3 - 1);
    // trusted by its fingerprint (`trustedCert`): it opens, and lists
    c.trusted_cert = Some(bad.fingerprint.clone());
    let s = S3
        .connect(&c, Some(&secret()), None, &mut |_| {})
        .expect("trusted, it opens");
    assert!(list(&*s, "/").is_ok());
    // another certificate trusted: refused, said as a changed trust
    c.trusted_cert = Some("00".repeat(32));
    let Err(Refusal::Certificate(again)) = S3.connect(&c, Some(&secret()), None, &mut |_| {})
    else {
        panic!("refused");
    };
    assert!(again.trust_changed);
}
