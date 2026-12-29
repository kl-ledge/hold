//! The clips of « Quoi de neuf » by ranges. Tauri serves the application's own files whole, with a
//! plain `200`, whatever `Range` asks: the WebView then cannot move in a video, and a click on its
//! bar starts it again. Each window that shows the clips has [`by_range`] finish Tauri's answer.

use std::borrow::Cow;

use hold_engine::preview::{Portion, portion};
use tauri::http::{HeaderValue, Method, Request, Response, StatusCode, header};

/// Makes Tauri's answer for a clip the one its `Range` header asks: `206` with the bytes of one
/// range, `416` for a range outside the clip, all of it otherwise, saying that ranges are served.
/// Tauri's own headers stay, and any other answer is left as it is.
pub fn by_range(request: Request<Vec<u8>>, response: &mut Response<Cow<'static, [u8]>>) {
    // (for a clip that is not there Tauri answers `index.html`, `200` too)
    let is_video = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|mime| mime.as_bytes().starts_with(b"video/"));
    if request.method() != Method::GET
        || !request.uri().path().ends_with(".webm")
        || response.status() != StatusCode::OK
        || !is_video
    {
        return;
    }
    let total = response.body().len();
    let range = request.headers().get(header::RANGE);
    let asked = portion(range.and_then(|r| r.to_str().ok()), total as u64);
    let headers = response.headers_mut();
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    let (status, range, bytes) = match asked {
        Portion::Whole => return,
        // (both are below `total`, a usize)
        Portion::Part { start, last } => (
            StatusCode::PARTIAL_CONTENT,
            format!("bytes {start}-{last}/{total}"),
            start as usize..last as usize + 1,
        ),
        Portion::Outside => (
            StatusCode::RANGE_NOT_SATISFIABLE,
            format!("bytes */{total}"),
            0..0,
        ),
    };
    // (digits and signs: always a header's value)
    if let Ok(range) = HeaderValue::from_str(&range) {
        headers.insert(header::CONTENT_RANGE, range);
    }
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(bytes.len()));
    *response.status_mut() = status;
    let mut body = std::mem::take(response.body_mut()).into_owned();
    body.truncate(bytes.end);
    body.drain(..bytes.start);
    *response.body_mut() = Cow::Owned(body);
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIP: &str = "tauri://localhost/assets/exemple-1a2b.webm";
    const POLICY: &str = "default-src 'self'";

    /// Tauri's answer of ten bytes for `uri`, as [`by_range`] leaves it.
    fn ask(uri: &str, mime: &str, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
        let mut request = Request::get(uri);
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        let mut response = Response::builder()
            .header(
                header::ACCESS_CONTROL_ALLOW_ORIGIN,
                "http://tauri.localhost",
            )
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_SECURITY_POLICY, POLICY)
            .body(Cow::Borrowed(&b"0123456789"[..]))
            .unwrap();
        by_range(request.body(Vec::new()).unwrap(), &mut response);
        // (nothing of Tauri's is lost, whatever is answered)
        let headers = response.headers();
        assert_eq!(headers[header::CONTENT_SECURITY_POLICY], POLICY);
        assert_eq!(headers[header::CONTENT_TYPE], mime);
        assert_eq!(
            headers[header::ACCESS_CONTROL_ALLOW_ORIGIN],
            "http://tauri.localhost"
        );
        response
    }

    #[test]
    fn a_range_of_a_clip_is_a_206() {
        for (range, said, bytes) in [
            ("bytes=2-5", "bytes 2-5/10", &b"2345"[..]),
            ("bytes=0-", "bytes 0-9/10", b"0123456789"),
            ("bytes=7-", "bytes 7-9/10", b"789"),
            ("bytes=-3", "bytes 7-9/10", b"789"),
            ("bytes=8-99", "bytes 8-9/10", b"89"),
        ] {
            let got = ask(CLIP, "video/webm", Some(range));
            assert_eq!(got.status(), StatusCode::PARTIAL_CONTENT, "{range}");
            let headers = got.headers();
            assert_eq!(headers[header::CONTENT_RANGE], said);
            assert_eq!(headers[header::CONTENT_LENGTH], bytes.len().to_string());
            assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
            assert_eq!(got.body().as_ref(), bytes);
        }
    }

    #[test]
    fn a_range_outside_a_clip_is_a_416() {
        let got = ask(CLIP, "video/webm", Some("bytes=10-"));
        assert_eq!(got.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(got.headers()[header::CONTENT_RANGE], "bytes */10");
        assert_eq!(got.headers()[header::CONTENT_LENGTH], "0");
        assert!(got.body().is_empty());
    }

    #[test]
    fn a_clip_is_whole_without_one_range() {
        for range in [None, Some("bytes=5-2"), Some("bytes=0-1,4-5"), Some("x")] {
            let got = ask(CLIP, "video/webm", range);
            assert_eq!(got.status(), StatusCode::OK, "{range:?}");
            assert_eq!(got.headers()[header::ACCEPT_RANGES], "bytes");
            assert!(!got.headers().contains_key(header::CONTENT_RANGE));
            assert_eq!(got.body().len(), 10);
        }
    }

    /// The other files, and the page Tauri gives in the place of a clip that is not there.
    #[test]
    fn nothing_else_changes() {
        for (uri, mime) in [
            ("tauri://localhost/index.html", "text/html"),
            ("tauri://localhost/assets/index-1a2b.js", "text/javascript"),
            (CLIP, "text/html"),
        ] {
            let got = ask(uri, mime, Some("bytes=2-5"));
            assert_eq!(got.status(), StatusCode::OK, "{uri}");
            assert!(!got.headers().contains_key(header::ACCEPT_RANGES));
            assert_eq!(got.body().len(), 10);
        }
    }
}
