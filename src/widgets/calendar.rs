//! A month's calendar: its days in a grid, a week to a row, today marked,
//! weeks starting as the system's region has them. In Chinese each day has
//! under it the festival or solar term that falls on it, else its lunar date;
//! where there is no such line, a small dot marks a festival or solar term.

use super::{Data, NARROW, TWO_ROWS, fit, s};
use crate::i18n::Strings;
use crate::lunar;
use crate::render::{Canvas, Rect, Weight};
use crate::theme::Rgba;
use crate::timefmt::{civil_from_days, days_from_civil};

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    c.plain_card(r);
    let (year, month) = (d.now.year, d.now.month);
    if r.h < TWO_ROWS && r.w < NARROW {
        compact(c, t, d, r);
    } else if r.h < TWO_ROWS {
        today(c, t, d, Rect::new(r.x + 20.0, r.y, 140.0, r.h));
        let x = r.x + 170.0;
        grid(c, t, d, year, month, Rect::new(x, r.y + 14.0, r.max_x() - 12.0 - x, r.h - 24.0), &SMALL);
    } else if r.w < 2.0 * NARROW {
        full(c, t, d, year, month, r);
    } else {
        // This month and the next, side by side.
        let half = (r.w - 1.5) / 2.0;
        full(c, t, d, year, month, Rect::new(r.x, r.y, half, r.h));
        c.fill_rect(Rect::new(r.x + half, r.y + 20.0, 1.5, r.h - 40.0), c.theme().border);
        let (next_year, next_month) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
        full(c, t, d, next_year, next_month, Rect::new(r.x + half + 1.5, r.y, half, r.h));
    }
}

/// How a grid is drawn: the size of the weekday letters and of the days'
/// numbers, whether each day has a line under it, and whether the days of
/// the months before and after fill the first and last weeks.
struct Look {
    letters: f32,
    digits: f32,
    lunar: bool,
    others: bool,
}

const SMALL: Look = Look { letters: 11.0, digits: 12.5, lunar: false, others: false };

/// A small card: the month's name, then its grid.
fn compact(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
    c.text(&(t.month_name)(d.now.month), l, r.y + 28.0, s(16.0).semibold());
    c.text(&d.now.year.to_string(), right, r.y + 28.0, s(13.0).color(th.ink3).right());
    grid(c, t, d, d.now.year, d.now.month, Rect::new(r.x + 10.0, r.y + 38.0, r.w - 20.0, r.h - 46.0), &SMALL);
}

/// Today, large: its weekday, its number, its date in words and what comes next.
fn today(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    let th = c.theme();
    let day = d.now.day_number();
    c.dot(r.x + 5.0, r.y + 25.0, 5.0, th.accent, false);
    c.text_max((t.weekday)(d.now), r.x + 16.0, r.y + 31.0, s(16.0).semibold().color(th.ink2), r.w - 16.0);
    c.text(&d.now.day.to_string(), r.x - 3.0, r.y + 98.0, s(60.0).bold());
    let words = match lunar::lunar(day).filter(|_| t.calendar_lunar) {
        Some(l) => (t.lunar_date)(&l),
        None => (t.month_year)(d.now.year, d.now.month),
    };
    let size = fit(c, &words, &[16.0, 15.0, 14.0, 13.0], Weight::Semibold, r.w);
    c.text_max(&words, r.x, r.y + 126.0, s(size).semibold(), r.w);
    // The nearest festival or solar term, and how far off it is.
    let term = lunar::next_term(day).map(|(k, at)| ((t.solar_term)(k), at));
    let festival = lunar::coming_festivals(day, 1).into_iter().next().map(|(f, at)| ((t.festival)(f), at));
    if let Some((name, at)) = [term, festival].into_iter().flatten().min_by_key(|(_, at)| *at) {
        let line = format!("{name} · {}", (t.days_away)(at - day));
        let size = fit(c, &line, &[14.0, 13.0, 12.0], Weight::Medium, r.w);
        c.text_max(&line, r.x, r.y + 152.0, s(size).color(th.ink3), r.w);
    }
}

/// A whole card for a month: its name and year above, its grid below.
fn full(c: &mut Canvas, t: &Strings, d: &Data, year: i32, month: u32, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let title = (t.month_year)(year, month);
    let tw = c.text(&title, l, r.y + 36.0, s(20.0).semibold());
    // In Chinese, the lunar year most of the month is in.
    if let Some(l15) = lunar::lunar(days_from_civil(year, month, 15)).filter(|_| t.calendar_lunar) {
        c.text_max(&(t.lunar_year)(l15.year), right, r.y + 36.0, s(15.0).color(th.ink3).right(), right - l - tw - 12.0);
    }
    let look = Look { letters: 12.0, digits: if t.calendar_lunar { 18.0 } else { 20.0 }, lunar: t.calendar_lunar, others: true };
    grid(c, t, d, year, month, Rect::new(r.x + 10.0, r.y + 50.0, r.w - 20.0, r.h - 58.0), &look);
}

/// What falls on a day, and its colour: a festival, a solar term, or a
/// festival kept on the same day every year.
fn special(c: &Canvas, t: &Strings, day: i64) -> Option<(String, Rgba)> {
    let th = c.theme();
    if let Some(f) = lunar::festival_on(day) {
        return Some(((t.festival)(f).to_string(), th.accent));
    }
    if let Some(k) = lunar::term_on(day) {
        return Some(((t.solar_term)(k).to_string(), th.good));
    }
    let (_, month, date) = civil_from_days(day);
    (t.holiday)(month, date).map(|h| (h.to_string(), th.accent))
}

