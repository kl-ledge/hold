//! Starting a program that lives on by itself, whatever becomes of the one that starts it: Hold
//! for `hold-mcp`, whose client may close its console, its pipes and its job at any time.

use std::ffi::{OsStr, OsString};
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::JobObjects::IsProcessInJob;
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, CreateProcessW,
    DETACHED_PROCESS, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetCurrentProcess, GetExitCodeProcess, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
    PROCESS_CREATE_PROCESS, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread,
    STARTF_FORCEOFFFEEDBACK, STARTUPINFOEXW, STARTUPINFOW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetShellWindow, GetWindowThreadProcessId,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

use crate::wide::wide;

/// A program started apart. Dropped, the program goes on.
#[derive(Debug)]
pub struct Apart {
    process: OwnedHandle,
    pid: u32,
}

impl Apart {
    /// Its process's number.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Its exit code, once it has ended.
    pub fn ended(&self) -> Option<i32> {
        let process = HANDLE(self.process.as_raw_handle());
        // SAFETY: the live handle of a process this one started, with every right; no time is waited.
        // https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-waitforsingleobject
        if unsafe { WaitForSingleObject(process, 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        // SAFETY: the same handle; `code` is a live u32.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getexitcodeprocess
        let told = unsafe { GetExitCodeProcess(process, &mut code) };
        // (an exit code is the program's i32, or an NTSTATUS)
        Some(told.map_or(-1, |()| code as i32))
    }

    /// Lets it put its window in front, if this process may itself.
    pub fn may_take_the_front(&self) {
        // SAFETY: a plain number. Refused when this process has not the right: nothing changes.
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-allowsetforegroundwindow
        let _ = unsafe { AllowSetForegroundWindow(self.pid) };
    }
}

/// Starts `program`, a full path, with `args`, its working folder `dir`. No shell reads the command
/// and nothing is looked for in the `PATH`.
///
/// It gets no handle of this process, not even its standard ones, no console, and not its job when
/// there is a way out of it: where the job lets nobody out, the desktop's shell is made its parent,
/// as if the person had started it. Without a shell either (a service's session), it starts in the
/// job, and may end with it. The pointer does not turn into the « starting » one.
///
/// Blocks on the disk: never on the window's thread.
///
/// # Errors
/// `program` is not a full path, or Windows refuses to start it.
pub fn start_apart(program: &Path, args: &[&OsStr], dir: &Path) -> io::Result<Apart> {
    if !program.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let command = Command {
        program: wide(program),
        line: wide(command_line(program.as_os_str(), args)),
        dir: wide(dir),
    };
    let alone = PROCESS_CREATION_FLAGS(0);
    // SAFETY: the current process's own handle needs no closing.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-getcurrentprocess
    if !in_a_job(unsafe { GetCurrentProcess() }) {
        return command.start(alone, None);
    }
    if let Ok(out) = command.start_out_of_the_job() {
        return Ok(out);
    }
    if let Some(shell) = shell()
        && let Ok(started) = command.start(alone, Some(&shell))
    {
        return Ok(started);
    }
    command.start(alone, None)
}

/// What `CreateProcessW` is given, NUL-terminated.
struct Command {
    program: Vec<u16>,
    line: Vec<u16>,
    dir: Vec<u16>,
}

impl Command {
    /// Starts it out of this process's job; fails, nothing left running, when a job of the chain
    /// keeps it.
    fn start_out_of_the_job(&self) -> io::Result<Apart> {
        let (started, thread) = self.create(CREATE_BREAKAWAY_FROM_JOB | CREATE_SUSPENDED, None)?;
        let process = HANDLE(started.process.as_raw_handle());
        if in_a_job(process) {
            // SAFETY: the live handle of the process just made, which has run nothing yet.
            // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-terminateprocess
            let _ = unsafe { TerminateProcess(process, 1) };
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // SAFETY: the live handle of its first thread, made suspended.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-resumethread
        if unsafe { ResumeThread(HANDLE(thread.as_raw_handle())) } == u32::MAX {
            let error = io::Error::last_os_error();
            // SAFETY: as above.
            let _ = unsafe { TerminateProcess(process, 1) };
            return Err(error);
        }
        Ok(started)
    }

    fn start(
        &self,
        more: PROCESS_CREATION_FLAGS,
        parent: Option<&OwnedHandle>,
    ) -> io::Result<Apart> {
        self.create(more, parent).map(|(started, _)| started)
    }

    /// Makes the process, a child of `parent` or of this one; gives its first thread too.
    fn create(
        &self,
        more: PROCESS_CREATION_FLAGS,
        parent: Option<&OwnedHandle>,
    ) -> io::Result<(Apart, OwnedHandle)> {
        // (DETACHED_PROCESS: no console, and a console program does not get this one's standard
        // handles, which Windows gives it otherwise, even when nothing is inherited)
        let mut flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | more;
        let mut startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size_of::<STARTUPINFOW>() as u32,
                dwFlags: STARTF_FORCEOFFFEEDBACK,
                ..Default::default()
            },
            ..Default::default()
        };
        let under = parent.map(Under::new).transpose()?;
        if let Some(under) = &under {
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            startup.lpAttributeList = under.list();
            flags |= EXTENDED_STARTUPINFO_PRESENT;
        }
        // (Windows may write in the command line)
        let mut line = self.line.clone();
        let mut made = PROCESS_INFORMATION::default();
        // SAFETY: the strings are NUL-terminated UTF-16 that outlive the call, `line` writable;
        // `startup` is a STARTUPINFOW of the size it says, or a whole STARTUPINFOEXW with the flag
        // that says so, its list alive in `under`; `made` is a live PROCESS_INFORMATION. No handle
        // is inherited.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw
        unsafe {
            CreateProcessW(
                PCWSTR(self.program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags,
                None,
                PCWSTR(self.dir.as_ptr()),
                &startup.StartupInfo,
                &mut made,
            )
        }?;
        // SAFETY: the two handles were just opened for this process, and nothing else closes them.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(made.hProcess.0),
                OwnedHandle::from_raw_handle(made.hThread.0),
            )
        };
        let pid = made.dwProcessId;
        Ok((Apart { process, pid }, thread))
    }
}

