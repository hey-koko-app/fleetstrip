//! Local date and time as plain numbers, without a date library. Words for
//! months and weekdays come from `i18n`.

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug)]
pub struct LocalTime {
    pub unix: i64,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 1 to 12.
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday.
    pub weekday: u32,
}

impl LocalTime {
    pub fn now() -> Self {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        Self::at(unix)
    }

    pub fn at(unix: i64) -> Self {
        // SAFETY: localtime_r only writes into the struct we pass.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let t: libc::time_t = unix as libc::time_t;
        unsafe { libc::localtime_r(&t, &mut tm) };
        Self {
            unix,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: (tm.tm_sec as u32).min(59),
            month: tm.tm_mon as u32 + 1,
            day: tm.tm_mday as u32,
            weekday: tm.tm_wday as u32,
        }
    }

    /// 24-hour "HH:MM".
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}
