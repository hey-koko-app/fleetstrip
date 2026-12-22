//! The Chinese calendar: lunar dates, the 24 solar terms and the traditional
//! festivals, as the Hong Kong Observatory's tables give them (`tables`), for
//! the lunar years 1901 to 2099. Days are counted from 1970-01-01, as
//! `timefmt::days_from_civil` counts them, in China's own time.

mod tables;

use crate::timefmt::{civil_from_days, days_from_civil};
use tables::{FIRST_NEW_YEAR, FIRST_YEAR, MONTHS, TERM_BASE, TERMS, TERMS_FIRST_YEAR};

/// A day of the lunar calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LunarDate {
    /// The Gregorian year its lunar year begins in.
    pub year: i32,
    /// 1 to 12; a leap month has the number of the month it follows.
    pub month: u32,
    pub leap: bool,
    /// 1 to 30.
    pub day: u32,
}

/// The months of the lunar year at `index` of `MONTHS`, in order: (number, leap, days).
fn months_of(index: usize) -> impl Iterator<Item = (u32, bool, i64)> {
    let bits = MONTHS[index];
    let leap = bits >> 13;
    let count = if leap > 0 { 13 } else { 12 };
    let mut number = 0;
    (0..count).map(move |i| {
        let days = if bits >> i & 1 == 1 { 30 } else { 29 };
        if leap > 0 && i == leap {
            (leap, true, days)
        } else {
            number += 1;
            (number, false, days)
        }
    })
}

/// The day each lunar year of the tables begins on, and the one after the last.
fn new_years() -> impl Iterator<Item = (i32, i64)> {
    let mut start = FIRST_NEW_YEAR;
    (0..=MONTHS.len()).map(move |i| {
        let year = (FIRST_YEAR + i as i32, start);
        if i < MONTHS.len() {
            start += months_of(i).map(|m| m.2).sum::<i64>();
        }
        year
    })
}

/// The day the lunar year `year` begins on: its Spring Festival.
pub fn new_year(year: i32) -> Option<i64> {
    new_years().find(|&(y, _)| y == year).map(|(_, day)| day)
}

/// The lunar date of `day`, if the tables reach it.
pub fn lunar(day: i64) -> Option<LunarDate> {
    let (year, start) = new_years().take_while(|&(_, start)| start <= day).last()?;
    let index = (year - FIRST_YEAR) as usize;
    if index >= MONTHS.len() {
        return None;
    }
    let mut first = start;
    for (month, leap, days) in months_of(index) {
        if day < first + days {
            return Some(LunarDate { year, month, leap, day: (day - first + 1) as u32 });
        }
        first += days;
    }
    None
}

/// The day of a lunar date, if the tables reach it and the month is long enough.
pub fn day_of(year: i32, month: u32, leap: bool, day: u32) -> Option<i64> {
    let index = usize::try_from(year - FIRST_YEAR).ok().filter(|&i| i < MONTHS.len())?;
    let mut first = new_year(year)?;
    for (m, l, days) in months_of(index) {
        if (m, l) == (month, leap) {
            return (day >= 1 && day as i64 <= days).then(|| first + day as i64 - 1);
        }
        first += days;
    }
    None
}

/// How many days the month `month` (not a leap month) of the lunar year has.
fn month_length(year: i32, month: u32) -> Option<i64> {
    let index = usize::try_from(year - FIRST_YEAR).ok().filter(|&i| i < MONTHS.len())?;
    months_of(index).find(|&(m, l, _)| m == month && !l).map(|m| m.2)
}

/// The day of the `term`-th solar term of the year (0, Minor Cold, in January,
/// to 23, the Winter Solstice), if the tables reach it.
pub fn term_day(year: i32, term: usize) -> Option<i64> {
    let bits = *TERMS.get(usize::try_from(year - TERMS_FIRST_YEAR).ok()?)?;
    let day = TERM_BASE.get(term)? + (bits >> (2 * term) & 3) as u8;
    Some(days_from_civil(year, term as u32 / 2 + 1, day as u32))
}

