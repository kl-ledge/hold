// Copyright (c) 2026 kl-ledge. MIT License: see https://github.com/kl-ledge/berth/blob/main/LICENSE.
// From Berth apps/berth/src-tauri/src/startup.rs at fde6d58, adapted for Hold.

//! What to run as, given the build. Pure: no file, window or log access.

/// The application identifier to run under, from the configured one (`base`).
///
/// It keys the WebView2 data folder (`%LOCALAPPDATA%\<identifier>`). A debug build
/// adds `.dev`, so that a development build runs beside the installed Hold and never
/// shares its webview data.
pub fn identifier(base: &str, debug_build: bool) -> String {
    if debug_build {
        format!("{base}.dev")
    } else {
        base.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::identifier;

    #[test]
    fn debug_build_runs_under_its_own_identifier() {
        assert_eq!(identifier("dev.hold.app", true), "dev.hold.app.dev");
        assert_eq!(identifier("dev.hold.app", false), "dev.hold.app");
    }
}
