//! `hold-mcp.exe [--distro <name>] [--dev]`: see the library. Stdout carries MCP only; what
//! goes wrong is said on stderr.

use std::process::ExitCode;
use std::sync::Arc;

use hold_mcp::link::{ClientName, Link, hold_beside, to_hold};
use hold_mcp::paths::caller;
use hold_mcp::tools::Server;
use rmcp::ServiceExt;
use rmcp::transport::stdio;

const USAGE: &str = "usage: hold-mcp [--distro <name of the WSL distribution>] [--dev]";

/// As the app's (`apps/hold/src-tauri/src/startup.rs`): a debug build has its own.
const HOLD: &str = "dev.hold.app";
const HOLD_DEV: &str = "dev.hold.app.dev";

#[derive(Default)]
struct Options {
    distro: Option<String>,
    dev: bool,
    #[cfg(debug_assertions)]
    fake: bool,
}

fn options(mut args: impl Iterator<Item = String>) -> Option<Options> {
    let mut options = Options::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--distro" => options.distro = Some(args.next()?),
            "--dev" => options.dev = true,
            #[cfg(debug_assertions)]
            "--fake" => options.fake = true,
            _ => return None,
        }
    }
    Some(options)
}

fn link(options: &Options, client: &ClientName) -> Arc<dyn Link> {
    #[cfg(debug_assertions)]
    if options.fake {
        return Arc::new(hold_mcp::link::Fake);
    }
    let identifier = if options.dev { HOLD_DEV } else { HOLD };
    let program = hold_beside(options.dev);
    Arc::new(to_hold(identifier, program, client.clone()))
}

fn main() -> ExitCode {
    let Some(options) = options(std::env::args().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let caller = caller(options.distro.as_deref(), &cwd.to_string_lossy());
    let client = ClientName::default();
    let server = Server::new(caller, link(&options, &client), client);

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => return failed(&e.to_string()),
    };
    let served = runtime.block_on(async {
        let running = server.serve(stdio()).await.map_err(|e| e.to_string())?;
        running.waiting().await.map_err(|e| e.to_string())
    });
    // (not waited for: a call may still be waiting for Hold)
    runtime.shutdown_background();
    match served {
        Ok(_) => ExitCode::SUCCESS,
        Err(why) => failed(&why),
    }
}

fn failed(why: &str) -> ExitCode {
    eprintln!("hold-mcp: {why}");
    ExitCode::FAILURE
}