/// The attribute that gives a process another parent than its maker.
struct Under {
    /// The list, opaque: Windows says how long it is. (of `usize`: aligned for pointers)
    list: Vec<usize>,
    /// What the list points to, which must not move.
    _parent: Box<HANDLE>,
}

impl Under {
    fn new(parent: &OwnedHandle) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: without a list, the call only writes the size needed, and says it is too small.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-initializeprocthreadattributelist
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut bytes) };
        let mut list = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        let to = LPPROC_THREAD_ATTRIBUTE_LIST(list.as_mut_ptr().cast());
        // SAFETY: `list` has the `bytes` asked for just above.
        unsafe { InitializeProcThreadAttributeList(Some(to), 1, None, &mut bytes) }?;
        let under = Under {
            list,
            _parent: Box::new(HANDLE(parent.as_raw_handle())),
        };
        // SAFETY: the list is initialized, with room for one attribute; its value is a HANDLE, boxed,
        // that lives as long as the list.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute
        unsafe {
            UpdateProcThreadAttribute(
                under.list(),
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                Some(std::ptr::from_ref(&*under._parent).cast()),
                size_of::<HANDLE>(),
                None,
                None,
            )
        }?;
        Ok(under)
    }

    fn list(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.list.as_ptr().cast_mut().cast())
    }
}

impl Drop for Under {
    fn drop(&mut self) {
        // SAFETY: initialized by `new`, deleted once.
        // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-deleteprocthreadattributelist
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// Whether `process` is in a job; true when Windows does not say.
fn in_a_job(process: HANDLE) -> bool {
    let mut inside = BOOL::default();
    // SAFETY: a live process handle; no job means any; `inside` is a live BOOL.
    // https://learn.microsoft.com/windows/win32/api/jobapi/nf-jobapi-isprocessinjob
    let told = unsafe { IsProcessInJob(process, None, &mut inside) };
    told.is_err() || inside.as_bool()
}

/// The desktop's shell (Explorer), to be made a parent.
fn shell() -> Option<OwnedHandle> {
    let mut pid = 0;
    // SAFETY: no argument; then a window or null, which gives 0; `pid` is a live u32.
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getshellwindow
    // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getwindowthreadprocessid
    let thread = unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid)) };
    if thread == 0 || pid == 0 {
        return None;
    }
    // SAFETY: plain values; the handle given is owned from here on.
    // https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-openprocess
    unsafe {
        let shell = OpenProcess(PROCESS_CREATE_PROCESS, false, pid).ok()?;
        Some(OwnedHandle::from_raw_handle(shell.0))
    }
}

/// The command line that `program` reads back as itself and `args`.
fn command_line(program: &OsStr, args: &[&OsStr]) -> OsString {
    // (a path has no quote in it)
    let mut line = OsString::from("\"");
    line.push(program);
    line.push("\"");
    for arg in args {
        line.push(" ");
        push_quoted(&mut line, arg);
    }
    line
}

