//! Launching a program from the command line, as Windows' Run box does: the default verb,
//! never `runas`, in the folder of the pane.

use std::path::Path;

use hold_core::command::has_scheme;
use windows::Win32::Foundation::GetLastError;
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_SHOWNORMAL};
use windows::core::PCWSTR;

use crate::open::{system_message, with_com};
use crate::wide::wide;

/// Why a program did not launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchError {
    /// The `GetLastError` code.
    pub code: u32,
    /// Windows' message for it, in the system's language; `erreur <code>` when it has none.
    pub message: String,
}

/// Launches `program` with `args`, its working folder `dir`, without administrator rights
/// (the default verb), and waits until the shell has handed it over: call it on a worker
/// thread, never on the window's. A document opens with its program. Windows' own error
/// dialogs are not shown: a failure comes back with Windows' message, for the alert line.
pub fn launch(program: &str, args: &str, dir: &Path) -> Result<(), LaunchError> {
    launch_shown(program, args, dir, SW_SHOWNORMAL)
}

fn launch_shown(
    program: &str,
    args: &str,
    dir: &Path,
    show: SHOW_WINDOW_CMD,
) -> Result<(), LaunchError> {
    with_com(|| {
        let file = wide(program);
        let params = (!args.is_empty()).then(|| wide(args));
        let folder = wide(dir);
        let info = &mut SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            // a null verb is the default one: never `runas`
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: params
                .as_ref()
                .map_or(PCWSTR::null(), |p| PCWSTR(p.as_ptr())),
            lpDirectory: PCWSTR(folder.as_ptr()),
            nShow: show.0,
            ..Default::default()
        };
        // SAFETY: `info` is a live SHELLEXECUTEINFOW of the size it says; its strings are
        // NUL-terminated UTF-16 that outlive the call; a null verb is the default verb.
        // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-shellexecuteexw
        let launched = unsafe { ShellExecuteExW(info) };
        // SAFETY: the last error of the call just above, read before anything else can set it.
        // https://learn.microsoft.com/windows/win32/api/errhandlingapi/nf-errhandlingapi-getlasterror
        let code = unsafe { GetLastError() }.0;
        launched.map_err(|e| {
            let code = if code == 0 {
                e.code().0 as u32 & 0xFFFF
            } else {
                code
            };
            let message = system_message(code);
            LaunchError {
                code,
                message: if message.is_empty() {
                    format!("erreur {code}")
                } else {
                    message
                },
            }
        })
    })
}

/// The program to hand the shell, as typed in `dir`: a relative path with a folder in it
/// (`outils\x.exe`, `.\build.bat`) and a name that is a file of `dir` (`rapport.pdf`) are
/// taken from `dir`; anything else is left to the shell, which looks in App Paths and the
/// `PATH` (`notepad`), and so is a URL (`https://…`, see [`has_scheme`]).
pub fn program_in(program: &str, dir: &Path) -> String {
    if has_scheme(program) {
        return program.to_string();
    }
    let typed = Path::new(program);
    let has_folder = program.contains(['\\', '/']);
    let in_dir = dir.join(program);
    if (typed.is_relative() && has_folder) || (!has_folder && in_dir.is_file()) {
        in_dir.to_string_lossy().into_owned()
    } else {
        program.to_string()
    }
}

/// Whether `path` is a folder (a link to one counts).
pub fn is_folder(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_program_runs_in_the_pane_s_folder() {
        let dir = temp("cwd");
        launch_shown("cmd.exe", "/d /c cd > ici.txt", &dir, SW_HIDE).unwrap();
        let file = dir.join("ici.txt");
        let end = Instant::now() + Duration::from_secs(20);
        let written = loop {
            if let Ok(text) = std::fs::read_to_string(&file)
                && !text.trim().is_empty()
            {
                break text;
            }
            assert!(Instant::now() < end, "cmd wrote its folder in time");
            std::thread::sleep(Duration::from_millis(50));
        };
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            written
                .trim()
                .eq_ignore_ascii_case(dir.to_string_lossy().trim_end_matches('\\')),
            "{written:?} is not {dir:?}"
        );
    }

    #[test]
    fn a_program_that_is_not_there_gives_windows_own_message() {
        let dir = std::env::temp_dir();
        let err = launch_shown(r"C:\definitely\not\here\x.exe", "", &dir, SW_HIDE).unwrap_err();
        assert!(err.code == 2 || err.code == 3, "{err:?}");
        assert!(!err.message.is_empty());
    }

    #[test]
    fn a_relative_program_is_taken_from_the_pane_s_folder() {
        let dir = temp("rel");
        std::fs::write(dir.join("rapport.txt"), b"x").unwrap();
        let in_dir = |p: &str| dir.join(p).to_string_lossy().into_owned();
        assert_eq!(program_in("rapport.txt", &dir), in_dir("rapport.txt"));
        assert_eq!(program_in(r"outils\x.exe", &dir), in_dir(r"outils\x.exe"));
        assert_eq!(program_in(r".\build.bat", &dir), in_dir(r".\build.bat"));
        assert_eq!(program_in("notepad", &dir), "notepad");
        assert_eq!(program_in(r"C:\x\y.exe", &dir), r"C:\x\y.exe");
        assert_eq!(
            program_in("https://example.com/a/b", &dir),
            "https://example.com/a/b"
        );
        assert_eq!(program_in("mailto:a@b.fr", &dir), "mailto:a@b.fr");
        assert!(is_folder(&dir));
        assert!(!is_folder(&dir.join("rapport.txt")));
        assert!(!is_folder(&dir.join("nulle-part")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
