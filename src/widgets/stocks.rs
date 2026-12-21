//! The stocks widget: one quote at a time when small, a list when larger.
//! Quotes that do not all fit take turns.

use super::{Data, NARROW, ONE_ROW, pages, s, turn};
use crate::feeds::stocks::{Quote, clean};
use crate::i18n::Strings;
use crate::layout::DEFAULT_SYMBOLS;
use crate::render::{Align, Canvas, Rect};
use crate::theme::Rgba;

/// A price with thousands marked, and as many decimals as it needs.
fn price(v: f64) -> String {
    let decimals = if v >= 10_000.0 {
        0
    } else if v >= 1.0 {
        2
    } else {
        4
    };
    let text = format!("{:.decimals$}", v.abs());
    let (int, frac) = match text.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (text.as_str(), None),
    };
    let mut out = String::from(if v < 0.0 { "−" } else { "" });
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

fn change(percent: f64) -> String {
    format!("{}{:.2}%", if percent >= 0.0 { "+" } else { "−" }, percent.abs())
}

/// What a quote is called on its card: an index by its name, anything else by its symbol.
fn title(symbol: &str, q: Option<&Quote>) -> (String, String) {
    match q {
        Some(q) if symbol.starts_with('^') => (q.name.clone(), String::new()),
        Some(q) => (symbol.to_string(), if q.name.eq_ignore_ascii_case(symbol) { String::new() } else { q.name.clone() }),
        None => (symbol.to_string(), String::new()),
    }
}

struct Ink {
    up: Rgba,
    down: Rgba,
}

impl Ink {
    fn of(&self, q: &Quote) -> Rgba {
        if q.change() >= 0.0 { self.up } else { self.down }
    }
}

pub fn draw(c: &mut Canvas, _t: &Strings, d: &Data, symbols: &[String], r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let mut list: Vec<String> = symbols.iter().filter_map(|s| clean(s)).collect();
    if list.is_empty() {
        list = DEFAULT_SYMBOLS.iter().map(|s| s.to_string()).collect();
    }
    let ink = if d.red_rises { Ink { up: th.critical, down: th.good } } else { Ink { up: th.good, down: th.critical } };
    let quote = |s: &str| d.quotes.get(s).and_then(|q| q.as_ref());
    // Inside the card's edge, where quotes turn over.
    let inside = r.inset(2.0, 2.0);
    if r.h < ONE_ROW || r.w < NARROW {
        let one = |c: &mut Canvas, i: usize| {
            let one = &list[i];
            if r.h < ONE_ROW && r.w >= NARROW {
                row(c, &ink, one, quote(one), r, true);
            } else if r.h < ONE_ROW {
                small(c, &ink, one, quote(one), r);
            } else {
                tile(c, &ink, one, quote(one), r);
            }
        };
        match pages(list.len(), 1, d) {
            (i, Some((before, k))) => turn(c, inside, k, |c| one(c, before), |c| one(c, i)),
            (i, None) => one(c, i),
        }
        return;
    }
    // As many rows as fit, each at least 58 high; fewer quotes get taller rows.
    let rows = (((r.h - 12.0) / 58.0).floor() as usize).clamp(1, list.len());
    let h = (r.h - 12.0) / rows as f32;
    let page = |c: &mut Canvas, first: usize| {
        for (i, sym) in list.iter().skip(first).take(rows).enumerate() {
            let cell = Rect::new(r.x, r.y + 6.0 + h * i as f32, r.w, h);
            if i > 0 {
                c.rule(r.x + 20.0, cell.y, r.w - 40.0);
            }
            row(c, &ink, sym, quote(sym), cell, h >= 76.0);
        }
    };
    match pages(list.len(), rows, d) {
        (first, Some((before, k))) => turn(c, inside, k, |c| page(c, before), |c| page(c, first)),
        (first, None) => page(c, first),
    }
}

