//! Local date and time as plain numbers, without a date library. Words for
//! months and weekdays come from `i18n`.

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug)]
pub struct LocalTime {
    pub unix: i64,
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 = Sunday.
    pub weekday: u32,
    /// Seconds ahead of UTC.
    pub offset: i32,
}

impl LocalTime {
    pub fn now() -> Self {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        Self::at(unix)
    }

    #[cfg(windows)]
    pub fn at(unix: i64) -> Self {
        Self::with_offset(unix, crate::platform::local_offset(unix))
    }

    #[cfg(not(windows))]
    pub fn at(unix: i64) -> Self {
        // SAFETY: localtime_r only writes into the struct we pass.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t: libc::time_t = unix as libc::time_t;
        unsafe { libc::localtime_r(&t, &mut tm) };
        Self {
            unix,
            year: tm.tm_year + 1900,
            month: tm.tm_mon as u32 + 1,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: (tm.tm_sec as u32).min(59),
            weekday: tm.tm_wday as u32,
            offset: tm.tm_gmtoff as i32,
        }
    }

    /// The time at `unix` where clocks are `offset` seconds ahead of UTC.
    pub fn with_offset(unix: i64, offset: i32) -> Self {
        let wall = unix + offset as i64;
        let days = wall.div_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let secs = wall.rem_euclid(86_400) as u32;
        Self {
            unix,
            year,
            month,
            day,
            hour: secs / 3600,
            minute: secs / 60 % 60,
            second: secs % 60,
            weekday: (days + 4).rem_euclid(7) as u32,
            offset,
        }
    }

    /// The same moment where clocks are `offset` seconds ahead of UTC. The
    /// moment is taken from the date and time, not `unix`, so that a time
    /// made up for a picture moves other places' times with it.
    pub fn elsewhere(&self, offset: i32) -> Self {
        Self::with_offset(self.wall_seconds() - self.offset as i64, offset)
    }

    /// Days since 1970-01-01 of this date.
    pub fn day_number(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// Seconds since 1970-01-01 00:00 of this date and time, as clocks here read.
    pub fn wall_seconds(&self) -> i64 {
        self.day_number() * 86_400 + (self.hour * 3600 + self.minute * 60 + self.second) as i64
    }

    /// 24-hour "HH:MM".
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

/// Days since 1970-01-01 of a date (Howard Hinnant's days_from_civil).
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let (m, d) = (month as i64, day as i64);
    let y = year as i64 - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date `days` after 1970-01-01: (year, month, day).
pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as i32, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_days_match() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2027, 1, 1) - days_from_civil(2026, 12, 20), 12);
        for days in [-1, 0, 59, 365, 10_957, 20_819, 24_000] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(civil_from_days(days_from_civil(2028, 2, 29)), (2028, 2, 29));
    }

    #[test]
    fn times_elsewhere() {
        // 2026-12-20 18:05:09 in Chicago, six hours behind UTC.
        let unix = days_from_civil(2026, 12, 21) * 86_400 + 5 * 60 + 9;
        let chicago = LocalTime::with_offset(unix, -6 * 3600);
        assert_eq!((chicago.year, chicago.month, chicago.day, chicago.hour, chicago.minute, chicago.second), (2026, 12, 20, 18, 5, 9));
        assert_eq!(chicago.weekday, 0);
        let beijing = chicago.elsewhere(8 * 3600);
        assert_eq!((beijing.month, beijing.day, beijing.hour, beijing.weekday), (12, 21, 8, 1));
        assert_eq!(beijing.unix, unix);
        let kathmandu = chicago.elsewhere(5 * 3600 + 45 * 60);
        assert_eq!((kathmandu.hour, kathmandu.minute), (5, 50));
    }
}