/// The solar term on `day` or the first after it: which, and its day.
pub fn next_term(day: i64) -> Option<(usize, i64)> {
    let (year, _, _) = civil_from_days(day);
    (year..=year + 1).flat_map(|y| (0..24).map(move |k| (k, term_day(y, k)))).find_map(|(k, d)| d.filter(|&d| d >= day).map(|d| (k, d)))
}

/// The solar term on `day`, if one falls on it.
pub fn term_on(day: i64) -> Option<usize> {
    next_term(day).filter(|&(_, d)| d == day).map(|(k, _)| k)
}

/// The heavenly stem (0 to 9) and earthly branch (0 to 11) that name a lunar
/// year; the branch is also its animal, from the Rat on.
pub fn stem_and_branch(year: i32) -> (usize, usize) {
    ((year - 4).rem_euclid(10) as usize, (year - 4).rem_euclid(12) as usize)
}

/// The traditional festivals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Festival {
    /// The last day of the lunar year.
    NewYearsEve,
    /// The first day of the lunar year.
    SpringFestival,
    Lantern,
    /// On the solar term Pure Brightness.
    Qingming,
    DragonBoat,
    Qixi,
    MidAutumn,
    DoubleNinth,
    Laba,
}

impl Festival {
    pub const ALL: [Festival; 9] = [
        Festival::NewYearsEve,
        Festival::SpringFestival,
        Festival::Lantern,
        Festival::Qingming,
        Festival::DragonBoat,
        Festival::Qixi,
        Festival::MidAutumn,
        Festival::DoubleNinth,
        Festival::Laba,
    ];

    /// Its day in the lunar year `year`.
    pub fn day_in(self, year: i32) -> Option<i64> {
        let on = |month, day| day_of(year, month, false, day);
        match self {
            Festival::NewYearsEve => new_year(year + 1).map(|d| d - 1).filter(|_| month_length(year, 12).is_some()),
            Festival::SpringFestival => on(1, 1),
            Festival::Lantern => on(1, 15),
            Festival::Qingming => term_day(year, 6),
            Festival::DragonBoat => on(5, 5),
            Festival::Qixi => on(7, 7),
            Festival::MidAutumn => on(8, 15),
            Festival::DoubleNinth => on(9, 9),
            Festival::Laba => on(12, 8),
        }
    }

    /// Its day on `day` or the first after it.
    pub fn next(self, day: i64) -> Option<i64> {
        let year = lunar(day)?.year;
        (year - 1..=year + 1).filter_map(|y| self.day_in(y)).filter(|&d| d >= day).min()
    }
}

/// The festival on `day`, if one falls on it.
pub fn festival_on(day: i64) -> Option<Festival> {
    let year = lunar(day)?.year;
    Festival::ALL.into_iter().find(|f| f.day_in(year) == Some(day))
}

/// The festivals on `day` or after it, the nearest first, `n` at most.
pub fn coming_festivals(day: i64, n: usize) -> Vec<(Festival, i64)> {
    let mut all: Vec<(Festival, i64)> = Festival::ALL.iter().filter_map(|&f| Some((f, f.next(day)?))).collect();
    all.sort_by_key(|&(_, d)| d);
    all.truncate(n);
    all
}

/// What a countdown can name besides a Gregorian date: a festival, a solar
/// term, or a lunar month and day, each coming every year.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Yearly {
    Festival(Festival),
    Term(usize),
    /// A lunar month and day, of the month itself, not of a leap month.
    Lunar(u32, u32),
}

