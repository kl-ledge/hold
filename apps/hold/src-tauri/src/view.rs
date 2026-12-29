//! The `hold-view` protocol: what the quick view and the viewer show, as pictures.
//!
//! - `hold-view://localhost/<token>/image`: the image;
//! - `hold-view://localhost/<token>/page/<n>?width=<px>`: page `n` (from 0) of the PDF, as a
//!   PNG `px` pixels wide;
//! - `hold-view://localhost/<token>/media`: the video or the sound, by pieces of at most 1 MiB,
//!   as its `Range` header asks (decision 170).
//!
//! (`http://hold-view.localhost/…` on Windows.) The view never names a file: the token is
//! the one the snapshot gives with the content shown, and any other is answered 404, as is
//! any other address. Asynchronous, as `hold-icon`: the window's thread only reads the
//! address, the preview service (`hold_engine::preview`) answers from its threads.

use hold_core::state::ViewToken;
use hold_engine::hub::Hub;
use hold_engine::preview::{MediaAnswer, MediaRespond, Picture, Respond};
use tauri::http::{Request, Response, StatusCode, header};
use tauri::{Manager, Runtime, UriSchemeContext, UriSchemeResponder};

/// The scheme's name.
pub const SCHEME: &str = "hold-view";

/// What a request asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Image(ViewToken),
    Page {
        token: ViewToken,
        page: u32,
        width: u32,
    },
    Media(ViewToken),
}

/// The request of a URI's path and query, written exactly as this module says; `None` for
/// anything else.
fn parse(path: &str, query: Option<&str>) -> Option<Ask> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let token = ViewToken(number(parts.next()?)?);
    let ask = match (parts.next()?, query) {
        ("image", None) => Ask::Image(token),
        ("media", None) => Ask::Media(token),
        ("page", Some(query)) => Ask::Page {
            token,
            page: number(parts.next()?)?,
            width: number(query.strip_prefix("width=")?)?,
        },
        _ => return None,
    };
    parts.next().is_none().then_some(ask)
}

/// A number in digits only (`parse` alone takes a `+` too).
fn number<T: std::str::FromStr>(text: &str) -> Option<T> {
    let digits = text.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| text.parse().ok()).flatten()
}

/// An SVG opened as a page of its own, not drawn as an image, would run its scripts: it may do
/// nothing but style itself and draw the pictures and fonts it holds.
const CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; sandbox";

/// The answer: the picture, or 404; never kept by the WebView, whose memory would hold what
/// a preview showed long after it closed.
fn answer(picture: Option<Picture>) -> Response<Vec<u8>> {
    let built = Response::builder()
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_SECURITY_POLICY, CSP);
    let built = match picture {
        Some(p) => built
            .header(header::CONTENT_TYPE, p.mime)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .body(p.bytes.to_vec()),
        None => built.status(StatusCode::NOT_FOUND).body(Vec::new()),
    };
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

/// The answer to a piece of a video or a sound: `206` with its range, `416` for a range outside
/// the file, `404` when there is none; never kept by the WebView either.
fn media_answer(answer: Option<MediaAnswer>) -> Response<Vec<u8>> {
    let built = Response::builder()
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_SECURITY_POLICY, CSP);
    let built = match answer {
        Some(MediaAnswer::Part {
            mime,
            start,
            total,
            bytes,
        }) => {
            let end = start + bytes.len() as u64 - 1;
            built
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .header(header::ACCEPT_RANGES, "bytes")
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{total}"),
                )
                .header(header::CONTENT_LENGTH, bytes.len())
                .body(bytes)
        }
        Some(MediaAnswer::Unsatisfiable { total }) => built
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total}"))
            .body(Vec::new()),
        None => built.status(StatusCode::NOT_FOUND).body(Vec::new()),
    };
    built.unwrap_or_else(|_| Response::new(Vec::new()))
}

