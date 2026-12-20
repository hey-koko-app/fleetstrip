//! Widgets of time: a clock on a dial, of this Mac or of another place,
//! and clocks of a few places side by side.

use super::{Data, ONE_ROW, TWO_ROWS, fit, s, two_lines};
use crate::i18n::Strings;
use crate::layout::{DEFAULT_CITIES, MOST_CITIES};
use crate::render::{Canvas, Rect, Weight};
use crate::theme::{Mode, Rgba, Theme};
use crate::timefmt::LocalTime;
use crate::zones::Report;

// MARK: Places

/// The time in `city` ("" for this Mac) and its name to show, or, until it is known, why not.
fn time_in(t: &Strings, d: &Data, city: &str) -> Result<(LocalTime, String), String> {
    let city = city.trim();
    match d.zones.get(city) {
        Some(Report::Ready(p)) if city.is_empty() => Ok((*d.now, if p.name.is_empty() { t.here.to_string() } else { p.name.clone() })),
        Some(Report::Ready(p)) => Ok((d.now.elsewhere(p.offset), p.name.clone())),
        Some(Report::NotFound) => Err((t.city_not_found)(city)),
        Some(Report::Failed) => Err((t.zone_failed)(city)),
        Some(Report::Looking) | None => Err(t.zone_looking.to_string()),
    }
}

/// Whether it is day where clocks read `time`: from six in the morning to six in the evening.
fn daytime(time: &LocalTime) -> bool {
    (6..18).contains(&time.hour)
}

// MARK: Analog clock

/// The time on a dial, the second hand turning each second: this Mac's, or
/// that of `city`, whose name the dial then shows. Large dials have the date;
/// a wide card has the time and the date beside the dial.
pub fn analog_clock(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let elsewhere = !city.trim().is_empty();
    let (time, label) = match time_in(t, d, city) {
        Ok((time, name)) => (Some(time), elsewhere.then_some(name)),
        Err(why) => (None, Some(why)),
    };
    let face = Face::of(th);
    if r.w >= r.h * 1.6 {
        let radius = r.h / 2.0 - 12.0;
        let cx = r.x + 14.0 + radius;
        dial(c, cx, r.mid_y(), radius, face, time.as_ref(), None, None);
        let l = cx + radius + 26.0;
        let w = r.max_x() - 22.0 - l;
        let Some(time) = time else {
            c.text_max(label.as_deref().unwrap_or_default(), l, r.mid_y() + 8.0, s(20.0).color(th.ink2), w);
            return;
        };
        let clock = time.clock();
        let size = fit(c, &clock, &[56.0, 50.0, 44.0], Weight::Bold, w);
        c.text(&clock, l - 2.0, r.mid_y() - 13.0, s(size).bold());
        c.text_max(&(t.date)(&time), l, r.mid_y() + 23.0, s(24.0).semibold(), w);
        let last = label.unwrap_or_else(|| (t.weekday)(&time).to_string());
        c.text_max(&last, l, r.mid_y() + 51.0, s(22.0).color(th.ink2), w);
        return;
    }
    let side = r.w.min(r.h);
    let radius = side / 2.0 - (side * 0.045).max(8.0);
    let date = time.filter(|_| radius >= 100.0).map(|time| ((t.weekday_short)(time.weekday).to_uppercase(), time.day.to_string()));
    dial(c, r.mid_x(), r.mid_y(), radius, face, time.as_ref(), label.as_deref(), date);
}

// MARK: World clock

/// A dial for each of `cities` ("" is this Mac), side by side, or two by two
/// in a square; under each, or beside it in one row, the city's name and how
/// its day and time differ from here. A dial is light by day and dark by night.
pub fn world_clock(c: &mut Canvas, t: &Strings, d: &Data, cities: &[String], r: Rect) {
    c.plain_card(r);
    let defaults: Vec<String>;
    let cities = if cities.is_empty() {
        defaults = DEFAULT_CITIES.iter().map(|s| s.to_string()).collect();
        &defaults[..]
    } else {
        cities
    };
    let grid = r.h >= TWO_ROWS;
    let room = if grid { 4 } else { ((r.w / 180.0) as usize).clamp(1, MOST_CITIES) };
    let shown = &cities[..cities.len().min(room)];
    let n = shown.len().max(1);
    let (cols, rows) = if grid && n > 2 { (2, 2) } else { (n, 1) };
    let inner = r.inset(6.0, if grid && rows == 1 { r.h / 4.0 } else { 0.0 });
    let (w, h) = (inner.w / cols as f32, inner.h / rows as f32);
    for (i, city) in shown.iter().enumerate() {
        let slot = Rect::new(inner.x + (i % cols) as f32 * w, inner.y + (i / cols) as f32 * h, w, h);
        place(c, t, d, city, slot);
    }
}

