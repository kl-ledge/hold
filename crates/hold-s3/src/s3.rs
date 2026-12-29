//! S3 (spec, « S3 : buckets, préfixes et objets »): [`S3`], the [`RemoteSource`] that opens a
//! session to Amazon S3 or a compatible service, with the AWS SDK (choice 3, ADR 0008).
//!
//! A path on the session is `/bucket/key`: always with the bucket (spec, « Adresses »), the
//! root `/` being the list of buckets (only the fixed one when the connection names one). A
//! prefix (`photos/`) is a folder; an empty object `photos/` only makes the folder exist (a
//! marker, never shown).
//!
//! Connecting: the account (an AWS profile read by `aws-config` from `%USERPROFILE%\.aws`, or
//! the connection's access key and the secret key Hold keeps), then one request that proves
//! it: the fixed bucket's `HeadBucket`, else `ListBuckets` (an account that may not list them
//! still opens: its root says so, spec). All within [`CONNECT_SECONDS`]. A secret is never
//! written anywhere and never said.
//!
//! Behind an SSH bastion, every connection to the service goes through it, for as long as the
//! session lives ([`Door`]); the account's own (SSO, STS) do not.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{Credentials, Region};
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{BucketVersioningStatus, CompletedMultipartUpload, CompletedPart};
use aws_smithy_runtime_api::client::http::SharedHttpClient;
use aws_smithy_runtime_api::client::orchestrator::HttpResponse;
use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::connection::{S3Access, S3Service};
use hold_core::remote::session::{self, CONNECT_SECONDS};
use hold_core::remote::{
    Connection, ConnectionId, ConnectionSettings, Dates, Health, Refusal, RemoteKind, Secret,
};
use hold_engine::remote::{Access, Conditions, PutWhen, RemoteError, RemoteSource, Session};
use hold_remote::bastion::{self, Door};

use crate::https;

/// How long one request may take once connected (spec, « Délais »).
const ASK_SECONDS: u64 = 20;
/// The objects of a page (spec: pages of 1 000).
const PAGE: i32 = 1000;
/// Above this, a file goes up in parts (multipart): S3 takes a part of 5 MiB at least.
const PART: usize = 8 * 1024 * 1024;

/// The steps of a connection, as the spec words them (« États », « Connexion en cours »).
pub mod steps {
    /// Reaching the service and signing in.
    pub const CONNECTING: &str = "Connexion";
    /// The first request that proves the account.
    pub const READING: &str = "Lecture du dossier";
}

/// The refusals the service's own words do not give.
mod texts {
    /// No secret key for « Clés d'accès »: asked (spec, « Mot de passe demandé »).
    pub const NO_SECRET: &str = "La clé secrète est demandée.";
    /// Not an S3 connection: never given by the state.
    pub const NOT_S3: &str = "Ce n'est pas une connexion S3.";
}

/// The S3 source: what opens an S3 session.
#[derive(Debug, Default, Clone, Copy)]
pub struct S3;

impl RemoteSource for S3 {
    fn connect(
        &self,
        access: &Access<'_>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        // (whoever calls: a bastion chosen never becomes a direct connection)
        if access.connection.bastion.is_some() && access.hop.is_none() {
            return Err(Refusal::BastionGone);
        }
        // (a certificate trusted is the connection's `trustedCert`, not a key to add)
        let connection = access.connection;
        let params = Params::of(connection, access.secret)?;
        let profile = params.profile_said();
        let door = match &access.hop {
            None => None,
            Some(hop) => {
                let mut step = |s: &str| on_step(s);
                let door = hold_remote::runtime().block_on(Door::open(hop, &mut step))?;
                Some(Arc::new(door))
            }
        };
        match &access.hop {
            None => on_step(steps::CONNECTING),
            Some(hop) => on_step(&bastion::steps::behind(&connection.name, &hop.hop.name)),
        }
        let trusted = connection.trusted_cert.as_deref();
        let refused = |why| Refusal::Refused { why };
        // (the bastion leads to the service: the account, SSO or STS, is reached as without one)
        let (http, account, check) = match &door {
            None => {
                let (http, check) = https::client(trusted).map_err(refused)?;
                (http.clone(), http, check)
            }
            Some(door) => {
                let (http, check) = https::client_by(door.clone(), trusted).map_err(refused)?;
                (http, https::client(None).map_err(refused)?.0, check)
            }
        };
        let client = hold_remote::runtime().block_on(params.client(&http, &account));
        on_step(steps::READING);
        let mut session = S3Session {
            client,
            door: door.clone(),
            bucket: params.bucket.clone(),
            listable: std::sync::atomic::AtomicBool::new(true),
            if_match: Mutex::new(None),
            versions: Mutex::new(HashMap::new()),
            kept: Mutex::new(HashMap::new()),
            read_tags: Mutex::new(HashMap::new()),
        };
        let mut proved = hold_remote::runtime().block_on(within(CONNECT_SECONDS, session.prove()));
        // Amazon without a region (none typed, none in the profile: us-east-1) answers a
        // fixed bucket of another region with that region (x-amz-bucket-region): the session
        // goes on there rather than failing (team's decision, 2026-12-28; plan, PR 10)
        if proved.is_err()
            && params.endpoint.is_none()
            && let Some(region) = hold_remote::runtime().block_on(session.bucket_region())
            && session.client.config().region().map(ToString::to_string) != Some(region.clone())
        {
            let params = Params {
                region: Some(region),
                ..params
            };
            session.client = hold_remote::runtime().block_on(params.client(&http, &account));
            proved = hold_remote::runtime().block_on(within(CONNECT_SECONDS, session.prove()));
        }
        match proved {
            Ok(()) => Ok(Arc::new(session)),
            // what stopped it on the way, in the bastion's words
            Err(Refusal::Unreachable | Refusal::Refused { .. })
                if let Some(refusal) = door.as_ref().and_then(|door| door.refused()) =>
            {
                Err(refusal)
            }
            // the certificate refused says why, whatever the request made of it
            Err(refusal) => Err(match check.refused() {
                Some(bad) => Refusal::Certificate(Box::new(bad)),
                // (the profile named, and the file Hold read: design-ux, 2026-12-28)
                None => match (refusal, profile) {
                    (Refusal::Refused { why }, Some(name)) if why == ACCOUNT => Refusal::Refused {
                        why: profile_gave_no_keys(&name, aws_config_file().as_deref()),
                    },
                    // (a profile's key refused: nothing to ask, the key is in the AWS files)
                    (Refusal::SecretRefused | Refusal::AccessKeyRefused, Some(name)) => {
                        profile_key_refused(&name)
                    }
                    (refusal, _) => refusal,
                },
            }),
        }
    }
}

/// What a session connects with.
#[derive(Debug, Clone)]
struct Params {
    /// The endpoint of a compatible service; `None` for Amazon.
    endpoint: Option<String>,
    region: Option<String>,
    path_style: bool,
    /// The fixed bucket; `None`: all the buckets of the account.
    bucket: Option<String>,
    /// The profile, with [`S3Access::Profile`].
    profile: Option<String>,
    /// The access key id and the secret key, with [`S3Access::Keys`].
    keys: Option<(String, Secret)>,
}

impl Params {
    /// The profile the account is read from, as the SDK takes it: the one named, else
    /// `AWS_PROFILE`, else `default`; `None` with keys typed.
    fn profile_said(&self) -> Option<String> {
        if self.keys.is_some() {
            return None;
        }
        Some(self.profile.clone().unwrap_or_else(|| {
            std::env::var("AWS_PROFILE")
                .ok()
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| "default".into())
        }))
    }

    fn of(connection: &Connection, secret: Option<&Secret>) -> Result<Self, Refusal> {
        let ConnectionSettings::S3 {
            service,
            endpoint,
            region,
            path_style,
            bucket,
            access,
            profile,
            access_key_id,
        } = &connection.settings
        else {
            return Err(Refusal::Refused {
                why: texts::NOT_S3.into(),
            });
        };
        let some = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
        let keys = match access {
            S3Access::Profile => None,
            S3Access::Keys => {
                let Some(secret) = secret.filter(|s| !s.expose().is_empty()) else {
                    return Err(Refusal::NeedsSecret {
                        tried: Some(texts::NO_SECRET.into()),
                    });
                };
                Some((access_key_id.trim().to_string(), secret.clone()))
            }
        };
        Ok(Self {
            endpoint: match service {
                S3Service::Amazon => None,
                S3Service::Compatible => some(endpoint),
            },
            region: some(region),
            path_style: *path_style && *service == S3Service::Compatible,
            bucket: some(bucket).map(|b| b.trim_matches('/').to_string()),
            profile: match access {
                S3Access::Profile => some(profile),
                S3Access::Keys => None,
            },
            keys,
        })
    }

    /// The client of these settings: the account read now (a profile's file, its SSO token,
    /// its `credential_process`) by `account`, each request signed with it and sent by `http`.
    async fn client(&self, http: &SharedHttpClient, account: &SharedHttpClient) -> Client {
        let mut loader = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .http_client(account.clone());
        if let Some(region) = &self.region {
            loader = loader.region(Region::new(region.clone()));
        }
        if let Some(profile) = &self.profile {
            loader = loader.profile_name(profile);
        }
        if let Some((id, secret)) = &self.keys {
            loader = loader.credentials_provider(Credentials::new(
                id,
                secret.expose(),
                None,
                None,
                "hold",
            ));
        }
        let shared = loader.load().await;
        let mut config = aws_sdk_s3::config::Builder::from(&shared)
            .http_client(http.clone())
            .force_path_style(self.path_style)
            .timeout_config(
                aws_sdk_s3::config::timeout::TimeoutConfig::builder()
                    .connect_timeout(Duration::from_secs(CONNECT_SECONDS))
                    .operation_attempt_timeout(Duration::from_secs(ASK_SECONDS))
                    .build(),
            );
        if let Some(endpoint) = &self.endpoint {
            config = config.endpoint_url(endpoint);
        }
        if shared.region().is_none() {
            // (a compatible service often ignores it; the SDK wants one to sign)
            config = config.region(Region::new("us-east-1"));
        }
        Client::from_conf(config.build())
    }
}

