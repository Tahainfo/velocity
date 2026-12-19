//! Adaptive concurrency controller: an explainable hill climber.
//!
//! * Starts at `min` connections.
//! * After every change it waits one *settle* window (new connections need a
//!   handshake and TCP slow start), then measures a window.
//! * If the step up bought ≥ `GAIN` more throughput it keeps climbing
//!   (doubling when the gain was large, otherwise +25%).
//! * If it bought less, the extra connections are released (revert) and the
//!   level becomes a temporary ceiling — more connections that do not add
//!   throughput only add server load.
//! * A rate-limit signal (429/503) halves the level immediately.
//! * While holding, a sustained throughput change (link got faster/slower)
//!   or ceiling expiry triggers a single +1 re-probe.

use velocity_core::SchedulerDecision;

const GAIN: f64 = 1.10;
const BIG_GAIN: f64 = 1.5;
// Ceilings and re-probing are wall-clock based so that changing the
// measurement window does not change how often a server is re-tested.
/// After "more connections did not help": don't retry that level for this long.
const REVERT_CEILING_MS: u64 = 15_000;
/// After a 429/503: the server told us its limit; respect it for this long.
const RATE_LIMIT_CEILING_MS: u64 = 60_000;
/// While holding steady, try one more connection this often.
const REPROBE_EVERY_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Last {
    None,
    Increase { from: usize },
    Decrease,
    Revert,
}

#[derive(Debug)]
pub struct AdaptiveController {
    pub min: usize,
    pub max: usize,
    target: usize,
    last: Last,
    baseline: Option<f64>,
    settle: bool,
    /// When false the caller (engine) handles settling by wall-clock time.
    internal_settle: bool,
    ceiling: Option<(usize, u64)>, // (level, until_ms)
    hold_windows: u32,
    last_change_ms: u64,
    probed: bool,
}

impl AdaptiveController {
    pub fn new(min: usize, max: usize, initial: Option<usize>) -> Self {
        let min = min.max(1);
        let max = max.max(min);
        let target = initial.unwrap_or(min).clamp(min, max);
        Self {
            min,
            max,
            target,
            last: Last::None,
            baseline: None,
            settle: true,
            internal_settle: true,
            ceiling: None,
            hold_windows: 0,
            last_change_ms: 0,
            probed: false,
        }
    }

    /// Let the caller decide when a measurement is valid after a change
    /// (the engine settles for max(window, 3 × time-to-first-byte)).
    pub fn with_external_settle(mut self) -> Self {
        self.internal_settle = false;
        self.settle = false;
        self
    }

    pub fn target(&self) -> usize {
        self.target
    }

    fn cap(&self, work_cap: usize) -> usize {
        let mut c = self.max.min(work_cap.max(1));
        if let Some((lvl, _)) = self.ceiling {
            c = c.min(lvl.max(self.min));
        }
        c.max(self.min.min(work_cap.max(1)))
    }

    fn change(
        &mut self,
        to: usize,
        last: Last,
        now_ms: u64,
        tput: f64,
        reason: String,
    ) -> Option<SchedulerDecision> {
        if to == self.target {
            return None;
        }
        let d = SchedulerDecision {
            at_ms: now_ms,
            from: self.target,
            to,
            throughput_bps: tput,
            reason,
        };
        self.target = to;
        self.last = last;
        self.settle = self.internal_settle;
        self.hold_windows = 0;
        self.last_change_ms = now_ms;
        Some(d)
    }

    /// Feed one measurement window. `work_cap` bounds useful parallelism.
    pub fn on_window(
        &mut self,
        tput: f64,
        work_cap: usize,
        now_ms: u64,
    ) -> Option<SchedulerDecision> {
        if let Some((lvl, until)) = self.ceiling {
            self.ceiling = if now_ms >= until {
                None
            } else {
                Some((lvl, until))
            };
        }
        if self.settle {
            self.settle = false;
            return None;
        }
        let cap = self.cap(work_cap);
        if self.target > cap && work_cap < self.target {
            // little work left: shed connections we cannot use
            return self.change(
                cap,
                Last::Decrease,
                now_ms,
                tput,
                format!("only enough work left for {cap}"),
            );
        }
        let mbps = tput * 8.0 / 1e6;
        match (self.last, self.baseline) {
            (Last::Increase { from }, Some(base)) if base > 0.0 => {
                let gain = tput / base;
                if gain >= GAIN {
                    self.baseline = Some(tput);
                    let step = if gain >= BIG_GAIN {
                        self.target
                    } else {
                        (self.target / 4).max(1)
                    };
                    let to = (self.target + step).min(cap);
                    if to > self.target {
                        return self.change(
                            to,
                            Last::Increase { from: self.target },
                            now_ms,
                            tput,
                            format!(
                                "+{:.0}% throughput ({mbps:.1} Mbit/s), probing higher",
                                (gain - 1.0) * 100.0
                            ),
                        );
                    }
                    self.last = Last::None;
                    None
                } else {
                    // Not worth it: release the extra connections.
                    self.ceiling = Some((
                        self.target.saturating_sub(1).max(from),
                        now_ms + REVERT_CEILING_MS,
                    ));
                    self.baseline = Some(base.max(tput));
                    self.change(
                        from,
                        Last::Revert,
                        now_ms,
                        tput,
                        format!(
                            "{} conns gave {:+.0}% (< {:.0}% needed), back to {from}",
                            self.target,
                            (gain - 1.0) * 100.0,
                            (GAIN - 1.0) * 100.0
                        ),
                    )
                }
            }
            _ => {
                let prev = self.baseline;
                self.hold_windows += 1;
                let shifted = self.hold_windows > 1
                    && prev.is_some_and(|b| b > 0.0 && (tput / b > 1.3 || tput / b < 0.7));
                self.baseline = Some(match prev {
                    Some(b) if self.hold_windows > 1 && !shifted => b * 0.7 + tput * 0.3,
                    _ => tput,
                });
                self.last = Last::None;
                let first = !self.probed;
                if (first
                    || shifted
                    || now_ms.saturating_sub(self.last_change_ms) >= REPROBE_EVERY_MS)
                    && self.target < cap
                {
                    self.probed = true;
                    self.baseline = Some(tput);
                    let to = if first {
                        (self.target * 2).min(cap)
                    } else {
                        self.target + 1
                    };
                    let why = if first {
                        "initial probe"
                    } else if shifted {
                        "throughput shifted, re-probing"
                    } else {
                        "periodic re-probe"
                    };
                    return self.change(
                        to,
                        Last::Increase { from: self.target },
                        now_ms,
                        tput,
                        format!("{why} at {mbps:.1} Mbit/s"),
                    );
                }
                None
            }
        }
    }

