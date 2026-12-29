//! An SSH server in the test's process (`russh::server`), on `127.0.0.1`: what a server, or a
//! bastion, does in a test is set by its [`Setup`], and what it saw is read back.
//!
//! It serves a session channel with an SFTP subsystem (enough for `realpath(".")` and an empty
//! folder), and `direct-tcpip` channels from its table of names. Its keys are made at the
//! test's run, never written in the repository.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::{HashAlg, PrivateKey, PublicKey};
use russh::server::{self, Auth, ChannelOpenHandle, Msg, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, ChannelOpenFailure, MethodKind, MethodSet};
use russh_sftp::protocol::{File, Handle, Name, SftpHandle, SftpString, Status, StatusCode};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinHandle};

/// The folder whose opening is never answered.
pub const STUCK: &str = "/muet";

/// How long [`Sshd::wait_until_closed`] waits before the test fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// The servers' runtime, apart from the one of the code under test.
pub fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("test-sshd")
            .enable_all()
            .build()
            .unwrap()
    })
}

/// A new Ed25519 key.
pub fn new_key() -> PrivateKey {
    // (a test key: std's per-process random keys are random enough, and need no dependency)
    let mut seed = [0; 32];
    for (at, part) in seed.chunks_mut(8).enumerate() {
        part.copy_from_slice(&RandomState::new().hash_one(at).to_le_bytes());
    }
    PrivateKey::from(Ed25519Keypair::from_seed(&seed))
}

/// What a `direct-tcpip` request for a `name:port` gets. A name not in the table gets
/// `ConnectFailed`.
#[derive(Debug, Clone, Copy)]
pub enum Forward {
    /// The channel opened, relayed to this address (`ConnectFailed` when nothing takes it).
    To(SocketAddr),
    /// Refused: `AdministrativelyProhibited`.
    Forbidden,
    /// Refused: `ConnectFailed`.
    Failed,
    /// The channel opened, and nothing ever said in it.
    Silent,
    /// Never answered, neither opened nor refused.
    Unanswered,
}

/// How a server behaves; may be changed while it runs ([`Sshd::set`]).
#[derive(Debug, Clone)]
pub struct Setup {
    /// The host key shown (to the connections accepted from then on).
    pub host_key: PrivateKey,
    /// The password accepted, whoever the user.
    pub password: Option<String>,
    /// The public key accepted, whoever the user.
    pub key: Option<PublicKey>,
    /// The ways announced; a way not announced is refused.
    pub methods: Vec<MethodKind>,
    /// The `direct-tcpip` table, `name:port` to what it gets.
    pub forwards: HashMap<String, Forward>,
}

impl Default for Setup {
    /// A host key of its own, passwords and keys announced, none accepted, no forwarding.
    fn default() -> Self {
        Self {
            host_key: new_key(),
            password: None,
            key: None,
            methods: vec![MethodKind::PublicKey, MethodKind::Password],
            forwards: HashMap::new(),
        }
    }
}

impl Setup {
    /// The default, taking `password`.
    pub fn with_password(password: &str) -> Self {
        Self {
            password: Some(password.into()),
            ..Self::default()
        }
    }
}