/// `fut`, or [`Refusal::Unreachable`] after `seconds`.
async fn within<T>(
    seconds: u64,
    fut: impl std::future::Future<Output = Result<T, Refusal>>,
) -> Result<T, Refusal> {
    match tokio::time::timeout(Duration::from_secs(seconds), fut).await {
        Ok(r) => r,
        Err(_) => Err(Refusal::Unreachable),
    }
}

/// An open S3 session. HTTP keeps no connection to lose: each request stands alone, and the
/// SDK's pool reuses what it can.
pub struct S3Session {
    client: Client,
    /// The bastion all its connections go through; `None`: the connection has none.
    door: Option<Arc<Door>>,
    bucket: Option<String>,
    /// The account may list its buckets (`ListBuckets` was not refused).
    listable: std::sync::atomic::AtomicBool,
    /// Whether the service refuses a write and a deletion whose `If-Match` is not the
    /// object's ETag, once tried (spec: « Hold le vérifie au premier usage »).
    if_match: Mutex<Option<bool>>,
    /// Whether each bucket keeps versions, once read.
    versions: Mutex<HashMap<String, bool>>,
    /// The uploads in parts a cut left on the service, by path: what
    /// [`Session::put_resumable`] goes on from. In the session's memory only, as SFTP keeps
    /// what it learnt (decision of 2026-12-28).
    kept: Mutex<HashMap<String, Kept>>,
    /// The ETag of each object as its last read from the start found it: a read resumed
    /// after a cut asks for the rest only while it is still that one (`If-Match` on the
    /// range), so a file changed meanwhile is never stitched from two versions.
    read_tags: Mutex<HashMap<String, String>>,
}

/// An upload in parts cut before its joining, left on the service under its `UploadId`.
#[derive(Debug, Clone)]
struct Kept {
    /// The identity of its source (`put_resumable`'s `key`): another source never goes on.
    source: String,
    /// Its `UploadId`.
    id: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// An ETag no object has: what a conditional request is tried with.
const NO_ETAG: &str = "\"00000000000000000000000000000000\"";

/// A path of the session, read: the bucket and the key (without its leading `/`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct At {
    bucket: String,
    key: String,
}

/// `path` (`/bucket/key`) read; `None` for the root.
fn at(path: &str) -> Option<At> {
    let rest = path.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    let (bucket, key) = rest.split_once('/').unwrap_or((rest, ""));
    Some(At {
        bucket: bucket.to_string(),
        key: key.to_string(),
    })
}

/// `key` as a folder's prefix: `""` for the bucket, else ending with `/`.
fn prefix(key: &str) -> String {
    let key = key.trim_end_matches('/');
    if key.is_empty() {
        String::new()
    } else {
        format!("{key}/")
    }
}

/// The name a key has in its folder `prefix`.
fn name_in<'a>(key: &'a str, prefix: &str) -> &'a str {
    key.strip_prefix(prefix)
        .unwrap_or(key)
        .trim_end_matches('/')
}

fn millis(t: Option<&aws_sdk_s3::primitives::DateTime>) -> i64 {
    t.and_then(|t| t.to_millis().ok()).unwrap_or(0)
}

fn hidden(name: &str) -> u32 {
    if name.starts_with('.') {
        attrs::HIDDEN
    } else {
        0
    }
}

/// What a failed request says, as the engine names it.
fn fault<E: ProvideErrorMetadata>(e: &SdkError<E, HttpResponse>) -> RemoteError {
    match e {
        // the account failed before anything went out (a profile absent, an SSO token
        // expired, `credential_process` in error): not a server that does not answer
        SdkError::DispatchFailure(d) if d.as_connector_error().is_some_and(|c| account(c)) => {
            RemoteError::Other(ACCOUNT.into())
        }
        // (a bastion lost may come back, as a network does: only what it said is told)
        SdkError::DispatchFailure(d)
            if let Some(why) = d.as_connector_error().and_then(|c| bastion_said(c)) =>
        {
            RemoteError::Other(why)
        }
        SdkError::TimeoutError(_) | SdkError::DispatchFailure(_) => RemoteError::Lost,
        SdkError::ServiceError(s) => {
            let code = s.err().code().unwrap_or_default();
            let message = s.err().message().unwrap_or(code).to_string();
            match code {
                // (an answer to HEAD has no body: a 403 says no more, never an empty text)
                "" if s.raw().status().as_u16() == 403 => {
                    RemoteError::Denied(hold_engine::ops::words::ACCESS_DENIED.into())
                }
                "NoSuchKey" | "NoSuchBucket" | "NotFound" => RemoteError::NotFound,
                "PreconditionFailed" | "ConditionalRequestConflict" => RemoteError::Changed,
                "AccessDenied"
                | "AllAccessDisabled"
                | "InvalidAccessKeyId"
                | "SignatureDoesNotMatch" => RemoteError::Denied(message),
                "InvalidObjectState" => RemoteError::Denied(ARCHIVED.into()),
                _ => RemoteError::Other(message),
            }
        }
        SdkError::ResponseError(_) => RemoteError::Lost,
        other => RemoteError::Other(
            other
                .as_service_error()
                .and_then(ProvideErrorMetadata::message)
                .map_or_else(|| "erreur du service".to_string(), str::to_string),
        ),
    }
}

/// The slowest a link up may be for Hold to wait on it, in bytes a second (256 kbit/s): a
/// request that sends `bytes` gets [`ASK_SECONDS`] plus their time at that pace, never 20 s for
/// a part of 8 MiB (review M5 of PR 10).
const UP_FLOOR: u64 = 32 * 1024;
/// The slowest a copy on the service may be (8 MiB/s), for CopyObject and UploadPartCopy.
const COPY_FLOOR: u64 = 8 * 1024 * 1024;

/// How long the service may take to join an upload's parts (CompleteMultipartUpload): it
/// may take minutes for a big object, answering only at the end (review-qa@hold-pc, r3).
const JOIN_SECONDS: u64 = 300;

/// The delays of joining an upload's parts.
fn joining() -> aws_sdk_s3::config::Builder {
    aws_sdk_s3::config::Builder::default().timeout_config(
        aws_sdk_s3::config::timeout::TimeoutConfig::builder()
            .connect_timeout(Duration::from_secs(CONNECT_SECONDS))
            .operation_attempt_timeout(Duration::from_secs(JOIN_SECONDS))
            .build(),
    )
}

/// The delays of one request that moves `bytes` at `floor` bytes a second at the slowest.
fn moving(bytes: u64, floor: u64) -> aws_sdk_s3::config::Builder {
    aws_sdk_s3::config::Builder::default().timeout_config(
        aws_sdk_s3::config::timeout::TimeoutConfig::builder()
            .connect_timeout(Duration::from_secs(CONNECT_SECONDS))
            .operation_attempt_timeout(Duration::from_secs(ASK_SECONDS + bytes / floor))
            .build(),
    )
}

