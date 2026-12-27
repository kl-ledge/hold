//! Ctrl Alt T (lot 6): the terminals this PC has, and opening one in a folder, without
//! administrator rights; and Windows' accent colour, for « Comme Berth » when Berth's accent
//! is Windows'.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use hold_core::settings::Terminal;
use hold_core::terminal::{Installed, Ssh, command, ssh_command};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::launch::{LaunchError, argument, launch_shown, system_dir};

/// The terminals and shells this PC has: Windows Terminal and PowerShell 7 on the `PATH`
/// (where Windows puts the apps' aliases, `%LOCALAPPDATA%\Microsoft\WindowsApps`) or, for
/// PowerShell 7, in its own folder; the user's WSL distributions in the registry, none
/// started. Reads the disk: call it off the window's thread.
pub fn installed() -> Installed {
    let dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map_or_else(Vec::new, |p| std::env::split_paths(&p).collect());
    let own_pwsh = std::env::var_os("ProgramFiles")
        .map(|p| PathBuf::from(p).join(r"PowerShell\7\pwsh.exe"))
        .is_some_and(|p| present(&p));
    Installed {
        wt: on_path(&dirs, "wt.exe"),
        pwsh: own_pwsh || on_path(&dirs, "pwsh.exe"),
        distros: crate::shares::distributions(),
    }
}

/// Whether `exe` is in one of `dirs`.
fn on_path(dirs: &[PathBuf], exe: &str) -> bool {
    dirs.iter().any(|d| present(&d.join(exe)))
}

/// Whether `path` is there. An app's alias is a link that cannot be followed: its own
/// entry is looked at.
fn present(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Opens `terminal` in the folder `dir`, as the Run box would (the default verb, never
/// `runas`), and waits until the shell has handed it over: call it on a worker thread. With
/// `ssh` (an SFTP pane), the terminal runs Windows' `ssh.exe` on that server, in its folder.
pub fn open(terminal: &Terminal, dir: &Path, ssh: Option<&Ssh>) -> Result<(), LaunchError> {
    let c = match ssh {
        Some(ssh) => ssh_command(terminal.host, ssh, dir),
        None => command(terminal, dir),
    };
    let program = match c.program {
        // (the console itself, whatever terminal Windows opens consoles in)
        "conhost.exe" => system_dir()
            .join("conhost.exe")
            .to_string_lossy()
            .into_owned(),
        other => other.to_string(),
    };
    let mut args = OsString::new();
    for (i, a) in c.args.iter().enumerate() {
        if i > 0 {
            args.push(" ");
        }
        args.push(argument(a));
    }
    // (no local folder for an SFTP pane: the user's own)
    let home = (dir.as_os_str().is_empty())
        .then(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .flatten();
    launch_shown(
        &program,
        &args,
        home.as_deref().unwrap_or(dir),
        SW_SHOWNORMAL,
    )
}

/// Where Windows keeps its accent's palette.
const ACCENT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";

/// Windows' accent colour as Berth takes it (`berth-shell::status::accent`, and
/// `berth-core::appearance::accent::resolve`): `AccentPalette`'s slot 4 (`AccentDark1`)
/// for the light theme and slot 1 (`AccentLight2`) for the dark one, as `#rrggbb`. `None`
/// when the value is missing or not 32 bytes. Reads the registry: off the window's thread.
pub fn windows_accent() -> Option<(String, String)> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::core::PCWSTR;
    let (key, value) = (
        crate::wide::wide(ACCENT_KEY),
        crate::wide::wide("AccentPalette"),
    );
    let mut data = [0u8; 32];
    let mut size = data.len() as u32;
    // SAFETY: `key` and `value` are NUL-terminated UTF-16 that outlive the call; `data` is
    // writable for `size` bytes, which `size` says.
    // https://learn.microsoft.com/windows/win32/api/winreg/nf-winreg-reggetvaluew
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    palette_accent(&data[..(size as usize).min(data.len())])
}

/// The light and dark accents of an `AccentPalette` value: eight colours of four bytes,
/// red, green, blue and alpha; `None` unless it is 32 bytes.
fn palette_accent(bytes: &[u8]) -> Option<(String, String)> {
    if bytes.len() != 32 {
        return None;
    }
    let hex = |slot: usize| {
        let c = &bytes[slot * 4..slot * 4 + 3];
        format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
    };
    Some((hex(4), hex(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_gives_berth_s_two_slots() {
        let bytes: Vec<u8> = (0..8u8)
            .flat_map(|i| [i, 0x10 + i, 0xa0 + i, 0xff])
            .collect();
        assert_eq!(
            palette_accent(&bytes),
            Some(("#0414a4".into(), "#0111a1".into()))
        );
        assert_eq!(palette_accent(&bytes[..31]), None);
    }

    #[test]
    fn a_program_is_found_on_the_path() {
        let dir = std::env::temp_dir().join(format!("hold-path-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("wt.exe"), b"").unwrap();
        assert!(on_path(
            &[PathBuf::from(r"C:\nowhere"), dir.clone()],
            "wt.exe"
        ));
        assert!(!on_path(std::slice::from_ref(&dir), "pwsh.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// This PC: the console's shells are always there.
    #[test]
    fn this_pc_s_terminals_are_found() {
        let pc = installed();
        assert_eq!(pc.default_terminal().distro, None);
    }
}
