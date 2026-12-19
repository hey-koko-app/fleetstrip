//! The weather widget, with the sky drawn as small vector icons.

use super::{Data, NARROW, TWO_ROWS, s};
use crate::feeds::weather::{Forecast, Report, Sky};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::{Rgba, Theme};
use std::f32::consts::TAU;

/// A temperature kept in °C, in the unit shown, as a whole number.
fn whole(d: &Data, celsius: f64) -> String {
    let v = if d.fahrenheit { celsius * 9.0 / 5.0 + 32.0 } else { celsius };
    let n = v.round();
    // No "-0".
    format!("{}", if n == 0.0 { 0.0 } else { n })
}

/// A temperature as `whole` gives it, with a degree sign.
fn degrees(d: &Data, celsius: f64) -> String {
    format!("{}°", whole(d, celsius))
}

/// The temperature now, large, with its unit behind it.
fn now(c: &mut Canvas, d: &Data, celsius: f64, x: f32, y: f32, size: f32) {
    let unit = if d.fahrenheit { "°F" } else { "°C" };
    c.value(&whole(d, celsius), unit, x, y, size, size * 0.5, c.theme().ink, Align::Left);
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    c.plain_card(r);
    match d.weather.get(city) {
        Some(Report::Ready(f)) => forecast(c, t, d, f, r),
        Some(Report::NotFound) => message(c, t, city, &(t.city_not_found)(city.trim()), r),
        Some(Report::Failed) => message(c, t, city, t.weather_unavailable, r),
        _ => message(c, t, city, t.weather_loading, r),
    }
}

/// The card's title and a word about why there is no forecast.
fn message(c: &mut Canvas, t: &Strings, city: &str, words: &str, r: Rect) {
    let th = c.theme();
    let l = r.x + 20.0;
    let title = if city.trim().is_empty() { t.weather } else { city.trim() };
    c.text_max(title, l, r.y + 34.0, s(20.0).semibold().color(th.ink2), r.w - 40.0);
    c.text_max(words, r.mid_x(), r.mid_y() + 16.0, s(18.0).color(th.ink3).center(), r.w - 32.0);
}

fn forecast(c: &mut Canvas, t: &Strings, d: &Data, f: &Forecast, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let today = f.days.first();
    let high_low = today.map(|day| (t.high_low)(&degrees(d, day.high), &degrees(d, day.low))).unwrap_or_default();
    if r.w < NARROW {
        icon(c, th, f.sky, f.day, right - 18.0, r.y + 30.0, 38.0);
        c.text_max(&f.place, l, r.y + 34.0, s(20.0).semibold(), r.w - 84.0);
        now(c, d, f.temp, l - 2.0, r.y + 96.0, 52.0);
        c.text_max((t.sky)(f.sky), l, r.y + 128.0, s(18.0).color(th.ink2), r.w - 40.0);
        c.text_max(&high_low, l, r.y + 156.0, s(16.0).color(th.ink2), r.w - 36.0);
        return;
    }

    // Now: the place and the temperature on the left, the sky on the right.
    c.text_max(&f.place, l, r.y + 32.0, s(20.0).semibold(), r.w * 0.55);
    now(c, d, f.temp, l - 2.0, r.y + 80.0, 46.0);
    icon(c, th, f.sky, f.day, right - 20.0, r.y + 30.0, 36.0);
    c.text_max((t.sky)(f.sky), right, r.y + 66.0, s(18.0).color(th.ink2).right(), r.w * 0.45);
    c.text_max(&high_low, right, r.y + 90.0, s(16.0).color(th.ink3).right(), r.w * 0.45);

    // The coming hours.
    let n = 6usize.min(f.hours.len());
    let step = (right - l) / n.max(1) as f32;
    for (i, h) in f.hours.iter().take(n).enumerate() {
        let cx = l + step * (i as f32 + 0.5);
        let label = if i == 0 { t.now.to_string() } else { (t.hour)(h.hour) };
        c.text(&label, cx, r.y + 116.0, s(15.0).color(th.ink3).center());
        icon(c, th, h.sky, h.day, cx, r.y + 137.0, 28.0);
        c.text(&degrees(d, h.temp), cx + 2.0, r.y + 164.0, s(18.0).semibold().center());
    }
    if r.h < TWO_ROWS {
        return;
    }

    // The coming days, each with its range on one scale.
    c.rule(l, r.y + 184.0, right - l);
    let days = &f.days[..f.days.len().min(((r.h - 194.0) / 34.0) as usize)];
    let lo = days.iter().map(|x| x.low).fold(f64::INFINITY, f64::min);
    let hi = days.iter().map(|x| x.high).fold(f64::NEG_INFINITY, f64::max);
    let span = (hi - lo).max(1.0);
    let name_w = days
        .iter()
        .enumerate()
        .map(|(i, x)| c.text_width(if i == 0 { t.today } else { (t.weekday_short)(x.weekday) }, 18.0, Weight::Medium))
        .fold(40.0, f32::max);
    // Name, icon, lowest, the range on one scale, highest.
    let icon_x = l + name_w + 26.0;
    let low_r = icon_x + 62.0;
    let (bar_l, bar_r) = (low_r + 12.0, right - 52.0);
    for (i, day) in days.iter().enumerate() {
        let y = r.y + 214.0 + i as f32 * 34.0;
        let name = if i == 0 { t.today } else { (t.weekday_short)(day.weekday) };
        c.text(name, l, y, s(18.0).color(th.ink));
        icon(c, th, day.sky, true, icon_x, y - 6.0, 26.0);
        c.text(&degrees(d, day.low), low_r, y, s(18.0).color(th.ink2).right());
        c.text(&degrees(d, day.high), right, y, s(18.0).semibold().right());
        let track = Rect::new(bar_l, y - 9.0, bar_r - bar_l, 6.0);
        c.pill(track, th.ink3.alpha(0.22), None);
        let x0 = track.x + track.w * ((day.low - lo) / span) as f32;
        let x1 = track.x + track.w * ((day.high - lo) / span) as f32;
        c.gradient_pill(Rect::new(x0, track.y, (x1 - x0).max(track.h), track.h), warmth(th, day.low), warmth(th, day.high));
    }
}

