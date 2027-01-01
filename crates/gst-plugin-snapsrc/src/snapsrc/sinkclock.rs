//! Watching the audio sink's clock slaving (see "Audio sink slaving" in
//! `docs/architecture.md`).
//!
//! With `slave-method=resample` (set by `adjust-sink`) the sink plays at the rate its
//! clock's calibration gives (`rate_num / rate_denom`): the rate of its card against
//! the pipeline clock. A real card is a few to a few hundred ppm off, so that rate
//! stays within about ±0.05 %. If the clock the sink gets is coarse or jumps (on
//! PipeWire: a graph driven by another card with a changing quantum, e.g. through a
//! combined sink, 2027-01-01), the slaving chases it, and the rate swings by
//! percents: the pitch bends audibly, and rooms drift apart. Nothing else reports
//! it (no underrun, no resync), so snapsrc watches the rate and warns.
//!
//! This module holds the decision (pure, tested); `imp.rs` reads the clock.

use std::time::{Duration, Instant};

/// How often the rate is read.
pub(super) const CHECK_EVERY: Duration = Duration::from_secs(1);
/// A rate further off than this (0.5 %) is no card's drift: the clock is jumpy.
pub(super) const LIMIT_PPM: f64 = 5_000.0;
/// At most one warning in this time.
const WARN_EVERY: Duration = Duration::from_secs(60);

/// The rate (ppm off 1.0) from a clock calibration's `rate_num / rate_denom`, or
/// `None` without one.
pub(super) fn rate_ppm(rate_num: u64, rate_denom: u64) -> Option<f64> {
    if rate_num == 0 || rate_denom == 0 {
        return None;
    }
    Some((rate_num as f64 / rate_denom as f64 - 1.0) * 1e6)
}

/// What a warning reports: the extremes since the last one, in ppm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Swing {
    pub min_ppm: f64,
    pub max_ppm: f64,
}

/// The rates seen, and when to read and to warn next.
#[derive(Debug)]
pub(super) struct SinkClockWatch {
    next_check: Instant,
    min_ppm: f64,
    max_ppm: f64,
    warned_at: Option<Instant>,
    /// Warnings so far (the first one also goes to the bus).
    pub warnings: u32,
}

impl SinkClockWatch {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            next_check: now + CHECK_EVERY,
            min_ppm: f64::INFINITY,
            max_ppm: f64::NEG_INFINITY,
            warned_at: None,
            warnings: 0,
        }
    }

    /// Whether the rate is to be read now (once per `CHECK_EVERY`).
    pub(super) fn due(&mut self, now: Instant) -> bool {
        if now < self.next_check {
            return false;
        }
        self.next_check = now + CHECK_EVERY;
        true
    }

    /// Takes a rate read at `now`; returns the swing to warn about, if the rate is
    /// beyond `LIMIT_PPM` and the last warning is `WARN_EVERY` ago.
    pub(super) fn observe(&mut self, now: Instant, ppm: f64) -> Option<Swing> {
        self.min_ppm = self.min_ppm.min(ppm);
        self.max_ppm = self.max_ppm.max(ppm);
        if ppm.abs() <= LIMIT_PPM {
            return None;
        }
        if self
            .warned_at
            .is_some_and(|at| now.duration_since(at) < WARN_EVERY)
        {
            return None;
        }
        let swing = Swing {
            min_ppm: self.min_ppm,
            max_ppm: self.max_ppm,
        };
        self.warned_at = Some(now);
        self.warnings += 1;
        self.min_ppm = f64::INFINITY;
        self.max_ppm = f64::NEG_INFINITY;
        Some(swing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_ppm_from_a_calibration() {
        assert_eq!(rate_ppm(1, 1), Some(0.0));
        assert_eq!(rate_ppm(0, 1), None);
        assert_eq!(rate_ppm(1, 0), None);
        let ppm = rate_ppm(1_000_300, 1_000_000).unwrap();
        assert!((ppm - 300.0).abs() < 1e-6, "{ppm}");
        let ppm = rate_ppm(94, 100).unwrap();
        assert!((ppm + 60_000.0).abs() < 1e-6, "{ppm}");
    }

    #[test]
    fn reads_once_a_second() {
        let t0 = Instant::now();
        let mut watch = SinkClockWatch::new(t0);
        assert!(!watch.due(t0));
        assert!(watch.due(t0 + CHECK_EVERY));
        assert!(!watch.due(t0 + CHECK_EVERY + Duration::from_millis(500)));
        assert!(watch.due(t0 + 2 * CHECK_EVERY));
    }

    #[test]
    fn a_drifting_card_is_no_warning() {
        let t0 = Instant::now();
        let mut watch = SinkClockWatch::new(t0);
        for (i, ppm) in [-300.0, -310.0, 250.0, 480.0, -4_999.0].iter().enumerate() {
            let now = t0 + Duration::from_secs(i as u64);
            assert_eq!(watch.observe(now, *ppm), None);
        }
        assert_eq!(watch.warnings, 0);
    }

    #[test]
    fn a_jumpy_clock_warns_once_a_minute_with_the_swing() {
        let t0 = Instant::now();
        let mut watch = SinkClockWatch::new(t0);
        assert_eq!(
            watch.observe(t0, 12_000.0),
            Some(Swing {
                min_ppm: 12_000.0,
                max_ppm: 12_000.0
            })
        );
        // Within the minute: no second warning, but the extremes are kept.
        assert_eq!(watch.observe(t0 + Duration::from_secs(1), -60_000.0), None);
        assert_eq!(watch.observe(t0 + Duration::from_secs(2), 15_000.0), None);
        let later = t0 + WARN_EVERY + Duration::from_secs(1);
        assert_eq!(
            watch.observe(later, 8_000.0),
            Some(Swing {
                min_ppm: -60_000.0,
                max_ppm: 15_000.0
            })
        );
        assert_eq!(watch.warnings, 2);
    }
}
