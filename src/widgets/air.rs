//! Air quality: the index now in its band's colour and words, a gauge of the
//! six bands, the particles and gases behind it, and the index a day back and
//! a day ahead.

use super::{Data, NARROW, ONE_ROW, TWO_ROWS, heading, s};
use crate::feeds::air::{Air, Report, level};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect};

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    c.plain_card(r);
    let city = city.trim();
    match d.air.get(city) {
        Some(Report::Ready(a)) => air(c, t, d, a, r),
        Some(Report::NotFound) => message(c, t, city, &(t.city_not_found)(city), r),
        Some(Report::Failed) => message(c, t, city, t.air_unavailable, r),
        _ => message(c, t, city, t.air_loading, r),
    }
}

/// The card's title and a word about why there is no air to show.
fn message(c: &mut Canvas, t: &Strings, city: &str, words: &str, r: Rect) {
    let th = c.theme();
    let title = if city.is_empty() { (t.widget_name)(crate::layout::Kind::AirQuality) } else { city };
    if r.h < ONE_ROW {
        c.text_max(title, r.x + 20.0, r.y + 32.0, s(17.0).semibold().color(th.ink2), r.w - 40.0);
        c.text_max(words, r.x + 20.0, r.y + 60.0, s(16.0).color(th.ink3), r.w - 40.0);
        return;
    }
    c.text_max(title, r.x + 20.0, r.y + 34.0, s(20.0).semibold().color(th.ink2), r.w - 40.0);
    c.text_max(words, r.mid_x(), r.mid_y() + 16.0, s(18.0).color(th.ink3).center(), r.w - 32.0);
}

/// A reading in µg/m³: one decimal below 10, else whole.
fn amount(v: Option<f64>) -> String {
    match v {
        Some(v) if v < 10.0 => format!("{v:.1}"),
        Some(v) => format!("{v:.0}"),
        None => "—".into(),
    }
}

fn air(c: &mut Canvas, t: &Strings, d: &Data, a: &Air, r: Rect) {
    let th = c.theme();
    let band = level(a.aqi);
    let color = th.aqi[band];
    let index = format!("{:.0}", a.aqi);
    let words = (t.aqi_level)(band);
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    if r.h < ONE_ROW {
        if r.w < NARROW {
            c.dot(l + 5.0, r.y + 25.0, 5.0, color, false);
            c.text_max(words, l + 16.0, r.y + 30.0, s(15.0).color(th.ink2), r.w - 56.0);
            c.value(&index, "AQI", l - 1.0, r.y + 66.0, 32.0, 15.0, th.ink, Align::Left);
            return;
        }
        c.dot(l + 5.0, r.y + 31.0, 5.0, color, false);
        c.text_max(&a.place, l + 18.0, r.y + 38.0, s(19.0).semibold(), 190.0);
        c.text_max(words, l, r.y + 63.0, s(15.0).color(th.ink2), 210.0);
        c.value(&index, "AQI", right, r.mid_y() + 15.0, 44.0, 17.0, th.ink, Align::Right);
        return;
    }
    heading(c, r, 20.0, color, &a.place);
    let column = if r.w < NARROW { r.w - 40.0 } else { 150.0 };
    c.value(&index, "AQI", l - 2.0, r.y + 104.0, 58.0, 18.0, th.ink, Align::Left);
    c.text_max(words, l, r.y + 132.0, s(17.0).semibold().color(th.ink2), column);
    gauge(c, a.aqi, Rect::new(l, r.y + 148.0, column, 8.0));
    if r.w < NARROW {
        return;
    }
    // The particles and gases, beside.
    let x = l + column + 28.0;
    c.text("µg/m³", right, r.y + 38.0, s(14.0).color(th.ink3).right());
    let rows = [("PM2.5", a.pm2_5), ("PM10", a.pm10), ("O₃", a.ozone), ("NO₂", a.nitrogen_dioxide)];
    for (i, (name, v)) in rows.into_iter().enumerate() {
        let y = r.y + 72.0 + i as f32 * 26.0;
        c.text(name, x, y, s(16.0).color(th.ink2));
        c.text(&amount(v), right, y, s(17.0).semibold().right());
    }
    if r.h < TWO_ROWS {
        return;
    }
    hours(c, t, d, a, Rect::new(l, r.y + 188.0, r.w - 40.0, r.h - 188.0 - 16.0));
}

/// The six bands side by side, and a mark where `aqi` is.
fn gauge(c: &mut Canvas, aqi: f64, r: Rect) {
    let th = c.theme();
    const BANDS: [(f64, f64); 6] = [(0.0, 50.0), (50.0, 100.0), (100.0, 150.0), (150.0, 200.0), (200.0, 300.0), (300.0, 500.0)];
    let gap = 2.0;
    let w = (r.w - gap * 5.0) / 6.0;
    for (i, color) in th.aqi.iter().enumerate() {
        c.pill(Rect::new(r.x + i as f32 * (w + gap), r.y, w, r.h), color.alpha(0.85), Some(r.h / 2.0));
    }
    let band = level(aqi);
    let (lo, hi) = BANDS[band];
    let within = ((aqi.min(500.0) - lo) / (hi - lo)).clamp(0.0, 1.0) as f32;
    let x = r.x + band as f32 * (w + gap) + within * w;
    c.dot(x, r.y + r.h / 2.0, r.h * 0.95, th.ink, false);
    c.dot(x, r.y + r.h / 2.0, r.h * 0.5, th.card_top, false);
}

/// The index each hour, a day back and a day ahead, a bar each in its band's
/// colour, those to come fainter; a line marks now.
fn hours(c: &mut Canvas, t: &Strings, d: &Data, a: &Air, r: Rect) {
    let th = c.theme();
    if a.hours.is_empty() {
        return;
    }
    let now = d.now.elsewhere(a.offset).wall_seconds();
    let top = a.hours.iter().map(|h| h.1).fold(100.0f64, f64::max);
    let n = a.hours.len() as f32;
    let step = r.w / n;
    let bar = (step - 2.0).max(1.5);
    let chart = Rect::new(r.x, r.y, r.w, r.h - 26.0);
    c.fill_rect(Rect::new(chart.x, chart.max_y() - 0.5, chart.w, 1.0), th.grid);
    let mut now_x = None;
    for (i, &(at, aqi)) in a.hours.iter().enumerate() {
        let x = r.x + step * i as f32 + (step - bar) / 2.0;
        let h = (chart.h * (aqi / top) as f32).max(2.0);
        let coming = at > now;
        let color = th.aqi[level(aqi)].alpha(if coming { 0.4 } else { 0.9 });
        c.pill(Rect::new(x, chart.max_y() - h, bar, h), color, Some((bar / 2.0).min(2.0)));
        if now_x.is_none() && at + 3600 > now {
            now_x = Some(x + bar / 2.0);
        }
    }
    let label_y = r.max_y() - 4.0;
    c.text(t.aqi_past, r.x, label_y, s(14.0).color(th.ink3));
    c.text(t.aqi_next, r.max_x(), label_y, s(14.0).color(th.ink3).right());
    if let Some(x) = now_x {
        c.fill_rect(Rect::new(x - 0.75, chart.y - 4.0, 1.5, chart.h + 4.0), th.ink2.alpha(0.6));
        c.text(t.now, x, label_y, s(14.0).semibold().color(th.ink2).center());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_keep_a_decimal_only_when_small() {
        assert_eq!(amount(Some(9.84)), "9.8");
        assert_eq!(amount(Some(80.8)), "81");
        assert_eq!(amount(None), "—");
    }
}
