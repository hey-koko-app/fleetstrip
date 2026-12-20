//! Today in the Chinese calendar: the lunar date and year, the coming solar
//! term and the coming festivals, with how many days until each.

use super::{Data, NARROW, ONE_ROW, TWO_ROWS, fit, s};
use crate::i18n::Strings;
use crate::lunar::{self, LunarDate};
use crate::render::{Canvas, Rect, Weight};
use crate::timefmt::civil_from_days;

/// Something coming: its name, its day, and the days until it.
struct Coming {
    name: &'static str,
    day: i64,
    away: i64,
}

/// The lunar date in `w` from (x, y), its baseline: on one line at the first
/// of `sizes` it fits, else the month above and the day below, large.
fn date(c: &mut Canvas, t: &Strings, date: &LunarDate, x: f32, y: f32, w: f32, sizes: &[f32]) {
    let whole = (t.lunar_date)(date);
    let smallest = sizes.last().copied().unwrap_or(20.0);
    if c.text_width(&whole, smallest, Weight::Bold) <= w {
        let size = fit(c, &whole, sizes, Weight::Bold, w);
        c.text(&whole, x, y, s(size).bold());
        return;
    }
    let th = c.theme();
    let big = sizes.first().copied().unwrap_or(30.0);
    c.text_max(&(t.lunar_month)(date), x, y - big * 0.95, s(18.0).semibold().color(th.ink2), w);
    let day = (t.lunar_day)(date.day);
    let size = fit(c, &day, sizes, Weight::Bold, w);
    c.text_max(&day, x, y, s(size).bold(), w);
}

/// The year as a card's title, with a dot, as large as fits; without the dot if it fits only so.
fn title(c: &mut Canvas, r: Rect, text: &str) {
    let th = c.theme();
    const SIZES: [f32; 4] = [24.0, 21.0, 18.0, 16.0];
    let dot = c.text_width(text, SIZES[3], Weight::Semibold) <= r.w - 62.0;
    let (x, room) = if dot { (r.x + 42.0, r.w - 62.0) } else { (r.x + 20.0, r.w - 40.0) };
    let size = fit(c, text, &SIZES, Weight::Semibold, room);
    if dot {
        c.dot(r.x + 26.0, r.y + 30.0, 6.0, th.accent, false);
    }
    c.text_max(text, x, r.y + 38.0, s(size).semibold().color(th.ink2), room);
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    // Chinese in a rounded design: softer, more like a calendar on the wall.
    c.rounded_chinese(true);
    card(c, t, d, r);
    c.rounded_chinese(false);
}

fn card(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let today = d.now.day_number();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let Some(lunar_date) = lunar::lunar(today) else {
        c.text_max((t.widget_name)(crate::layout::Kind::Lunar), l, r.y + 34.0, s(20.0).semibold().color(th.ink2), r.w - 40.0);
        c.text_max(t.lunar_beyond, r.mid_x(), r.mid_y() + 16.0, s(18.0).color(th.ink3).center(), r.w - 32.0);
        return;
    };
    let year = (t.lunar_year)(lunar_date.year);
    let term = lunar::next_term(today).map(|(k, day)| Coming { name: (t.solar_term)(k), day, away: day - today });
    let festivals: Vec<Coming> =
        lunar::coming_festivals(today, 5).into_iter().map(|(f, day)| Coming { name: (t.festival)(f), day, away: day - today }).collect();
    // The solar term and festivals together, the nearest first.
    let mut coming: Vec<&Coming> = term.iter().chain(festivals.iter()).collect();
    coming.sort_by_key(|c| c.day);
    if r.h < ONE_ROW {
        let w = if r.w < NARROW { r.w - 40.0 } else { 200.0 };
        let whole = (t.lunar_date)(&lunar_date);
        // On one line, the date if it fits, else the month above and the day.
        let (above, below) = if c.text_width(&whole, 20.0, Weight::Semibold) <= w {
            (year.clone(), whole)
        } else {
            ((t.lunar_month)(&lunar_date), (t.lunar_day)(lunar_date.day))
        };
        c.text_max(&above, l, r.y + 31.0, s(15.0).color(th.ink2), w);
        let size = fit(c, &below, &[26.0, 23.0, 20.0], Weight::Semibold, w);
        c.text_max(&below, l, r.y + 63.0, s(size).semibold(), w);
        if let (false, Some(next)) = (r.w < NARROW, coming.first()) {
            let room = r.w - 40.0 - w - 16.0;
            c.text_max(&(t.days_away)(next.away), right, r.y + 31.0, s(15.0).color(th.ink2).right(), room);
            let size = fit(c, next.name, &[22.0, 19.0, 16.0], Weight::Semibold, room);
            c.text_max(next.name, right, r.y + 63.0, s(size).semibold().right(), room);
        }
        return;
    }
    title(c, r, &year);
    if r.w < NARROW {
        date(c, t, &lunar_date, l, r.y + 104.0, r.w - 40.0, &[34.0, 30.0, 26.0]);
        if let Some(next) = coming.first() {
            let size = fit(c, next.name, &[18.0, 16.0, 14.0], Weight::Semibold, r.w - 40.0);
            c.text_max(next.name, l, r.y + 136.0, s(size).semibold(), r.w - 40.0);
            c.text_max(&(t.days_away)(next.away), l, r.y + 158.0, s(15.0).color(th.ink2), r.w - 40.0);
        }
        return;
    }
    // Today on the left; what comes next on the right, or in a list below on a full card.
    let left = if r.h < TWO_ROWS { 190.0 } else { r.w - 40.0 };
    date(c, t, &lunar_date, l - 2.0, r.y + 108.0, left, &[48.0, 42.0, 36.0, 30.0]);
    c.text_max(&(t.date_and_weekday)(d.now), l, r.y + 142.0, s(17.0).color(th.ink2), left);
    if r.h < TWO_ROWS {
        let x = l + left + 16.0;
        let w = right - x;
        for (i, next) in coming.iter().take(2).enumerate() {
            let y = r.y + 82.0 + i as f32 * 56.0;
            let size = fit(c, next.name, &[22.0, 19.0, 17.0, 15.0], Weight::Semibold, w);
            c.text_max(next.name, x, y, s(size).semibold(), w);
            c.text_max(&(t.days_away)(next.away), x, y + 24.0, s(15.0).color(th.ink2), w);
        }
        return;
    }
    c.rule(l, r.y + 164.0, r.w - 40.0);
    for (i, next) in coming.iter().take(5).enumerate() {
        let y = r.y + 200.0 + i as f32 * 34.0;
        let (_, month, day) = civil_from_days(next.day);
        c.text_max(next.name, l, y, s(19.0).semibold(), r.w * 0.45);
        c.text(&format!("{month}/{day}"), l + r.w * 0.48, y, s(17.0).color(th.ink2));
        c.text(&(t.days_away)(next.away), right, y, s(17.0).color(th.ink2).right());
    }
}
