//! « Tester » of a bastion, without Hold's window: a name of `~/.ssh/config`, or an address,
//! signed in to as Hold does with « Agent SSH », through its `ProxyCommand` if it has one, then
//! left. For the acceptance on Windows. It asks nothing and writes nothing: a key never met is
//! said, not trusted.
//!
//! ```text
//! cargo run -p hold-remote --example bastion_check -- <hôte ou nom>
//! ```
//!
//! Exits 0 when the bastion lets in, 1 with its refusal, 2 without a host.

use std::process::ExitCode;
use std::time::Instant;

use hold_core::remote::Hop;
use hold_core::remote::connection::SftpAuth;
use hold_engine::remote::{HopAccess, RemoteSource};
use hold_remote::sftp::Sftp;

fn main() -> ExitCode {
    let Some(host) = std::env::args().nth(1) else {
        eprintln!("usage: bastion_check <host>");
        return ExitCode::from(2);
    };
    let hop = Hop {
        id: None,
        name: host.clone(),
        host,
        port: 22,
        user: String::new(),
        auth: SftpAuth::Agent,
        key: String::new(),
        remember: false,
    };
    let access = HopAccess {
        hop: &hop,
        secret: None,
        trust: None,
    };
    let since = Instant::now();
    match Sftp.reach(&access, &mut |step| println!("{step}")) {
        Ok(()) => {
            println!("ok, {} ms", since.elapsed().as_millis());
            ExitCode::SUCCESS
        }
        Err(refusal) => {
            println!("{refusal:?}");
            ExitCode::FAILURE
        }
    }
}
