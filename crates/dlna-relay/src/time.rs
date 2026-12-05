//! UPnP AV times: `H+:MM:SS[.F+]` or `H+:MM:SS.F0/F1` (AVTransport 1, 2.2.15), as in
//! `RelTime`, `TrackDuration` and `CurrentTrackDuration`.
//!
//! No crate reads this format, and it is three numbers and a fraction, so it is split with
//! `str` methods here.

use std::time::Duration;

/// Reads a UPnP time. `None` for `NOT_IMPLEMENTED`, an empty string, or anything else that
/// isn't a time.
pub fn parse(text: &str) -> Option<Duration> {
    let text = text.trim();
    let (hms, fraction) = match text.split_once('.') {
        Some((hms, fraction)) => (hms, Some(fraction)),
        None => (text, None),
    };
    let mut parts = hms.split(':');
    let (h, m, s) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let number = |field: &str| -> Option<u64> {
        (!field.is_empty() && field.bytes().all(|b| b.is_ascii_digit()))
            .then(|| field.parse().ok())
            .flatten()
    };
    let (h, m, s) = (number(h)?, number(m)?, number(s)?);
    if m >= 60 || s >= 60 {
        return None;
    }
    let fraction = match fraction {
        None => Duration::ZERO,
        // F0/F1: a fraction of a second as a ratio.
        Some(f) if f.contains('/') => {
            let (num, den) = f.split_once('/')?;
            let (num, den) = (number(num)?, number(den)?);
            if den == 0 || num >= den {
                return None;
            }
            Duration::from_secs_f64(num as f64 / den as f64)
        }
        // F+: decimal digits.
        Some(f) => {
            number(f)?;
            Duration::from_secs_f64(format!("0.{f}").parse().ok()?)
        }
    };
    Some(Duration::from_secs(h * 3600 + m * 60 + s) + fraction)
}

#[cfg(test)]
mod tests {
    use super::parse;
    use std::time::Duration;

    #[test]
    fn upnp_times() {
        let ms = Duration::from_millis;
        assert_eq!(parse("0:03:12"), Some(ms(192_000)));
        assert_eq!(parse("00:00:42.500"), Some(ms(42_500)));
        assert_eq!(parse("12:00:00"), Some(ms(43_200_000)));
        assert_eq!(parse("123:00:01"), Some(ms(442_801_000)));
        assert_eq!(parse("0:00:01.1/4"), Some(ms(1_250)));
        assert_eq!(parse(" 0:00:05 "), Some(ms(5_000)));
    }

    #[test]
    fn not_times() {
        for text in [
            "NOT_IMPLEMENTED",
            "",
            "0:60:00",
            "0:00:60",
            "1:2",
            "1:2:3:4",
            "a:00:00",
            "-1:00:00",
            "0:00:01.",
            "0:00:01.x",
            "0:00:01.1/0",
            "0:00:01.5/4",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
    }
}
