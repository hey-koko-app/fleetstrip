//! Sunrise and sunset: the sun's way through the day as a curve over the
//! horizon, the sun where it is now, and when it next rises or sets; on the
//! largest card also how long the days are through the year, and today among
//! them. The times come with the weather's forecast for the place; the year's
//! days are worked out here.

use super::{Data, NARROW, ONE_ROW, TWO_ROWS, fit, heading, s};
use crate::feeds::weather::{Forecast, Report, Sun};
use crate::i18n::Strings;
use crate::render::{Canvas, Rect, Weight};
use crate::sky;
use crate::timefmt::{civil_from_days, days_from_civil};
use std::f32::consts::{PI, TAU};

const DAY: f32 = 86_400.0;

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    c.plain_card(r);
    let city = city.trim();
    match d.weather.get(city) {
        Some(Report::Ready(f)) if !f.suns.is_empty() => sun(c, t, d, f, r),
        Some(Report::Ready(_) | Report::Failed) => message(c, t, city, t.weather_unavailable, r),
        Some(Report::NotFound) => message(c, t, city, &(t.city_not_found)(city), r),
        _ => message(c, t, city, t.weather_loading, r),
    }
}

/// The card's title and a word about why there is no sun to show.
fn message(c: &mut Canvas, t: &Strings, city: &str, words: &str, r: Rect) {
    let th = c.theme();
    let title = if city.is_empty() { (t.widget_name)(crate::layout::Kind::Sun) } else { city };
    if r.h < ONE_ROW {
        c.text_max(title, r.x + 20.0, r.y + 32.0, s(17.0).semibold().color(th.ink2), r.w - 40.0);
        c.text_max(words, r.x + 20.0, r.y + 60.0, s(16.0).color(th.ink3), r.w - 40.0);
        return;
    }
    c.text_max(title, r.x + 20.0, r.y + 34.0, s(20.0).semibold().color(th.ink2), r.w - 40.0);
    c.text_max(words, r.mid_x(), r.mid_y() + 16.0, s(18.0).color(th.ink3).center(), r.w - 32.0);
}