/// Whether `e`, or what it comes from, is the account's keys that could not be had.
fn account(e: &(dyn std::error::Error + 'static)) -> bool {
    use aws_credential_types::provider::error::{CredentialsError, TokenError};
    let mut at = Some(e);
    while let Some(e) = at {
        if e.is::<CredentialsError>() || e.is::<TokenError>() {
            return true;
        }
        at = e.source();
    }
    false
}

/// What the bastion said no with, on the way of a request.
fn bastion_said(e: &(dyn std::error::Error + 'static)) -> Option<String> {
    let refusal = https::blocked(e).filter(|refusal| !bastion::passing(refusal))?;
    Some(match refusal {
        Refusal::AtBastion {
            name,
            address,
            refusal,
        } => session::bastion_tried(name, address, refusal).text(),
        // (they name the bastion and the service, never the connection)
        refusal => {
            let any = Connection::new(ConnectionId::Typed(0), "", RemoteKind::S3);
            session::refusal_alert(refusal, &any)?.text()
        }
    })
}

/// The account gave no keys (review M7 of PR 10), where the profile is not known; at the
/// connection, [`profile_gave_no_keys`] names it.
pub const ACCOUNT: &str = "Le profil AWS n'a pas donné de clés : vérifiez-le.";

/// design-ux, 2026-12-28 (one text for a profile absent, an SSO token expired or
/// `credential_process` in error, all true): « Le profil default n'a pas donné de clés :
/// vérifiez-le dans C:\Users\moi\.aws\config. »
fn profile_gave_no_keys(profile: &str, file: Option<&std::path::Path>) -> String {
    match file {
        Some(file) => format!(
            "Le profil {profile} n'a pas donné de clés : vérifiez-le dans {}.",
            file.display()
        ),
        None => format!("Le profil {profile} n'a pas donné de clés : vérifiez-le."),
    }
}

/// The AWS config file the SDK reads: `AWS_CONFIG_FILE`, else `.aws\config` in the home.
fn aws_config_file() -> Option<std::path::PathBuf> {
    aws_files().0
}

/// The AWS files the SDK reads, config then credentials: `AWS_CONFIG_FILE` and
/// `AWS_SHARED_CREDENTIALS_FILE`, else `.aws\config` and `.aws\credentials` in the home.
fn aws_files() -> (Option<std::path::PathBuf>, Option<std::path::PathBuf>) {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from);
    hold_core::remote::profiles::aws_files(home.as_deref(), |k| std::env::var(k).ok())
}

/// `profile`'s key refused by the service (review C1 of PR 10; design-ux, 2026-12-28): the
/// file Hold read it from, `AWS_SHARED_CREDENTIALS_FILE` when set; the config, when the
/// profile gets its key elsewhere (SSO, `credential_process`).
fn profile_key_refused(profile: &str) -> Refusal {
    let (config, credentials) = aws_files();
    let read =
        |p: &Option<std::path::PathBuf>| p.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    profile_key_refusal(
        profile,
        (config.as_deref(), read(&config).as_deref()),
        (credentials.as_deref(), read(&credentials).as_deref()),
    )
}

/// [`profile_key_refused`] from the files' paths and texts.
fn profile_key_refusal(
    profile: &str,
    (config, config_text): (Option<&std::path::Path>, Option<&str>),
    (credentials, credentials_text): (Option<&std::path::Path>, Option<&str>),
) -> Refusal {
    use hold_core::remote::profiles::{KeyPlace, key_place};
    let (file, key_in_file) = match key_place(profile, config_text, credentials_text) {
        KeyPlace::Credentials => (credentials, true),
        KeyPlace::Config => (config, true),
        KeyPlace::Elsewhere => (config, false),
    };
    Refusal::ProfileKeyRefused {
        profile: profile.to_string(),
        file: file.map(|f| f.display().to_string()).unwrap_or_default(),
        key_in_file,
    }
}

/// An object archived in Glacier (spec, « Ce qui change selon le type »).
const ARCHIVED: &str =
    "Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire.";
/// The root of an account that may not list its buckets (spec, « S3 : buckets… »).
pub const BUCKETS_REFUSED: &str =
    "Ce compte ne peut pas lister les buckets : indiquez le bucket dans la connexion.";

/// The refusal a connection meets when the service refuses its key (decision 167, design-ux
/// 2026-12-28): a wrong secret key (`SignatureDoesNotMatch`) is asked again, an access key id
/// the service does not know (`InvalidAccessKeyId`) is said. `None` for any other answer.
fn key_refused<E: ProvideErrorMetadata, R>(e: &SdkError<E, R>) -> Option<Refusal> {
    match e.as_service_error()?.code()? {
        "SignatureDoesNotMatch" => Some(Refusal::SecretRefused),
        "InvalidAccessKeyId" => Some(Refusal::AccessKeyRefused),
        _ => None,
    }
}

/// What the fixed `bucket`'s refusal was, from the error of the request read again (`None`:
/// it was not refused): its key, the network cut meanwhile (review b1), else the bucket.
fn denial<E: ProvideErrorMetadata>(
    again: Option<&SdkError<E, HttpResponse>>,
    bucket: &str,
) -> Refusal {
    let denied = || Refusal::AccessDenied {
        path: format!("/{bucket}"),
    };
    match again {
        Some(e) => key_refused(e).unwrap_or_else(|| match fault(e) {
            RemoteError::Lost => Refusal::Unreachable,
            _ => denied(),
        }),
        None => denied(),
    }
}

/// The HTTP status of an answer, when there was one.
fn status(answer: Option<&HttpResponse>) -> Option<u16> {
    answer.map(|a| a.status().as_u16())
}

fn list_fault<E: ProvideErrorMetadata>(e: &SdkError<E, HttpResponse>) -> ListError {
    match fault(e) {
        RemoteError::NotFound => ListError::NotFound,
        RemoteError::Denied(_) => ListError::AccessDenied,
        _ => ListError::ServerSilent,
    }
}

impl S3Session {
    /// The region Amazon gives for the fixed bucket (`x-amz-bucket-region`, on the answer to
    /// HeadBucket, a 301 when asked in another region); `None` without a bucket or a header.
    async fn bucket_region(&self) -> Option<String> {
        let bucket = self.bucket.as_ref()?;
        let header = |h: &aws_smithy_runtime_api::http::Headers| {
            h.get("x-amz-bucket-region").map(str::to_string)
        };
        match self.client.head_bucket().bucket(bucket).send().await {
            Ok(out) => out.bucket_region().map(str::to_string),
            Err(e) => e.raw_response().and_then(|r| header(r.headers())),
        }
    }

    /// The one request that proves the account at connection. A key the service refuses never
    /// opens the session: a wrong secret key is asked again, an unknown access key id said.
    async fn prove(&self) -> Result<(), Refusal> {
        let refused = |e: RemoteError| match e {
            RemoteError::Lost => Refusal::Unreachable,
            RemoteError::Denied(why) => Refusal::Refused { why },
            RemoteError::NotFound => Refusal::Refused {
                why: "bucket introuvable".into(),
            },
            other => Refusal::Refused {
                why: other.message(),
            },
        };
        match &self.bucket {
            Some(bucket) => match self.client.head_bucket().bucket(bucket).send().await {
                Ok(_) => Ok(()),
                Err(e) => Err(match key_refused(&e) {
                    Some(refusal) => refusal,
                    // (an answer to HEAD has no body, so no code: a 403 is read again)
                    None if status(e.raw_response()) == Some(403) => self.denied(bucket).await,
                    None => refused(fault(&e)),
                }),
            },
            None => match self.client.list_buckets().send().await {
                Ok(_) => Ok(()),
                Err(e) => match (key_refused(&e), fault(&e)) {
                    (Some(refusal), _) => Err(refusal),
                    // (an account that may not list its buckets still opens: the root says so)
                    (None, RemoteError::Denied(_)) => {
                        self.listable
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                        Ok(())
                    }
                    (None, other) => Err(refused(other)),
                },
            },
        }
    }

    /// Why the fixed `bucket`'s `HeadBucket` was refused, read from a request whose answer has
    /// a body: its key, or the bucket itself (« Accès refusé : s3://s3-compat/photos-famille »).
    async fn denied(&self, bucket: &str) -> Refusal {
        let listed = (self.client.list_objects_v2())
            .bucket(bucket)
            .max_keys(1)
            .send()
            .await;
        denial(listed.err().as_ref(), bucket)
    }

    /// Tries, in the folder `folder`, whether the service honours `If-Match` on `PutObject`
    /// and on `DeleteObject`: an object of Hold's own (`.hold-probe-…`), written over and
    /// deleted with an ETag it does not have, both of which must be refused, then deleted.
    /// `None` when the object could not be made there (a folder the account cannot write in).
    async fn probe(&self, folder: &At) -> Option<bool> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let test = At {
            bucket: folder.bucket.clone(),
            key: format!(
                "{}.hold-probe-{}-{stamp}",
                prefix(&folder.key),
                std::process::id()
            ),
        };
        self.put(&test, Vec::new(), &Over::Nothing).await.ok()?;
        let refused = |e: Option<RemoteError>| e == Some(RemoteError::Changed);
        let put = self
            .client
            .put_object()
            .bucket(&test.bucket)
            .key(&test.key)
            .if_match(NO_ETAG)
            .body(ByteStream::from(b"x".to_vec()))
            .send()
            .await
            .err()
            .map(|e| fault(&e));
        let delete = self
            .client
            .delete_object()
            .bucket(&test.bucket)
            .key(&test.key)
            .if_match(NO_ETAG)
            .send()
            .await
            .err()
            .map(|e| fault(&e));
        let _ = self
            .client
            .delete_object()
            .bucket(&test.bucket)
            .key(&test.key)
            .send()
            .await;
        Some(refused(put) && refused(delete))
    }

    /// Whether `bucket` keeps versions (versioning enabled; suspended keeps only the old
    /// ones, not what a write replaces). `None` when the service does not say.
    async fn versioned(&self, bucket: &str) -> Option<bool> {
        let out = self
            .client
            .get_bucket_versioning()
            .bucket(bucket)
            .send()
            .await
            .ok()?;
        Some(out.status() == Some(&BucketVersioningStatus::Enabled))
    }

    /// `at`'s bucket, refused when the connection is limited to another one.
    fn allowed(&self, at: &At) -> Result<(), RemoteError> {
        match &self.bucket {
            Some(b) if *b != at.bucket => {
                Err(RemoteError::Denied(format!("limitée au bucket {b}")))
            }
            _ => Ok(()),
        }
    }

    async fn buckets(&self) -> Result<Vec<Entry>, ListError> {
        if let Some(b) = &self.bucket {
            return Ok(vec![Entry::new(b, EntryKind::Dir, 0, 0, attrs::DIRECTORY)]);
        }
        if !self.listable.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(ListError::AccessDenied);
        }
        let out = self
            .client
            .list_buckets()
            .send()
            .await
            .map_err(|e| list_fault(&e))?;
        Ok(out
            .buckets()
            .iter()
            .filter_map(|b| {
                let name = b.name()?;
                Some(Entry::new(
                    name,
                    EntryKind::Dir,
                    0,
                    millis(b.creation_date()),
                    attrs::DIRECTORY | hidden(name),
                ))
            })
            .collect())
    }

    /// The object `at`, or `None` when nothing is there; with its ETag and storage class.
    async fn head(&self, at: &At) -> Result<Option<Head>, RemoteError> {
        if at.key.is_empty() {
            return Ok(None);
        }
        match self
            .client
            .head_object()
            .bucket(&at.bucket)
            .key(&at.key)
            .send()
            .await
        {
            Ok(h) => Ok(Some(Head {
                size: h.content_length().unwrap_or(0).max(0) as u64,
                modified_ms: millis(h.last_modified()),
                etag: h.e_tag().unwrap_or_default().to_string(),
                file_date: h
                    .metadata()
                    .and_then(|m| m.get(MTIME))
                    .and_then(|v| file_date(v)),
            })),
            Err(e) => match fault(&e) {
                RemoteError::NotFound => Ok(None),
                // (HEAD has no body: a 404 comes without its code)
                RemoteError::Other(_)
                    if e.raw_response().is_some_and(|r| r.status().as_u16() == 404) =>
                {
                    Ok(None)
                }
                other => Err(other),
            },
        }
    }

    /// Whether the folder `at` exists: its prefix holds something (or its marker).
    async fn folder(&self, at: &At) -> Result<bool, RemoteError> {
        if at.key.is_empty() {
            return match self.client.head_bucket().bucket(&at.bucket).send().await {
                Ok(_) => Ok(true),
                Err(e) => match fault(&e) {
                    RemoteError::NotFound => Ok(false),
                    RemoteError::Other(_)
                        if e.raw_response().is_some_and(|r| r.status().as_u16() == 404) =>
                    {
                        Ok(false)
                    }
                    other => Err(other),
                },
            };
        }
        let out = self
            .client
            .list_objects_v2()
            .bucket(&at.bucket)
            .prefix(prefix(&at.key))
            .max_keys(1)
            .send()
            .await
            .map_err(|e| fault(&e))?;
        Ok(out.key_count().unwrap_or(0) > 0)
    }

    async fn put(&self, at: &At, body: Vec<u8>, over: &Over) -> Result<(), RemoteError> {
        use sha2::Digest;
        // (the service checks it on arrival and keeps it: what check_file gives back)
        let sum = aws_smithy_types::base64::encode(sha2::Sha256::digest(&body));
        let size = body.len() as u64;
        let req = self
            .client
            .put_object()
            .bucket(&at.bucket)
            .key(&at.key)
            .checksum_sha256(sum)
            .body(ByteStream::from(body));
        let req = match over {
            Over::Nothing => req.if_none_match("*"),
            Over::Etag(etag) => req.if_match(etag),
            Over::Anything => req,
        };
        req.customize()
            .config_override(moving(size, UP_FLOOR))
            .send()
            .await
            .map(|_| ())
            .map_err(|e| over.refused(fault(&e)))
    }
}

