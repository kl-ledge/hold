//! S3 with « Profil AWS » against a real MinIO (tools/remote-test): a profile whose key the
//! service refuses is said with the file the key is in, and nothing is asked (review C1 of
//! PR 10). The AWS files are made for the test; the test runs again in a child process that
//! reads them (`AWS_SHARED_CREDENTIALS_FILE`, `AWS_CONFIG_FILE`), never changing its own
//! environment.
//!
//! ```sh
//! tools/remote-test/up.sh
//! HOLD_REMOTE_TESTS=1 cargo test -p hold-s3 --test profile -- --ignored
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use hold_core::remote::connection::{S3Access, S3Service};
use hold_core::remote::{Connection, ConnectionId, ConnectionSettings, Refusal, RemoteKind};
use hold_engine::remote::{Access, RemoteSource};
use hold_s3::s3::S3;

/// The S3 service of compose.yaml.
const ENDPOINT: &str = "http://127.0.0.1:9000";
/// Set in the child: the folder of its AWS files.
const CHILD: &str = "HOLD_TEST_AWS_DIR";

fn connection(profile: &str) -> Connection {
    let mut c = Connection::new(ConnectionId::Typed(1), "minio", RemoteKind::S3);
    c.settings = ConnectionSettings::S3 {
        service: S3Service::Compatible,
        endpoint: ENDPOINT.into(),
        region: "us-east-1".into(),
        path_style: true,
        bucket: String::new(),
        access: S3Access::Profile,
        profile: profile.into(),
        access_key_id: String::new(),
    };
    c
}

/// What the child checks, its AWS files in `dir`: a wrong secret key and an unknown key id,
/// each written in the credentials' file, never asked again.
fn check_in(dir: &Path) {
    let credentials = dir.join("credentials");
    for profile in ["mauvaise-cle", "id-inconnu"] {
        let refused = S3
            .connect(
                &Access::direct(&connection(profile), None, None),
                &mut |_| {},
            )
            .err();
        assert_eq!(
            refused,
            Some(Refusal::ProfileKeyRefused {
                profile: profile.into(),
                file: credentials.display().to_string(),
                key_in_file: true,
            }),
            "profile {profile}"
        );
    }
}

#[test]
#[ignore = "needs MinIO: tools/remote-test/up.sh"]
fn a_profile_whose_key_is_refused_says_its_file_and_asks_nothing() {
    if let Some(dir) = std::env::var_os(CHILD) {
        check_in(Path::new(&dir));
        return;
    }
    assert!(
        std::env::var_os("HOLD_REMOTE_TESTS").is_some(),
        "start the servers (tools/remote-test/up.sh) and set HOLD_REMOTE_TESTS=1"
    );
    let dir: PathBuf = std::env::temp_dir().join(format!("hold-s3-profil-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config"), "[default]\nregion = us-east-1\n").unwrap();
    std::fs::write(
        dir.join("credentials"),
        "[mauvaise-cle]\naws_access_key_id = hold\naws_secret_access_key = pas-la-bonne\n\
         [id-inconnu]\naws_access_key_id = inconnue\naws_secret_access_key = peu-importe\n",
    )
    .unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_profile_whose_key_is_refused_says_its_file_and_asks_nothing",
            "--include-ignored",
            "--nocapture",
        ])
        .env(CHILD, &dir)
        .env("AWS_SHARED_CREDENTIALS_FILE", dir.join("credentials"))
        .env("AWS_CONFIG_FILE", dir.join("config"))
        .env_remove("AWS_PROFILE")
        .env_remove("AWS_ACCESS_KEY_ID")
        .env_remove("AWS_SECRET_ACCESS_KEY")
        .status()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(status.success(), "the child's check failed: {status}");
}