impl Yearly {
    /// Its day on `day` or the first after it. A lunar day 30 falls on the
    /// 29th in a year whose month is short.
    pub fn next(self, day: i64) -> Option<i64> {
        match self {
            Yearly::Festival(f) => f.next(day),
            Yearly::Term(k) => {
                let (year, _, _) = civil_from_days(day);
                (year..=year + 1).filter_map(|y| term_day(y, k)).find(|&d| d >= day)
            }
            Yearly::Lunar(month, d) => {
                let year = lunar(day)?.year;
                (year - 1..=year + 1)
                    .filter_map(|y| day_of(y, month, false, d.min(month_length(y, month)? as u32)))
                    .filter(|&found| found >= day)
                    .min()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> i64 {
        days_from_civil(y, m, d)
    }

    #[test]
    fn festivals_are_found_by_their_day() {
        assert_eq!(festival_on(day(2027, 2, 6)), Some(Festival::SpringFestival));
        assert_eq!(festival_on(day(2027, 2, 5)), Some(Festival::NewYearsEve));
        assert_eq!(festival_on(day(2027, 9, 15)), Some(Festival::MidAutumn));
        assert_eq!(festival_on(day(2027, 4, 5)), Some(Festival::Qingming));
        assert_eq!(festival_on(day(2026, 12, 22)), None);
    }

    #[test]
    fn lunar_dates_as_the_observatory_gives_them() {
        assert_eq!(lunar(day(1901, 2, 19)), Some(LunarDate { year: 1901, month: 1, leap: false, day: 1 }));
        assert_eq!(lunar(day(1901, 2, 18)), None);
        assert_eq!(lunar(day(2026, 12, 20)), Some(LunarDate { year: 2026, month: 11, leap: false, day: 12 }));
        assert_eq!(lunar(day(2027, 2, 6)), Some(LunarDate { year: 2027, month: 1, leap: false, day: 1 }));
        // 2023 had a second 2nd month; 2033 a second 11th, after the 11th.
        assert_eq!(lunar(day(2023, 3, 22)), Some(LunarDate { year: 2023, month: 2, leap: true, day: 1 }));
        assert_eq!(lunar(day(2033, 12, 22)), Some(LunarDate { year: 2033, month: 11, leap: true, day: 1 }));
        assert_eq!(new_year(2028), Some(day(2028, 1, 26)));
        assert_eq!(day_of(2026, 8, false, 15), Some(day(2026, 9, 25)));
        assert_eq!(day_of(2026, 6, true, 1), None);
    }

    #[test]
    fn every_day_has_one_lunar_date() {
        let (first, last) = (day(1901, 2, 19), new_year(2100).unwrap() - 1);
        let mut previous = lunar(first).unwrap();
        for d in first + 1..=last {
            let now = lunar(d).unwrap();
            assert_eq!(day_of(now.year, now.month, now.leap, now.day), Some(d));
            assert!(now.day == previous.day + 1 || (now.day == 1 && previous.day >= 29), "{d}");
            previous = now;
        }
    }

    #[test]
    fn solar_terms_and_festivals() {
        assert_eq!(next_term(day(2026, 12, 20)), Some((23, day(2026, 12, 22))));
        assert_eq!(next_term(day(2026, 12, 23)), Some((0, day(2027, 1, 5))));
        assert_eq!(term_on(day(2026, 2, 4)), Some(2));
        assert_eq!(term_day(2026, 6), Some(day(2026, 4, 5)));
        assert_eq!(Festival::SpringFestival.next(day(2026, 12, 20)), Some(day(2027, 2, 6)));
        assert_eq!(Festival::NewYearsEve.next(day(2026, 12, 20)), Some(day(2027, 2, 5)));
        assert_eq!(Festival::MidAutumn.next(day(2026, 12, 20)), Some(day(2027, 9, 15)));
        assert_eq!(Festival::Laba.next(day(2026, 12, 20)), Some(day(2027, 1, 15)));
        let coming: Vec<Festival> = coming_festivals(day(2026, 12, 20), 3).into_iter().map(|f| f.0).collect();
        assert_eq!(coming, [Festival::Laba, Festival::NewYearsEve, Festival::SpringFestival]);
        assert_eq!(Yearly::Lunar(8, 15).next(day(2026, 12, 20)), Some(day(2027, 9, 15)));
        assert_eq!(Yearly::Term(23).next(day(2026, 12, 22)), Some(day(2026, 12, 22)));
        assert_eq!(stem_and_branch(2026), (2, 6));
    }
}
