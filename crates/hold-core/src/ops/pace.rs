// Copyright (c) 2026 Özer Güzel (gelenmedya). MIT License: see vendor/rustyfiles/LICENSE.
// From rustyfiles crates/rf-core/src/transfer.rs at 00303a5, adapted for Hold.

//! The pace of an operation under way: the speed smoothed over 4 s, the time left, and the
//! life of a card in the copies window (it shows after 600 ms, stays 4 s once done). Nothing
//! here reads the clock: times come in as seconds or milliseconds. Hold adds the French
//! writing of a speed and a time left.

use std::collections::VecDeque;

use crate::format::NBSP;

/// How far back the average looks. Long enough that one fast burst (a small file landing in
/// the disk cache) or one slow stretch (a folder of tiny files) does not make the number jump,
/// short enough that it follows a real change within a few seconds.
pub const SPEED_WINDOW_SECS: f64 = 4.0;

/// A rate is not given before the samples span this long: two reports 20 ms apart say nothing.
const MIN_SPAN_SECS: f64 = 0.75;

/// With no new report for this long the operation has stalled and the rate is 0.
const STALL_SECS: f64 = 1.5;

/// A time left past this is not an estimate worth showing.
const MAX_ETA_SECS: f64 = 100.0 * 3600.0;

/// A moving average of how fast a counter (bytes, or the engine's own units) grows.
#[derive(Debug, Clone, Default)]
pub struct SpeedMeter {
    /// (time in seconds since the operation began, counter), oldest first.
    samples: VecDeque<(f64, u64)>,
    last_done: u64,
    paused: bool,
    /// The whole run's average: the counter and the seconds of the stretches already behind a pause, and where the running
    /// stretch began (time, counter). Waiting does not count.
    run_done: u64,
    run_secs: f64,
    stretch: Option<(f64, u64)>,
}

impl SpeedMeter {
    /// A progress report. A counter that goes backwards (a new phase starts counting again)
    /// starts the average over. Times that go backwards are ignored.
    pub fn push(&mut self, t: f64, done: u64) {
        if self.paused {
            return;
        }
        if let Some(&(lt, ld)) = self.samples.back() {
            if t < lt {
                return;
            }
            if done < ld {
                self.samples.clear();
                // a new phase counts from 0 again: so does the run's average
                (self.run_done, self.run_secs, self.stretch) = (0, 0.0, None);
            }
        }
        if self.stretch.is_none() {
            self.stretch = Some((t, done));
        }
        self.last_done = done;
        self.samples.push_back((t, done));
        // keep exactly one sample at or before the window's start: it is the average's base
        let cutoff = t - SPEED_WINDOW_SECS;
        while self.samples.len() >= 2 && self.samples[1].0 <= cutoff {
            self.samples.pop_front();
        }
    }

    /// The operation waits: no rate, and the waiting time must not drag the average down later.
    pub fn pause(&mut self) {
        if !self.paused
            && let (Some((t0, d0)), Some(&(t1, _))) = (self.stretch.take(), self.samples.back())
        {
            self.run_done += self.last_done.saturating_sub(d0);
            self.run_secs += (t1 - t0).max(0.0);
        }
        self.paused = true;
    }

    /// Carries on at `t`: the average starts over from the counter as it was.
    pub fn resume(&mut self, t: f64) {
        if self.paused {
            self.paused = false;
            self.samples.clear();
            self.samples.push_back((t, self.last_done));
            self.stretch = Some((t, self.last_done));
        }
    }

    /// Units per second over the whole run up to `now`, the time spent paused or waiting left out: a calm number to read, where
    /// [`rate`](Self::rate) follows the last few seconds (a Reddit comment: "the copy speed should show the average speed, not the
    /// current speed that keeps refreshing"). `None` while paused or in the first two seconds.
    pub fn average(&self, now: f64) -> Option<f64> {
        if self.paused {
            return None;
        }
        let (t0, d0) = self.stretch?;
        let secs = self.run_secs + (now - t0).max(0.0);
        let done = self.run_done + self.last_done.saturating_sub(d0);
        (secs >= 2.0).then_some(done as f64 / secs)
    }

