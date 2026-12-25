//! An intent acts once. When the answer to a request is lost, Tauri's script sends the request
//! again (`ipc-protocol.js`), though its command may have run. So each page numbers its intents
//! (`src/lib/intentOrder.ts`), in the header [`HEADER`], `<page> <number>`, and one already
//! passed is not run again.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use tauri::Runtime;
use tauri::ipc::Invoke;

/// The page's id, drawn as it loads, then the intent's number.
const HEADER: &str = "Hold-Intent";

/// What to do with a request.
#[derive(Debug, PartialEq, Eq)]
enum Turn {
    /// New, or without a number.
    Run,
    /// The last one again: it ran.
    Repeated,
    /// A later one of its page came first.
    Late,
}

/// The page of each webview, by label, and its last intent's number.
#[derive(Default)]
struct Turns(Mutex<HashMap<String, (String, u64)>>);

impl Turns {
    /// Another page in the same webview (loaded again, its window opened again) starts again. A
    /// header that does not read counts as none: a fault of ours must cost this guard, not the
    /// keyboard.
    fn turn(&self, webview: &str, header: Option<&str>) -> Turn {
        let read = header.and_then(|h| h.split_once(' '));
        let Some((page, Ok(number))) = read.map(|(page, n)| (page, n.parse::<u64>())) else {
            return Turn::Run;
        };
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((known, passed)) = last.get(webview)
            && known == page
            && number <= *passed
        {
            return if number == *passed {
                Turn::Repeated
            } else {
                Turn::Late
            };
        }
        last.insert(webview.to_string(), (page.to_string(), number));
        Turn::Run
    }
}

/// `handler`, but for the intents already passed. On the window's thread: a look in a small table.
pub fn once<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    let turns = Turns::default();
    move |invoke| {
        let message = &invoke.message;
        let header = message.headers().get(HEADER).and_then(|h| h.to_str().ok());
        match turns.turn(message.webview_ref().label(), header) {
            // (the page needs its answer, and the same choice made twice is the same)
            Turn::Repeated if message.command() != "dialog_format" => invoke.resolver.resolve(()),
            Turn::Late => invoke.resolver.reject("late: a later intent came first"),
            Turn::Run | Turn::Repeated => return handler(invoke),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_intent_passes_once_and_never_after_a_later_one() {
        let turns = Turns::default();
        let turn = |header| turns.turn("main", Some(header));
        assert_eq!(turn("a 1"), Turn::Run);
        assert_eq!(turn("a 1"), Turn::Repeated);
        assert_eq!(turn("a 2"), Turn::Run);
        // (one that never came holds nothing)
        assert_eq!(turn("a 4"), Turn::Run);
        assert_eq!(turn("a 3"), Turn::Late);
        assert_eq!(turn("a 4"), Turn::Repeated);
        assert_eq!(turn("a 10"), Turn::Run);
    }

    #[test]
    fn a_page_loaded_again_starts_again() {
        let turns = Turns::default();
        assert_eq!(turns.turn("settings", Some("a 7")), Turn::Run);
        assert_eq!(turns.turn("settings", Some("b 1")), Turn::Run);
        assert_eq!(turns.turn("settings", Some("b 1")), Turn::Repeated);
        assert_eq!(turns.turn("settings", Some("b 2")), Turn::Run);
    }

    #[test]
    fn each_window_has_its_own_numbers() {
        let turns = Turns::default();
        assert_eq!(turns.turn("main", Some("a 5")), Turn::Run);
        assert_eq!(turns.turn("settings", Some("b 1")), Turn::Run);
        assert_eq!(turns.turn("main", Some("a 6")), Turn::Run);
        assert_eq!(turns.turn("settings", Some("b 1")), Turn::Repeated);
    }

    #[test]
    fn a_request_without_a_number_that_reads_always_passes() {
        let turns = Turns::default();
        for header in [None, Some(""), Some("a"), Some("a x"), Some("a -1")] {
            assert_eq!(turns.turn("main", header), Turn::Run);
            assert_eq!(turns.turn("main", header), Turn::Run);
        }
        // (nor does it change what was passed)
        assert_eq!(turns.turn("main", Some("a 1")), Turn::Run);
        assert_eq!(turns.turn("main", Some("a x")), Turn::Run);
        assert_eq!(turns.turn("main", Some("a 1")), Turn::Repeated);
    }
}
