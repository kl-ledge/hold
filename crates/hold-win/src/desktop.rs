//! The person's desktop: a program started by it, as if they had opened it themselves; and whether
//! this process belongs to it.
//!
//! An agent's program has its client's rights, environment, console and job. Hold started for it must
//! have none of them, so the desktop is asked to start it, by the automation object of its shell
//! (`IShellDispatch2::ShellExecute` of the desktop's own view: Raymond Chen, « How can I launch an
//! unelevated process from my elevated process and vice versa? »).

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
    TokenElevationTypeFull,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
    SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, Interface};

use crate::open::with_com;
use crate::ops::engine_guard::shell_present;

/// Asks the desktop to start `program`, a full path to a file that is there, with the arguments
/// `args`, as one line, in its own folder. It gets the desktop's rights and environment, and nothing
/// of this process. What becomes of it is not known here.
///
/// The desktop is asked on a thread of its own, which is left behind when it does not answer within
/// `limit`: the program may then still start.
///
/// # Errors
/// `InvalidInput` for a path that is not full, `NotFound` when `program` is not a file: the desktop
/// is not asked, and would say so to the person. `TimedOut` past `limit`. Any other kind when there
/// is no desktop here, or it refuses.
pub fn start_from_desktop(program: &Path, args: &str, limit: Duration) -> io::Result<()> {
    if !program.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if !program.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    if !shell_present() {
        return Err(io::Error::other("there is no desktop here"));
    }
    let folder = program.parent().unwrap_or(program);
    let units = |path: &Path| path.as_os_str().encode_wide().collect::<Vec<u16>>();
    let (file, folder) = (units(program), units(folder));
    let args = args.to_owned();
    let (tell, told) = mpsc::channel();
    thread::Builder::new()
        .name("hold-desktop".into())
        .spawn(move || {
            let _ = tell.send(with_com(|| {
                ask(&BSTR::from_wide(&file), &args, BSTR::from_wide(&folder))
            }));
        })?;
    match told.recv_timeout(limit) {
        Ok(started) => Ok(started?),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::Error::other("the asking failed")),
    }
}

fn ask(file: &BSTR, args: &str, folder: BSTR) -> windows::core::Result<()> {
    let mut hwnd = 0;
    // SAFETY: COM is initialised on this thread (`with_com`). Every argument is a live value of the
    // type asked for, and lives until its call returns; the interfaces are released as they go,
    // before COM is let go.
    // https://learn.microsoft.com/windows/win32/api/exdisp/nf-exdisp-ishellwindows-findwindowsw
    // https://learn.microsoft.com/windows/win32/shell/ishelldispatch2-object
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut hwnd,
            SWFO_NEEDDISPATCH,
        )?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let view: IDispatch = browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
        shell.ShellExecute(
            file,
            &VARIANT::from(args),
            &VARIANT::from(folder),
            &VARIANT::from("open"),
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}

/// Why nothing that works for the person, unseen, should run in this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Apart {
    /// It has an administrator's rights that the person's programs do not have.
    Elevated,
    /// It is not on a desktop: a service's session, or a remote command's.
    NoDesktop,
}

/// Whether this process is apart from the person's desktop: `None` when it is one of its programs.
///
/// An account that has the same rights everywhere (Windows' own administrator, or a PC without the
/// account control) is not elevated: there is nothing below it.
pub fn apart() -> Option<Apart> {
    let mut session = 0;
    // SAFETY: this process's number, and a live u32.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-processidtosessionid
    let known = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.is_ok();
    judge(elevation(), known.then_some(session), shell_present())
}

/// What is not known counts against it. Session 0 is the services'.
fn judge(
    elevation: Option<TOKEN_ELEVATION_TYPE>,
    session: Option<u32>,
    shell: bool,
) -> Option<Apart> {
    if elevation.is_none_or(|e| e == TokenElevationTypeFull) {
        return Some(Apart::Elevated);
    }
    (session.is_none_or(|s| s == 0) || !shell).then_some(Apart::NoDesktop)
}

pub(crate) fn elevation() -> Option<TOKEN_ELEVATION_TYPE> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    let mut token = HANDLE::default();
    // SAFETY: the process's own pseudo handle; `token` receives a handle, owned from here on.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocesstoken
    let token = unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        OwnedHandle::from_raw_handle(token.0)
    };
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut long = 0;
    // SAFETY: a live token; `kind` is a live value of the size told.
    // https://learn.microsoft.com/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation
    unsafe {
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenElevationType,
            Some(std::ptr::from_mut(&mut kind).cast()),
            size_of_val(&kind) as u32,
            &mut long,
        )
    }
    .ok()?;
    Some(kind)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Security::{TokenElevationTypeDefault, TokenElevationTypeLimited};

    use super::*;

    #[test]
    fn an_elevated_program_or_one_without_a_desktop_is_apart() {
        let limited = Some(TokenElevationTypeLimited);
        assert_eq!(judge(limited, Some(1), true), None);
        let no_control = Some(TokenElevationTypeDefault);
        assert_eq!(judge(no_control, Some(3), true), None, "nothing below it");
        let full = Some(TokenElevationTypeFull);
        assert_eq!(judge(full, Some(1), true), Some(Apart::Elevated));
        assert_eq!(judge(full, Some(0), false), Some(Apart::Elevated));
        assert_eq!(judge(limited, Some(0), true), Some(Apart::NoDesktop));
        assert_eq!(judge(limited, Some(1), false), Some(Apart::NoDesktop));
        assert_eq!(judge(None, Some(1), true), Some(Apart::Elevated));
        assert_eq!(judge(limited, None, true), Some(Apart::NoDesktop));
        assert!(elevation().is_some(), "this program's own is read");
    }

    #[test]
    fn only_a_program_that_is_there_is_asked_for() {
        let start = |path: &str| {
            let limit = Duration::from_secs(5);
            start_from_desktop(Path::new(path), "", limit).map_err(|e| e.kind())
        };
        assert_eq!(start("cmd.exe"), Err(io::ErrorKind::InvalidInput));
        assert_eq!(start(r"C:\nowhere\hold.exe"), Err(io::ErrorKind::NotFound));
        let system = crate::launch::system_dir();
        let there = system.join("cmd.exe");
        let none = crate::ops::engine_guard::with_forced_shell(false, || {
            start_from_desktop(&there, "", Duration::from_secs(5))
        });
        assert_eq!(none.map_err(|e| e.kind()), Err(io::ErrorKind::Other));
    }
}
