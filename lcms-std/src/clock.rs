//! Host clock (unit std-file-io). C: `_cmsGetTime` (`time(NULL)` followed by `gmtime`).
use lcms_core::io::Clock;
use lcms_core::types::DateTime;
use std::time::{SystemTime, UNIX_EPOCH};

/// The wall clock in UTC. Use it wherever C stamps `Created` (D13).
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> DateTime {
        datetime_from_unix(unix_now())
    }
}

/// C: `time(NULL)`. Seconds since the epoch, truncated like `time_t`. A clock set before 1970 gives a negative value.
pub fn unix_now() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

/// C: `gmtime(&t)` turned into the calendar fields of `DateTime` (`tm_year + 1900`, `tm_mon + 1`, ...).
///
/// Uses the civil-from-days algorithm on proleptic Gregorian dates, so it matches glibc and Darwin `gmtime_r`
/// for every representable year. The year is truncated to 16 bits as the on-disk field is.
pub fn datetime_from_unix(t: i64) -> DateTime {
    let days = t.div_euclid(86_400);
    let sod = t.rem_euclid(86_400);

    // Howard Hinnant's civil_from_days, with days counted from 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);

    DateTime {
        year: year as u16,
        month: month as u16,
        day: day as u16,
        hours: (sod / 3600) as u16,
        minutes: ((sod % 3600) / 60) as u16,
        seconds: (sod % 60) as u16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_known_dates() {
        assert_eq!(datetime_from_unix(0), DateTime { year: 1970, month: 1, day: 1, hours: 0, minutes: 0, seconds: 0 });
        // 2023-11-14 22:13:20 UTC, the C reference's fixed time.
        assert_eq!(
            datetime_from_unix(1_700_000_000),
            DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 }
        );
        // Leap day and the day before the epoch.
        assert_eq!(datetime_from_unix(951_782_400), DateTime { year: 2000, month: 2, day: 29, hours: 0, minutes: 0, seconds: 0 });
        assert_eq!(datetime_from_unix(-1), DateTime { year: 1969, month: 12, day: 31, hours: 23, minutes: 59, seconds: 59 });
    }

    #[test]
    fn system_clock_is_after_2020() {
        let d = SystemClock.now_utc();
        assert!(d.year >= 2020 && (1..=12).contains(&d.month) && (1..=31).contains(&d.day));
    }
}
