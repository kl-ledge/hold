//! Launching a program from the command line, as Windows' Run box does: the default verb,
//! never `runas`, in the folder of the pane.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use hold_core::command::{has_scheme, program_path};
use windows::Win32::Foundation::{ERROR_INVALID_NAME, GetLastError};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_SHOWNORMAL};
use windows::core::PCWSTR;

use crate::open::{system_message, with_com};
use crate::wide::{ends_in_dot_or_space, from_wide, may_name_another, wide};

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
    launch_shown(program, args.as_ref(), dir, SW_SHOWNORMAL)
}

pub(crate) fn launch_shown(
    program: &str,
    args: &OsStr,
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

/// Opens `file` (its full path) in `editor`, the path of a program, or in Notepad without
/// one; as [`launch`], without administrator rights and on a worker thread.
///
/// The editor starts in its own folder, not in the file's: it would keep that folder from
/// being renamed or deleted, and a program lying there could be taken for the editor.
///
/// A file whose path holds a `%` is refused, before anything starts, unless the editor is an
/// `.exe`: Windows runs a script (`.cmd`, `.bat`) through cmd, which replaces `%NAME%` in the
/// arguments it is given, quoted or not, and has no way to write the `%` itself. So is, whatever
/// the editor, a path with a name that ends in a dot or a space: most programs would open, and
/// save over, the file without it.
pub fn edit(editor: Option<&str>, file: &Path) -> Result<(), LaunchError> {
    edit_shown(editor, file, SW_SHOWNORMAL)
}

fn edit_shown(editor: Option<&str>, file: &Path, show: SHOW_WINDOW_CMD) -> Result<(), LaunchError> {
    let (program, args, dir) = edit_command(editor, file)?;
    launch_shown(&program, &args, &dir, show)
}

/// What [`edit`] launches: the program, its arguments and its working folder.
fn edit_command(
    editor: Option<&str>,
    file: &Path,
) -> Result<(String, OsString, PathBuf), LaunchError> {
    let editor = editor.filter(|e| !e.trim().is_empty());
    let script = editor.is_some_and(|e| !is_exe(e));
    let refused = another_refused(file).or_else(|| percent_refused(file).filter(|_| script));
    if let Some(message) = refused {
        return Err(LaunchError {
            code: ERROR_INVALID_NAME.0,
            message: message.to_string(),
        });
    }
    let system = system_dir();
    let program = match editor {
        Some(editor) => editor.to_string(),
        None => system.join("notepad.exe").to_string_lossy().into_owned(),
    };
    let dir = match Path::new(&program).parent() {
        Some(own) if own.is_absolute() => own.to_path_buf(),
        _ => system,
    };
    Ok((program, argument(file.as_os_str()), dir))
}

/// Whether `editor` names an `.exe`. Anything else may be a script, a bare `code` too: the
/// shell finds `code.cmd` for it in the `PATH`.
fn is_exe(editor: &str) -> bool {
    Path::new(editor)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

/// Why `file` is not handed to any editor: its name, or a folder's above it, ends in a dot or a
/// space.
fn another_refused(file: &Path) -> Option<&'static str> {
    if file.file_name().is_some_and(ends_in_dot_or_space) {
        Some(
            "Le nom de ce fichier finit par un point ou une espace : \
             l'éditeur ouvrirait un autre fichier.",
        )
    } else if may_name_another(file) {
        Some(
            "Le chemin de ce fichier contient un nom qui finit par un point ou une espace : \
             l'éditeur ouvrirait un autre fichier.",
        )
    } else {
        None
    }
}

/// Why `file` is not handed to a script: its name, or a folder above it, holds a `%`.
fn percent_refused(file: &Path) -> Option<&'static str> {
    let has_percent = |text: &OsStr| text.as_encoded_bytes().contains(&b'%');
    if file.file_name().is_some_and(has_percent) {
        Some("Le nom de ce fichier contient « % » : cet éditeur ne peut pas l'ouvrir.")
    } else if has_percent(file.as_os_str()) {
        Some("Le chemin de ce fichier contient « % » : cet éditeur ne peut pas l'ouvrir.")
    } else {
        None
    }
}

/// Windows' own folder of programs (`C:\Windows\System32`).
pub(crate) fn system_dir() -> PathBuf {
    // (a folder's path fits in MAX_PATH here: Windows is not installed under a longer one)
    let mut buf = [0u16; 260];
    // SAFETY: the slice tells the call how much it may write.
    // https://learn.microsoft.com/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemdirectoryw
    let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    PathBuf::from(from_wide(&buf[..n.min(buf.len())]))
}

