//! Which processes live, and since when: a number alone is given again to another process.

use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, WAIT_TIMEOUT};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    WaitForSingleObject,
};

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
}