/// What a server saw, and the connections it holds.
#[derive(Default)]
struct State {
    setup: Mutex<Setup>,
    /// TCP connections accepted since the start, restarts included.
    connections: AtomicUsize,
    /// TCP connections whose SSH session has not ended.
    open: watch::Sender<usize>,
    passwords: Mutex<Vec<String>>,
    /// The `name:port` of every `direct-tcpip` request, whatever it got.
    asked: Mutex<Vec<String>>,
    /// Who each of these requests said it comes from, `address:port`.
    origins: Mutex<Vec<String>>,
    /// The requests left unanswered (dropped, one would be refused).
    unanswered: Mutex<Vec<ChannelOpenHandle>>,
    /// The folders opened by SFTP.
    listed: Mutex<Vec<String>>,
    /// The sockets of the open connections, to cut them.
    sockets: Mutex<HashMap<u64, std::net::TcpStream>>,
    next: AtomicU64,
    /// The relays of the `direct-tcpip` channels, to cut them.
    relays: Mutex<Vec<AbortHandle>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A running server; stopped when dropped.
pub struct Sshd {
    address: SocketAddr,
    state: Arc<State>,
    /// The task that accepts, holding the listener; `None` while stopped.
    accepting: Option<JoinHandle<()>>,
}

impl Sshd {
    /// Starts a server on a port the system chooses. Its port is forgotten from the tests'
    /// `known_hosts`, where an earlier server may have left a key for it.
    pub fn start(setup: Setup) -> Self {
        let (path, _lock) = super::known_hosts();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        forget(&path, address.port());
        let state = Arc::new(State {
            setup: Mutex::new(setup),
            ..State::default()
        });
        let accepting = Some(serve(listener, state.clone()));
        Self {
            address,
            state,
            accepting,
        }
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// The host key as Hold writes it: `ED25519 SHA256:…`.
    pub fn key_text(&self) -> String {
        key_text(&lock(&self.state.setup).host_key)
    }

    /// How the server behaves now.
    pub fn setup(&self) -> Setup {
        lock(&self.state.setup).clone()
    }

    /// Changes how the server behaves from now on.
    pub fn set(&self, change: impl FnOnce(&mut Setup)) {
        change(&mut lock(&self.state.setup));
    }

    /// The TCP connections accepted since the start.
    pub fn connections(&self) -> usize {
        self.state.connections.load(Ordering::SeqCst)
    }

    /// Every password received, accepted or not.
    pub fn passwords(&self) -> Vec<String> {
        lock(&self.state.passwords).clone()
    }

    /// The `name:port` of every `direct-tcpip` request received.
    pub fn asked(&self) -> Vec<String> {
        lock(&self.state.asked).clone()
    }

    /// Who each of these requests said it comes from, `address:port`.
    pub fn origins(&self) -> Vec<String> {
        lock(&self.state.origins).clone()
    }

    /// The folders opened by SFTP; [`STUCK`] is never answered.
    pub fn listed(&self) -> Vec<String> {
        lock(&self.state.listed).clone()
    }

    /// Waits until no connection is open; fails the test past [`PATIENCE`].
    pub fn wait_until_closed(&self) {
        assert!(self.closed_in_time(), "a connection is still open");
    }

    /// Whether no connection is open, within [`PATIENCE`].
    fn closed_in_time(&self) -> bool {
        let mut open = self.state.open.subscribe();
        runtime().block_on(async {
            let closed = tokio::time::timeout(PATIENCE, open.wait_for(|n| *n == 0)).await;
            closed.is_ok()
        })
    }

    /// Stops listening and cuts every connection: the port refuses from here on.
    pub fn stop(&mut self) {
        let Some(accepting) = self.accepting.take() else {
            return;
        };
        accepting.abort();
        // (once it has ended, the listener is closed and no connection is added)
        let _ = runtime().block_on(accepting);
        for socket in lock(&self.state.sockets).values() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
        for relay in lock(&self.state.relays).drain(..) {
            relay.abort();
        }
    }

    /// Listens again on the same port, after [`Sshd::stop`]. Windows refuses the port while a
    /// connection accepted on it still closes: they end first, then it is asked for again for up
    /// to [`PATIENCE`].
    pub fn restart(&mut self) {
        assert!(self.accepting.is_none(), "still running");
        self.closed_in_time();
        let since = Instant::now();
        let listener = loop {
            match std::net::TcpListener::bind(self.address) {
                Ok(listener) => break listener,
                Err(e) if since.elapsed() >= PATIENCE => panic!("the port is still taken: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        self.accepting = Some(serve(listener, self.state.clone()));
    }
}

impl Drop for Sshd {
    fn drop(&mut self) {
        self.stop();
    }
}

/// `ED25519 SHA256:…` for one of these keys.
pub fn key_text(key: &PrivateKey) -> String {
    format!("ED25519 {}", key.public_key().fingerprint(HashAlg::Sha256))
}

/// Writes `key` as a key file of the tests' home, encrypted with `passphrase` if any; its path.
pub fn key_file(name: &str, key: &PrivateKey, passphrase: Option<&str>) -> String {
    let mut text = Vec::new();
    match passphrase {
        Some(phrase) => {
            russh::keys::encode_pkcs8_pem_encrypted(key, phrase.as_bytes(), 16, &mut text)
        }
        None => russh::keys::encode_pkcs8_pem(key, &mut text),
    }
    .unwrap();
    let path = super::home().join(".ssh").join(name);
    std::fs::write(&path, text).unwrap();
    path.display().to_string()
}

/// `known_hosts` at `path` without its lines for `port`.
fn forget(path: &std::path::Path, port: u16) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let host = format!("[127.0.0.1]:{port} ");
    let kept: String = text
        .split_inclusive('\n')
        .filter(|l| !l.starts_with(&host))
        .collect();
    if kept != text {
        std::fs::write(path, kept).unwrap();
    }
}

/// The task that accepts on `listener`.
fn serve(listener: std::net::TcpListener, state: Arc<State>) -> JoinHandle<()> {
    listener.set_nonblocking(true).unwrap();
    let _entered = runtime().enter();
    let listener = TcpListener::from_std(listener).unwrap();
    runtime().spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                continue;
            };
            // (nothing awaited from here to the next accept: an abort leaves no connection
            // half noted)
            connection(stream, state.clone());
        }
    })
}