/// What an object written may go over.
enum Over {
    /// Nothing: a new object (`If-None-Match: *`).
    Nothing,
    /// The object while its ETag is this one (`If-Match`).
    Etag(String),
    /// Whatever is there.
    Anything,
}

impl Over {
    /// What a refusal of the service means for this write: a name taken, or a file changed.
    fn refused(&self, e: RemoteError) -> RemoteError {
        match (self, e) {
            (Over::Nothing, RemoteError::Changed) => RemoteError::Exists,
            (_, e) => e,
        }
    }
}

/// What a folder (a prefix, a bucket, the root) stamps as: nothing but being one.
fn folder_stamp() -> Stamp {
    Stamp {
        dir: true,
        size: 0,
        modified_ms: 0,
        id: None,
    }
}

/// The metadata that keeps a file's own date (`x-amz-meta-mtime`, rclone's: seconds since
/// 1970, with decimals).
const MTIME: &str = "mtime";

/// The date a `mtime` metadata says, in Unix milliseconds; `None` for anything else.
fn file_date(said: &str) -> Option<i64> {
    let seconds: f64 = said.trim().parse().ok()?;
    let ms = seconds * 1000.0;
    // (a date out of this world is not one: the year 9999 at most)
    (ms.is_finite() && ms > 0.0 && ms < 253_402_300_800_000.0).then(|| ms.round() as i64)
}

/// What `HeadObject` says.
#[derive(Debug, Clone)]
struct Head {
    size: u64,
    modified_ms: i64,
    etag: String,
    /// The file's own date, from its `mtime` metadata.
    file_date: Option<i64>,
}

impl Session for S3Session {
    fn list(
        &self,
        path: &str,
        batch: usize,
        cancelled: &dyn Fn() -> bool,
        on_batch: &mut dyn FnMut(Vec<Entry>),
    ) -> Result<usize, ListError> {
        hold_remote::runtime().block_on(async {
            let Some(at) = at(path) else {
                let all = self.buckets().await?;
                let n = all.len();
                if !all.is_empty() {
                    on_batch(all);
                }
                return Ok(n);
            };
            if self.allowed(&at).is_err() {
                return Err(ListError::AccessDenied);
            }
            let prefix = prefix(&at.key);
            let mut token: Option<String> = None;
            let mut count = 0;
            let mut seen_any = false;
            loop {
                if cancelled() {
                    return Err(ListError::Cancelled);
                }
                let page = self
                    .client
                    .list_objects_v2()
                    .bucket(&at.bucket)
                    .prefix(&prefix)
                    .delimiter("/")
                    .max_keys(PAGE)
                    .set_continuation_token(token.take())
                    .send()
                    .await;
                let page = match page {
                    Ok(p) => p,
                    Err(e) => return Err(list_fault(&e)),
                };
                let mut out = Vec::new();
                for p in page.common_prefixes() {
                    seen_any = true;
                    let Some(key) = p.prefix() else { continue };
                    let name = name_in(key, &prefix);
                    if name.is_empty() {
                        continue;
                    }
                    out.push(Entry::new(
                        name,
                        EntryKind::Dir,
                        0,
                        0,
                        attrs::DIRECTORY | hidden(name),
                    ));
                }
                for o in page.contents() {
                    seen_any = true;
                    let Some(key) = o.key() else { continue };
                    // the folder's own marker (`photos/`, empty): never shown
                    if key == prefix || key.ends_with('/') {
                        continue;
                    }
                    let name = name_in(key, &prefix);
                    if name.is_empty() {
                        continue;
                    }
                    out.push(Entry::new(
                        name,
                        EntryKind::File,
                        o.size().unwrap_or(0).max(0) as u64,
                        millis(o.last_modified()),
                        hidden(name),
                    ));
                }
                for chunk in out.chunks(batch.max(1)) {
                    count += chunk.len();
                    on_batch(chunk.to_vec());
                }
                match page.next_continuation_token() {
                    Some(t) if page.is_truncated() == Some(true) => token = Some(t.to_string()),
                    _ => break,
                }
            }
            // nothing under a key that is not the bucket: a file opened as a folder, or nothing
            if !seen_any && !at.key.is_empty() {
                return Err(match self.head(&at).await {
                    Ok(Some(_)) => ListError::NotADirectory,
                    _ => ListError::NotFound,
                });
            }
            Ok(count)
        })
    }

    fn health(&self) -> Health {
        match &self.door {
            // (« Reconnecter » asks what the bastion wants now)
            Some(door) if door.is_shut() => Health::Lost {
                tries: session::LOST_TRIES,
            },
            _ => Health::Open,
        }
    }

    // (a listing gives when each object was sent, never its metadata)
    fn dates(&self) -> Dates {
        Dates::Apart
    }

    fn file_date(&self, path: &str) -> Result<Option<i64>, RemoteError> {
        let Some(at) = at(path) else {
            return Ok(None);
        };
        self.allowed(&at)?;
        hold_remote::runtime().block_on(async {
            let head = self.head(&at).await?.ok_or(RemoteError::NotFound)?;
            Ok(head.file_date)
        })
    }

    fn stat(&self, path: &str) -> Result<Option<Stamp>, RemoteError> {
        let Some(at) = at(path) else {
            return Ok(Some(folder_stamp()));
        };
        self.allowed(&at)?;
        hold_remote::runtime().block_on(async {
            if let Some(h) = self.head(&at).await? {
                return Ok(Some(Stamp {
                    dir: false,
                    size: h.size,
                    modified_ms: h.modified_ms,
                    id: None,
                }));
            }
            Ok(self.folder(&at).await?.then(folder_stamp))
        })
    }