    /// Server signalled overload (429 / 503).
    ///
    /// Right after a step up (not yet evaluated) the previous level is known
    /// to have worked without 429s, so go back exactly there: halving would
    /// turn "limit is 4, probed 5" into 2 connections for the next minute.
    /// A 429 at a level that was already running means the server's limit
    /// changed or is unknown: halve.
    pub fn on_rate_limited(&mut self, now_ms: u64, tput: f64) -> Option<SchedulerDecision> {
        let (to, reason) = match self.last {
            Last::Increase { from } if from < self.target => (
                from,
                format!(
                    "server rate-limited (429/503) at {}: back to {from}",
                    self.target
                ),
            ),
            _ => (
                (self.target / 2).max(self.min.min(self.target)).max(1),
                "server rate-limited (429/503): halving connections".to_string(),
            ),
        };
        self.ceiling = Some((to, now_ms + RATE_LIMIT_CEILING_MS));
        self.baseline = None;
        self.change(to, Last::Decrease, now_ms, tput, reason)
            .or_else(|| {
                self.ceiling = Some((self.target, now_ms + RATE_LIMIT_CEILING_MS));
                None
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulated link: each connection gets `per_conn`, total capped at `cap`.
    fn tput(n: usize, per_conn: f64, cap: f64) -> f64 {
        (n as f64 * per_conn).min(cap)
    }

    fn run(per_conn: f64, cap: f64, windows: usize) -> (usize, usize) {
        let mut c = AdaptiveController::new(2, 32, None);
        let mut peak = c.target();
        for w in 0..windows {
            c.on_window(tput(c.target(), per_conn, cap), 1000, w as u64 * 1000);
            peak = peak.max(c.target());
        }
        (c.target(), peak)
    }

    #[test]
    fn climbs_when_connections_help() {
        // 1 MB/s per connection, 12 MB/s link -> needs ~12 connections
        let (end, _) = run(1e6, 12e6, 40);
        assert!((10..=16).contains(&end), "settled at {end}");
    }

    #[test]
    fn stays_low_when_single_connection_saturates() {
        // one connection already fills the link
        let (end, peak) = run(50e6, 50e6, 40);
        assert!(end <= 2, "settled at {end}");
        assert!(peak <= 4, "probed up to {peak}");
    }

    #[test]
    fn halves_on_rate_limit() {
        let mut c = AdaptiveController::new(1, 32, Some(16));
        let d = c.on_rate_limited(0, 1e6).unwrap();
        assert_eq!((d.from, d.to), (16, 8));
        // ceiling prevents immediate climb back
        for w in 0..10 {
            c.on_window(1e9, 1000, w);
        }
        assert!(c.target() <= 8);
    }

    #[test]
    fn rate_limit_ceiling_is_wall_clock_not_window_count() {
        // 250 ms windows: the old window-count ceiling expired after 10 s
        let mut c = AdaptiveController::new(1, 32, Some(8));
        c.on_rate_limited(0, 4e6).unwrap();
        let mut peak = 0;
        let mut t = 0;
        while t < 59_000 {
            c.on_window(1e9, 1000, t); // throughput looks great; ceiling must still hold
            peak = peak.max(c.target());
            t += 250;
        }
        assert!(
            peak <= 4,
            "climbed to {peak} within the 60 s rate-limit ceiling"
        );
        let mut probed = 0;
        for _ in 0..80 {
            c.on_window(1e9, 1000, t);
            probed = probed.max(c.target());
            t += 250;
        }
        // flat throughput: it tries more once the ceiling expires, then reverts
        assert!(probed > 4, "should re-probe once the ceiling expires");
    }

    #[test]
    fn sheds_connections_when_work_runs_out() {
        let mut c = AdaptiveController::new(1, 32, Some(16));
        c.on_window(1e6, 1000, 0); // settle
        let d = c.on_window(1e6, 3, 1000).unwrap();
        assert_eq!(d.to, 3);
    }

    #[test]
    fn rate_limit_after_probe_returns_to_last_good_level() {
        let mut c = AdaptiveController::new(2, 16, None);
        // state after a probe 4 -> 5 that has not been evaluated yet
        c.target = 5;
        c.last = Last::Increase { from: 4 };
        let d = c.on_rate_limited(750, 20.0).unwrap();
        assert_eq!((d.from, d.to), (5, 4), "known-good level, not 5/2");
        // a 429 while steady at 4 halves
        c.last = Last::None;
        let d = c.on_rate_limited(1000, 20.0).unwrap();
        assert_eq!(d.to, 2);
    }
}