/// "07:31" for seconds after midnight.
fn clock(seconds: i64) -> String {
    let m = seconds.rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// The next sunrise or sunset after `now` (seconds since 1970-01-01 as the
/// place's clocks read): whether it is a sunrise, and when. None while the sun
/// stays up or down for all the days known.
fn next(suns: &[Sun], now: i64) -> Option<(bool, i64)> {
    let events = suns.iter().flat_map(|s| [s.rise.map(|r| (true, s.day * 86_400 + r)), s.set.map(|v| (false, s.day * 86_400 + v))]);
    events.flatten().filter(|&(_, at)| at > now).min_by_key(|&(_, at)| at)
}

fn sun(c: &mut Canvas, t: &Strings, d: &Data, f: &Forecast, r: Rect) {
    let th = c.theme();
    let here = d.now.elsewhere(f.offset);
    let now = here.wall_seconds();
    let today_number = here.day_number();
    let today = *f.suns.iter().find(|s| s.day == today_number).unwrap_or(&f.suns[0]);
    let tomorrow = f.suns.iter().find(|s| s.day == today_number + 1);
    let since_midnight = (now - today_number * 86_400) as f32;
    // The words for what comes next: its name and time, and how long until then; or, for a day the sun stays up or down, that.
    let coming = next(&f.suns, now);
    let (event, at, until) = match coming {
        Some((rise, at)) => ((if rise { t.sunrise } else { t.sunset }), clock(at), (t.in_duration)(at - now)),
        None => ((if today.daylight > 0.0 { t.midnight_sun } else { t.polar_night }), String::new(), String::new()),
    };
    let rise = today.rise.map(clock).unwrap_or_else(|| "—".into());
    let set = today.set.map(clock).unwrap_or_else(|| "—".into());
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    if r.h < ONE_ROW {
        if r.w < NARROW {
            let first = if at.is_empty() { f.place.clone() } else { format!("{event} · {until}") };
            c.text_max(&first, l, r.y + 30.0, s(15.0).color(th.ink2), r.w - 40.0);
            let big = if at.is_empty() { event } else { &at };
            c.text_max(big, l - 1.0, r.y + 66.0, s(32.0).bold(), r.w - 40.0);
            return;
        }
        c.text(t.sunrise, l, r.y + 32.0, s(15.0).color(th.ink2));
        c.text(&rise, l, r.y + 63.0, s(26.0).semibold());
        c.text(t.sunset, right, r.y + 32.0, s(15.0).color(th.ink2).right());
        c.text(&set, right, r.y + 63.0, s(26.0).semibold().right());
        curve(c, &today, since_midnight, Rect::new(l + 92.0, r.y + 14.0, r.w - 224.0, r.h - 28.0));
        return;
    }
    if r.w < NARROW {
        heading(c, r, 20.0, th.sun, &f.place);
        c.text_max(event, l, r.y + 70.0, s(17.0).color(th.ink2), r.w - 40.0);
        if !at.is_empty() {
            c.text(&at, l - 1.0, r.y + 108.0, s(40.0).bold());
        }
        curve(c, &today, since_midnight, Rect::new(l, r.y + 122.0, r.w - 40.0, r.h - 140.0));
        return;
    }
    let length = (t.duration)(today.daylight.round() as i64);
    // While the sun stays up or down, that is said instead of the day's length and times.
    let up_and_down = today.rise.is_some() && today.set.is_some();
    if r.h < TWO_ROWS {
        let note = if up_and_down { format!("{} {length}", t.daylight) } else { event.to_string() };
        let width = c.text_width(&note, 16.0, Weight::Medium);
        c.text(&note, right, r.y + 38.0, s(16.0).color(th.ink2).right());
        title(c, r, &f.place, r.w - 40.0 - width - 16.0);
        curve(c, &today, since_midnight, Rect::new(l, r.y + 54.0, r.w - 40.0, 84.0));
        if up_and_down {
            c.text(&format!("{} {rise}", t.sunrise), l, r.max_y() - 18.0, s(17.0).semibold());
            c.text(&format!("{} {set}", t.sunset), right, r.max_y() - 18.0, s(17.0).semibold().right());
        }
        return;
    }
    // A full card: what comes next, large; the day's curve; the day in
    // figures; and the days through the year.
    heading(c, r, 20.0, th.sun, &f.place);
    if at.is_empty() {
        c.text_max(event, l - 1.0, r.y + 104.0, s(40.0).bold(), r.w - 40.0);
    } else {
        c.text_max(event, l, r.y + 68.0, s(16.0).color(th.ink2), r.w - 40.0);
        c.text(&at, l - 2.0, r.y + 110.0, s(46.0).bold());
        c.text_max(&until, right, r.y + 110.0, s(17.0).color(th.ink2).right(), r.w - 200.0);
    }
    curve(c, &today, since_midnight, Rect::new(l, r.y + 122.0, r.w - 40.0, 56.0));
    let w = (r.w - 40.0) / 3.0;
    for (i, (label, value)) in [(t.sunrise, rise), (t.sunset, set), (t.daylight, length)].into_iter().enumerate() {
        let x = l + w * i as f32;
        c.text_max(label, x, r.y + 200.0, s(13.5).color(th.ink2), w - 8.0);
        let size = fit(c, &value, &[19.0, 17.0, 15.0, 14.0], Weight::Semibold, w - 8.0);
        c.text_max(&value, x, r.y + 223.0, s(size).semibold(), w - 8.0);
    }
    let change = tomorrow.filter(|_| up_and_down).map(|next_day| (t.daylight_change)((next_day.daylight - today.daylight).round() as i64));
    let days = Year::of(today_number, f.latitude, f.longitude);
    year(c, t, &days, change.as_deref(), Rect::new(l, r.y + 238.0, r.w - 40.0, r.h - 238.0 - 12.0));
}

/// The place's name with the sun's dot, as `heading` writes a title, in no more than `room`.
fn title(c: &mut Canvas, r: Rect, place: &str, room: f32) {
    let th = c.theme();
    c.dot(r.x + 26.0, r.y + 30.0, 6.0, th.sun, false);
    c.text_max(place, r.x + 42.0, r.y + 38.0, s(24.0).semibold().color(th.ink2), room - 22.0);
}

/// The sun's way through the day in `area`: a curve over the whole day, above
/// the horizon from sunrise to sunset and below it at night, the day under it
/// lit down to the horizon, drawn from sunrise to sunset; its highest point
/// marked with the time; and the sun where it is `now` seconds after midnight.
fn curve(c: &mut Canvas, sun: &Sun, now: f32, area: Rect) {
    let th = c.theme();
    let rises_and_sets = matches!((sun.rise, sun.set), (Some(rise), Some(set)) if set > rise);
    let (noon, length) = match (sun.rise, sun.set) {
        (Some(rise), Some(set)) if rises_and_sets => ((rise + set) as f32 / 2.0, (set - rise) as f32),
        _ => (DAY / 2.0, (sun.daylight as f32).clamp(0.0, DAY)),
    };
    // How high the sun stands, from 1 at noon to -1 at midnight, shifted so that it is 0 at sunrise and sunset.
    let cut = (PI * length / DAY).cos();
    let height = |time: f32| (TAU * (time - noon) / DAY).cos() - cut;
    let x = |time: f32| area.x + area.w * time / DAY;
    let y = |time: f32| area.y + (1.0 - cut - height(time)) / 2.0 * area.h;
    let horizon = area.y + (1.0 - cut) / 2.0 * area.h;
    const STEPS: usize = 96;
    let points: Vec<(f32, f32, bool)> = (0..=STEPS)
        .map(|i| {
            let time = DAY * i as f32 / STEPS as f32;
            (x(time), y(time), height(time) >= 0.0)
        })
        .collect();
    // The day, lit between the curve and the horizon.
    let mut lit: Vec<(f32, f32)> = points.iter().map(|&(px, py, _)| (px, py.min(horizon))).collect();
    lit.push((area.max_x(), horizon));
    lit.push((area.x, horizon));
    c.polygon(&lit, th.sun.alpha(0.16));
    // The horizon, from sunrise to sunset only.
    let (from, to) = (x((noon - length / 2.0).max(0.0)), x((noon + length / 2.0).min(DAY)));
    if to > from {
        c.fill_rect(Rect::new(from, horizon - 0.75, to - from, 1.5), th.ink3.alpha(0.45));
    }
    for pair in points.windows(2) {
        let ((x0, y0, up0), (x1, y1, up1)) = (pair[0], pair[1]);
        let (color, width) = if up0 && up1 { (th.sun, 2.5) } else { (th.ink3.alpha(0.55), 1.5) };
        c.line(x0, y0, x1, y1, width, color);
    }
    let (sx, sy) = (x(now), y(now));
    // The highest point, at noon by the sun: a ring, a line down to the
    // horizon and the time under it, where there is room. The sun's dot is the
    // mark while it is there.
    if rises_and_sets {
        const LABEL: f32 = 12.0;
        let (px, py) = (x(noon), y(noon));
        c.line(px, py + 5.0, px, horizon, 1.0, th.ink3.alpha(0.6));
        if (px - sx).hypot(py - sy) >= 11.0 {
            c.dot(px, py, 4.5, th.card_bottom, false);
            c.circle(px, py, 3.5, 2.0, th.sun);
        }
        if area.max_y() - horizon >= LABEL + 4.0 {
            c.text(&clock(noon.round() as i64), px, horizon + LABEL + 3.0, s(LABEL).color(th.ink2).center());
        }
    }
    if height(now) >= 0.0 {
        c.dot(sx, sy, 7.0, th.sun, true);
    } else {
        c.dot(sx, sy, 5.0, th.ink3, false);
    }
}

/// The days of one year at a place.
struct Year {
    /// How long the sun is up on each, in seconds, from the first of January.
    lengths: Vec<f64>,
    /// Where each month starts among them.
    months: [usize; 12],
    /// Which of them is today.
    today: usize,
}

impl Year {
    /// The year of the day numbered `today` (days since 1970-01-01 as the
    /// place's clocks read) at `latitude` and `longitude`.
    fn of(today: i64, latitude: f64, longitude: f64) -> Year {
        let (year, _, _) = civil_from_days(today);
        let first = days_from_civil(year, 1, 1);
        let lengths = (first..days_from_civil(year + 1, 1, 1))
            .map(|day| {
                // At noon by the sun there.
                let noon = (day * 86_400 + 43_200) as f64 - longitude / 15.0 * 3600.0;
                sky::day_length(noon, latitude)
            })
            .collect();
        let months = std::array::from_fn(|m| (days_from_civil(year, m as u32 + 1, 1) - first) as usize);
        Year { lengths, months, today: (today - first) as usize }
    }

    /// Which day is the longest, and which the shortest: where days are as
    /// long for weeks, as under the midnight sun, the middle of the longest
    /// such run.
    fn extremes(&self) -> (usize, usize) {
        let pick = |longer: bool| {
            let order = |a: &f64, b: &f64| a.total_cmp(b);
            let days = self.lengths.iter().copied();
            let Some(most) = (if longer { days.max_by(order) } else { days.min_by(order) }) else { return 0 };
            let n = self.lengths.len();
            let such = |i: usize| (self.lengths[i % n] - most).abs() < 1.0;
            // Runs are counted round the year, from a day not among them: the
            // polar night goes on from December into January.
            let Some(start) = (0..n).find(|&i| !such(i)) else { return n / 2 };
            let (mut best, mut run) = ((0, 0), 0);
            for i in start..start + n {
                run = if such(i) { run + 1 } else { 0 };
                if run > best.1 {
                    best = (i + 1 - run, run);
                }
            }
            (best.0 + best.1 / 2) % n
        };
        (pick(true), pick(false))
    }
}

/// How long the days are through the year, in `area`: a caption, with `note`
/// on its right; a line from the first of January to the last of December, the
/// longest and the shortest day on it marked down to the months under it and
/// named with their lengths; and today as a dot on it.
fn year(c: &mut Canvas, t: &Strings, days: &Year, note: Option<&str>, area: Rect) {
    let th = c.theme();
    const LABEL: f32 = 12.0;
    let caption = area.y + 14.0;
    let used = c.text(t.daylight_year, area.x, caption, s(13.5).color(th.ink2));
    if let Some(note) = note {
        c.text_max(note, area.max_x(), caption, s(13.5).color(th.ink3).right(), area.w - used - 12.0);
    }
    let n = days.lengths.len();
    if n == 0 || days.today >= n {
        return;
    }
    // The line keeps a row above it for the longest day's length and one
    // below for the shortest's, and spans at least six hours, so that days
    // much the same all year are drawn nearly flat.
    let axis = area.max_y() - LABEL - 5.0;
    let (top, bottom) = (caption + 2.0 * LABEL + 4.0, axis - LABEL - 9.0);
    let (longest, shortest) = days.extremes();
    let (hi, lo) = (days.lengths[longest], days.lengths[shortest]);
    let (mid, half) = ((hi + lo) / 2.0, ((hi - lo) / 2.0).max(3.0 * 3600.0));
    let x = |i: usize| area.x + area.w * (i as f32 + 0.5) / n as f32;
    let y = |length: f64| top + ((mid + half - length) / (2.0 * half)) as f32 * (bottom - top);

    // The months along the bottom.
    c.fill_rect(Rect::new(area.x, axis - 0.5, area.w, 1.0), th.ink3.alpha(0.35));
    for &start in &days.months {
        c.fill_rect(Rect::new(x(start) - 0.5, axis, 1.0, 4.0), th.ink3.alpha(0.5));
    }

    let points: Vec<(f32, f32)> = days.lengths.iter().enumerate().map(|(i, &length)| (x(i), y(length))).collect();
    let lines: Vec<(f32, f32, f32, f32)> = points.windows(2).map(|p| (p[0].0, p[0].1, p[1].0, p[1].1)).collect();
    c.lines(&lines, 2.0, th.sun);
    // The longest and the shortest day: a ring on the line and a line down
    // from it to the months; where today's dot stands on one, the dot is its
    // mark. Days much the same all year have only the longest marked.
    let (tx, ty) = points[days.today];
    let marked: &[usize] = if hi - lo >= 60.0 { &[longest, shortest] } else { &[longest] };
    for &day in marked {
        let (px, py) = points[day];
        c.line(px, py + 5.0, px, axis, 1.0, th.ink3.alpha(0.6));
        if (px - tx).hypot(py - ty) >= 11.0 {
            c.dot(px, py, 4.5, th.card_bottom, false);
            c.circle(px, py, 3.5, 2.0, th.sun);
        }
    }
    // Today: a dot on the line.
    c.dot(tx, ty, 7.0, th.card_bottom, false);
    c.dot(tx, ty, 5.0, th.sun, false);
    for (m, &start) in days.months.iter().enumerate().step_by(3) {
        c.text(&(t.month_short)(m as u32 + 1), x(start), area.max_y(), s(LABEL).color(th.ink3));
    }

    // The longest day's length over it; the shortest's under it, beside its
    // line, on the side with room.
    let longest_name = (t.duration)(hi.round() as i64);
    let w = c.text_width(&longest_name, LABEL, Weight::Medium);
    let lx = (x(longest) - w / 2.0).clamp(area.x, area.max_x() - w);
    c.text(&longest_name, lx, y(hi) - 10.0, s(LABEL).color(th.ink2));
    if marked.len() > 1 {
        let name = (t.duration)(lo.round() as i64);
        let (sx, w) = (x(shortest), c.text_width(&name, LABEL, Weight::Medium));
        let left = if sx + 7.0 + w <= area.max_x() { sx + 7.0 } else { sx - 7.0 - w };
        c.text(&name, left, y(lo) + LABEL + 8.0, s(LABEL).color(th.ink2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_sunrise_or_sunset() {
        let day = |n: i64, rise: i64, set: i64| Sun { day: n, rise: Some(rise), set: Some(set), daylight: (set - rise) as f64 };
        let suns = [day(10, 7 * 3600, 17 * 3600), day(11, 7 * 3600 + 60, 17 * 3600 - 60)];
        assert_eq!(next(&suns, 10 * 86_400 + 3600), Some((true, 10 * 86_400 + 7 * 3600)));
        assert_eq!(next(&suns, 10 * 86_400 + 12 * 3600), Some((false, 10 * 86_400 + 17 * 3600)));
        assert_eq!(next(&suns, 10 * 86_400 + 20 * 3600), Some((true, 11 * 86_400 + 7 * 3600 + 60)));
        let night = Sun { day: 10, rise: None, set: None, daylight: 0.0 };
        assert_eq!(next(&[night], 10 * 86_400), None);
        assert_eq!(clock(7 * 3600 + 31 * 60), "07:31");
    }

    #[test]
    fn a_year_of_days_from_the_first_of_january() {
        // Chicago on 2026-12-17: the longest day at midsummer, the shortest at midwinter.
        let today = days_from_civil(2026, 12, 17);
        let days = Year::of(today, 41.88, -87.63);
        assert_eq!(days.lengths.len(), 365);
        assert_eq!(days.today, 350);
        assert_eq!((days.months[0], days.months[1], days.months[11]), (0, 31, 334));
        let (longest, shortest) = days.extremes();
        assert!((169..=173).contains(&longest), "{longest}");
        assert!(shortest >= 352 || shortest <= 1, "{shortest}");
        // Under the midnight sun, the middle of the weeks it does not set.
        let tromso = Year::of(today, 69.65, 18.96);
        let (longest, shortest) = tromso.extremes();
        assert!((165..=178).contains(&longest), "{longest}");
        assert!(shortest >= 352 || shortest <= 2, "{shortest}");
        // A leap year has a day more.
        assert_eq!(Year::of(days_from_civil(2028, 3, 1), 41.88, -87.63).lengths.len(), 366);
    }
}