    fn read(
        &self,
        path: &str,
        from: u64,
        out: &mut dyn Write,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let at = at(path).ok_or(RemoteError::NotFound)?;
        self.allowed(&at)?;
        hold_remote::runtime().block_on(async {
            let mut req = self.client.get_object().bucket(&at.bucket).key(&at.key);
            if from > 0 {
                req = req.range(format!("bytes={from}-"));
                // (the version read before the cut, or the service says it changed)
                if let Some(etag) = lock(&self.read_tags).get(path) {
                    req = req.if_match(etag);
                }
            }
            let got = req.send().await.map_err(|e| fault(&e))?;
            if from == 0 {
                let mut tags = lock(&self.read_tags);
                match got.e_tag() {
                    Some(etag) => tags.insert(path.to_string(), etag.to_string()),
                    None => tags.remove(path),
                };
            }
            let mut body = got.body;
            let mut written = 0u64;
            loop {
                if cancelled() {
                    return Err(RemoteError::Cancelled);
                }
                match body.try_next().await {
                    Ok(Some(bytes)) => {
                        // (the writer refusing, a preview's cap: stop there, cleanly)
                        out.write_all(&bytes)
                            .map_err(|e| RemoteError::Local(e.to_string()))?;
                        written += bytes.len() as u64;
                    }
                    Ok(None) => return Ok(written),
                    Err(_) => return Err(RemoteError::Lost),
                }
            }
        })
    }

    fn write(
        &self,
        path: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let at = at(path).ok_or(RemoteError::Denied("pas de bucket".into()))?;
        self.allowed(&at)?;
        if at.key.is_empty() || from > 0 {
            // (a resumed upload comes with the parts' resumption, later in PR 10)
            return Err(RemoteError::Unsupported);
        }
        let mut first = vec![0u8; PART];
        let n = fill(data, &mut first)?;
        first.truncate(n);
        hold_remote::runtime().block_on(async {
            if n < PART {
                self.put(&at, first, &Over::Nothing).await?;
                return Ok(n as u64);
            }
            if self.head(&at).await?.is_some() {
                return Err(RemoteError::Exists);
            }
            self.multipart(&at, first, data, cancelled, &Over::Nothing)
                .await
        })
    }

    fn rename(&self, from: &str, to: &str) -> Result<(), RemoteError> {
        let (Some(a), Some(b)) = (at(from), at(to)) else {
            return Err(RemoteError::Unsupported);
        };
        self.allowed(&a)?;
        self.allowed(&b)?;
        hold_remote::runtime().block_on(async {
            let Some(head) = self.head(&a).await? else {
                // a folder does not rename (spec): its text is the state's
                return Err(if self.folder(&a).await? {
                    RemoteError::Unsupported
                } else {
                    RemoteError::NotFound
                });
            };
            if self.head(&b).await?.is_some() || self.folder(&b).await? {
                return Err(RemoteError::Exists);
            }
            // (over 5 GiB in parts, as Shift F5: one CopyObject cannot)
            self.copy_to(&a, &b, head.size, &head.etag, &|| false)
                .await?;
            // the old one goes alone only where the service refuses a deletion on a wrong ETag
            // (spec l.295); elsewhere both stay, and the card offers to delete the old one
            if !self.if_match_known(&a).await {
                return Ok(());
            }
            self.client
                .delete_object()
                .bucket(&a.bucket)
                .key(&a.key)
                .if_match(&head.etag)
                .send()
                .await
                .map(|_| ())
                .map_err(|e| fault(&e))
        })
    }

    fn duplicate(
        &self,
        from: &str,
        to: &str,
        dir: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        let (Some(a), Some(b)) = (at(from), at(to)) else {
            return Err(RemoteError::Unsupported);
        };
        self.allowed(&a)?;
        self.allowed(&b)?;
        if a.key.is_empty() || b.key.is_empty() {
            // (a bucket is never made nor copied by Hold)
            return Err(RemoteError::Unsupported);
        }
        hold_remote::runtime().block_on(async {
            if self.head(&b).await?.is_some() || self.folder(&b).await? {
                return Err(RemoteError::Exists);
            }
            if !dir {
                let Some(head) = self.head(&a).await? else {
                    return Err(RemoteError::NotFound);
                };
                return self.copy_to(&a, &b, head.size, &head.etag, cancelled).await;
            }
            self.copy_folder(&a, &b, cancelled).await
        })
    }

    fn refuses_taken_names(&self) -> bool {
        // (the rename checks the name, then copies: never over an object seen there)
        true
    }

    fn conditions(&self, folder: &str) -> Conditions {
        let Some(at) = at(folder) else {
            return Conditions::default();
        };
        if self.allowed(&at).is_err() {
            return Conditions::default();
        }
        let known = *lock(&self.if_match);
        let kept = lock(&self.versions).get(&at.bucket).copied();
        hold_remote::runtime().block_on(async {
            let if_match = match known {
                Some(k) => k,
                None => match within(ASK_SECONDS, async { Ok(self.probe(&at).await) }).await {
                    Ok(Some(found)) => {
                        *lock(&self.if_match) = Some(found);
                        found
                    }
                    // (not tried: asked again at the next use)
                    _ => false,
                },
            };
            let versions = match kept {
                Some(k) => k,
                None => match within(ASK_SECONDS, async { Ok(self.versioned(&at.bucket).await) })
                    .await
                {
                    Ok(Some(found)) => {
                        lock(&self.versions).insert(at.bucket.clone(), found);
                        found
                    }
                    _ => false,
                },
            };
            Conditions { if_match, versions }
        })
    }

    fn check_file(&self, path: &str, length: u64) -> Option<[u8; 32]> {
        let at = at(path)?;
        self.allowed(&at).ok()?;
        if at.key.is_empty() {
            return None;
        }
        hold_remote::runtime().block_on(async {
            let head = self
                .client
                .head_object()
                .bucket(&at.bucket)
                .key(&at.key)
                .checksum_mode(aws_sdk_s3::types::ChecksumMode::Enabled)
                .send()
                .await
                .ok()?;
            // (the whole object's SHA-256 only: a part's sums composed say nothing of its bytes)
            let whole = head.content_length().unwrap_or(-1) == i64::try_from(length).ok()?
                && !matches!(
                    head.checksum_type(),
                    Some(aws_sdk_s3::types::ChecksumType::Composite)
                );
            let sum = aws_smithy_types::base64::decode(head.checksum_sha256()?).ok()?;
            whole.then(|| sum.try_into().ok()).flatten()
        })
    }

    fn reads_resume(&self) -> bool {
        // (a range under `If-Match` on the ETag the read began with)
        true
    }

    fn publishes_in_place(&self) -> bool {
        // (a rename is a copy then a deletion: it never keeps the old object aside)
        true
    }

    fn tag(&self, path: &str) -> Result<Option<(Stamp, String)>, RemoteError> {
        let Some(at) = at(path) else {
            return Ok(None);
        };
        self.allowed(&at)?;
        hold_remote::runtime().block_on(async {
            Ok(self.head(&at).await?.map(|h| {
                (
                    Stamp {
                        dir: false,
                        size: h.size,
                        modified_ms: h.modified_ms,
                        id: None,
                    },
                    h.etag,
                )
            }))
        })
    }

    fn put_over(
        &self,
        path: &str,
        if_match: Option<&str>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let at = at(path).ok_or(RemoteError::NotFound)?;
        self.allowed(&at)?;
        if at.key.is_empty() {
            return Err(RemoteError::NotFound);
        }
        let over = if_match.map_or(Over::Anything, |e| Over::Etag(e.to_string()));
        let mut first = vec![0u8; PART];
        let n = fill(data, &mut first)?;
        first.truncate(n);
        hold_remote::runtime().block_on(async {
            if self.head(&at).await?.is_none() {
                return Err(RemoteError::NotFound);
            }
            if n < PART {
                self.put(&at, first, &over).await?;
                return Ok(n as u64);
            }
            // (the condition is on the joining: the parts change nothing until then)
            self.multipart(&at, first, data, cancelled, &over).await
        })
    }

