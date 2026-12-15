//! Civil-date conversions for archive timestamps (DOS, NTFS).

use std::time::{Duration, SystemTime};

/// DOS timestamps have no timezone. Treating them as UTC is predictable and
/// avoids DST ambiguity when the same archive is read in different sessions.
/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's
/// algorithm). Callers validate month/day ranges first.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Seconds since the Unix epoch for a UTC civil date-time, with range
/// validation (including month lengths and leap years).
pub(crate) fn epoch_seconds_from_civil(
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
) -> Option<i64> {
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return None,
    };
    if day == 0 || day > days_in_month {
        return None;
    }
    Some(
        days_from_civil(year, month, day) * 86_400
            + hour as i64 * 3_600
            + minute as i64 * 60
            + second as i64,
    )
}

pub(crate) fn zip_time_to_system_time(time: ::zip::DateTime) -> Option<SystemTime> {
    let secs = crate::epoch_seconds_from_civil(
        time.year().into(),
        time.month().into(),
        time.day().into(),
        time.hour().into(),
        time.minute().into(),
        time.second().into(),
    )?;
    if secs >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(Duration::new(secs as u64, 0))
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(Duration::new(secs.unsigned_abs(), 0))
    }
}

/// Convert a Windows FILETIME (100 ns since 1601) without panicking.
pub(crate) fn nt_time_to_system_time(time: sevenz_rust2::NtTime) -> Option<SystemTime> {
    const TICKS_PER_SECOND: u64 = 10_000_000;
    const EPOCH_DIFFERENCE: u64 = 11_644_473_600;

    let ticks: u64 = time.into();
    if ticks == 0 {
        return None;
    }
    let seconds = (ticks / TICKS_PER_SECOND).checked_sub(EPOCH_DIFFERENCE)?;
    let nanos = ((ticks % TICKS_PER_SECOND) * 100) as u32;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(seconds, nanos))
}