/// One accepted connection, on its own task.
fn connection(stream: TcpStream, state: Arc<State>) {
    let _ = stream.set_nodelay(true);
    let stream = stream.into_std().unwrap();
    let id = state.next.fetch_add(1, Ordering::SeqCst);
    lock(&state.sockets).insert(id, stream.try_clone().unwrap());
    let stream = TcpStream::from_std(stream).unwrap();
    state.connections.fetch_add(1, Ordering::SeqCst);
    state.open.send_modify(|n| *n += 1);
    let setup = lock(&state.setup).clone();
    let mut config = server::Config::default();
    config.keys = vec![setup.host_key];
    config.methods = MethodSet::from(setup.methods.as_slice());
    config.auth_rejection_time = Duration::ZERO;
    config.auth_rejection_time_initial = Some(Duration::ZERO);
    config.inactivity_timeout = None;
    let config = Arc::new(config);
    let handler = Connection {
        state: state.clone(),
        channels: HashMap::new(),
    };
    tokio::spawn(async move {
        if let Ok(session) = server::run_stream(config, stream, handler).await {
            let _ = session.await;
        }
        lock(&state.sockets).remove(&id);
        state.open.send_modify(|n| *n -= 1);
    });
}

/// The server's side of one connection.
struct Connection {
    state: Arc<State>,
    /// The session channels not yet given to a subsystem.
    channels: HashMap<ChannelId, Channel<Msg>>,
}

impl Connection {
    fn announced(&self, method: MethodKind) -> bool {
        lock(&self.state.setup).methods.contains(&method)
    }
}

fn answer(accepted: bool) -> Auth {
    if accepted {
        Auth::Accept
    } else {
        Auth::reject()
    }
}

impl server::Handler for Connection {
    type Error = russh::Error;

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        lock(&self.state.passwords).push(password.to_string());
        let right = lock(&self.state.setup).password.as_deref() == Some(password);
        Ok(answer(right && self.announced(MethodKind::Password)))
    }

    async fn auth_publickey(
        &mut self,
        _user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        let right = lock(&self.state.setup)
            .key
            .as_ref()
            .is_some_and(|k| k.key_data() == key.public_key.key_data());
        Ok(answer(right && self.announced(MethodKind::PublicKey)))
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match self.channels.remove(&id) {
            Some(channel) if name == "sftp" => {
                session.channel_success(id)?;
                russh_sftp::server::run(channel.into_stream(), Folder(self.state.clone())).await;
            }
            _ => session.channel_failure(id)?,
        }
        Ok(())
    }

    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<Msg>,
        host: &str,
        port: u32,
        originator: &str,
        originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let asked = format!("{host}:{port}");
        lock(&self.state.asked).push(asked.clone());
        lock(&self.state.origins).push(format!("{originator}:{originator_port}"));
        let forward = lock(&self.state.setup).forwards.get(&asked).copied();
        let relay = match forward {
            Some(Forward::Forbidden) => {
                reply
                    .reject(ChannelOpenFailure::AdministrativelyProhibited)
                    .await;
                return Ok(());
            }
            Some(Forward::Failed) | None => {
                reply.reject(ChannelOpenFailure::ConnectFailed).await;
                return Ok(());
            }
            Some(Forward::Unanswered) => {
                lock(&self.state.unanswered).push(reply);
                return Ok(());
            }
            Some(Forward::To(address)) => {
                let Ok(mut target) = TcpStream::connect(address).await else {
                    reply.reject(ChannelOpenFailure::ConnectFailed).await;
                    return Ok(());
                };
                let _ = target.set_nodelay(true);
                reply.accept().await;
                tokio::spawn(async move {
                    let mut channel = channel.into_stream();
                    let _ = tokio::io::copy_bidirectional(&mut channel, &mut target).await;
                })
            }
            Some(Forward::Silent) => {
                reply.accept().await;
                tokio::spawn(async move {
                    let mut channel = channel.into_stream();
                    let _ = tokio::io::copy(&mut channel, &mut tokio::io::sink()).await;
                })
            }
        };
        lock(&self.state.relays).push(relay.abort_handle());
        Ok(())
    }
}

/// The SFTP subsystem: every folder is empty, and `.` is `/home/alice`.
struct Folder(Arc<State>);

fn done(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".into(),
        language_tag: "en-US".into(),
    }
}

impl russh_sftp::server::Handler for Folder {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, Self::Error> {
        let path = match path.to_string().as_str() {
            "." => "/home/alice".to_string(),
            other => other.to_string(),
        };
        Ok(Name {
            id,
            files: vec![File::dummy(path)],
        })
    }

    async fn opendir(&mut self, id: u32, path: SftpString) -> Result<Handle, Self::Error> {
        let path = path.to_string();
        lock(&self.0.listed).push(path.clone());
        if path == STUCK {
            std::future::pending::<()>().await;
        }
        Ok(Handle {
            id,
            handle: path.into(),
        })
    }

    async fn readdir(&mut self, _id: u32, _handle: SftpHandle) -> Result<Name, Self::Error> {
        Err(StatusCode::Eof)
    }

    async fn close(&mut self, id: u32, _handle: SftpHandle) -> Result<Status, Self::Error> {
        Ok(done(id))
    }
}