/// The protocol's handler.
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let hub = ctx.app_handle().try_state::<Hub>();
    let previews = hub.as_ref().and_then(|hub| hub.previews());
    let ask = parse(request.uri().path(), request.uri().query());
    if let Some(Ask::Media(token)) = ask {
        let respond: MediaRespond = Box::new(move |piece| responder.respond(media_answer(piece)));
        let range = request.headers().get(header::RANGE);
        // (a header that is not text is no range: refused as one outside the file)
        let range = range.map(|r| r.to_str().unwrap_or(""));
        return match previews {
            Some(previews) => previews.media(token, range, respond),
            None => respond(None),
        };
    }
    let respond: Respond = Box::new(move |picture| responder.respond(answer(picture)));
    match (previews, ask) {
        (Some(previews), Some(Ask::Image(token))) => previews.image(token, respond),
        (Some(previews), Some(Ask::Page { token, page, width })) => {
            previews.page(token, page, width, respond);
        }
        _ => respond(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn parses_image_and_page() {
        let token = ViewToken(12);
        assert_eq!(parse("/12/image", None), Some(Ask::Image(token)));
        let page = Ask::Page {
            token,
            page: 0,
            width: 960,
        };
        assert_eq!(parse("/12/page/0", Some("width=960")), Some(page));
        assert_eq!(parse("/12/media", None), Some(Ask::Media(token)));
    }

    #[test]
    fn refuses_anything_else() {
        for path in [
            "",
            "/",
            "/12",
            "/12/",
            "/image",
            "/12/image/",
            "/12/image/x",
            "/12/text",
            "//12/image",
            "/-1/image",
            "/+1/image",
            "/ 1/image",
            "/1.0/image",
            "/99999999999999999999/image",
            "/12/../image",
            "/../12/image",
            "/12/..",
            "/12%2Fimage",
            "/C:/Windows/win.ini",
            "/C%3A%5CWindows%5Cwin.ini",
            r"/12/C:\Windows\win.ini",
        ] {
            assert_eq!(parse(path, None), None, "{path}");
            assert_eq!(parse(path, Some("width=960")), None, "{path}");
        }
        assert_eq!(parse("/12/image", Some("path=x")), None);
        for (path, query) in [
            ("/12/media", Some("")),
            ("/12/media", Some("x=1")),
            ("/12/media/", None),
            ("/12/media/0", None),
            ("/media", None),
        ] {
            assert_eq!(parse(path, query), None, "{path} {query:?}");
        }
        for (path, query) in [
            ("/12/page/0", None),
            ("/12/page/0", Some("")),
            ("/12/page/0", Some("width=")),
            ("/12/page/0", Some("width=-1")),
            ("/12/page/0", Some("width=960&x=1")),
            ("/12/page/0", Some("w=960")),
            ("/12/page/-1", Some("width=960")),
            ("/12/page/", Some("width=960")),
            ("/12/page", Some("width=960")),
            ("/12/page/0/1", Some("width=960")),
        ] {
            assert_eq!(parse(path, query), None, "{path} {query:?}");
        }
    }

    #[test]
    fn nothing_is_kept_by_the_view() {
        let found = answer(Some(Picture {
            mime: "image/svg+xml",
            bytes: Arc::from(&b"<svg/>"[..]),
        }));
        assert_eq!(found.status(), StatusCode::OK);
        assert_eq!(found.headers()[header::CONTENT_TYPE], "image/svg+xml");
        assert_eq!(found.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(found.body(), b"<svg/>");
        let none = answer(None);
        assert_eq!(none.status(), StatusCode::NOT_FOUND);
        assert_eq!(none.headers()[header::CACHE_CONTROL], "no-store");
        // opened as a page, a picture (an SVG) runs nothing and loads nothing
        for answered in [found, none] {
            assert_eq!(
                answered.headers()[header::CONTENT_SECURITY_POLICY],
                "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; sandbox"
            );
        }
    }

    /// The Content-Security-Policy lets the protocol draw images and play videos and sounds,
    /// and nothing else (decision 170).
    #[test]
    fn the_csp_opens_to_images_and_media_only() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        for csp in ["csp", "devCsp"] {
            let rules = conf["app"]["security"][csp].as_object().unwrap();
            for (rule, value) in rules {
                let open = value.as_str().unwrap().contains(SCHEME);
                assert_eq!(
                    open,
                    rule == "img-src" || rule == "media-src",
                    "{csp} {rule}"
                );
            }
            let media = rules["media-src"].as_str().unwrap();
            // ('self': the clips of « Quoi de neuf », built into the app)
            assert_eq!(
                media, "'self' http://hold-view.localhost hold-view:",
                "{csp}"
            );
        }
    }

    #[test]
    fn a_piece_is_a_206_with_its_range() {
        let piece = media_answer(Some(MediaAnswer::Part {
            mime: "video/mp4",
            start: 100,
            total: 5000,
            bytes: vec![7; 50],
        }));
        assert_eq!(piece.status(), StatusCode::PARTIAL_CONTENT);
        let headers = piece.headers();
        assert_eq!(headers[header::CONTENT_TYPE], "video/mp4");
        assert_eq!(headers[header::CONTENT_RANGE], "bytes 100-149/5000");
        assert_eq!(headers[header::CONTENT_LENGTH], "50");
        assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(piece.body(), &vec![7; 50]);
    }

    #[test]
    fn a_range_outside_is_a_416_and_nothing_a_404() {
        let outside = media_answer(Some(MediaAnswer::Unsatisfiable { total: 5000 }));
        assert_eq!(outside.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(outside.headers()[header::CONTENT_RANGE], "bytes */5000");
        assert!(outside.body().is_empty());
        let none = media_answer(None);
        assert_eq!(none.status(), StatusCode::NOT_FOUND);
        assert_eq!(none.headers()[header::CACHE_CONTROL], "no-store");
        assert!(none.body().is_empty());
    }
}
