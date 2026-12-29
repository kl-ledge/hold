//! Which processes live, and since when: a number alone is given again to another process.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    TerminateProcess, WaitForSingleObject,
};
use windows::core::PWSTR;

/// What is known of a process by its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Process {
    /// It lives, since then (Windows' clock, in 100 ns).
    Since(u64),
    /// No process has this number.
    Gone,
    /// Windows does not say.
    Unknown,
}

/// The process `pid`.
pub fn process(pid: u32) -> Process {
    // SAFETY: plain values; the handle given is closed below.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocess
    let opened = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        )
    };
    let handle = match opened {
        Ok(handle) => handle,
        Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Process::Gone,
        Err(_) => return Process::Unknown,
    };
    let mut times = [FILETIME::default(); 4];
    let [since, exit, kernel, user] = &mut times;
    // SAFETY: `handle` is the live handle opened above, with the right the call asks; the four out
    // values are live FILETIMEs.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes
    let told = unsafe { GetProcessTimes(handle, since, exit, kernel, user) };
    // (one that ended is still there while someone has a handle on it)
    // SAFETY: the same handle, opened with the right to wait; no time is waited.
    // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject
    let alive = unsafe { WaitForSingleObject(handle, 0) } == WAIT_TIMEOUT;
    // SAFETY: the handle opened above, closed once.
    // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
    let _ = unsafe { CloseHandle(handle) };
    match told {
        _ if !alive => Process::Gone,
        Ok(()) => {
            let t = times[0];
            Process::Since(u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime))
        }
        Err(_) => Process::Unknown,
    }
}

/// The program process `pid` runs, its full path; `None` when it is gone or Windows does not say.
pub fn program_of(pid: u32) -> Option<PathBuf> {
    let mut path = vec![0u16; 32 * 1024];
    let mut long = path.len() as u32;
    // SAFETY: plain values; the handle given is closed below.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocess
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    // SAFETY: the live handle opened above; `path` is writable for the `long` characters told.
    // https://learn.microsoft.com/windows/win32/api/winbase/nf-winbase-queryfullprocessimagenamew
    let told = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut long,
        )
    };
    // SAFETY: the handle opened above, closed once.
    // https://learn.microsoft.com/windows/win32/api/handleapi/nf-handleapi-closehandle
    let _ = unsafe { CloseHandle(handle) };
    told.ok()?;
    Some(OsString::from_wide(&path[..long as usize]).into())
}

/// Ends this process now, with `code`, without the clean-up of the libraries it loaded.
///
/// `std::process::exit` ends every other thread, then runs that clean-up on this one: a library
/// that waits there for a thread of its own waits for ever. The process stays, its window gone, and
/// keeps the next Hold from starting. Whatever must outlive the process is written before this.
pub fn end_at_once(code: u32) -> ! {
    // SAFETY: this process's own pseudo-handle, which is never closed. Nothing runs after it.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), code) };
    // (it does not return for one's own process; if it did)
    std::process::exit(i32::try_from(code).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_is_known_until_it_ends() {
        let me = process(std::process::id());
        assert!(matches!(me, Process::Since(t) if t > 0), "{me:?}");
        assert_eq!(process(std::process::id()), me, "always the same");
        let mut other = std::process::Command::new("cmd")
            .args(["/d", "/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let since = process(other.id());
        assert!(matches!(since, Process::Since(_)) && since != me);
        other.kill().unwrap();
        other.wait().unwrap();
        // (its handle is still open here)
        assert_eq!(process(other.id()), Process::Gone);
    }

    #[test]
    fn a_program_is_known_by_its_process() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(program_of(std::process::id()), Some(me));
        assert_eq!(program_of(0), None);
    }

    /// Run again by the test itself, in a process of its own: it ends there.
    #[test]
    fn a_process_ends_at_once_with_its_code() {
        const CHILD: &str = "HOLD_TEST_END_AT_ONCE";
        if std::env::var_os(CHILD).is_some() {
            super::end_at_once(7);
        }
        let ended = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process::tests::a_process_ends_at_once_with_its_code",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert_eq!(ended.status.code(), Some(7));
    }
}
