//! `hold-s3` behind a company's proxy: the program itself, started with `HTTPS_PROXY` and
//! `NO_PROXY` as Windows gives them to it, and a proxy of the test's own. Nothing leaves the PC:
//! the service's name does not exist, and the proxy refuses every tunnel once it has noted it.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use hold_core::remote::connection::{S3Access, S3Service};
use hold_core::remote::{Connection, ConnectionId, ConnectionSettings, RemoteKind, Secret};
use hold_engine::remote::{Access, RemoteSource};
use hold_remote::companion::Companion;

/// A proxy that notes the first line of each request, then refuses it; its address.
fn proxy() -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (tx, asked) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
            let first = lines.next().unwrap_or_default();
            // (the rest of the head, so that closing does not cut the answer)
            lines.take_while(|l| !l.is_empty()).for_each(drop);
            let _ = (&stream).write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n");
            if tx.send(first).is_err() {
                return;
            }
        }
    });
    (at, asked)
}

/// Opens a connection to `endpoint` with a `hold-s3` whose environment has these proxies.
fn connect(endpoint: &str, https_proxy: &str, no_proxy: &str) {
    let (https_proxy, no_proxy) = (https_proxy.to_string(), no_proxy.to_string());
    let companion = Companion::started_by(move || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hold-s3"));
        for name in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "NO_PROXY"] {
            command.env_remove(name).env_remove(name.to_lowercase());
        }
        let mut child = command
            .env("HTTPS_PROXY", &https_proxy)
            .env("NO_PROXY", &no_proxy)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (out, stdin) = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        Ok((Box::new(out), Box::new(stdin), Some(child)))
    });
    let mut c = Connection::new(ConnectionId::Typed(1), "s3", RemoteKind::S3);
    c.settings = ConnectionSettings::S3 {
        service: S3Service::Compatible,
        endpoint: endpoint.into(),
        region: "us-east-1".into(),
        path_style: true,
        bucket: "photos".into(),
        access: S3Access::Keys,
        profile: String::new(),
        access_key_id: "exemple".into(),
    };
    let opened = companion.connect(
        &Access::direct(&c, Some(&Secret::new("exemple")), None),
        &mut |_| {},
    );
    assert!(opened.is_err(), "no such service");
}

#[test]
fn a_service_is_reached_through_the_proxy_of_the_environment() {
    let (at, asked) = proxy();
    connect("https://s3.exemple.invalid", &at, "");
    assert_eq!(
        asked.recv_timeout(Duration::from_secs(1)).as_deref(),
        Ok("CONNECT s3.exemple.invalid:443 HTTP/1.1")
    );
}

#[test]
fn a_service_no_proxy_names_is_reached_directly() {
    let (at, asked) = proxy();
    connect(
        "https://s3.exemple.invalid",
        &at,
        "localhost,.exemple.invalid",
    );
    assert!(asked.try_recv().is_err());
}

/// The PC itself is never asked of the proxy, even where `NO_PROXY` forgets it.
#[test]
fn the_pc_itself_is_reached_directly() {
    let (at, asked) = proxy();
    connect("https://127.0.0.1:1", &at, "");
    assert!(asked.try_recv().is_err());
}