/// What a day says under its number, and in what colour: what falls on it,
/// the lunar month on its first day, else the lunar day.
fn under(c: &Canvas, t: &Strings, day: i64) -> Option<(String, Rgba)> {
    let th = c.theme();
    special(c, t, day).or_else(|| {
        let l = lunar::lunar(day)?;
        Some(if l.day == 1 { ((t.lunar_month)(&l), th.ink2) } else { ((t.lunar_day)(l.day), th.ink3) })
    })
}

/// The days of `month` of `year` in `r`: a row of weekday letters, then a week to a row.
fn grid(c: &mut Canvas, t: &Strings, d: &Data, year: i32, month: u32, r: Rect, look: &Look) {
    let th = c.theme();
    let today = d.now.day_number();
    let first = days_from_civil(year, month, 1);
    let next = if month == 12 { days_from_civil(year + 1, 1, 1) } else { days_from_civil(year, month + 1, 1) };
    // 1970-01-01 was a Thursday.
    let lead = ((first + 4).rem_euclid(7) - d.week_start as i64).rem_euclid(7);
    let rows = ((lead + next - first) as usize).div_ceil(7);
    let w = r.w / 7.0;
    let weekend = |col: usize| matches!((d.week_start as usize + col) % 7, 0 | 6);
    for col in 0..7 {
        let ink = if weekend(col) { th.accent.alpha(0.85) } else { th.ink3 };
        let letter = (t.weekday_letter)((d.week_start + col as u32) % 7);
        c.text(letter, r.x + w * (col as f32 + 0.5), r.y + look.letters, s(look.letters).color(ink).center());
    }
    let top = r.y + look.letters + 6.0;
    let h = (r.max_y() - top) / rows as f32;
    let small = look.digits * 0.58;
    for i in 0..rows * 7 {
        let (row, col) = (i / 7, i % 7);
        let day = first - lead + i as i64;
        let inside = (first..next).contains(&day);
        if !inside && !look.others {
            continue;
        }
        let (cx, mid) = (r.x + w * (col as f32 + 0.5), top + h * (row as f32 + 0.5));
        let line = if look.lunar && inside { under(c, t, day) } else { None };
        // The number's middle, and with a line under it, the line's baseline.
        let (number_mid, line_base) = if look.lunar { (mid - small * 0.62, mid + small * 1.25) } else { (mid, 0.0) };
        let is_today = day == today;
        let round = (w.min(h) / 2.0 - 1.0).min(look.digits * 0.95);
        if is_today {
            if look.lunar {
                let (bw, bh) = ((w - 4.0).min(h * 1.25), h - 4.0);
                c.pill(Rect::new(cx - bw / 2.0, mid - bh / 2.0, bw, bh), th.accent, Some(9.0));
            } else {
                c.dot(cx, number_mid, round, th.accent, false);
            }
        }
        // Without a line to name it, a dot under the number marks what falls on the day.
        if !look.lunar && inside {
            if let Some((_, color)) = special(c, t, day) {
                let radius = (look.digits * 0.12).max(1.6);
                let below = number_mid + look.digits * 0.36 + (look.digits * 0.22).max(2.5) + radius;
                // Today's stays inside its round mark, in white.
                let (y, color) = if is_today { (below.min(number_mid + round - radius - 2.0), Rgba::hex(0xFFFFFF)) } else { (below, color) };
                c.dot(cx, y, radius, color, false);
            }
        }
        let (_, _, date) = civil_from_days(day);
        let ink = match (is_today, inside, weekend(col)) {
            (true, ..) => Rgba::hex(0xFFFFFF),
            (_, false, _) => th.ink3.alpha(0.55),
            (_, true, true) => th.accent,
            (_, true, false) => th.ink,
        };
        let weight = if is_today || look.lunar { s(look.digits).semibold() } else { s(look.digits) };
        c.text(&date.to_string(), cx, number_mid + look.digits * 0.36, weight.color(ink).center());
        if let Some((words, color)) = line {
            let color = if is_today { Rgba::hex(0xFFFFFF).alpha(0.9) } else { color };
            let size = fit(c, &words, &[small, small * 0.9, small * 0.8], Weight::Medium, w - 2.0);
            c.text_max(&words, cx, line_base, s(size).color(color).center(), w - 2.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_mark_the_festivals_and_solar_terms() {
        let c = Canvas::new(10, 10).unwrap();
        let marked = |t: &Strings| (1..=31).filter(|&d| special(&c, t, days_from_civil(2026, 12, d)).is_some()).collect::<Vec<_>>();
        // Major Snow and the Winter Solstice; in Chinese, Christmas too.
        assert_eq!(marked(crate::i18n::Lang::En.strings()), [7, 22]);
        assert_eq!(marked(crate::i18n::Lang::ZhHans.strings()), [7, 22, 25]);
    }

    #[test]
    fn a_days_line_names_what_falls_on_it() {
        let c = Canvas::new(10, 10).unwrap();
        let t = crate::i18n::Lang::ZhHans.strings();
        let on = |y, m, d| under(&c, t, days_from_civil(y, m, d)).map(|(w, _)| w);
        assert_eq!(on(2026, 12, 22).as_deref(), Some("冬至"));
        assert_eq!(on(2027, 2, 6).as_deref(), Some("春节"));
        assert_eq!(on(2026, 12, 25).as_deref(), Some("圣诞节"));
        // The first of a lunar month says which month; other days their number.
        assert_eq!(on(2026, 12, 9).as_deref(), Some("冬月"));
        assert_eq!(on(2026, 12, 20).as_deref(), Some("十二"));
    }
}
