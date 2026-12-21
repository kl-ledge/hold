//! A look at Hold's context menu on this PC, for a file of its own (or the paths given).
//!
//!   cargo run -p hold-win --example ctxmenu_probe                 rows only, nothing opened
//!   cargo run -p hold-win --example ctxmenu_probe -- --show       opens the menu, closes it
//!   cargo run -p hold-win --example ctxmenu_probe -- --show --wait 10000 [path…]
//!
//! Rows: the menu is built with Hold's rows on the menu thread, printed, and released.
//!
//! `--show` checks the risk of lot 3's plan (task 4): a window of the main thread stands for
//! Hold's (Tauri's) window and has the foreground; the menu opens on the menu thread, whose
//! own hidden window owns it, and is closed by the probe after `--wait` ms (1500 by default)
//! with `WM_CANCELMODE`, then Escape if it is still there. Nothing of the menu is ever run.
//! It then tries the other way, a menu owned by the main thread's window but tracked on the
//! menu thread, and says what Windows answered.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    probe::main();
}

#[cfg(windows)]
mod probe {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use hold_core::ctxmenu::extras_for;
    use hold_win::ctxmenu::{self, MenuFor, ShellTarget};
    use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, FindWindowW, GetForegroundWindow, IsWindowVisible, MF_STRING, MSG,
        PM_REMOVE, PeekMessageW, PostMessageW, RegisterClassW, SMTO_ABORTIFHUNG, SW_SHOW,
        SendMessageTimeoutW, SetForegroundWindow, ShowWindow, TPM_RETURNCMD, TrackPopupMenuEx,
        TranslateMessage, WINDOW_EX_STYLE, WM_CANCELMODE, WM_KEYDOWN, WNDCLASSW,
        WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    /// Pumps the main thread's messages until `rx` answers.
    fn pump_until<T>(rx: &mpsc::Receiver<T>, limit: Duration) -> Option<T> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Ok(v) = rx.try_recv() {
                return Some(v);
            }
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    /// After `wait`, closes the open menu: `WM_CANCELMODE` to its owner, then Escape to the
    /// menu's own window while one is still visible. Says whether a menu was seen open.
    fn close_after(owner: isize, wait: Duration) -> std::thread::JoinHandle<bool> {
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let menu = unsafe { FindWindowW(w!("#32768"), None) }.unwrap_or_default();
            let seen = !menu.0.is_null() && unsafe { IsWindowVisible(menu) }.as_bool();
            unsafe {
                let _ = SendMessageTimeoutW(
                    HWND(owner as *mut _),
                    WM_CANCELMODE,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    1000,
                    None,
                );
            }
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(200));
                let Ok(m) = (unsafe { FindWindowW(w!("#32768"), None) }) else {
                    break;
                };
                if m.0.is_null() || !unsafe { IsWindowVisible(m) }.as_bool() {
                    break;
                }
                unsafe {
                    let _ = PostMessageW(
                        Some(m),
                        WM_KEYDOWN,
                        WPARAM(0x1B), /* VK_ESCAPE */
                        LPARAM(0),
                    );
                }
            }
            seen
        })
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let show = args.iter().any(|a| a == "--show");
        let wait = args
            .iter()
            .position(|a| a == "--wait")
            .and_then(|i| args.get(i + 1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(1500u64);
        let mut paths: Vec<PathBuf> = args
            .iter()
            .enumerate()
            .filter(|(i, a)| !a.starts_with("--") && (*i == 0 || args[i - 1] != "--wait"))
            .map(|(_, a)| PathBuf::from(a))
            .collect();
        let scratch =
            std::env::temp_dir().join(format!("hold-ctxmenu-probe-{}", std::process::id()));
        if paths.is_empty() {
            std::fs::create_dir_all(&scratch).unwrap();
            let file = scratch.join("note.txt");
            std::fs::write(&file, "Hold").unwrap();
            paths.push(file);
        }

        // the rows, as data
        let (tx, rx) = mpsc::channel();
        let target = ShellTarget::Items(paths.clone());
        let what = if paths.len() > 1 {
            MenuFor::Many(paths.len())
        } else if paths[0].is_dir() {
            MenuFor::Folder { favorite: false }
        } else {
            MenuFor::File
        };
        let extras = extras_for(what);
        let (t, e) = (target.clone(), extras.clone());
        hold_win::sta::run_menu(move |owner| {
            let started = Instant::now();
            let out = match ctxmenu::build(owner, &t, false, &e) {
                Ok((session, rows)) => {
                    ctxmenu::release(session);
                    rows.iter()
                        .map(|r| {
                            if r.separator {
                                "  ----".to_string()
                            } else {
                                format!(
                                    "  {}{} [{}]",
                                    r.label,
                                    if r.id >= ctxmenu::EXTRA_BASE {
                                        " (Hold)"
                                    } else {
                                        ""
                                    },
                                    r.verb
                                )
                            }
                        })
                        .collect()
                }
                Err(e) => vec![format!("  error: {e}")],
            };
            let _ = tx.send((out, started.elapsed()));
        });
        let (rows, took) = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| (vec!["  (no answer)".into()], Duration::ZERO));
        println!(
            "menu of {:?}, built in {} ms on the menu thread:",
            paths,
            took.as_millis()
        );
        for r in rows {
            println!("{r}");
        }

        if show {
            // a window of this thread stands for Hold's
            let main_window = unsafe {
                let hinst = GetModuleHandleW(None).unwrap();
                let class = w!("Hold.ProbeWindow");
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: hinst.into(),
                    lpszClassName: class,
                    ..Default::default()
                });
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    w!("Hold · ctxmenu_probe"),
                    WS_OVERLAPPEDWINDOW,
                    200,
                    200,
                    480,
                    320,
                    None,
                    None,
                    Some(hinst.into()),
                    None,
                )
                .unwrap();
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                hwnd
            };
            let main_raw = main_window.0 as isize;
            // (a process started from a console may not be given the foreground: the last
            // check says nothing then)
            let had_foreground = pump_until(&mpsc::channel::<()>().1, Duration::from_millis(300))
                .is_none()
                && unsafe { GetForegroundWindow() } == main_window;
            println!(
                "the stand-in for Hold's window has the foreground before the menu: {had_foreground}"
            );
            let (owner_tx, owner_rx) = mpsc::channel::<isize>();
            let (tx, rx) = mpsc::channel();
            let (t, e) = (target.clone(), extras.clone());
            hold_win::sta::run_menu(move |owner| {
                let _ = owner_tx.send(owner.0 as isize);
                let started = Instant::now();
                let outcome = ctxmenu::show(
                    owner,
                    Some(HWND(main_raw as *mut _)),
                    &t,
                    (260, 260),
                    false,
                    &e,
                );
                let _ = tx.send((outcome.map_err(|e| e.to_string()), started.elapsed()));
            });
            let owner = owner_rx
                .recv_timeout(Duration::from_secs(30))
                .expect("the menu thread answers");
            let closer = close_after(owner, Duration::from_millis(wait));
            let answer = pump_until(&rx, Duration::from_millis(wait) + Duration::from_secs(30));
            let seen = closer.join().unwrap_or(false);
            let back = unsafe { GetForegroundWindow() } == main_window;
            match answer {
                Some((outcome, open_for)) => println!(
                    "show (owner: the menu thread's window): menu seen open {seen}, {outcome:?} after {} ms; Hold's window has the foreground again: {back}",
                    open_for.as_millis()
                ),
                None => println!("show: no answer"),
            }

            // the other way: owned by the main thread's window, tracked on the menu thread
            let (tx, rx) = mpsc::channel();
            let (owner_tx, owner_rx) = mpsc::channel::<isize>();
            hold_win::sta::run_menu(move |owner| {
                let _ = owner_tx.send(owner.0 as isize);
                let started = Instant::now();
                let r = unsafe {
                    let m = CreatePopupMenu().unwrap();
                    let _ = AppendMenuW(m, MF_STRING, 1, w!("Hold"));
                    let cmd = TrackPopupMenuEx(
                        m,
                        TPM_RETURNCMD.0,
                        260,
                        260,
                        HWND(main_raw as *mut _),
                        None,
                    );
                    let err = GetLastError();
                    let _ = DestroyMenu(m);
                    (cmd.0, err.0)
                };
                let _ = tx.send((r, started.elapsed()));
            });
            let _ = owner_rx.recv_timeout(Duration::from_secs(30));
            let closer = close_after(main_raw, Duration::from_millis(wait));
            let answer = pump_until(&rx, Duration::from_millis(wait) + Duration::from_secs(30));
            let seen = closer.join().unwrap_or(false);
            match answer {
                Some(((cmd, err), took)) => println!(
                    "TrackPopupMenuEx with a window of another thread as owner: menu seen open {seen}, returned {cmd} after {} ms, last error {err}",
                    took.as_millis()
                ),
                None => println!("foreign owner: no answer"),
            }
            unsafe {
                let _ = DestroyWindow(main_window);
            }
        }
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