/// One city of a world clock in `r`: a dial with its name and difference
/// under it, or, in one row, beside it.
fn place(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    let th = c.theme();
    // How the place's day and time differ from here, and, for little room, its time alone.
    let (time, name, note, short) = match time_in(t, d, city) {
        Ok((time, name)) => {
            let (days, minutes) = (time.day_number() - d.now.day_number(), (time.offset - d.now.offset) / 60);
            let note = if city.trim().is_empty() { t.local_time.to_string() } else { (t.time_difference)(days, minutes) };
            let short = if city.trim().is_empty() { note.clone() } else { (t.hours_difference)(minutes) };
            (Some(time), name, note, short)
        }
        Err(why) => (None, city.trim().to_string(), why.clone(), why),
    };
    let face = match time {
        Some(time) if !daytime(&time) => Face::Night,
        Some(_) => Face::Day,
        None => Face::of(th),
    };
    if r.h < ONE_ROW {
        let radius = r.h / 2.0 - 9.0;
        let room = r.w - 2.0 * radius - 32.0;
        let note = if c.text_width(&note, 15.0, Weight::Medium) <= room { note } else { short };
        let words = c.text_width(&name, 19.0, Weight::Semibold).max(c.text_width(&note, 15.0, Weight::Medium)).min(room);
        // The dial and the words beside it, in the middle of the room.
        let cx = r.x + ((r.w - 2.0 * radius - 12.0 - words) / 2.0).max(10.0) + radius;
        dial(c, cx, r.mid_y(), radius, face, time.as_ref(), None, None);
        let l = cx + radius + 12.0;
        c.text_max(&name, l, r.mid_y() - 3.0, s(19.0).semibold(), room);
        c.text_max(&note, l, r.mid_y() + 19.0, s(15.0).color(th.ink2), room);
        return;
    }
    let radius = ((r.h - 76.0) / 2.0).min(r.w / 2.0 - 12.0);
    let cy = r.y + 14.0 + radius;
    dial(c, r.mid_x(), cy, radius, face, time.as_ref(), None, None);
    c.text_max(&name, r.mid_x(), cy + radius + 26.0, s(20.0).semibold().center(), r.w - 12.0);
    let note = if c.text_width(&note, 15.0, Weight::Medium) <= r.w - 12.0 { note } else { short };
    c.text_max(&note, r.mid_x(), cy + radius + 47.0, s(15.0).color(th.ink2).center(), r.w - 12.0);
}

// MARK: Dial

/// How a dial looks: light, as by day, or dark, as by night.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Day,
    Night,
}

impl Face {
    /// The face that goes with the theme: light on a light card, dark on a dark one.
    fn of(th: &Theme) -> Face {
        match th.mode {
            Mode::Light => Face::Day,
            Mode::Dark => Face::Night,
        }
    }
}

/// The colours of a dial.
struct Colors {
    /// The shadow it casts on the card, darkest at its edge.
    shadow: Rgba,
    middle: Rgba,
    edge: Rgba,
    rim: Rgba,
    ink: Rgba,
    /// Minute marks and the name of the place.
    faint: Rgba,
    soft: Rgba,
}

fn colors(face: Face, th: &Theme) -> Colors {
    let shadow = match th.mode {
        Mode::Light => Rgba::hex(0x1B2330).alpha(0.16),
        Mode::Dark => Rgba::hex(0x000000).alpha(0.5),
    };
    match face {
        Face::Day => Colors {
            shadow,
            middle: Rgba::hex(0xFFFFFF),
            edge: Rgba::hex(0xF0F2F5),
            rim: Rgba::hex(0x0B0B0B).alpha(0.07),
            ink: Rgba::hex(0x15181D),
            faint: Rgba::hex(0x8A8F98),
            soft: Rgba::hex(0x5F646C),
        },
        Face::Night => Colors {
            shadow,
            middle: Rgba::hex(0x0F1218),
            edge: Rgba::hex(0x0A0C10),
            rim: Rgba::hex(0xFFFFFF).alpha(0.12),
            ink: Rgba::hex(0xF3F6FA),
            faint: Rgba::hex(0x6F7B8B),
            soft: Rgba::hex(0xA3AEBD),
        },
    }
}

