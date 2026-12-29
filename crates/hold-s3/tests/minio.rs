//! S3 against a real MinIO (tools/remote-test), what the engine rests on and the double in
//! memory cannot show:
//!
//! ```sh
//! tools/remote-test/up.sh
//! HOLD_REMOTE_TESTS=1 cargo test -p hold-s3 -- --ignored
//! ```
//!
//! Buckets, prefixes as folders, the empty marker `photos/` never shown, an object and a prefix
//! of the same name as two rows, pages of 1 000, a creation that never replaces (`If-None-Match`),
//! a rename by conditional copy, a big file in parts, a read resumed by range.

#[path = "../../hold-remote/tests/common/mod.rs"]
mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use hold_core::entry::{Entry, EntryKind};
use hold_core::listing::ListError;
use hold_core::remote::certificate::CertReason;
use hold_core::remote::connection::{S3Access, S3Service, SftpAuth};
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Dates, Hop, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, Conditions, HopAccess, RemoteError, RemoteSource, Session};
use hold_s3::s3::S3;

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
    connection_at(ENDPOINT, bucket)
}

fn connection_at(endpoint: &str, bucket: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "minio", RemoteKind::S3);
    c.settings = ConnectionSettings::S3 {
        service: S3Service::Compatible,
        endpoint: endpoint.into(),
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
    S3.connect(
        &Access::direct(&connection(bucket), Some(&secret()), None),
        &mut |_| {},
    )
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

/// Runs `f` with an SDK client of its own on MinIO: what the tests do that Hold never does
/// (make a bucket, turn its versions on).
fn sdk<F: std::future::Future<Output = ()>>(f: impl FnOnce(aws_sdk_s3::Client) -> F) {
    sdk_at(ENDPOINT, f)
}

fn sdk_at<F: std::future::Future<Output = ()>>(
    endpoint: &str,
    f: impl FnOnce(aws_sdk_s3::Client) -> F,
) {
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
            .endpoint_url(endpoint)
            .region(aws_sdk_s3::config::Region::new("us-east-1"))
            .credentials_provider(creds)
            .force_path_style(true)
            .build();
        f(aws_sdk_s3::Client::from_conf(conf)).await;
    });
}

/// Makes `b` with the SDK directly: Hold never makes nor deletes a bucket.
fn make_bucket(b: &str) {
    make_bucket_at(ENDPOINT, b)
}

fn make_bucket_at(endpoint: &str, b: &str) {
    sdk_at(endpoint, |c| async move {
        c.create_bucket()
            .bucket(b)
            .send()
            .await
            .expect("bucket made");
    });
}

/// Whether the server at `endpoint` refuses, in `b`, a `PutObject` and a `DeleteObject` whose
/// `If-Match` is not the object's ETag. (A MinIO of 2025 refuses the first and deletes anyway on
/// the second: a service without conditions, for Hold. Versity's gateway refuses both.)
fn refuses_a_wrong_etag(endpoint: &str, b: &str) -> (bool, bool) {
    use aws_sdk_s3::error::ProvideErrorMetadata;
    use aws_sdk_s3::primitives::ByteStream;
    let wrong = "\"00000000000000000000000000000000\"";
    let seen = std::cell::Cell::new((false, false));
    let found = &seen;
    sdk_at(endpoint, |c| async move {
        let refused = |code: Option<&str>| code == Some("PreconditionFailed");
        c.put_object()
            .bucket(b)
            .key("etag-test")
            .body(ByteStream::from(Vec::new()))
            .send()
            .await
            .expect("object made");
        let put = c
            .put_object()
            .bucket(b)
            .key("etag-test")
            .if_match(wrong)
            .body(ByteStream::from(b"x".to_vec()))
            .send()
            .await;
        let delete = c
            .delete_object()
            .bucket(b)
            .key("etag-test")
            .if_match(wrong)
            .send()
            .await;
        let _ = c.delete_object().bucket(b).key("etag-test").send().await;
        found.set((
            put.as_ref().err().is_some_and(|e| refused(e.code())),
            delete.as_ref().err().is_some_and(|e| refused(e.code())),
        ));
    });
    seen.get()
}

