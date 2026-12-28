//! `hold-s3.exe`: Hold's S3 component, started by hold.exe, never by the person. It answers on
//! stdout the requests read on stdin (`hold_remote::companion::wire`) and ends when hold.exe
//! closes the pipe; what goes wrong is said on stderr, which hold.exe does not keep.

use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let source = Arc::new(hold_s3::s3::S3);
    match hold_remote::companion::serve(source, std::io::stdin(), std::io::stdout()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hold-s3: {e}");
            ExitCode::FAILURE
        }
    }
}
