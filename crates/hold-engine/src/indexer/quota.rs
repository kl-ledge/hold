// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-win/src/indexer.rs at 00303a5, adapted for Hold.

//! The index's guards, as pure functions of the time: when a walk may start, when one is given
//! up, when an index is written. The clock and the idle time come from the source, so that the
//! tests walk every side without waiting.

use std::time::{Duration, Instant};

/// How long nobody has touched the keyboard or mouse before a walk that can wait starts (a walk
/// again while the old index answers, any walk of a hard drive). WHY (rustyfiles, 2026-11-23:
/// fans at full speed for days on an older PC with hard drives).
pub const IDLE_BEFORE_WALK: Duration = Duration::from_secs(60);

/// How long a walk of a volume without a change journal may run before it is given up: past
/// it, it is not making progress anyone can see, and walking on costs the drive, the CPU and
/// the fan (rustyfiles issue 2839: a volume busy for its own reasons kept a walk going for
/// hours). What was walked keeps answering.
pub const WALK_LIMIT: Duration = Duration::from_secs(5 * 60);

/// How long a root whose walk was given up is left alone before it is walked again.
pub const QUIET: Duration = Duration::from_secs(10 * 60);

/// How long the PC must have been idle for a root given up to be walked again before
/// [`QUIET`] has passed.
pub const QUIET_IDLE: Duration = Duration::from_secs(2 * 60);

/// How often a share or a cloud drive is walked again whole.
pub const REWALK_EVERY: Duration = Duration::from_secs(30 * 60);

/// How often an unchanged index's journal position is written (a few bytes in a file of its
/// own): a crash then reads at most that much of the journal again.
pub const POSITION_EVERY: Duration = Duration::from_secs(5 * 60);

/// How often a changed index is written whole (MBs on a busy drive: rustyfiles issue 2145
/// wrote it every ten minutes, 860 MB a day for a 6 MB index). A start catches up from the
/// journal; a clean stop writes it whole.
pub const WHOLE_EVERY: Duration = Duration::from_secs(30 * 60);

/// More folders changed than this since the last read: the journal is « lost », a walk is
/// cheaper than listing them all.
pub const MAX_FOLDERS: usize = 200_000;

/// Journal reads failing in a row before the root is walked again.
pub const UNREADABLE_LIMIT: u32 = 10;

/// How often what a first walk found so far is made searchable.
pub const PARTIAL_EVERY: Duration = Duration::from_secs(2);

/// Whether a walk may start, or must stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    /// Walk.
    Go,
    /// Not yet.
    Wait,
    /// The walk under way has run past [`WALK_LIMIT`]: cancel it.
    GiveUp,
}

/// Whether a walk that `can_wait` may start now, `given_up` being when the last walk of the
/// root was given up (if it was). `idle`: how long nobody touched the keyboard or mouse.
pub fn may_start(can_wait: bool, given_up: Option<Instant>, now: Instant, idle: Duration) -> Quota {
    if let Some(at) = given_up
        && now.saturating_duration_since(at) < QUIET
        && idle < QUIET_IDLE
    {
        return Quota::Wait;
    }
    if can_wait && idle < IDLE_BEFORE_WALK {
        return Quota::Wait;
    }
    Quota::Go
}

/// Whether a walk that started at `started` goes on (`bounded`: a volume without a journal;
/// a journaled walk is never given up, as its follow never floods).
pub fn walking(bounded: bool, started: Instant, now: Instant) -> Quota {
    if bounded && now.saturating_duration_since(started) >= WALK_LIMIT {
        Quota::GiveUp
    } else {
        Quota::Go
    }
}

/// What to write of an index now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Save {
    /// Nothing.
    Nothing,
    /// The journal position alone.
    Position,
    /// The whole index.
    Whole,
}

/// What to write of an index `changed` or not, written last `since` ago.
pub fn save_due(changed: bool, since: Duration) -> Save {
    if changed && since >= WHOLE_EVERY {
        Save::Whole
    } else if !changed && since >= POSITION_EVERY {
        Save::Position
    } else {
        Save::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_that_can_wait_waits_for_the_idle_pc() {
        let now = Instant::now();
        assert_eq!(may_start(false, None, now, Duration::ZERO), Quota::Go);
        assert_eq!(may_start(true, None, now, Duration::ZERO), Quota::Wait);
        assert_eq!(may_start(true, None, now, IDLE_BEFORE_WALK), Quota::Go);
    }

    #[test]
    fn a_root_given_up_is_left_alone_for_the_quiet_or_until_idle() {
        let now = Instant::now();
        assert_eq!(
            may_start(false, Some(now), now, Duration::ZERO),
            Quota::Wait
        );
        assert_eq!(
            may_start(false, Some(now), now + QUIET, Duration::ZERO),
            Quota::Go
        );
        assert_eq!(may_start(false, Some(now), now, QUIET_IDLE), Quota::Go);
    }

    #[test]
    fn only_a_walk_without_journal_is_given_up_at_the_limit() {
        let now = Instant::now();
        assert_eq!(walking(true, now, now + WALK_LIMIT), Quota::GiveUp);
        assert_eq!(walking(true, now, now + WALK_LIMIT / 2), Quota::Go);
        assert_eq!(walking(false, now, now + WALK_LIMIT * 3), Quota::Go);
    }

    #[test]
    fn position_every_5_min_whole_every_30() {
        let min = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(save_due(false, min(4)), Save::Nothing);
        assert_eq!(save_due(false, min(5)), Save::Position);
        assert_eq!(save_due(true, min(5)), Save::Nothing);
        assert_eq!(save_due(true, min(30)), Save::Whole);
    }
}