/// Turns the versions of `b` on.
fn keep_versions(b: &str) {
    use aws_sdk_s3::types::{BucketVersioningStatus, VersioningConfiguration};
    sdk(|c| async move {
        c.put_bucket_versioning()
            .bucket(b)
            .versioning_configuration(
                VersioningConfiguration::builder()
                    .status(BucketVersioningStatus::Enabled)
                    .build(),
            )
            .send()
            .await
            .expect("versions on");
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
        &Access::direct(&connection("nexiste-pas-du-tout"), Some(&secret()), None),
        &mut |_| {},
    );
    assert!(
        matches!(wrong, Err(Refusal::Refused { .. })),
        "{:?}",
        wrong.err()
    );
}

/// A key the service refuses never opens the session, with or without a fixed bucket
/// (review-qa, B1): a wrong secret key is asked again, an unknown access key id said. Without
/// the fix, the account opened as one that may not list its buckets, and a fixed bucket's
/// refusal was empty.
#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_refused_key_never_opens_the_session() {
    let (_s, b) = bucket("cle");
    for fixed in ["", b.as_str()] {
        let wrong = S3
            .connect(
                &Access::direct(
                    &connection(fixed),
                    Some(&Secret::new("pas-la-bonne-cle")),
                    None,
                ),
                &mut |_| {},
            )
            .err();
        assert_eq!(wrong, Some(Refusal::SecretRefused), "bucket {fixed:?}");
        let mut unknown = connection(fixed);
        if let ConnectionSettings::S3 { access_key_id, .. } = &mut unknown.settings {
            *access_key_id = "inconnue".into();
        }
        let unknown = S3
            .connect(
                &Access::direct(&unknown, Some(&secret()), None),
                &mut |_| {},
            )
            .err();
        assert_eq!(unknown, Some(Refusal::AccessKeyRefused), "bucket {fixed:?}");
    }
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
    // MinIO deletes in spite of a wrong ETag: the old one is never deleted alone there
    // (spec l.295), the card offers to
    assert!(
        s.stat(&a).unwrap().is_some(),
        "the old one stays where If-Match is not honoured"
    );
    s.remove_file(&a).unwrap();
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
fn a_folder_s_own_object_that_holds_bytes_is_never_deleted() {
    let (s, b) = bucket("objet-dossier");
    // `photos/` made by another tool with 12 bytes in it: data, not a marker
    sdk(|c| {
        let b = b.clone();
        async move {
            c.put_object()
                .bucket(&b)
                .key("photos/")
                .body(b"douze octets".to_vec().into())
                .send()
                .await
                .expect("object put");
        }
    });
    let dir = format!("/{b}/photos");
    assert_eq!(
        s.remove_dir(&dir),
        Err(RemoteError::Denied(
            "photos/ contient aussi un objet S3 de 12\u{a0}o : il est gardé, et le dossier avec lui."
                .into()
        ))
    );
    assert!(s.stat(&dir).unwrap().unwrap().dir, "the folder stays");
    // its empty marker goes as before
    s.make_dir(&format!("/{b}/vide")).unwrap();
    s.remove_dir(&format!("/{b}/vide")).unwrap();
    assert_eq!(s.stat(&format!("/{b}/vide")).unwrap(), None);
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

/// The same MinIO by the name only the bastion of compose.yaml resolves.
#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_bucket_behind_a_bastion_lists_and_takes_a_big_file_both_ways() {
    common::home();
    let (_, b) = bucket("rebond");
    let mut c = connection_at("http://s3:9000", &b);
    c.bastion = Some("b1".into());
    let key =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/remote-test/keys/cle");
    let hop = Hop {
        id: None,
        name: "Bastion prod".into(),
        host: "127.0.0.1".into(),
        port: 2224,
        user: "rebond".into(),
        auth: SftpAuth::Key,
        key: key.to_string_lossy().into_owned(),
        remember: false,
    };
    let secret = secret();
    let connect = |trust: Option<&str>| {
        let access = Access {
            hop: Some(HopAccess {
                hop: &hop,
                secret: None,
                trust,
            }),
            ..Access::direct(&c, Some(&secret), None)
        };
        S3.connect(&access, &mut |_| {})
    };
    let trust = match connect(None).map(|_| ()) {
        Err(Refusal::AtBastion { refusal, .. }) => match *refusal {
            Refusal::UnknownHost { key, .. } => key,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    };
    let s = connect(Some(&trust)).unwrap_or_else(|e| panic!("trusted, then {e:?}"));
    // (in parts, sent and read by several connections at a time)
    let big: Vec<u8> = (0..(60 * 1024 * 1024u32))
        .map(|i| (i % 251) as u8)
        .collect();
    let copies: Vec<_> = (0..3)
        .map(|n| {
            let (s, big, path) = (s.clone(), big.clone(), format!("/{b}/gros-{n}.bin"));
            std::thread::spawn(move || {
                assert_eq!(put(&*s, &path, &big).unwrap(), big.len() as u64);
                let mut back = Vec::new();
                s.read(&path, 0, &mut back, &|| false).unwrap();
                assert!(back == big, "{path}");
            })
        })
        .collect();
    for copy in copies {
        copy.join().unwrap();
    }
    let n = s.list(&format!("/{b}"), 1000, &|| false, &mut |_| {});
    assert_eq!(n, Ok(3));
}

/// The S3 service of compose.yaml over HTTPS, its certificate signed by itself.
const TLS_ENDPOINT: &str = "https://localhost:9443";

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn if_match_is_tried_once_and_the_versions_read_by_bucket() {
    let (s, plain) = bucket("conditions");
    let (_, kept) = bucket("versions");
    keep_versions(&kept);
    // what this MinIO does, seen without Hold: the probe must say the same (spec: « Oui, si le
    // service accepte If-Match sur PutObject et DeleteObject »)
    let (put, delete) = refuses_a_wrong_etag(ENDPOINT, &plain);
    let if_match = put && delete;
    let here = s.conditions(&format!("/{plain}/photos"));
    assert_eq!(
        here,
        Conditions {
            if_match,
            versions: false
        }
    );
    assert_eq!(
        s.conditions(&format!("/{kept}")),
        Conditions {
            if_match,
            versions: true
        }
    );
    // its test object is gone: nothing of Hold's is left behind
    assert!(list(&*s, &format!("/{plain}")).unwrap().is_empty());
    assert!(list(&*s, &format!("/{plain}/photos")).is_err());
    // the root and a bucket the connection does not reach guarantee nothing
    assert_eq!(s.conditions("/"), Conditions::default());
    let fixed = open(&plain);
    assert_eq!(fixed.conditions(&format!("/{kept}")), Conditions::default());
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_certificate_signed_by_itself_is_refused_then_taken_once_trusted() {
    let mut c = connection("");
    if let ConnectionSettings::S3 { endpoint, .. } = &mut c.settings {
        *endpoint = TLS_ENDPOINT.into();
    }
    let refused = S3.connect(&Access::direct(&c, Some(&secret()), None), &mut |_| {});
    let Err(Refusal::Certificate(bad)) = refused else {
        panic!("{:?}", refused.err());
    };
    assert_eq!(bad.host, "localhost");
    assert_eq!(bad.names, ["localhost", "127.0.0.1"]);
    assert_eq!(bad.reasons, [CertReason::SelfSigned]);
    assert!(!bad.trust_changed);
    assert_eq!(bad.fingerprint.len(), 32 * 3 - 1);
    // trusted by its fingerprint (`trustedCert`): it opens, and lists
    c.trusted_cert = Some(bad.fingerprint.clone());
    let s = S3
        .connect(&Access::direct(&c, Some(&secret()), None), &mut |_| {})
        .expect("trusted, it opens");
    assert!(list(&*s, "/").is_ok());
    // another certificate trusted: refused, said as a changed trust
    c.trusted_cert = Some("00".repeat(32));
    let Err(Refusal::Certificate(again)) =
        S3.connect(&Access::direct(&c, Some(&secret()), None), &mut |_| {})
    else {
        panic!("refused");
    };
    assert!(again.trust_changed);
}

/// The S3 of compose.yaml that honours If-Match on DeleteObject too (Versity's gateway).
const IF_MATCH_ENDPOINT: &str = "http://127.0.0.1:9002";

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_service_that_refuses_both_wrong_etags_is_said_with_if_match() {
    let b = format!("with-if-match-{}", std::process::id());
    make_bucket_at(IF_MATCH_ENDPOINT, &b);
    // the case the spec names « avec If-Match », seen without Hold
    assert_eq!(refuses_a_wrong_etag(IF_MATCH_ENDPOINT, &b), (true, true));
    let s = S3
        .connect(
            &Access::direct(&connection_at(IF_MATCH_ENDPOINT, ""), Some(&secret()), None),
            &mut |_| {},
        )
        .expect("the gateway opens");
    assert_eq!(
        s.conditions(&format!("/{b}/photos")),
        Conditions {
            if_match: true,
            versions: false
        }
    );
    // its test object is gone
    assert!(list(&*s, &format!("/{b}")).unwrap().is_empty());
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_file_is_written_over_in_place_only_while_its_etag_is_the_one_named() {
    let (s, b) = bucket("over");
    let path = format!("/{b}/a.txt");
    s.write(&path, 0, &mut &b"old"[..], &|| false).unwrap();
    assert!(s.publishes_in_place());
    let (stamp, etag) = s.tag(&path).unwrap().expect("tagged");
    assert_eq!(stamp.size, 3);
    // a wrong ETag: the service refuses, nothing changes
    let wrong = "\"00000000000000000000000000000000\"";
    assert_eq!(
        s.put_over(&path, Some(wrong), &mut &b"new"[..], &|| false),
        Err(RemoteError::Changed)
    );
    assert_eq!(s.tag(&path).unwrap().unwrap().1, etag);
    assert_eq!(
        s.put_over(&path, Some(&etag), &mut &b"new!"[..], &|| false),
        Ok(4)
    );
    assert_eq!(s.stat(&path).unwrap().unwrap().size, 4);
    assert_eq!(s.put_over(&path, None, &mut &b"x"[..], &|| false), Ok(1));
    assert_eq!(
        s.put_over(&format!("/{b}/none.txt"), None, &mut &b"x"[..], &|| false),
        Err(RemoteError::NotFound)
    );
    assert_eq!(s.tag(&format!("/{b}/none.txt")), Ok(None));
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_file_sent_in_one_go_gives_back_its_sha256() {
    use sha2::Digest;
    let (s, b) = bucket("sum");
    let path = format!("/{b}/a.txt");
    s.write(&path, 0, &mut &b"hello"[..], &|| false).unwrap();
    let mine: [u8; 32] = sha2::Sha256::digest(b"hello").into();
    assert_eq!(s.check_file(&path, 5), Some(mine));
    // (only for the whole object)
    assert_eq!(s.check_file(&path, 3), None);
    s.put_over(&path, None, &mut &b"bye"[..], &|| false)
        .unwrap();
    assert_eq!(
        s.check_file(&path, 3),
        Some(sha2::Sha256::digest(b"bye").into())
    );
}

/// A bucket of its own on the service at `endpoint`, and a session on it.
fn bucket_at(endpoint: &str, name: &str) -> (std::sync::Arc<dyn Session>, String) {
    static N: AtomicU64 = AtomicU64::new(0);
    let b = format!(
        "{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    );
    make_bucket_at(endpoint, &b);
    let s = S3
        .connect(
            &Access::direct(&connection_at(endpoint, ""), Some(&secret()), None),
            &mut |_| {},
        )
        .expect("the service opens");
    (s, b)
}

/// Puts `key` in `b` with the SDK, with the metadata `mtime` F5 writes.
fn put_kept(endpoint: &str, b: &str, key: &str, bytes: &[u8]) {
    sdk_at(endpoint, |c| async move {
        c.put_object()
            .bucket(b)
            .key(key)
            .metadata("mtime", "1766880000000")
            .content_type("image/jpeg")
            .body(bytes.to_vec().into())
            .send()
            .await
            .expect("object put");
    });
}

/// What `key` holds in `b`, its metadata `mtime` and its type; `None` when there is none.
fn object(endpoint: &str, b: &str, key: &str) -> Option<(Vec<u8>, Option<String>, Option<String>)> {
    let mut out = None;
    let slot = &mut out;
    sdk_at(endpoint, |c| async move {
        if let Ok(o) = c.get_object().bucket(b).key(key).send().await {
            let mtime = o.metadata().and_then(|m| m.get("mtime").cloned());
            let kind = o.content_type().map(str::to_string);
            let bytes = o.body.collect().await.unwrap().into_bytes().to_vec();
            *slot = Some((bytes, mtime, kind));
        }
    });
    out
}

/// Shift F5 on the service at `endpoint`: a file and a folder, kept as they are, never over a
/// name taken. `full_marker`: the folder's marker `photos/` holds bytes (MinIO keeps them; a
/// gateway on a disk's folders cannot). An object and a prefix of the same name need real S3:
/// MinIO then lists only the object, even recursively, and a disk cannot hold the two; the
/// engine says which one is copied (`dir`).
fn duplicates_on(endpoint: &str, full_marker: bool) {
    let (s, b) = bucket_at(endpoint, "dupliquer");
    put_kept(endpoint, &b, "a.jpg", b"photo");
    let marker: &[u8] = if full_marker { b"le marqueur" } else { b"" };
    put_kept(endpoint, &b, "photos/", marker);
    put_kept(endpoint, &b, "photos/1.jpg", b"un");
    put_kept(endpoint, &b, "photos/2026/2.jpg", b"deux");
    let at = |key: &str| format!("/{b}/{key}");
    let none = &|| false;

    s.duplicate(&at("a.jpg"), &at("a (2).jpg"), false, none)
        .unwrap();
    let kept = Some((
        b"photo".to_vec(),
        Some("1766880000000".to_string()),
        Some("image/jpeg".to_string()),
    ));
    assert_eq!(
        object(endpoint, &b, "a (2).jpg"),
        kept,
        "the object as it is"
    );
    assert_eq!(
        s.duplicate(&at("a.jpg"), &at("a (2).jpg"), false, none),
        Err(RemoteError::Exists)
    );
    assert_eq!(
        s.duplicate(&at("a.jpg"), &at("photos"), false, none),
        Err(RemoteError::Exists),
        "a folder there"
    );
    assert_eq!(
        s.duplicate(&at("rien.jpg"), &at("rien (2).jpg"), false, none),
        Err(RemoteError::NotFound)
    );

    // the folder: every object of its prefix, its marker with them
    s.duplicate(&at("photos"), &at("photos (2)"), true, none)
        .unwrap();
    assert_eq!(
        object(endpoint, &b, "photos (2)/1.jpg").map(|o| o.0),
        Some(b"un".to_vec())
    );
    assert_eq!(
        object(endpoint, &b, "photos (2)/2026/2.jpg").map(|o| o.0),
        Some(b"deux".to_vec())
    );
    if full_marker {
        assert_eq!(
            object(endpoint, &b, "photos (2)/").map(|o| o.0),
            Some(b"le marqueur".to_vec())
        );
    }
    let listed = names(&list(&*s, &at("photos (2)")).unwrap());
    assert_eq!(listed, ["1.jpg", "2026/"]);
    assert_eq!(
        s.duplicate(&at("photos"), &at("photos (2)"), true, none),
        Err(RemoteError::Exists),
        "a folder there"
    );
    assert_eq!(
        s.duplicate(&at("photos"), &at("a.jpg"), true, none),
        Err(RemoteError::Exists),
        "an object there"
    );
    assert_eq!(
        object(endpoint, &b, "a.jpg").map(|o| o.0),
        Some(b"photo".to_vec())
    );
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn shift_f5_copies_on_minio_as_it_is_never_over_a_name() {
    duplicates_on(ENDPOINT, true);
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn shift_f5_copies_on_versity_as_it_is_never_over_a_name() {
    duplicates_on(IF_MATCH_ENDPOINT, false);
}

/// An object over the limit of one request copies in parts, kept as it is (here the limit is
/// 1 MiB and the parts 5 MiB, MinIO's least: S3's are 5 GiB and 512 MiB).
fn duplicates_in_parts_on(endpoint: &str) {
    hold_s3::s3::copy_in_parts_above(1 << 20, 5 << 20);
    let (s, b) = bucket_at(endpoint, "parties");
    let big: Vec<u8> = (0..(12 * 1024 * 1024u32))
        .map(|i| (i % 251) as u8)
        .collect();
    put_kept(endpoint, &b, "gros.bin", &big);
    s.duplicate(
        &format!("/{b}/gros.bin"),
        &format!("/{b}/gros (2).bin"),
        false,
        &|| false,
    )
    .unwrap();
    let (bytes, mtime, kind) = object(endpoint, &b, "gros (2).bin").expect("the copy");
    assert!(bytes == big, "the same bytes");
    assert_eq!(mtime.as_deref(), Some("1766880000000"));
    assert_eq!(kind.as_deref(), Some("image/jpeg"));
    assert_eq!(
        s.duplicate(
            &format!("/{b}/gros.bin"),
            &format!("/{b}/gros (2).bin"),
            false,
            &|| false
        ),
        Err(RemoteError::Exists)
    );
    // (cancelled before it starts: nothing is made)
    assert_eq!(
        s.duplicate(
            &format!("/{b}/gros.bin"),
            &format!("/{b}/gros (3).bin"),
            false,
            &|| true
        ),
        Err(RemoteError::Cancelled)
    );
    assert_eq!(object(endpoint, &b, "gros (3).bin"), None);
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_big_object_copies_in_parts_on_minio() {
    duplicates_in_parts_on(ENDPOINT);
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_big_object_copies_in_parts_on_versity() {
    duplicates_in_parts_on(IF_MATCH_ENDPOINT);
}

/// What « Comparer les dossiers » asks: the listed dates are those of the upload, a file's own
/// date is its metadata `mtime` (decision 12: seconds with decimals, as rclone writes it).
#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_files_own_date_is_its_mtime_metadata() {
    let (s, b) = bucket("dates");
    let root = format!("/{b}");
    sdk(|c| {
        let b = b.clone();
        async move {
            for (key, mtime) in [("garde.txt", "1766880000.5"), ("autre.txt", "hier")] {
                c.put_object()
                    .bucket(&b)
                    .key(key)
                    .metadata("mtime", mtime)
                    .body(b"a".to_vec().into())
                    .send()
                    .await
                    .expect("object put");
            }
        }
    });
    put(&*s, &format!("{root}/sans.txt"), b"a").unwrap();
    assert_eq!(s.dates(), Dates::Apart);
    let date = |name: &str| s.file_date(&format!("{root}/{name}")).unwrap();
    assert_eq!(date("garde.txt"), Some(1_766_880_000_500));
    // none kept, or not a number: unknown, never the upload's
    assert_eq!(date("sans.txt"), None);
    assert_eq!(date("autre.txt"), None);
    assert_eq!(
        s.file_date(&format!("{root}/rien.txt")),
        Err(RemoteError::NotFound)
    );
}
