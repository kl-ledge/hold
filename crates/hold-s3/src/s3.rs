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

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

use aws_sdk_s3::Client;
use aws_sdk_s3::config::{Credentials, Region};
use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::primitives::ByteStream;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use hold_core::entry::{Entry, EntryKind, attrs};
use hold_core::listing::ListError;
use hold_core::ops::Stamp;
use hold_core::remote::connection::{S3Access, S3Service};
use hold_core::remote::session::CONNECT_SECONDS;
use hold_core::remote::{Connection, ConnectionSettings, Health, Refusal, Secret};
use hold_engine::remote::{RemoteError, RemoteSource, Session};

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
        connection: &Connection,
        secret: Option<&Secret>,
        // (a certificate trusted is the connection's `trustedCert`, not a key to add)
        _trust: Option<&str>,
        on_step: &mut dyn FnMut(&str),
    ) -> Result<Arc<dyn Session>, Refusal> {
        let params = Params::of(connection, secret)?;
        on_step(steps::CONNECTING);
        let (http, check) = crate::https::client(connection.trusted_cert.as_deref())
            .map_err(|why| Refusal::Refused { why })?;
        let client = hold_remote::runtime().block_on(params.client(http));
        on_step(steps::READING);
        let session = S3Session {
            client,
            bucket: params.bucket.clone(),
            listable: std::sync::atomic::AtomicBool::new(true),
        };
        match hold_remote::runtime().block_on(within(CONNECT_SECONDS, session.prove())) {
            Ok(()) => Ok(Arc::new(session)),
            // the certificate refused says why, whatever the request made of it
            Err(refusal) => Err(match check.refused() {
                Some(bad) => Refusal::Certificate(Box::new(bad)),
                None => refusal,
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
    /// its `credential_process`), each request signed with it.
    async fn client(&self, http: aws_smithy_runtime_api::client::http::SharedHttpClient) -> Client {
        let mut loader =
            aws_config::defaults(aws_config::BehaviorVersion::latest()).http_client(http);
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
    bucket: Option<String>,
    /// The account may list its buckets (`ListBuckets` was not refused).
    listable: std::sync::atomic::AtomicBool,
}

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
fn fault<E: ProvideErrorMetadata, R>(e: &SdkError<E, R>) -> RemoteError
where
    R: std::fmt::Debug,
{
    match e {
        SdkError::TimeoutError(_) | SdkError::DispatchFailure(_) => RemoteError::Lost,
        SdkError::ServiceError(s) => {
            let code = s.err().code().unwrap_or_default();
            let message = s.err().message().unwrap_or(code).to_string();
            match code {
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

/// An object archived in Glacier (spec, « Ce qui change selon le type »).
const ARCHIVED: &str =
    "Ce fichier est archivé : il faut le restaurer dans la console S3 avant de le lire.";
/// The root of an account that may not list its buckets (spec, « S3 : buckets… »).
pub const BUCKETS_REFUSED: &str =
    "Ce compte ne peut pas lister les buckets : indiquez le bucket dans la connexion.";

fn list_fault<E: ProvideErrorMetadata, R: std::fmt::Debug>(e: &SdkError<E, R>) -> ListError {
    match fault(e) {
        RemoteError::NotFound => ListError::NotFound,
        RemoteError::Denied(_) => ListError::AccessDenied,
        _ => ListError::ServerSilent,
    }
}

impl S3Session {
    /// The one request that proves the account at connection.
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
            Some(bucket) => self
                .client
                .head_bucket()
                .bucket(bucket)
                .send()
                .await
                .map(|_| ())
                .map_err(|e| refused(fault(&e))),
            None => match self.client.list_buckets().send().await {
                Ok(_) => Ok(()),
                Err(e) => match fault(&e) {
                    // (an account that may not list its buckets still opens: the root says so)
                    RemoteError::Denied(_) => {
                        self.listable
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                        Ok(())
                    }
                    other => Err(refused(other)),
                },
            },
        }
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

    async fn put(&self, at: &At, body: Vec<u8>, new: bool) -> Result<(), RemoteError> {
        let mut req = self
            .client
            .put_object()
            .bucket(&at.bucket)
            .key(&at.key)
            .body(ByteStream::from(body));
        if new {
            req = req.if_none_match("*");
        }
        match req.send().await {
            Ok(_) => Ok(()),
            Err(e) => Err(match fault(&e) {
                RemoteError::Changed if new => RemoteError::Exists,
                other => other,
            }),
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

/// What `HeadObject` says.
#[derive(Debug, Clone)]
struct Head {
    size: u64,
    modified_ms: i64,
    etag: String,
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
        Health::Open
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
            }
            let mut body = req.send().await.map_err(|e| fault(&e))?.body;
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
                self.put(&at, first, true).await?;
                return Ok(n as u64);
            }
            if self.head(&at).await?.is_some() {
                return Err(RemoteError::Exists);
            }
            self.multipart(&at, first, data, cancelled).await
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
            self.client
                .copy_object()
                .bucket(&b.bucket)
                .key(&b.key)
                .copy_source(copy_source(&a))
                .copy_source_if_match(&head.etag)
                .send()
                .await
                .map_err(|e| fault(&e))?;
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

    fn refuses_taken_names(&self) -> bool {
        // (the rename checks the name, then copies: never over an object seen there)
        true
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
            if out.contents().is_empty() {
                return Ok(());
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
            self.put(&marker, Vec::new(), true).await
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
        let joined = self
            .client
            .complete_multipart_upload()
            .bucket(&at.bucket)
            .key(&at.key)
            .upload_id(&id)
            .multipart_upload(done)
            .if_none_match("*")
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
                Err(match fault(&e) {
                    RemoteError::Changed => RemoteError::Exists,
                    other => other,
                })
            }
        }
    }

    async fn parts(
        &self,
        at: &At,
        id: &str,
        first: Vec<u8>,
        data: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<(CompletedPart, u64)>, RemoteError> {
        let mut parts = Vec::new();
        let mut chunk = first;
        let mut number = 1;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