    fn put_resumable(
        &self,
        path: &str,
        when: &PutWhen,
        key: &str,
        from: u64,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<u64, RemoteError> {
        let at = at(path).ok_or(RemoteError::NotFound)?;
        self.allowed(&at)?;
        if at.key.is_empty() {
            return Err(RemoteError::NotFound);
        }
        let over = match when {
            PutWhen::Absent => Over::Nothing,
            PutWhen::Etag(etag) => Over::Etag(etag.clone()),
            PutWhen::Anything => Over::Anything,
        };
        let kept = lock(&self.kept).remove(path);
        hold_remote::runtime().block_on(async {
            // going on: the parts the service has, read again (ListParts), and `from` there
            let resumed = match kept {
                Some(k) if from > 0 && k.source == key => {
                    let parts = self.listed(&at, &k.id).await;
                    match parts {
                        Ok(parts) if sum(&parts) == from => Some((k.id, parts)),
                        _ => {
                            self.abort(&at, &k.id).await;
                            None
                        }
                    }
                }
                Some(k) => {
                    // another source, or from the start: the old upload is let go
                    self.abort(&at, &k.id).await;
                    None
                }
                None => None,
            };
            if from > 0 && resumed.is_none() {
                return Err(RemoteError::Unsupported);
            }
            let mut first = vec![0u8; PART];
            let n = fill(data, &mut first)?;
            first.truncate(n);
            let (id, done) = match resumed {
                Some(r) => r,
                None => {
                    match &over {
                        Over::Nothing if self.head(&at).await?.is_some() => {
                            return Err(RemoteError::Exists);
                        }
                        Over::Etag(_) if self.head(&at).await?.is_none() => {
                            return Err(RemoteError::NotFound);
                        }
                        _ => {}
                    }
                    if n < PART {
                        // (one request: nothing to keep)
                        self.put(&at, first, &over).await?;
                        return Ok(n as u64);
                    }
                    (self.create(&at).await?, Vec::new())
                }
            };
            let sent = if n == 0 {
                Ok(done)
            } else {
                self.parts_from(&at, &id, done, first, data, cancelled)
                    .await
            };
            let parts = match sent {
                Ok(p) => p,
                Err(RemoteError::Cancelled) => {
                    self.abort(&at, &id).await;
                    return Err(RemoteError::Cancelled);
                }
                Err(e) => {
                    // a cut: the parts sent stay on the service, to go on from
                    lock(&self.kept).insert(
                        path.to_string(),
                        Kept {
                            source: key.to_string(),
                            id,
                        },
                    );
                    return Err(e);
                }
            };
            let total = sum(&parts);
            self.join(&at, &id, parts, &over).await.map(|()| total)
        })
    }

    fn resumable(&self, path: &str, key: &str) -> Option<u64> {
        let kept = lock(&self.kept).get(path).cloned()?;
        if kept.source != key {
            return None;
        }
        let at = at(path)?;
        // (read on the service: an upload it no longer has is not gone on from)
        match hold_remote::runtime().block_on(self.listed(&at, &kept.id)) {
            Ok(parts) if !parts.is_empty() => Some(sum(&parts)),
            _ => {
                lock(&self.kept).remove(path);
                None
            }
        }
    }

    fn remove_file(&self, path: &str) -> Result<(), RemoteError> {
        let at = at(path).ok_or(RemoteError::NotFound)?;
        self.allowed(&at)?;
        hold_remote::runtime().block_on(async {
            if self.head(&at).await?.is_none() {
                return Err(RemoteError::NotFound);
            }
            self.client
                .delete_object()
                .bucket(&at.bucket)
                .key(&at.key)
                .send()
                .await
                .map(|_| ())
                .map_err(|e| fault(&e))
        })
    }

    fn remove_dir(&self, path: &str) -> Result<(), RemoteError> {
        let at = at(path).ok_or(RemoteError::Unsupported)?;
        self.allowed(&at)?;
        if at.key.is_empty() {
            // (a bucket is never deleted by Hold)
            return Err(RemoteError::Unsupported);
        }
        hold_remote::runtime().block_on(async {
            let marker = prefix(&at.key);
            let out = self
                .client
                .list_objects_v2()
                .bucket(&at.bucket)
                .prefix(&marker)
                .max_keys(2)
                .send()
                .await
                .map_err(|e| fault(&e))?;
            let others = out
                .contents()
                .iter()
                .any(|o| o.key() != Some(marker.as_str()));
            if others {
                return Err(RemoteError::Denied("le dossier n'est pas vide".into()));
            }
            let Some(own) = out.contents().first() else {
                return Ok(());
            };
            // an object `photos/` that holds bytes (another tool made it) is data: never
            // deleted, and the folder stays with it (spec l.367; v0.9.12, design-ux)
            let size = own.size().unwrap_or(0).max(0) as u64;
            if size > 0 {
                return Err(RemoteError::Denied(kept_object(&marker, size)));
            }
            self.client
                .delete_object()
                .bucket(&at.bucket)
                .key(&marker)
                .send()
                .await
                .map(|_| ())
                .map_err(|e| fault(&e))
        })
    }

    fn make_dir(&self, path: &str) -> Result<(), RemoteError> {
        let at = at(path).ok_or(RemoteError::Unsupported)?;
        self.allowed(&at)?;
        if at.key.is_empty() {
            return Err(RemoteError::Exists);
        }
        hold_remote::runtime().block_on(async {
            let file = At {
                bucket: at.bucket.clone(),
                key: at.key.trim_end_matches('/').to_string(),
            };
            if self.head(&file).await?.is_some() || self.folder(&at).await? {
                return Err(RemoteError::Exists);
            }
            let marker = At {
                bucket: at.bucket.clone(),
                key: prefix(&at.key),
            };
            self.put(&marker, Vec::new(), &Over::Nothing).await
        })
    }
}

impl S3Session {
    /// Sends `first` and the rest of `data` in parts, then joins them, never over an object
    /// that appeared meanwhile (`If-None-Match` on the completion). Cancelled or failed, the
    /// upload is abandoned: nothing is left on the service.
    async fn multipart(
        &self,
        at: &At,
        first: Vec<u8>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
        over: &Over,
    ) -> Result<u64, RemoteError> {
        let upload = self
            .client
            .create_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .send()
            .await
            .map_err(|e| fault(&e))?;
        let id = upload.upload_id().unwrap_or_default().to_string();
        let sent = self.parts(at, &id, first, data, cancelled).await;
        let parts = match sent {
            Ok(p) => p,
            Err(e) => {
                let _ = self
                    .client
                    .abort_multipart_upload()
                    .bucket(&at.bucket)
                    .key(&at.key)
                    .upload_id(&id)
                    .send()
                    .await;
                return Err(e);
            }
        };
        let total = parts.iter().map(|(_, n)| *n).sum();
        let done = CompletedMultipartUpload::builder()
            .set_parts(Some(parts.into_iter().map(|(p, _)| p).collect()))
            .build();
        let join = self
            .client
            .complete_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .upload_id(&id)
            .multipart_upload(done);
        let joined = match over {
            Over::Nothing => join.if_none_match("*"),
            Over::Etag(etag) => join.if_match(etag),
            Over::Anything => join,
        }
        .customize()
        .config_override(joining())
        .send()
        .await;
        match joined {
            Ok(_) => Ok(total),
            Err(e) => {
                let _ = self
                    .client
                    .abort_multipart_upload()
                    .bucket(&at.bucket)
                    .key(&at.key)
                    .upload_id(&id)
                    .send()
                    .await;
                Err(over.refused(fault(&e)))
            }
        }
    }

    /// Starts an upload in parts of `at`; its `UploadId`.
    async fn create(&self, at: &At) -> Result<String, RemoteError> {
        let upload = self
            .client
            .create_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .send()
            .await
            .map_err(|e| fault(&e))?;
        Ok(upload.upload_id().unwrap_or_default().to_string())
    }

    /// Lets the upload `id` of `at` go: the service drops its parts. A failure changes nothing
    /// for the person (the service's own rules end it later).
    async fn abort(&self, at: &At, id: &str) {
        let _ = self
            .client
            .abort_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .upload_id(id)
            .send()
            .await;
    }

    /// Joins the parts of upload `id`, under the condition `over`; refused, the upload is let
    /// go and nothing is written.
    async fn join(
        &self,
        at: &At,
        id: &str,
        parts: Vec<(CompletedPart, u64)>,
        over: &Over,
    ) -> Result<(), RemoteError> {
        let done = CompletedMultipartUpload::builder()
            .set_parts(Some(parts.into_iter().map(|(p, _)| p).collect()))
            .build();
        let join = self
            .client
            .complete_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .upload_id(id)
            .multipart_upload(done);
        let joined = match over {
            Over::Nothing => join.if_none_match("*"),
            Over::Etag(etag) => join.if_match(etag),
            Over::Anything => join,
        }
        .customize()
        .config_override(joining())
        .send()
        .await;
        match joined {
            Ok(_) => Ok(()),
            Err(e) => {
                self.abort(at, id).await;
                Err(over.refused(fault(&e)))
            }
        }
    }

    /// The parts the service has of upload `id`, in order, from the first and without a gap
    /// (`ListParts`, by pages): what a resumed upload goes on after. A part missing or not
    /// whole ([`PART`] bytes) ends what is taken.
    async fn listed(&self, at: &At, id: &str) -> Result<Vec<(CompletedPart, u64)>, RemoteError> {
        let mut all = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let mut req = self
                .client
                .list_parts()
                .bucket(&at.bucket)
                .key(&at.key)
                .upload_id(id);
            if let Some(m) = &marker {
                req = req.part_number_marker(m);
            }
            let page = req.send().await.map_err(|e| fault(&e))?;
            for p in page.parts() {
                if let (Some(number), Some(size)) = (p.part_number(), p.size()) {
                    all.push((number, p.e_tag().map(str::to_string), size));
                }
            }
            match page.next_part_number_marker() {
                Some(m) if page.is_truncated() == Some(true) => marker = Some(m.to_string()),
                _ => break,
            }
        }
        all.sort_by_key(|(n, _, _)| *n);
        let mut parts = Vec::new();
        for (i, (number, etag, size)) in all.into_iter().enumerate() {
            if i32::try_from(i + 1) != Ok(number) || usize::try_from(size) != Ok(PART) {
                break;
            }
            parts.push((
                CompletedPart::builder()
                    .part_number(number)
                    .set_e_tag(etag)
                    .build(),
                PART as u64,
            ));
        }
        Ok(parts)
    }