/// A colour for how warm a temperature in °C is: blue when freezing, green
/// when mild, yellow when warm, orange when hot.
fn warmth(th: &Theme, celsius: f64) -> Rgba {
    match celsius {
        c if c < 0.0 => th.cpu,
        c if c < 15.0 => th.memory,
        c if c < 26.0 => th.warning,
        _ => th.gpu,
    }
}

// MARK: Icons

/// The sky as an icon `size` units across, centred on (cx, cy).
pub fn icon(c: &mut Canvas, th: &Theme, sky: Sky, day: bool, cx: f32, cy: f32, size: f32) {
    let k = size;
    let (cloud_ink, back_ink) = (th.ink2, th.ink3);
    let rain = th.cpu;
    match sky {
        Sky::Clear => orb(c, th, day, cx, cy, k),
        Sky::MostlyClear => {
            orb(c, th, day, cx - 0.06 * k, cy - 0.06 * k, k * 0.9);
            cloud(c, cx + 0.16 * k, cy + 0.2 * k, k * 0.5, cloud_ink);
        }
        Sky::PartlyCloudy => {
            orb(c, th, day, cx - 0.16 * k, cy - 0.14 * k, k * 0.72);
            cloud(c, cx + 0.06 * k, cy + 0.08 * k, k * 0.8, cloud_ink);
        }
        Sky::Overcast => {
            cloud(c, cx + 0.12 * k, cy - 0.1 * k, k * 0.7, back_ink);
            cloud(c, cx - 0.04 * k, cy + 0.08 * k, k * 0.85, cloud_ink);
        }
        Sky::Fog => {
            cloud(c, cx, cy - 0.12 * k, k * 0.85, cloud_ink);
            for (i, w) in [0.62, 0.46].into_iter().enumerate() {
                let y = cy + (0.22 + i as f32 * 0.14) * k;
                c.line(cx - w * k / 2.0, y, cx + w * k / 2.0, y, 0.07 * k, back_ink);
            }
        }
        Sky::Drizzle | Sky::Rain | Sky::Showers | Sky::FreezingRain => {
            cloud(c, cx, cy - 0.12 * k, k * 0.85, cloud_ink);
            let long = if sky == Sky::Drizzle { 0.1 } else { 0.18 };
            for i in 0..3 {
                let x = cx + (i as f32 - 1.0) * 0.2 * k;
                let y = cy + 0.22 * k;
                if sky == Sky::FreezingRain && i == 1 {
                    c.dot(x, y + 0.06 * k, 0.05 * k, th.ink, false);
                } else {
                    c.line(x + 0.04 * k, y, x - 0.04 * k, y + long * k, 0.065 * k, rain);
                }
            }
        }
        Sky::Snow | Sky::SnowShowers => {
            cloud(c, cx, cy - 0.12 * k, k * 0.85, cloud_ink);
            for (i, dy) in [0.0, 0.1, 0.0].into_iter().enumerate() {
                let x = cx + (i as f32 - 1.0) * 0.2 * k;
                c.dot(x, cy + (0.26 + dy) * k, 0.055 * k, th.ink, false);
            }
        }
        Sky::Thunder => {
            cloud(c, cx, cy - 0.12 * k, k * 0.85, cloud_ink);
            let bolt = [(0.04, 0.1), (-0.1, 0.32), (0.0, 0.32), (-0.06, 0.48), (0.12, 0.24), (0.02, 0.24), (0.1, 0.1)];
            let pts: Vec<(f32, f32)> = bolt.iter().map(|&(x, y)| (cx + x * k, cy + y * k)).collect();
            c.polygon(&pts, th.warning);
        }
    }
}