/// A dial of `radius` around (cx, cy), lifted off the card by a soft shadow,
/// with hands showing `time` if known. `label` names the place above the
/// middle; `date` (the weekday and the day) is written under it. Large dials
/// have every number and minute mark, smaller ones fewer, the smallest none.
#[allow(clippy::too_many_arguments)]
fn dial(c: &mut Canvas, cx: f32, cy: f32, radius: f32, face: Face, time: Option<&LocalTime>, label: Option<&str>, date: Option<(String, String)>) {
    use std::f32::consts::TAU;
    let th = c.theme();
    let k = colors(face, th);
    // Where `turn` round from twelve o'clock (0 to 1), at `length` from the middle, is.
    let at = |turn: f32, length: f32| (cx + length * (turn * TAU).sin(), cy - length * (turn * TAU).cos());
    let u = radius / 100.0;
    let blur = (8.0 * u).max(4.0);
    c.shaded_dot(cx, cy + blur * 0.4, radius + blur, &[((radius - blur) / (radius + blur), k.shadow), (1.0, k.shadow.alpha(0.0))]);
    c.shaded_dot(cx, cy, radius, &[(0.0, k.middle), (0.7, k.middle), (1.0, k.edge)]);
    c.circle(cx, cy, radius - 0.5, 1.0, k.rim);
    let minutes = radius >= 60.0;
    for i in 0..60 {
        let (from, width, color) = match (i % 5 == 0, minutes) {
            (true, _) => (0.87, (2.6 * u).max(1.6), k.ink),
            (false, true) => (0.915, (1.1 * u).max(1.0), k.faint),
            (false, false) => continue,
        };
        let turn = i as f32 / 60.0;
        let ((x0, y0), (x1, y1)) = (at(turn, radius * from), at(turn, radius * 0.95));
        c.line(x0, y0, x1, y1, width, color);
    }
    // Every number on a large dial; the four quarters, larger, on a smaller one.
    let numbers: (&[u32], f32) = match radius {
        r if r >= 100.0 => (&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 17.0 * u),
        r if r >= 60.0 => (&[3, 6, 9, 12], 21.0 * u),
        _ => (&[], 0.0),
    };
    for &h in numbers.0 {
        let (x, y) = at(h as f32 / 12.0, radius * 0.71);
        c.text(&h.to_string(), x, y + numbers.1 * 0.36, s(numbers.1).color(k.ink).center());
    }
    match (label, time) {
        // The place's name, above the middle.
        (Some(label), Some(_)) => {
            let size = (11.0 * u).clamp(12.0, 19.0);
            c.text_max(&label.to_uppercase(), cx, cy - 33.0 * u + size * 0.36, s(size).semibold().color(k.soft).center(), radius * 0.9);
        }
        // Why there are no hands, across the middle.
        (Some(why), None) => {
            let size = (12.0 * u).clamp(13.0, 18.0);
            let lines = two_lines(c, why, size, radius * 1.3);
            let top = cy - (lines.len() as f32 - 1.0) * size * 0.65 + size * 0.36;
            for (n, line) in lines.iter().enumerate() {
                c.text_max(line, cx, top + n as f32 * size * 1.3, s(size).color(k.soft).center(), radius * 1.4);
            }
        }
        _ => {}
    }
    if let Some((weekday, day)) = date {
        let size = (10.5 * u).clamp(13.0, 19.0);
        let gap = size * 0.3;
        let (ww, dw) = (c.text_width(&weekday, size, Weight::Semibold), c.text_width(&day, size, Weight::Semibold));
        let (l, y) = (cx - (ww + gap + dw) / 2.0, cy + 38.0 * u + size * 0.36);
        c.text(&weekday, l, y, s(size).semibold().color(th.accent));
        c.text(&day, l + ww + gap, y, s(size).semibold().color(k.ink));
    }
    let Some(time) = time else { return };
    // The hands, each with a soft shadow: two strokes, wider and fainter, a little below.
    let second = time.second as f32;
    let minute = time.minute as f32 + second / 60.0;
    let hour = (time.hour % 12) as f32 + minute / 60.0;
    let drop = (1.6 * u).max(1.0);
    let segment = |c: &mut Canvas, turn: f32, from: f32, to: f32, width: f32, color: Rgba| {
        let ((x0, y0), (x1, y1)) = (at(turn, radius * from), at(turn, radius * to));
        for (wider, a) in [(3.0 * u + 2.0, 0.25), (1.2 * u + 0.5, 0.45)] {
            c.line(x0, y0 + drop, x1, y1 + drop, width + wider, k.shadow.alpha(k.shadow.a * a));
        }
        c.line(x0, y0, x1, y1, width, color);
    };
    // Hour and minute hands have a slim neck from the middle.
    let neck = (2.4 * u).max(1.6);
    for (turn, length, width) in [(hour / 12.0, 0.52, (7.5 * u).max(3.5)), (minute / 60.0, 0.84, (5.4 * u).max(2.6))] {
        segment(c, turn, 0.0, 0.17, neck, k.ink);
        segment(c, turn, 0.17, length, width, k.ink);
    }
    c.dot(cx, cy, (5.0 * u).max(3.0), k.ink, false);
    let turn = second / 60.0;
    segment(c, turn + 0.5, 0.06, 0.20, (3.2 * u).max(2.0), th.accent);
    segment(c, turn, 0.0, 0.92, (1.3 * u).max(1.0), th.accent);
    c.dot(cx, cy, (3.4 * u).max(2.2), th.accent, false);
    c.dot(cx, cy, (1.3 * u).max(0.8), k.middle, false);
}
