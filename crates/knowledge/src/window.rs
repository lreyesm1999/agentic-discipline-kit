//! Validity windows: `effective_from` and `effective_to` in a node's payload.

use adk_assurance::json::{py_str, truthy};
use serde_json::{Map, Value};

const SECOND: i64 = 1_000_000;
const DAY: i64 = 86_400 * SECOND;

/// Inclusive bounds in microseconds since 1970-01-01 UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub from: i64,
    pub to: i64,
    /// A bound could not be read, or the window ends before it starts.
    pub malformed: bool,
}

impl Window {
    /// An absent bound is open. So is an unreadable one: comparing it as unlimited can
    /// report a conflict too many, never hide one.
    pub fn of(payload: &Map<String, Value>) -> Window {
        let bound = |key: &str| {
            payload
                .get(key)
                .filter(|v| truthy(v))
                .map(|v| instant(&py_str(v)))
        };
        let (from, to) = (bound("effective_from"), bound("effective_to"));
        let unreadable = from == Some(None) || to == Some(None);
        // Python's datetime.min and datetime.max.
        let from = from.flatten().unwrap_or(days(1, 1, 1) * DAY);
        let to = to.flatten().unwrap_or(days(10_000, 1, 1) * DAY - 1);
        Window {
            from,
            to,
            malformed: unreadable || from > to,
        }
    }

    pub fn overlaps(&self, other: &Window) -> bool {
        self.from.max(other.from) <= self.to.min(other.to)
    }
}

/// Reads `YYYY-MM-DD`, optionally followed by any separator and `HH[:MM[:SS[.fff]]]`
/// with an optional UTC offset. Without one the time is UTC.
fn instant(text: &str) -> Option<i64> {
    let text = text.replace('Z', "+00:00");
    let date = text.get(..10)?;
    let bytes = date.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let (year, month, day) = (
        digits(&date[..4])?,
        digits(&date[5..7])?,
        digits(&date[8..])?,
    );
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let length = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year == 0 || !(1..=length).contains(&day) {
        return None;
    }
    let midnight = days(year, month, day) * DAY;
    let mut rest = text[10..].chars();
    if rest.next().is_none() {
        return Some(midnight);
    }
    let time = rest.as_str();
    let (time, offset) = match time.find(['+', '-']) {
        None => (time, 0),
        Some(at) => {
            let offset = clock(&time[at + 1..])?;
            let negative = time[at..].starts_with('-');
            (&time[..at], if negative { -offset } else { offset })
        }
    };
    Some(midnight + clock(time)? - offset)
}

/// Microseconds of `HH[:MM[:SS[.fff]]]`, below 24 hours.
fn clock(text: &str) -> Option<i64> {
    let (whole, fraction) = match text.split_once(['.', ',']) {
        None => (text, None),
        Some((whole, fraction)) => (whole, Some(fraction)),
    };
    let mut total = 0;
    let mut parts = 0;
    for (part, (unit, limit)) in whole.split(':').zip([(3600, 24), (60, 60), (1, 60)]) {
        let value = digits(part).filter(|v| part.len() == 2 && *v < limit)?;
        total += value * unit * SECOND;
        parts += 1;
    }
    if whole.split(':').count() != parts {
        return None;
    }
    match fraction {
        None => Some(total),
        Some(_) if parts != 3 => None,
        Some(fraction) => {
            digits(fraction)?;
            // Digits past the microsecond are dropped, not rounded.
            let micros: String = fraction.chars().chain("00000".chars()).take(6).collect();
            Some(total + digits(&micros)?)
        }
    }
}

fn digits(text: &str) -> Option<i64> {
    let valid = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    // Only the first digits of a long fraction are ever used as a number.
    valid.then(|| {
        text.bytes()
            .take(9)
            .fold(0, |n, b| n * 10 + i64::from(b - b'0'))
    })
}

/// Days since 1970-01-01 in the proleptic Gregorian calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // Counting years from March puts the leap day last.
    let year = if month <= 2 { year - 1 } else { year };
    let month = (month + 9) % 12;
    let before = 365 * year + year / 4 - year / 100 + year / 400;
    before + (153 * month + 2) / 5 + day - 1 - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_count_from_the_epoch() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1), 11_017);
        assert_eq!(days(1, 1, 1), -719_162);
        assert_eq!(days(10_000, 1, 1), 2_932_897);
    }

    #[test]
    fn offsets_and_fractions_shift_the_instant() {
        let day = days(2026, 1, 2) * DAY;
        assert_eq!(instant("2026-01-02"), Some(day));
        assert_eq!(
            instant("2026-01-02T03:00:00Z"),
            Some(day + 3 * 3600 * SECOND)
        );
        assert_eq!(instant("2026-01-02T03:00+03:00"), Some(day));
        assert_eq!(instant("2026-01-01T21:00-03:00"), Some(day));
        assert_eq!(instant("2026-01-02 00:00:00.5"), Some(day + 500_000));
        assert_eq!(instant("2026-01-02 00:00:00,1234569"), Some(day + 123_456));
    }
}