/// One quote across the card: name, the day's line, price and change.
fn row(c: &mut Canvas, ink: &Ink, symbol: &str, q: Option<&Quote>, r: Rect, roomy: bool) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let (name, sub) = title(symbol, q);
    let (big, small) = if roomy { (22.0, 15.0) } else { (20.0, 14.0) };
    let mid = r.mid_y();
    let left_w = (r.w * 0.3).max(96.0);
    if sub.is_empty() {
        c.text_max(&name, l, mid + big * 0.36, s(big).semibold(), left_w);
    } else {
        c.text_max(&name, l, mid - 2.0, s(big).semibold(), left_w);
        c.text_max(&sub, l, mid + small + 4.0, s(small).color(th.ink3), left_w);
    }
    let Some(q) = q else {
        c.text("—", right, mid + 7.0, s(big).semibold().color(th.ink3).right());
        return;
    };
    let pill_w = 82.0;
    let pw = c.text(&price(q.price), right, mid - 2.0, s(big).semibold().right());
    let pill = Rect::new(right - pill_w, mid + 6.0, pill_w, small + 7.0);
    c.pill(pill, ink.of(q), Some(6.0));
    c.text(&change(q.change_percent()), pill.mid_x(), pill.max_y() - 5.5, s(small).semibold().color(Rgba::hex(0xFFFFFF)).center());
    let chart_l = l + left_w + 16.0;
    let chart_r = right - pw.max(pill_w) - 16.0;
    if chart_r - chart_l >= 40.0 {
        let pad = if roomy { 14.0 } else { 9.0 };
        c.price_line(Rect::new(chart_l, r.y + pad, chart_r - chart_l, r.h - 2.0 * pad), &q.points, q.previous, ink.of(q));
    }
}

/// One quote in a card one row high and two columns wide.
fn small(c: &mut Canvas, ink: &Ink, symbol: &str, q: Option<&Quote>, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
    let (name, _) = title(symbol, q);
    c.text_max(&name, l, r.y + 30.0, s(18.0).semibold().color(th.ink2), r.w - 36.0);
    let Some(q) = q else {
        c.text("—", l, r.y + 64.0, s(24.0).semibold().color(th.ink3));
        return;
    };
    let cw = c.text(&change(q.change_percent()), right, r.y + 64.0, s(16.0).semibold().color(ink.of(q)).right());
    c.value_fit(&price(q.price), "", l, r.y + 64.0, &[(24.0, 12.0), (20.0, 12.0), (17.0, 12.0)], right - l - cw - 8.0, th.ink, Align::Left);
}

/// One quote in a two-by-two tile, with the day's line.
fn tile(c: &mut Canvas, ink: &Ink, symbol: &str, q: Option<&Quote>, r: Rect) {
    let th = c.theme();
    let (l, right, w) = (r.x + 20.0, r.max_x() - 20.0, r.w - 40.0);
    let (name, sub) = title(symbol, q);
    c.text_max(&name, l, r.y + 34.0, s(20.0).semibold(), w);
    if !sub.is_empty() {
        c.text_max(&sub, l, r.y + 54.0, s(14.0).color(th.ink3), w);
    }
    let Some(q) = q else {
        c.text("—", l, r.max_y() - 26.0, s(26.0).semibold().color(th.ink3));
        return;
    };
    c.price_line(Rect::new(l, r.y + 66.0, w, r.h - 124.0), &q.points, q.previous, ink.of(q));
    let cw = c.text(&change(q.change_percent()), right, r.max_y() - 26.0, s(16.0).semibold().color(ink.of(q)).right());
    c.value_fit(&price(q.price), "", l, r.max_y() - 26.0, &[(26.0, 12.0), (22.0, 12.0), (18.0, 12.0)], w - cw - 8.0, th.ink, Align::Left);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_read_well() {
        assert_eq!(price(337.76), "337.76");
        assert_eq!(price(7301.333), "7,301.33");
        assert_eq!(price(45646.09), "45,646");
        assert_eq!(price(0.123456), "0.1235");
        assert_eq!(price(1_234_567.0), "1,234,567");
        assert_eq!(change(2.747), "+2.75%");
        assert_eq!(change(-0.5), "−0.50%");
    }
}