    /// Whether it is paused.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Units per second over the last [`SPEED_WINDOW_SECS`] ending at `now`. `None` while paused or
    /// while there is too little to go on; `Some(0.0)` once reports have stopped coming.
    pub fn rate(&self, now: f64) -> Option<f64> {
        if self.paused {
            return None;
        }
        let &(end_t, end_d) = self.samples.back()?;
        let cutoff = now - SPEED_WINDOW_SECS;
        let at = self.samples.partition_point(|s| s.0 <= cutoff);
        let (base_t, base_d) = if at == 0 {
            // the whole run so far is inside the window
            *self.samples.front()?
        } else {
            // the counter as it was at the window's start: between two close reports it is
            // interpolated; across a silence it stayed where it was (the next report is what
            // moved it, and that movement belongs to the window it arrived in)
            let (t0, d0) = self.samples[at - 1];
            let d = match self.samples.get(at) {
                Some(&(t1, d1)) if t1 - t0 <= STALL_SECS => {
                    d0 + (d1.saturating_sub(d0) as f64 * (cutoff - t0) / (t1 - t0)) as u64
                }
                _ => d0,
            };
            (cutoff, d)
        };
        if now - end_t >= STALL_SECS {
            // nothing came for a while: the average runs out to 0 as the old samples leave the window
            let span = (now - base_t).max(MIN_SPAN_SECS);
            return Some(if base_t >= end_t {
                0.0
            } else {
                end_d.saturating_sub(base_d) as f64 / span
            });
        }
        let span = now.max(end_t) - base_t;
        if end_t <= base_t || span < MIN_SPAN_SECS {
            return None;
        }
        Some(end_d.saturating_sub(base_d) as f64 / span)
    }
}

/// Seconds left at `rate` units a second with `remaining` units to go. `None` when it cannot be
/// said: nothing left, no (or a zero) rate, or an absurdly long time.
pub fn eta_secs(remaining: u64, rate: Option<f64>) -> Option<f64> {
    let rate = rate?;
    if remaining == 0
        || rate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
        || !rate.is_finite()
    {
        return None;
    }
    let s = remaining as f64 / rate;
    (s.is_finite() && s <= MAX_ETA_SECS).then_some(s)
}

/// A card appears this long after an operation starts, so a short one never flashes it.
pub const CARD_APPEAR_MS: u64 = 600;
/// A finished copy's card stays this long (with "open the destination" and "undo").
pub const CARD_DONE_MS: u64 = 4000;
/// A cancelled one's, shorter: nothing is left to act on.
pub const CARD_CANCELLED_MS: u64 = 2000;

/// How an operation ended, for its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Everything done.
    Done,
    /// Cancelled by its button.
    Cancelled,
    /// Ended with items not done, or nothing done: the card stays until « Fermer ».
    Failed,
}

/// What a card needs to know of an operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardIn {
    /// `None` while it runs.
    pub outcome: Option<Outcome>,
    /// Milliseconds since it started (while it runs), or how long it ran (once it ended).
    pub ran_ms: u64,
    /// Milliseconds since it ended (0 while it runs).
    pub since_end_ms: u64,
    /// Waiting for an answer.
    pub asking: bool,
    /// The user sent the card away.
    pub dismissed: bool,
    /// Its result is what was asked for (a test): it stays until sent away, however short it was.
    pub stays: bool,
}

/// Where a card stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Not shown.
    Hidden,
    /// Shown, the operation under way.
    Running,
    /// A question: the card does not wait for the delay, the operation is stopped on it.
    Asking,
    /// Shown with its result.
    Result(Outcome),
}

