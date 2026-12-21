//! The lines hold-win writes to Hold's log (`HOLD_TRACE=1`): what rustyfiles' code sent to
//! `log::`. Nothing is written until the app gives a sink ([`set_sink`]), so the engine's
//! lines cost one atomic read when the trace is off.

use std::sync::OnceLock;

/// Where the lines go.
type Sink = Box<dyn Fn(&str) + Send + Sync>;

static SINK: OnceLock<Sink> = OnceLock::new();

/// Sends hold-win's lines to `sink` from now on. Only the first call counts: the app sets it
/// once at start when `HOLD_TRACE=1`.
pub fn set_sink(sink: impl Fn(&str) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(sink));
}

/// Whether a sink was given.
pub(crate) fn enabled() -> bool {
    SINK.get().is_some()
}

/// Writes one line to the sink, if there is one.
pub(crate) fn line(text: &str) {
    if let Some(sink) = SINK.get() {
        sink(text);
    }
}

/// `format!` into Hold's log, formatted only when the trace is on.
macro_rules! trace {
    ($($arg:tt)*) => {
        if $crate::trace::enabled() {
            $crate::trace::line(&format!($($arg)*));
        }
    };
}

pub(crate) use trace;