/// Adds `arg`, between quotes when it needs them: a quote in it, and the backslashes just before one,
/// are then escaped.
/// https://learn.microsoft.com/cpp/c-language/parsing-c-command-line-arguments
fn push_quoted(line: &mut OsString, arg: &OsStr) {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let [quote, backslash] = [u16::from(b'"'), u16::from(b'\\')];
    let special = [b' ', b'\t', b'\n', 0x0B, b'"'].map(u16::from);
    if !arg.is_empty() && !arg.encode_wide().any(|c| special.contains(&c)) {
        line.push(arg);
        return;
    }
    let mut quoted = vec![quote];
    let mut backslashes = 0;
    for c in arg.encode_wide() {
        if c == quote {
            quoted.extend(std::iter::repeat_n(backslash, backslashes + 1));
        }
        backslashes = if c == backslash { backslashes + 1 } else { 0 };
        quoted.push(c);
    }
    quoted.extend(std::iter::repeat_n(backslash, backslashes));
    quoted.push(quote);
    line.push(OsString::from_wide(&quoted));
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Command as Std, Stdio};
    use std::time::{Duration, Instant};

    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
        JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows::Win32::System::Threading::PROCESS_TERMINATE;

    use super::*;
    use crate::launch::system_dir;
    use crate::process::{Process, process};

    /// Tells the test program, run again by a test, to be the one that starts another.
    const STARTER: &str = "HOLD_TEST_STARTS_APART";

    /// Ends process `pid`, that a test started.
    fn end(pid: u32) {
        // SAFETY: plain values; the handle is closed once.
        unsafe {
            let it = OpenProcess(PROCESS_TERMINATE, false, pid).expect("still there");
            let it = OwnedHandle::from_raw_handle(it.0);
            TerminateProcess(HANDLE(it.as_raw_handle()), 0).expect("ended");
        }
    }

    /// Not a test by itself: the program that starts another, in the job of the test that runs it.
    #[test]
    fn starts_one_when_told_to() {
        if std::env::var_os(STARTER).is_none() {
            return;
        }
        // (once in the job)
        std::io::stdin().read_line(&mut String::new()).unwrap();
        let system = system_dir();
        let args = ["-n", "60", "127.0.0.1"].map(OsStr::new);
        let started = start_apart(&system.join("ping.exe"), &args, &system).unwrap();
        println!("\nstarted {}", started.pid());
        std::thread::sleep(Duration::from_secs(60));
    }

    /// A job whose processes end with it.
    fn job(more: JOB_OBJECT_LIMIT) -> OwnedHandle {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | more;
        // SAFETY: no attributes, no name; `limits` is a live value of the type and size told.
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).unwrap();
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size_of_val(&limits) as u32,
            )
            .unwrap();
            OwnedHandle::from_raw_handle(job.0)
        }
    }

    /// The client goes, with its job: what was started lives on, and holds no end of its pipes.
    fn outlives(job: OwnedHandle) {
        let mut starter = Std::new(std::env::current_exe().unwrap())
            .args(["--exact", "apart::tests::starts_one_when_told_to"])
            .args(["--nocapture", "--test-threads=1"])
            .env(STARTER, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // SAFETY: two live handles.
        unsafe {
            let process = HANDLE(starter.as_raw_handle());
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), process).unwrap();
        }
        starter.stdin.take().unwrap().write_all(b"\n").unwrap();
        let mut said = BufReader::new(starter.stdout.take().unwrap());
        let pid: u32 = loop {
            let mut line = String::new();
            assert_ne!(said.read_line(&mut line).unwrap(), 0, "it said no number");
            if let Some(pid) = line.trim().strip_prefix("started ") {
                break pid.parse().unwrap();
            }
        };
        assert!(matches!(process(pid), Process::Since(_)));

        let gone = Instant::now();
        drop(job);
        starter.wait().unwrap();
        // (these return once nobody has the other end)
        said.read_to_end(&mut Vec::new()).unwrap();
        let mut errors = starter.stderr.take().unwrap();
        errors.read_to_end(&mut Vec::new()).unwrap();
        assert!(gone.elapsed() < Duration::from_secs(20), "its pipes stay");
        std::thread::sleep(Duration::from_millis(300));
        let alive = matches!(process(pid), Process::Since(_));
        if alive {
            end(pid);
        }
        assert!(alive, "it ended with its starter's job");
    }

    #[test]
    fn it_outlives_a_job_that_lets_it_out() {
        outlives(job(JOB_OBJECT_LIMIT_BREAKAWAY_OK));
    }

    #[test]
    fn it_outlives_a_job_that_keeps_its_processes() {
        if shell().is_none() {
            eprintln!("no shell on this desktop: nothing to be a child of");
            return;
        }
        outlives(job(JOB_OBJECT_LIMIT(0)));
    }

    #[test]
    fn its_end_is_known_with_its_code() {
        let system = system_dir();
        let args = ["/d", "/c", "exit 3"].map(OsStr::new);
        let started = start_apart(&system.join("cmd.exe"), &args, &system).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        while started.ended().is_none() {
            assert!(Instant::now() < until, "never ended");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(started.ended(), Some(3));
    }

    #[test]
    fn only_a_full_path_is_started() {
        let start = |program: &str| start_apart(Path::new(program), &[], Path::new(r"C:\"));
        assert!(start("cmd.exe").is_err());
        assert!(start(r"C:\nowhere\hold.exe").is_err());
    }

    #[test]
    fn arguments_come_back_as_they_were() {
        let args = [r"D:\a b\", r#"D:""#, r#"a\"b"#, "", "é|&%PATH%", r"\\nas\x"];
        let args = args.map(OsStr::new);
        let line = command_line(OsStr::new(r"C:\Program Files\x.exe"), &args);
        assert_eq!(
            line.to_string_lossy(),
            r#""C:\Program Files\x.exe" "D:\a b\\" "D:\"" "a\\\"b" "" é|&%PATH% \\nas\x"#
        );
    }
}
