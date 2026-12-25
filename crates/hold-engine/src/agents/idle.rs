//! When a Hold whose window never showed closes by itself. Pure: the caller gives the time.

use std::time::{Duration, Instant};

/// How long a Hold started for an agent stays once the last one left and nothing goes on.
pub const IDLE_EXIT: Duration = Duration::from_secs(300);

/// Counts the time without an agent, an operation or a question.
#[derive(Debug)]
pub struct IdleExit {
    limit: Duration,
    /// Since when nothing goes on; `None` before the first look.
    since: Option<Instant>,
}

impl IdleExit {
    /// Closes after `limit`.
    pub fn new(limit: Duration) -> Self {
        Self { limit, since: None }
    }

    /// Whether Hold is to close at `now`. While `busy` (an agent connected, an operation not over, a
    /// question) it never is, and the time counts from the last look that found it so; or from the
    /// first look, the start, when no agent came.
    pub fn check(&mut self, now: Instant, busy: bool) -> bool {
        if busy {
            self.since = Some(now);
            return false;
        }
        let since = *self.since.get_or_insert(now);
        now.saturating_duration_since(since) >= self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn idle_counts_from_the_last_agent() {
        let start = Instant::now();
        let mut idle = IdleExit::new(IDLE_EXIT);
        for s in 0..1000 {
            assert!(!idle.check(start + s * S, true), "{s} s, an agent is there");
        }
        assert!(!idle.check(start + 1000 * S, false));
        assert!(!idle.check(start + 1298 * S, false));
        assert!(idle.check(start + 1299 * S, false));

        // no agent ever came: from the start
        let mut idle = IdleExit::new(IDLE_EXIT);
        assert!(!idle.check(start, false));
        assert!(!idle.check(start + 299 * S, false));
        assert!(idle.check(start + 300 * S, false));
    }

    #[test]
    fn busy_starts_it_again() {
        let start = Instant::now();
        let mut idle = IdleExit::new(10 * S);
        assert!(!idle.check(start, false));
        assert!(!idle.check(start + 9 * S, false));
        assert!(!idle.check(start + 10 * S, true), "due, but busy");
        assert!(!idle.check(start + 11 * S, false));
        assert!(!idle.check(start + 19 * S, false));
        assert!(idle.check(start + 20 * S, false));
    }
}
