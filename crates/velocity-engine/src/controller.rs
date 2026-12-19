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
const CEILING_TTL_WINDOWS: u32 = 20;
const REPROBE_EVERY: u32 = 10;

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
    ceiling: Option<(usize, u32)>, // (level, windows remaining)
    hold_windows: u32,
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
        Some(d)
    }

    /// Feed one measurement window. `work_cap` bounds useful parallelism.
    pub fn on_window(
        &mut self,
        tput: f64,
        work_cap: usize,
        now_ms: u64,
    ) -> Option<SchedulerDecision> {
        if let Some((lvl, ttl)) = self.ceiling {
            self.ceiling = if ttl <= 1 { None } else { Some((lvl, ttl - 1)) };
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
                    self.ceiling =
                        Some((self.target.saturating_sub(1).max(from), CEILING_TTL_WINDOWS));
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
                if (first || shifted || self.hold_windows.is_multiple_of(REPROBE_EVERY))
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
    pub fn on_rate_limited(&mut self, now_ms: u64, tput: f64) -> Option<SchedulerDecision> {
        let to = (self.target / 2).max(self.min.min(self.target)).max(1);
        self.ceiling = Some((to, CEILING_TTL_WINDOWS * 2));
        self.baseline = None;
        self.change(
            to,
            Last::Decrease,
            now_ms,
            tput,
            "server rate-limited (429/503): halving connections".into(),
        )
        .or_else(|| {
            self.ceiling = Some((self.target, CEILING_TTL_WINDOWS * 2));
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
    fn sheds_connections_when_work_runs_out() {
        let mut c = AdaptiveController::new(1, 32, Some(16));
        c.on_window(1e6, 1000, 0); // settle
        let d = c.on_window(1e6, 3, 1000).unwrap();
        assert_eq!(d.to, 3);
    }
}