/// The stage of a card now.
pub fn card_stage(c: &CardIn) -> Stage {
    if c.dismissed {
        return Stage::Hidden;
    }
    match c.outcome {
        None if c.asking => Stage::Asking,
        None if c.ran_ms >= CARD_APPEAR_MS => Stage::Running,
        None => Stage::Hidden,
        // a failure always says so, however short the operation was; it stays until sent away
        Some(Outcome::Failed) => Stage::Result(Outcome::Failed),
        Some(Outcome::Done) if c.stays => Stage::Result(Outcome::Done),
        // the result of an operation whose card never showed would be a flash out of nowhere
        Some(_) if c.ran_ms < CARD_APPEAR_MS => Stage::Hidden,
        Some(Outcome::Done) if c.since_end_ms < CARD_DONE_MS => Stage::Result(Outcome::Done),
        Some(Outcome::Cancelled) if c.since_end_ms < CARD_CANCELLED_MS => {
            Stage::Result(Outcome::Cancelled)
        }
        Some(_) => Stage::Hidden,
    }
}

/// A speed as a card writes it: `184 Mo/s`, `4,2 Mo/s`, `512 o/s` (base 1024, a decimal
/// under 10 only, a no-break space before the unit).
pub fn speed_fr(bytes_per_sec: f64) -> String {
    const UNITS: [&str; 5] = ["o/s", "Ko/s", "Mo/s", "Go/s", "To/s"];
    let mut value = bytes_per_sec.max(0.0);
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit > 0 && value < 9.95 {
        let tenths = (value * 10.0).round() as u64;
        format!("{},{}{NBSP}{}", tenths / 10, tenths % 10, UNITS[unit])
    } else {
        format!("{}{NBSP}{}", value.round() as u64, UNITS[unit])
    }
}

/// A time left as a card writes it: `0:41`, `12:05`, `1:02:05`.
pub fn eta_fr(secs: f64) -> String {
    let s = secs.max(0.0).ceil() as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_is_smoothed_and_gives_a_time_left() {
        let mut m = SpeedMeter::default();
        assert_eq!(m.rate(0.0), None);
        for i in 0..=10 {
            m.push(f64::from(i) * 0.5, i as u64 * 100 * 1024 * 1024);
        }
        let rate = m.rate(5.0).expect("a rate");
        assert!((rate - 200.0 * 1024.0 * 1024.0).abs() < 1.0, "{rate}");
        assert_eq!(speed_fr(rate), format!("200{NBSP}Mo/s"));
        let eta = eta_secs(41 * 200 * 1024 * 1024, Some(rate)).unwrap();
        assert_eq!(eta_fr(eta), "0:41");
        m.pause();
        assert_eq!(m.rate(5.5), None, "paused: no rate");
        assert!(m.is_paused());
    }

    #[test]
    fn speeds_and_times_in_french() {
        assert_eq!(speed_fr(184.0 * 1024.0 * 1024.0), format!("184{NBSP}Mo/s"));
        assert_eq!(speed_fr(4.2 * 1024.0 * 1024.0), format!("4,2{NBSP}Mo/s"));
        assert_eq!(speed_fr(512.0), format!("512{NBSP}o/s"));
        assert_eq!(eta_fr(41.0), "0:41");
        assert_eq!(eta_fr(725.0), "12:05");
        assert_eq!(eta_fr(3725.0), "1:02:05");
        assert_eq!(eta_secs(0, Some(1.0)), None);
        assert_eq!(eta_secs(10, None), None);
    }

    #[test]
    fn a_card_shows_after_600_ms_and_stays_4_s_once_done() {
        let card = |outcome, ran_ms, since_end_ms| CardIn {
            outcome,
            ran_ms,
            since_end_ms,
            asking: false,
            dismissed: false,
            stays: false,
        };
        assert_eq!(card_stage(&card(None, 599, 0)), Stage::Hidden);
        assert_eq!(card_stage(&card(None, 600, 0)), Stage::Running);
        assert_eq!(
            card_stage(&card(Some(Outcome::Done), 700, 3999)),
            Stage::Result(Outcome::Done)
        );
        assert_eq!(
            card_stage(&card(Some(Outcome::Done), 700, 4000)),
            Stage::Hidden
        );
        assert_eq!(
            card_stage(&card(Some(Outcome::Done), 100, 0)),
            Stage::Hidden
        );
        assert_eq!(
            card_stage(&card(Some(Outcome::Failed), 100, 99_000)),
            Stage::Result(Outcome::Failed)
        );
    }
}
