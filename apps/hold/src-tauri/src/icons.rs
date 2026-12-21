//! The `hold-icon` protocol: `hold-icon://localhost/<key>?scale=<ratio>`
//! (`http://hold-icon.localhost/…` on Windows) answers a row's picture as PNG.
//!
//! Asynchronous: the handler only reads the request and hands the key to the icon service
//! (`hold_engine::icons`), whose workers answer later. No shell work and no disk on the
//! window's thread, nor under the state's lock. A key whose picture does not come (no
//! picture, a painting dropped by a navigation) is answered 404, so that the view keeps its
//! stand-in.

use std::sync::Arc;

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

/// The protocol's handler.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let Some((key, scale)) = parse(request.uri().path(), request.uri().query()) else {
        return responder.respond(answer(None));
    };
    let Some(icons) = ctx.app_handle().try_state::<Arc<Icons>>() else {
        return responder.respond(answer(None));
    };
    icons.get(
        &key,
        scale,
        Box::new(move |png| responder.respond(answer(png))),
    );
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