    /// [`parts`](Self::parts) of upload `id` after those `done` already on the service: `first`
    /// and the rest of `data` go on with the next number.
    async fn parts_from(
        &self,
        at: &At,
        id: &str,
        done: Vec<(CompletedPart, u64)>,
        first: Vec<u8>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<(CompletedPart, u64)>, RemoteError> {
        let next = i32::try_from(done.len() + 1).unwrap_or(i32::MAX);
        let mut all = done;
        all.extend(
            self.parts_numbered(at, id, next, first, data, cancelled)
                .await?,
        );
        Ok(all)
    }

    async fn parts(
        &self,
        at: &At,
        id: &str,
        first: Vec<u8>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<(CompletedPart, u64)>, RemoteError> {
        self.parts_numbered(at, id, 1, first, data, cancelled).await
    }

    /// Sends `first` and the rest of `data` as parts of upload `id`, numbered from `number`.
    async fn parts_numbered(
        &self,
        at: &At,
        id: &str,
        mut number: i32,
        first: Vec<u8>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<(CompletedPart, u64)>, RemoteError> {
        let mut parts = Vec::new();
        let mut chunk = first;
        loop {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            let n = chunk.len() as u64;
            let part = self
                .client
                .upload_part()
                .bucket(&at.bucket)
                .key(&at.key)
                .upload_id(id)
                .part_number(number)
                .body(ByteStream::from(chunk))
                .customize()
                .config_override(moving(n, UP_FLOOR))
                .send()
                .await
                .map_err(|e| fault(&e))?;
            parts.push((
                CompletedPart::builder()
                    .part_number(number)
                    .set_e_tag(part.e_tag().map(str::to_string))
                    .build(),
                n,
            ));
            let mut next = vec![0u8; PART];
            let got = fill(data, &mut next)?;
            if got == 0 {
                return Ok(parts);
            }
            next.truncate(got);
            chunk = next;
            number += 1;
        }
    }
}

/// The bytes the parts `parts` hold.
fn sum(parts: &[(CompletedPart, u64)]) -> u64 {
    parts.iter().map(|(_, n)| *n).sum()
}

/// Up to this size an object is copied in one request (S3's limit, 5 GiB); above it, in parts.
static COPY_WHOLE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(5 << 30);
/// The size of a part of such a copy (at least the size over 10 000 parts, S3's most).
static COPY_PART: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(512 << 20);

/// Where a copy on the service goes in parts, and their size: for the tests, which cannot copy
/// 5 GiB. Hold never calls it.
#[doc(hidden)]
pub fn copy_in_parts_above(whole: u64, part: u64) {
    COPY_WHOLE.store(whole, std::sync::atomic::Ordering::Relaxed);
    COPY_PART.store(part, std::sync::atomic::Ordering::Relaxed);
}

/// Shift F5 (spec « Ce qui change selon le type »): a copy on the service, the object kept as
/// it is (its metadata, `mtime` with it), never over an object there (`If-None-Match`), and
/// only of the object read (`x-amz-copy-source-if-match`). An archived one (Glacier) is
/// refused by the service, with the spec's text ([`fault`]).
impl S3Session {
    /// Whether the service refuses a deletion on a wrong ETag (`If-Match`), asked once and
    /// kept, as [`Session::conditions`] does; not known is `false`.
    async fn if_match_known(&self, at: &At) -> bool {
        let known = *lock(&self.if_match);
        if let Some(k) = known {
            return k;
        }
        // (tried in the object's folder, where the rename writes)
        let folder = At {
            bucket: at.bucket.clone(),
            key: at
                .key
                .rsplit_once('/')
                .map_or("", |(dir, _)| dir)
                .to_string(),
        };
        match within(ASK_SECONDS, async { Ok(self.probe(&folder).await) }).await {
            Ok(Some(found)) => {
                *lock(&self.if_match) = Some(found);
                found
            }
            _ => false,
        }
    }

    async fn copy_to(
        &self,
        a: &At,
        b: &At,
        size: u64,
        etag: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        if cancelled() {
            return Err(RemoteError::Cancelled);
        }
        if size > COPY_WHOLE.load(std::sync::atomic::Ordering::Relaxed) {
            return self.multipart_copy(a, b, size, etag, cancelled).await;
        }
        self.client
            .copy_object()
            .bucket(&b.bucket)
            .key(&b.key)
            .copy_source(copy_source(a))
            .copy_source_if_match(etag)
            .if_none_match("*")
            .customize()
            .config_override(moving(size, COPY_FLOOR))
            .send()
            .await
            .map(|_| ())
            .map_err(|e| fault(&e))
    }

    /// A folder: each object of its prefix (its marker `photos/` too, empty or not), under the
    /// same name in `b`'s. What was copied before a refusal stays, as on the disk.
    async fn copy_folder(
        &self,
        a: &At,
        b: &At,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        let (from, to) = (prefix(&a.key), prefix(&b.key));
        let mut token: Option<String> = None;
        let mut any = false;
        loop {
            if cancelled() {
                return Err(RemoteError::Cancelled);
            }
            let page = self
                .client
                .list_objects_v2()
                .bucket(&a.bucket)
                .prefix(&from)
                .max_keys(PAGE)
                .set_continuation_token(token.take())
                .send()
                .await
                .map_err(|e| fault(&e))?;
            for o in page.contents() {
                let Some(key) = o.key() else { continue };
                any = true;
                let source = At {
                    bucket: a.bucket.clone(),
                    key: key.to_string(),
                };
                let copy = At {
                    bucket: b.bucket.clone(),
                    key: format!("{to}{}", &key[from.len()..]),
                };
                let size = u64::try_from(o.size().unwrap_or(0)).unwrap_or(0);
                self.copy_to(
                    &source,
                    &copy,
                    size,
                    o.e_tag().unwrap_or_default(),
                    cancelled,
                )
                .await?;
            }
            match page.next_continuation_token() {
                Some(next) if page.is_truncated() == Some(true) => token = Some(next.to_string()),
                _ => break,
            }
        }
        if any {
            Ok(())
        } else {
            Err(RemoteError::NotFound)
        }
    }

    /// An object over 5 GiB, copied in parts (`UploadPartCopy`), each of the object read; then
    /// joined, never over an object there. Cancelled or failed, the upload is abandoned.
    async fn multipart_copy(
        &self,
        a: &At,
        b: &At,
        size: u64,
        etag: &str,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), RemoteError> {
        // (what copy_object keeps by itself: the metadata and the type)
        let head = self
            .client
            .head_object()
            .bucket(&a.bucket)
            .key(&a.key)
            .if_match(etag)
            .send()
            .await
            .map_err(|e| fault(&e))?;
        let upload = self
            .client
            .create_multipart_upload()
            .bucket(&b.bucket)
            .key(&b.key)
            .set_metadata(head.metadata().cloned())
            .set_content_type(head.content_type().map(str::to_string))
            .send()
            .await
            .map_err(|e| fault(&e))?;
        let id = upload.upload_id().unwrap_or_default().to_string();
        let part = COPY_PART
            .load(std::sync::atomic::Ordering::Relaxed)
            .max(size.div_ceil(10_000))
            .max(1);
        let copied = async {
            let mut parts = Vec::new();
            let (mut first, mut number) = (0u64, 1);
            while first < size {
                if cancelled() {
                    return Err(RemoteError::Cancelled);
                }
                let last = (first + part).min(size) - 1;
                let done = self
                    .client
                    .upload_part_copy()
                    .bucket(&b.bucket)
                    .key(&b.key)
                    .upload_id(&id)
                    .part_number(number)
                    .copy_source(copy_source(a))
                    .copy_source_if_match(etag)
                    .copy_source_range(format!("bytes={first}-{last}"))
                    .customize()
                    .config_override(moving(last + 1 - first, COPY_FLOOR))
                    .send()
                    .await
                    .map_err(|e| fault(&e))?;
                parts.push(
                    CompletedPart::builder()
                        .part_number(number)
                        .set_e_tag(
                            done.copy_part_result()
                                .and_then(|r| r.e_tag())
                                .map(str::to_string),
                        )
                        .build(),
                );
                first = last + 1;
                number += 1;
            }
            Ok(parts)
        }
        .await;
        let joined = match copied {
            Ok(parts) => self
                .client
                .complete_multipart_upload()
                .bucket(&b.bucket)
                .key(&b.key)
                .upload_id(&id)
                .multipart_upload(
                    CompletedMultipartUpload::builder()
                        .set_parts(Some(parts))
                        .build(),
                )
                .if_none_match("*")
                .customize()
                .config_override(joining())
                .send()
                .await
                .map(|_| ())
                .map_err(|e| fault(&e)),
            Err(e) => Err(e),
        };
        if joined.is_err() {
            let _ = self
                .client
                .abort_multipart_upload()
                .bucket(&b.bucket)
                .key(&b.key)
                .upload_id(&id)
                .send()
                .await;
        }
        joined
    }
}

/// `x-amz-copy-source` of `at`: `bucket/key`, the key's characters encoded as a URL wants.
fn copy_source(at: &At) -> String {
    let mut out = format!("{}/", at.bucket);
    for b in at.key.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Fills `buf` from `data` as far as it goes; the bytes read.
fn fill(data: &mut dyn Read, buf: &mut [u8]) -> Result<usize, RemoteError> {
    let mut n = 0;
    while n < buf.len() {
        match data.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(RemoteError::Local(e.to_string())),
        }
    }
    Ok(n)
}

/// What the card says of a folder's own object that holds bytes, left with its folder
/// (design-ux, 2026-12-28): « photos/ contient aussi un objet S3 de 12 Ko : il est gardé, et le
/// dossier avec lui. »
fn kept_object(marker: &str, size: u64) -> String {
    let name = marker
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(marker);
    format!(
        "{name}/ contient aussi un objet S3 de {} : il est gardé, et le dossier avec lui.",
        hold_core::format::size_fr(size)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_without_keys_is_not_a_server_that_does_not_answer() {
        use aws_credential_types::provider::error::CredentialsError;
        use aws_sdk_s3::operation::list_buckets::ListBucketsError;
        use aws_smithy_runtime_api::client::orchestrator::HttpResponse;
        use aws_smithy_runtime_api::client::result::ConnectorError;
        let failed = |source: aws_smithy_runtime_api::box_error::BoxError| {
            SdkError::<ListBucketsError, HttpResponse>::dispatch_failure(ConnectorError::other(
                source, None,
            ))
        };
        // (the profile, the SSO token or credential_process: the SDK's words for each)
        let profile = failed(Box::new(CredentialsError::not_loaded(
            "no profile named absent",
        )));
        assert_eq!(fault(&profile), RemoteError::Other(ACCOUNT.into()));
        let process = failed(Box::new(CredentialsError::provider_error("exit status 1")));
        assert_eq!(fault(&process), RemoteError::Other(ACCOUNT.into()));
        // a network that does not answer stays lost
        let io = SdkError::<ListBucketsError, HttpResponse>::dispatch_failure(ConnectorError::io(
            Box::new(std::io::Error::from(std::io::ErrorKind::ConnectionRefused)),
        ));
        assert_eq!(fault(&io), RemoteError::Lost);
    }

    #[test]
    fn a_profile_without_keys_is_named_with_the_file_read() {
        assert_eq!(
            profile_gave_no_keys(
                "photos",
                Some(std::path::Path::new("/home/alice/.aws/config"))
            ),
            "Le profil photos n'a pas donné de clés : vérifiez-le dans /home/alice/.aws/config."
        );
    }

    /// A bucket refused is read again: a cut meanwhile is not « Accès refusé » (review b1).
    #[test]
    fn a_bucket_read_again_tells_a_key_a_cut_and_a_refusal_apart() {
        use aws_sdk_s3::operation::list_objects_v2::ListObjectsV2Error;
        use aws_smithy_runtime_api::http::{Response, StatusCode};
        use aws_smithy_types::body::SdkBody;
        use aws_smithy_types::error::ErrorMetadata;
        let answer = |code: &str| {
            SdkError::service_error(
                ListObjectsV2Error::generic(ErrorMetadata::builder().code(code).build()),
                Response::new(StatusCode::try_from(403).unwrap(), SdkBody::empty()),
            )
        };
        let denied = Refusal::AccessDenied {
            path: "/photos-famille".into(),
        };
        let at =
            |e: Option<&SdkError<ListObjectsV2Error, HttpResponse>>| denial(e, "photos-famille");
        assert_eq!(
            at(Some(&answer("SignatureDoesNotMatch"))),
            Refusal::SecretRefused
        );
        assert_eq!(at(Some(&answer("AccessDenied"))), denied);
        let cut = SdkError::timeout_error("délai dépassé");
        assert_eq!(at(Some(&cut)), Refusal::Unreachable);
        assert_eq!(at(None), denied);
    }

    /// A profile's key refused names the file it is in, else the config (review C1).
    #[test]
    fn a_profile_s_refused_key_names_the_file_it_is_in() {
        use std::path::Path;
        let config = Path::new("/home/alice/.aws/config");
        let credentials = Path::new("/home/alice/.aws/credentials");
        let said = |config_text: &str, credentials_text: &str| {
            profile_key_refusal(
                "photos",
                (Some(config), Some(config_text)),
                (Some(credentials), Some(credentials_text)),
            )
        };
        let refusal = |file: &Path, key_in_file| Refusal::ProfileKeyRefused {
            profile: "photos".into(),
            file: file.display().to_string(),
            key_in_file,
        };
        assert_eq!(
            said(
                "[profile photos]\nregion = eu-west-3\n",
                "[photos]\naws_access_key_id = AKIAEXEMPLE\n"
            ),
            refusal(credentials, true)
        );
        assert_eq!(
            said(
                "[profile photos]\naws_access_key_id = AKIAEXEMPLE\n",
                "[default]\n"
            ),
            refusal(config, true)
        );
        assert_eq!(
            said("[profile photos]\nsso_session = exemple\n", ""),
            refusal(config, false)
        );
    }

    #[test]
    fn a_part_of_8_mib_is_given_its_time_at_256_kbit_s() {
        let took = |b: aws_sdk_s3::config::Builder| {
            b.build()
                .timeout_config()
                .and_then(|t| t.operation_attempt_timeout())
        };
        assert_eq!(
            took(moving(8 * 1024 * 1024, UP_FLOOR)),
            Some(Duration::from_secs(ASK_SECONDS + 256))
        );
        assert_eq!(
            took(moving(0, UP_FLOOR)),
            Some(Duration::from_secs(ASK_SECONDS))
        );
    }

    #[test]
    fn joining_the_parts_is_given_minutes() {
        let join = joining().build();
        assert_eq!(
            join.timeout_config()
                .and_then(|t| t.operation_attempt_timeout()),
            Some(Duration::from_secs(JOIN_SECONDS))
        );
    }

    #[test]
    fn a_folder_s_own_object_is_named_with_its_size() {
        assert_eq!(
            kept_object("vacances/photos/", 12 * 1024),
            "photos/ contient aussi un objet S3 de 12,0\u{a0}Ko : il est gardé, et le dossier avec lui."
        );
    }

    #[test]
    fn a_path_is_a_bucket_and_a_key() {
        assert_eq!(at("/"), None);
        assert_eq!(
            at("/photos-famille"),
            Some(At {
                bucket: "photos-famille".into(),
                key: String::new()
            })
        );
        assert_eq!(
            at("/photos-famille/2026/Noël 01.jpg"),
            Some(At {
                bucket: "photos-famille".into(),
                key: "2026/Noël 01.jpg".into()
            })
        );
        assert_eq!(prefix(""), "");
        assert_eq!(prefix("2026"), "2026/");
        assert_eq!(prefix("2026/"), "2026/");
        assert_eq!(name_in("2026/a.jpg", "2026/"), "a.jpg");
        assert_eq!(name_in("2026/sous/", "2026/"), "sous");
    }

    #[test]
    fn a_copy_source_is_encoded_as_a_url() {
        let a = At {
            bucket: "b".into(),
            key: "2026/Noël 01.jpg".into(),
        };
        assert_eq!(copy_source(&a), "b/2026/No%C3%ABl%2001.jpg");
    }

    /// The service's answer for an object archived in Glacier, to a copy (Shift F5) and to a
    /// read: the spec's text, never the service's words.
    #[test]
    fn an_archived_object_is_refused_with_the_spec_s_text() {
        use aws_sdk_s3::operation::copy_object::CopyObjectError;
        use aws_sdk_s3::operation::get_object::GetObjectError;
        use aws_smithy_runtime_api::http::{Response, StatusCode};
        use aws_smithy_types::body::SdkBody;
        use aws_smithy_types::error::ErrorMetadata;
        let archived = || {
            ErrorMetadata::builder()
                .code("InvalidObjectState")
                .message("The operation is not valid for the object's storage class")
                .build()
        };
        let answer = || Response::new(StatusCode::try_from(403).unwrap(), SdkBody::empty());
        let text =
            "Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire.";
        let copy = SdkError::service_error(CopyObjectError::generic(archived()), answer());
        assert_eq!(fault(&copy), RemoteError::Denied(text.into()));
        assert_eq!(fault(&copy).message(), text);
        let read = SdkError::service_error(GetObjectError::generic(archived()), answer());
        assert_eq!(fault(&read).message(), text);
    }

    /// A 403 to HEAD comes without a body, so without a code: « Accès refusé. », never an
    /// empty text (review-qa, m2).
    #[test]
    fn a_head_refused_without_a_code_says_access_denied() {
        use aws_sdk_s3::operation::head_object::HeadObjectError;
        use aws_smithy_runtime_api::http::{Response, StatusCode};
        use aws_smithy_types::body::SdkBody;
        use aws_smithy_types::error::ErrorMetadata;
        let answer =
            |status| Response::new(StatusCode::try_from(status).unwrap(), SdkBody::empty());
        let bare = || HeadObjectError::generic(ErrorMetadata::builder().build());
        let head = SdkError::service_error(bare(), answer(403));
        assert_eq!(fault(&head), RemoteError::Denied("Accès refusé.".into()));
        assert_eq!(list_fault(&head), ListError::AccessDenied);
        // (another status without a code is not said as a refusal)
        let other = SdkError::service_error(bare(), answer(500));
        assert_eq!(fault(&other), RemoteError::Other(String::new()));
    }
}
