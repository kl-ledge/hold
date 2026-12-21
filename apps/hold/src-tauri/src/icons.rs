//! The `hold-icon` protocol: `hold-icon://localhost/<key>?scale=<ratio>`
//! (`http://hold-icon.localhost/…` on Windows) answers a row's picture as PNG.
//!
//! Asynchronous: the handler only reads the request and hands the key to the icon service
//! (`hold_engine::icons`), whose workers answer later. No shell work and no disk on the
//! window's thread, nor under the state's lock. A key whose picture does not come (no
//! picture, a painting dropped by a navigation) is answered 404, so that the view keeps its
//! stand-in.
//!
//! With `HOLD_TRACE=1` each request is logged ([`IconTrace`]): its key, its status (200, 404,
//! or timeout while no answer came) and its time.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hold_engine::icons::{Icons, Png};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

/// The scheme's name.
pub const SCHEME: &str = "hold-icon";

/// The key and the device pixel ratio of a request's URI path and query: the key comes
/// percent-encoded (`t%3Amd%3A16`, as `convertFileSrc` writes it).
fn parse(path: &str, query: Option<&str>) -> Option<(String, f64)> {
    let key = percent_decode(path.trim_start_matches('/'))?;
    let scale = query
        .into_iter()
        .flat_map(|q| q.split('&'))
        .find_map(|p| p.strip_prefix("scale="))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(1.0);
    Some((key, scale))
}

/// `%XX` escapes decoded; `None` for a text that is not ASCII once decoded (no key is).
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out.is_ascii()
        .then(|| String::from_utf8(out).ok())
        .flatten()
}

/// The answer: the PNG, kept by the WebView for good (a key never changes its picture: a
/// changed file has another key); or 404, not kept, so that the picture is asked again
/// when its row is drawn again.
fn answer(png: Option<Png>) -> Response<Vec<u8>> {
    let built = match png {
        Some(png) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/png")
            .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
            .body(png.to_vec()),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CACHE_CONTROL, "no-store")
            .body(Vec::new()),
    };
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

/// How long a request may wait for its picture before the trace says `timeout`.
const LATE: Duration = Duration::from_secs(10);

/// One line of the trace for a request answered: `trace: icon t:md:16 200 3 ms`.
fn answered_line(key: &str, status: u16, ms: u128) -> String {
    format!("trace: icon {key} {status} {ms} ms")
}

/// One line of the trace for a request still without an answer after [`LATE`].
fn timeout_line(key: &str, ms: u128) -> String {
    format!("trace: icon {key} timeout {ms} ms")
}

/// A request the trace follows.
struct Asked {
    key: String,
    at: Instant,
    /// Logged as `timeout` already.
    late: bool,
}

/// The `HOLD_TRACE=1` log of the protocol: each request with its key, its status and its
/// time; a request without an answer after [`LATE`] is logged `timeout` (when the next
/// request comes or is answered), and again with its status if it is answered at last.
pub struct IconTrace {
    log: Box<dyn Fn(&str) + Send + Sync>,
    asked: Mutex<HashMap<u64, Asked>>,
    next: AtomicU64,
}

impl IconTrace {
    /// A trace writing its lines with `log`.
    pub fn new(log: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self {
            log: Box::new(log),
            asked: Mutex::default(),
            next: AtomicU64::new(0),
        }
    }

    /// A request for `key` came: its number, for [`IconTrace::answered`].
    fn asked(&self, key: &str) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                id,
                Asked {
                    key: key.to_string(),
                    at: Instant::now(),
                    late: false,
                },
            );
        self.sweep(LATE);
        id
    }

    /// Request `id` was answered with `status`.
    fn answered(&self, id: u64, status: u16) {
        let asked = self
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        if let Some(a) = asked {
            (self.log)(&answered_line(&a.key, status, a.at.elapsed().as_millis()));
        }
        self.sweep(LATE);
    }

    /// Logs `timeout` for each request waiting longer than `late`, once.
    fn sweep(&self, late: Duration) {
        let lines: Vec<String> = {
            let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked
                .values_mut()
                .filter(|a| !a.late && a.at.elapsed() >= late)
                .map(|a| {
                    a.late = true;
                    timeout_line(&a.key, a.at.elapsed().as_millis())
                })
                .collect()
        };
        for line in lines {
            (self.log)(&line);
        }
    }
}

/// The protocol's handler.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let parsed = parse(request.uri().path(), request.uri().query());
    let trace = ctx
        .app_handle()
        .try_state::<Arc<IconTrace>>()
        .map(|t| t.inner().clone());
    let id = trace
        .as_ref()
        .map(|t| t.asked(parsed.as_ref().map_or(request.uri().path(), |p| &p.0)));
    let respond = move |png: Option<Png>| {
        if let (Some(trace), Some(id)) = (&trace, id) {
            trace.answered(id, if png.is_some() { 200 } else { 404 });
        }
        responder.respond(answer(png));
    };
    let Some((key, scale)) = parsed else {
        return respond(None);
    };
    let Some(icons) = ctx.app_handle().try_state::<Arc<Icons>>() else {
        return respond(None);
    };
    icons.get(&key, scale, Box::new(respond));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_names_its_key_and_its_scale() {
        assert_eq!(
            parse("/t%3Amd%3A16", Some("scale=1.5")),
            Some(("t:md:16".to_string(), 1.5))
        );
        assert_eq!(
            parse("/f%3A00ff00ff00ff00ff%3A16", None),
            Some(("f:00ff00ff00ff00ff:16".to_string(), 1.0))
        );
        assert_eq!(parse("/t:md:16", Some("x=1&scale=2")).unwrap().1, 2.0);
        assert_eq!(parse("/t%3", None), None, "a broken escape");
        assert_eq!(parse("/%C3%A9", None), None, "no key is anything but ASCII");
    }

    /// The trace's lines, kept by the test.
    fn traced() -> (IconTrace, Arc<Mutex<Vec<String>>>) {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = lines.clone();
        (
            IconTrace::new(move |l| kept.lock().unwrap().push(l.to_string())),
            lines,
        )
    }

    #[test]
    fn the_trace_logs_each_request_with_its_status_and_its_time() {
        let (trace, lines) = traced();
        let a = trace.asked("t:md:16");
        let b = trace.asked("m:0123456789abcdef:96x80");
        trace.answered(a, 200);
        trace.answered(b, 404);
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("trace: icon t:md:16 200 "),
            "{}",
            lines[0]
        );
        assert!(lines[0].ends_with(" ms"));
        assert!(lines[1].starts_with("trace: icon m:0123456789abcdef:96x80 404 "));
    }

    #[test]
    fn a_request_without_an_answer_is_logged_as_a_timeout_once() {
        let (trace, lines) = traced();
        let id = trace.asked("m:0123456789abcdef:96x80");
        trace.sweep(Duration::ZERO);
        trace.sweep(Duration::ZERO);
        assert_eq!(lines.lock().unwrap().len(), 1, "once");
        assert!(
            lines.lock().unwrap()[0].starts_with("trace: icon m:0123456789abcdef:96x80 timeout ")
        );
        // answered at last: logged with its status
        trace.answered(id, 200);
        assert!(lines.lock().unwrap()[1].contains(" 200 "));
    }

    #[test]
    fn a_picture_is_kept_and_its_absence_is_not() {
        let ok = answer(Some(Png::from(vec![1u8, 2, 3])));
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(ok.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(ok.body(), &vec![1, 2, 3]);
        let none = answer(None);
        assert_eq!(none.status(), StatusCode::NOT_FOUND);
        assert_eq!(none.headers()[header::CACHE_CONTROL], "no-store");
    }
}