/// `text` as one argument of a command line: between quotes, each quote of its own written
/// `\"`, and the backslashes before a quote (the last one included) doubled so that they do not
/// escape it.
/// https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-commandlinetoargvw
pub(crate) fn argument(text: &OsStr) -> OsString {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let mut quoted = vec![QUOTE];
    let mut slashes = 0;
    for unit in text.encode_wide() {
        if unit == QUOTE {
            quoted.extend(std::iter::repeat_n(BACKSLASH, slashes + 1));
        }
        slashes = if unit == BACKSLASH { slashes + 1 } else { 0 };
        quoted.push(unit);
    }
    quoted.extend(std::iter::repeat_n(BACKSLASH, slashes));
    quoted.push(QUOTE);
    OsString::from_wide(&quoted)
}

/// The program to hand the shell, as typed in `dir`: a path is read from `dir` (see
/// [`program_path`]), and so is a name that is a file of `dir` (`rapport.pdf`); anything else is
/// left to the shell, which looks in App Paths and the `PATH` (`notepad`), and so is a URL
/// (`https://…`).
pub fn program_in(program: &str, dir: &Path) -> String {
    let in_dir = || Some(dir.join(program)).filter(|p| !has_scheme(program) && p.is_file());
    match program_path(program, dir).or_else(in_dir) {
        Some(path) => path.to_string_lossy().into_owned(),
        None => program.to_string(),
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
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::UI::Shell::CommandLineToArgvW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::PWSTR;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hold-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The text of `file`, waited for: cmd writes it after it was launched.
    fn written_by_cmd(file: &Path) -> String {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(text) = std::fs::read_to_string(file)
                && !text.trim().is_empty()
            {
                return text;
            }
            assert!(Instant::now() < end, "cmd wrote {file:?} in time");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The arguments a program started with `args` gets, read by Windows itself.
    fn argv(args: &OsStr) -> Vec<String> {
        let mut line = OsString::from("x.exe ");
        line.push(args);
        let line = wide(line);
        let mut count = 0;
        // SAFETY: `line` is NUL-terminated UTF-16 that outlives the call; the answer is an
        // array of `count` NUL-terminated strings in one block, copied then freed once here.
        // https://learn.microsoft.com/windows/win32/api/shellapi/nf-shellapi-commandlinetoargvw
        unsafe {
            let list = CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut count);
            assert!(!list.is_null());
            let args: &[PWSTR] = std::slice::from_raw_parts(list, count as usize);
            let args = args[1..].iter().map(|a| a.to_string().unwrap()).collect();
            LocalFree(Some(HLOCAL(list.cast())));
            args
        }
    }

    #[test]
    fn a_program_runs_in_the_pane_s_folder() {
        let dir = temp("cwd");
        launch_shown("cmd.exe", "/d /c cd > ici.txt".as_ref(), &dir, SW_HIDE).unwrap();
        let written = written_by_cmd(&dir.join("ici.txt"));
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
        let err =
            launch_shown(r"C:\definitely\not\here\x.exe", "".as_ref(), &dir, SW_HIDE).unwrap_err();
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
        assert_eq!(program_in(r".\build.bat", &dir), in_dir("build.bat"));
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

    /// (a script stands for the editor: it writes the argument it was given, and ends)
    #[test]
    fn editor_path_with_spaces() {
        let dir = temp("edit");
        let program = dir.join("mon éditeur & co").join("ed 1.cmd");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "@echo %1> \"%~dp0vu.txt\"\r\n").unwrap();
        let file = dir.join("mes notes").join("a & b.txt");
        edit_shown(program.to_str(), &file, SW_HIDE).unwrap();
        let seen = written_by_cmd(&program.with_file_name("vu.txt"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(seen.trim(), format!("\"{}\"", file.display()));
    }

    #[test]
    fn missing_editor_is_an_error() {
        let file = Path::new(r"C:\Mes notes\a.txt");
        for editor in [r"C:\definitely\not here\ed.exe", "hold-no-such-editor.exe"] {
            let err = edit_shown(Some(editor), file, SW_HIDE).unwrap_err();
            assert!(err.code == 2 || err.code == 3, "{editor}: {err:?}");
            assert!(!err.message.is_empty());
        }
    }

    /// cmd replaces `%NAME%` in the arguments of a script, between quotes too: the name of a
    /// file could open another one, or give the editor options.
    #[test]
    fn a_percent_in_the_path_never_reaches_a_script() {
        let dir = temp("percent");
        let script = dir.join("ed.cmd");
        std::fs::write(&script, "@echo %*> \"%~dp0vu.txt\"\r\n").unwrap();
        let name = "Le nom de ce fichier contient « % » : cet éditeur ne peut pas l'ouvrir.";
        let path = "Le chemin de ce fichier contient « % » : cet éditeur ne peut pas l'ouvrir.";
        for (file, message) in [
            ("a %USERNAME% b.txt", name),
            ("x%CMDCMDLINE% --install-extension evil.txt", name),
            ("100%.txt", name),
            (r"%CMDCMDLINE% --x\a.txt", path),
            (r"%A%\%B%.txt", name),
        ] {
            let file = dir.join(file);
            for editor in [script.to_str().unwrap(), "hold-no-such-editor"] {
                let err = edit_shown(Some(editor), &file, SW_HIDE).unwrap_err();
                assert_eq!(err.message, message, "{editor} {file:?}");
            }
        }
        assert!(!dir.join("vu.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows drops them from a plain path: the editor would open, then save over, `a.txt`
    /// for `a.txt.`.
    #[test]
    fn a_name_ending_in_a_dot_or_a_space_is_refused_to_every_editor() {
        let name = "Le nom de ce fichier finit par un point ou une espace : \
                    l'éditeur ouvrirait un autre fichier.";
        let path = "Le chemin de ce fichier contient un nom qui finit par un point ou une \
                    espace : l'éditeur ouvrirait un autre fichier.";
        for (file, message) in [
            (r"C:\notes\a.txt.", name),
            (r"C:\notes\a.txt ", name),
            (r"C:\notes.\a.txt.", name),
            (r"C:\notes.\a.txt", path),
            (r"C:\notes \sous\a.txt", path),
            (r"C:\notes\100%.", name),
        ] {
            for editor in [None, Some(r"D:\ed.exe"), Some("code")] {
                let err = edit_command(editor, Path::new(file)).unwrap_err();
                assert_eq!(err.message, message, "{editor:?} {file:?}");
            }
        }
        for file in [r"C:\.notes\a.txt", r"C:\a. b\.txt", r"\\nas\partage\a.txt"] {
            assert!(edit_command(None, Path::new(file)).is_ok(), "{file}");
        }
    }

    #[test]
    fn a_percent_is_only_refused_to_what_may_be_a_script() {
        let file = Path::new(r"C:\notes\x%CMDCMDLINE% --x.txt");
        for editor in [None, Some(r"D:\Mes outils\ed.exe"), Some("Code.EXE")] {
            let (_, args, _) = edit_command(editor, file).unwrap();
            assert_eq!(argv(&args), [file.to_str().unwrap()]);
        }
        for editor in [
            "code",
            r"D:\ed.bat",
            r"D:\ed.exe.cmd",
            r"D:\ed.com",
            r"D:\a.exe\ed",
        ] {
            assert!(edit_command(Some(editor), file).is_err(), "{editor}");
            let plain = Path::new(r"C:\notes\a & b.txt");
            assert!(edit_command(Some(editor), plain).is_ok(), "{editor}");
        }
    }

    /// (only the command line: a real Notepad would stay on the screen)
    #[test]
    fn without_an_editor_it_is_windows_notepad() {
        let file = Path::new(r"C:\Mes notes\a.txt");
        for editor in [None, Some(""), Some("  ")] {
            let (program, args, dir) = edit_command(editor, file).unwrap();
            assert!(Path::new(&program).is_file(), "{program}");
            assert!(program.to_lowercase().ends_with(r"\notepad.exe"));
            assert_eq!(args, OsStr::new(r#""C:\Mes notes\a.txt""#));
            assert!(dir.is_dir(), "{dir:?}");
        }
    }

    #[test]
    fn the_editor_never_starts_in_the_file_s_folder() {
        let file = Path::new(r"C:\Mes notes\a.txt");
        let (program, _, dir) = edit_command(Some(r"D:\Mes outils\ed.exe"), file).unwrap();
        assert_eq!(program, r"D:\Mes outils\ed.exe");
        assert_eq!(dir, Path::new(r"D:\Mes outils"));
        let (program, _, dir) = edit_command(Some("ed.exe"), file).unwrap();
        assert_eq!((program.as_str(), dir), ("ed.exe", system_dir()));
    }

    #[test]
    fn the_file_is_one_argument_whatever_its_name() {
        for name in [
            r"C:\a.txt",
            r"C:\Mes notes\a  b.txt",
            r"C:\R&D\100% ^sûr (1), %PATH%;'x'.txt",
            r"\\nas\partage\日本語.txt",
            r"C:\Mes notes\",
            r"C:\double\\",
            // (a `ProxyCommand` of Ctrl Alt T holds quotes, and a server's folder may)
            r#"ProxyCommand=ssh.exe -i "C:\id bastion" -W [%h]:%p -- bastion.exemple.fr"#,
            r#"a\"b \\"c\\""#,
        ] {
            assert_eq!(argv(&argument(OsStr::new(name))), [name]);
        }
    }
}