/// The sun by day, the moon by night.
fn orb(c: &mut Canvas, th: &Theme, day: bool, cx: f32, cy: f32, k: f32) {
    if day {
        c.dot(cx, cy, 0.2 * k, th.warning, false);
        for i in 0..8 {
            let a = i as f32 * TAU / 8.0;
            let (sx, sy) = (a.cos(), a.sin());
            c.line(cx + sx * 0.31 * k, cy + sy * 0.31 * k, cx + sx * 0.43 * k, cy + sy * 0.43 * k, 0.07 * k, th.warning);
        }
    } else {
        c.polygon(&crescent(cx, cy, 0.3 * k), th.ink2);
    }
}

/// A crescent moon: a disc of `radius` with a smaller one taken out at its top right.
fn crescent(cx: f32, cy: f32, radius: f32) -> Vec<(f32, f32)> {
    let (dx, dy, inner) = (0.5 * radius, -0.38 * radius, 0.84 * radius);
    let toward = dy.atan2(dx);
    let steps = 56;
    let outside = |x: f32, y: f32| (x - dx).powi(2) + (y - dy).powi(2) > inner * inner;
    let inside = |x: f32, y: f32| x * x + y * y < radius * radius;
    let mut outer: Vec<(f32, f32)> = (1..steps)
        .map(|i| toward + TAU * i as f32 / steps as f32)
        .map(|a| (radius * a.cos(), radius * a.sin()))
        .filter(|&(x, y)| outside(x, y))
        .collect();
    let mut bite: Vec<(f32, f32)> = (1..steps)
        .map(|i| toward + TAU * i as f32 / steps as f32)
        .map(|a| (dx + inner * a.cos(), dy + inner * a.sin()))
        .filter(|&(x, y)| inside(x, y))
        .collect();
    // The bite's arc goes back from where the outer arc ends.
    if let (Some(&end), Some(&first), Some(&last)) = (outer.last(), bite.first(), bite.last()) {
        let dist = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2);
        if dist(end, last) < dist(end, first) {
            bite.reverse();
        }
    }
    outer.append(&mut bite);
    outer.into_iter().map(|(x, y)| (cx + x, cy + y)).collect()
}

/// A cloud about `k` units wide, its middle at (cx, cy).
fn cloud(c: &mut Canvas, cx: f32, cy: f32, k: f32, ink: Rgba) {
    c.pill(Rect::new(cx - 0.42 * k, cy - 0.02 * k, 0.84 * k, 0.26 * k), ink, None);
    c.dot(cx - 0.17 * k, cy + 0.0 * k, 0.19 * k, ink, false);
    c.dot(cx + 0.1 * k, cy - 0.06 * k, 0.25 * k, ink, false);
}
