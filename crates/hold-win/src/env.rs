//! Environment variables in a typed path (`%APPDATA%`), for the Ctrl L field.

use hold_core::state::ExpandVars;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::PCWSTR;

use crate::wide::{from_wide, wide};

/// `text` with every `%NAME%` of a variable that exists replaced by its value, as Windows
/// expands it; an unknown `%NAME%` stays as it is.
pub fn expand(text: &str) -> String {
    let source = wide(text);
    let mut buf = vec![0u16; text.len() + 64];
    loop {
        // SAFETY: `source` is NUL-terminated UTF-16 that outlives the call; the slice tells
        // the call how much it may write.
        // https://learn.microsoft.com/windows/win32/api/processenv/nf-processenv-expandenvironmentstringsw
        let needed =
            unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buf)) } as usize;
        if needed == 0 {
            return text.to_string();
        }
        if needed <= buf.len() {
            return from_wide(&buf[..needed]);
        }
        buf.resize(needed, 0);
    }
}

/// Windows' expansion of the variables of a typed path, for the state ([`hold_core::state::Env`]).
pub struct WindowsVars;

impl ExpandVars for WindowsVars {
    fn expand(&self, text: &str) -> String {
        expand(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_variables_are_expanded_and_unknown_ones_kept() {
        let root = std::env::var("SystemRoot").expect("SystemRoot");
        assert_eq!(
            expand(r"%SystemRoot%\System32"),
            format!(r"{root}\System32")
        );
        assert_eq!(expand(r"%systemroot%"), root, "names without case");
        assert_eq!(expand("%HOLD_NO_SUCH_VARIABLE%"), "%HOLD_NO_SUCH_VARIABLE%");
        assert_eq!(expand(r"D:\Projets"), r"D:\Projets");
        let appdata = std::env::var("APPDATA").expect("APPDATA");
        assert_eq!(expand("%APPDATA%"), appdata);
        let long = format!("{}%SystemRoot%", "x".repeat(4000));
        assert_eq!(expand(&long), format!("{}{root}", "x".repeat(4000)));
    }

    #[test]
    fn the_state_gets_windows_expansion() {
        let appdata = std::env::var("APPDATA").expect("APPDATA");
        assert_eq!(
            WindowsVars.expand(r"%APPDATA%\Hold"),
            format!(r"{appdata}\Hold")
        );
    }
}
