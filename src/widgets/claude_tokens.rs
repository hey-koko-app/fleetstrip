//! The Claude tokens widget: how many tokens Claude Code used on this Mac
//! today, what they would cost at API prices, and the last seven days.

use super::{Data, NARROW, ONE_ROW, TWO_ROWS, fit, s};
use crate::claude_tokens::{Count, DAYS, Stats, model_name};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect, Weight};

fn sum(days: &[Count]) -> Count {
    days.iter().fold(Count::default(), |a, d| Count {
        input: a.input + d.input,
        output: a.output + d.output,
        cache_write: a.cache_write + d.cache_write,
        cache_read: a.cache_read + d.cache_read,
        cost: a.cost + d.cost,
        unpriced: a.unpriced + d.unpriced,
    })
}

/// A number of tokens in a line of text: "1.52M", "152 万".
fn tokens(t: &Strings, n: u64) -> String {
    match (t.token_count)(n) {
        (n, "") => n,
        (n, unit) if unit.is_ascii() => format!("{n}{unit}"),
        (n, unit) => format!("{n} {unit}"),
    }
}

/// "$0.42", "$129", "$1,234"; with a "+" when some tokens have no price.
fn dollars(c: &Count) -> String {
    let v = c.cost;
    let mut out = if v < 9.995 {
        format!("${v:.2}")
    } else if v < 999.5 {
        format!("${v:.0}")
    } else {
        let digits = (v.round() as u64).to_string();
        let mut grouped = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(ch);
        }
        format!("${grouped}")
    };
    if c.unpriced > 0 {
        out.push('+');
    }
    out
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let Some(stats) = d.tokens else {
        c.dot(l + 5.0, r.y + 26.0, 5.0, th.claude, false);
        c.text_max(t.claude_tokens, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2), right - l - 16.0);
        let y = if r.h < ONE_ROW { r.y + 64.0 } else { r.mid_y() + 12.0 };
        let x = if r.h < ONE_ROW { l } else { r.mid_x() };
        let st = s(16.0).color(th.ink3);
        c.text_max(t.tokens_counting, x, y, if r.h < ONE_ROW { st } else { st.center() }, right - l);
        return;
    };
    let today = &stats.days[0];
    if r.h < ONE_ROW {
        if r.w < NARROW {
            line(c, t, today, r);
        } else {
            cells(c, t, stats, r);
        }
    } else if r.w < NARROW {
        tile(c, t, today, r);
    } else {
        wide(c, t, stats, d.now.weekday, r);
    }
}

/// A card one row high and two wide: today's tokens, the output among them, the cost.
fn line(c: &mut Canvas, t: &Strings, today: &Count, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
    c.dot(l + 4.0, r.y + 24.0, 4.0, th.claude, false);
    let (n, unit) = (t.token_count)(today.total());
    let vw = c.value(&n, unit, right, r.y + 31.0, 24.0, 15.0, th.ink, Align::Right);
    c.text_max(t.tokens_today, l + 14.0, r.y + 30.0, s(17.0).color(th.ink2), right - l - 14.0 - vw - 8.0);
    let cw = c.text(&dollars(today), right, r.y + 66.0, s(15.0).semibold().color(th.ink2).right());
    let output = format!("{} {}", t.tokens_output, tokens(t, today.output));
    let size = fit(c, &output, &[15.0, 14.0, 13.0], Weight::Medium, right - l - cw - 10.0);
    c.text_max(&output, l, r.y + 66.0, s(size).color(th.ink3), right - l - cw - 10.0);
}

/// A card one row high and four wide: today, the seven days, today's cost.
fn cells(c: &mut Canvas, t: &Strings, stats: &Stats, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
    let w = (right - l - 32.0) / 3.0;
    let today = &stats.days[0];
    let (n0, u0) = (t.token_count)(today.total());
    let (n1, u1) = (t.token_count)(sum(&stats.days).total());
    let cost = dollars(today);
    let cells = [(t.tokens_today, n0, u0), (t.tokens_week, n1, u1), (t.tokens_api, cost, "")];
    for (i, (label, number, unit)) in cells.into_iter().enumerate() {
        let x = l + (w + 16.0) * i as f32;
        let lx = if i == 0 {
            c.dot(x + 4.0, r.y + 24.0, 4.0, th.claude, false);
            x + 14.0
        } else {
            x
        };
        c.text_max(label, lx, r.y + 30.0, s(15.0).color(th.ink2), w - (lx - x));
        c.value_fit(&number, unit, x, r.y + 66.0, &[(26.0, 16.0), (22.0, 14.0), (19.0, 12.0)], w, th.ink, Align::Left);
    }
}

/// A square card: today's tokens big, the output among them, the cost.
fn tile(c: &mut Canvas, t: &Strings, today: &Count, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let w = right - l;
    c.dot(l + 6.0, r.y + 30.0, 6.0, th.claude, false);
    let size = fit(c, t.claude_tokens, &[20.0, 18.0, 16.0], Weight::Semibold, w - 20.0);
    c.text_max(t.claude_tokens, l + 20.0, r.y + 37.0, s(size).semibold().color(th.ink2), w - 20.0);
    let (n, unit) = (t.token_count)(today.total());
    c.value_fit(&n, unit, l - 2.0, r.y + 96.0, &[(52.0, 24.0), (44.0, 20.0), (38.0, 18.0)], w, th.ink, Align::Left);
    let output = format!("{} · {} {}", t.tokens_today, t.tokens_output, tokens(t, today.output));
    let size = fit(c, &output, &[15.0, 14.0, 13.0], Weight::Medium, w);
    c.text_max(&output, l, r.y + 126.0, s(size).color(th.ink3), w);
    let cost = (t.tokens_at_api)(&dollars(today));
    let size = fit(c, &cost, &[16.0, 15.0, 14.0], Weight::Semibold, w);
    c.text_max(&cost, l, r.y + 154.0, s(size).semibold().color(th.ink2), w);
}

/// A wide card: today, how it splits, the seven days as bars, and on the
/// largest, today's models.
fn wide(c: &mut Canvas, t: &Strings, stats: &Stats, weekday: u32, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let today = &stats.days[0];
    c.dot(l + 5.0, r.y + 26.0, 5.0, th.claude, false);
    let tw = c.text(t.claude_tokens, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2));
    c.text_max(t.tokens_today, right, r.y + 32.0, s(15.0).color(th.ink3).right(), right - l - tw - 30.0);
    let (n, unit) = (t.token_count)(today.total());
    if r.h < TWO_ROWS {
        // Today on the left, the week on the right.
        let w = 150.0;
        c.value_fit(&n, unit, l - 2.0, r.y + 98.0, &[(46.0, 22.0), (40.0, 20.0), (34.0, 17.0)], w, th.ink, Align::Left);
        let output = format!("{} {}", t.tokens_output, tokens(t, today.output));
        c.text_max(&output, l, r.y + 128.0, s(15.0).color(th.ink3), w);
        let cost = (t.tokens_at_api)(&dollars(today));
        let size = fit(c, &cost, &[15.0, 14.0, 13.0], Weight::Semibold, w);
        c.text_max(&cost, l, r.y + 154.0, s(size).semibold().color(th.ink2), w);
        week(c, t, stats, weekday, Rect::new(l + w + 24.0, r.y + 50.0, right - l - w - 24.0, r.h - 62.0));
        return;
    }
    // Today, and its cost at the right.
    let cost = dollars(today);
    let cw = c.value(&cost, "", right, r.y + 92.0, 30.0, 0.0, th.ink, Align::Right);
    c.text(t.tokens_api, right, r.y + 114.0, s(13.0).color(th.ink3).right());
    let cw = cw.max(c.text_width(t.tokens_api, 13.0, Weight::Medium));
    c.value_fit(&n, unit, l - 2.0, r.y + 102.0, &[(52.0, 24.0), (44.0, 20.0), (38.0, 18.0)], right - l - cw - 16.0, th.ink, Align::Left);
    // How today splits.
    let parts = [
        (t.tokens_input, today.input),
        (t.tokens_output, today.output),
        (t.tokens_cache_write, today.cache_write),
        (t.tokens_cache_read, today.cache_read),
    ];
    let w = (right - l) / 4.0;
    for (i, (label, n)) in parts.into_iter().enumerate() {
        let x = l + w * i as f32;
        c.text_max(label, x, r.y + 146.0, s(13.0).color(th.ink3), w - 8.0);
        c.text_max(&tokens(t, n), x, r.y + 170.0, s(18.0).semibold(), w - 8.0);
    }
    // The week, then today's models where there is room.
    let models_room = r.max_y() - (r.y + 290.0);
    let bottom = if models_room >= 40.0 { r.y + 286.0 } else { r.max_y() - 10.0 };
    week(c, t, stats, weekday, Rect::new(l, r.y + 186.0, right - l, bottom - r.y - 186.0));
    if models_room >= 40.0 {
        let mut y = r.y + 316.0;
        for (id, count) in &stats.models {
            if y > r.max_y() - 12.0 {
                break;
            }
            let value = format!("{} · {}", tokens(t, count.total()), dollars(count));
            let vw = c.text(&value, right, y, s(15.0).semibold().color(th.ink2).right());
            c.dot(l + 4.0, y - 5.0, 4.0, th.claude.alpha(0.7), false);
            c.text_max(&model_name(id), l + 14.0, y, s(15.0).color(th.ink2), right - l - 14.0 - vw - 10.0);
            y += 26.0;
        }
    }
}

/// The last seven days as bars, today at the right, under a line with their sum.
fn week(c: &mut Canvas, t: &Strings, stats: &Stats, weekday: u32, r: Rect) {
    let th = c.theme();
    let total = sum(&stats.days);
    let caption = format!("{} {} · {}", t.tokens_week, tokens(t, total.total()), dollars(&total));
    c.text_max(&caption, r.x, r.y + 14.0, s(14.0).color(th.ink3), r.w);
    let (top, base) = (r.y + 26.0, r.max_y() - 22.0);
    let most = stats.days.iter().map(Count::total).max().unwrap_or(0).max(1);
    let gap = (r.w * 0.04).clamp(4.0, 10.0);
    let bw = (r.w - gap * (DAYS as f32 - 1.0)) / DAYS as f32;
    for i in 0..DAYS {
        // Oldest at the left.
        let ago = DAYS - 1 - i;
        let x = r.x + i as f32 * (bw + gap);
        let v = stats.days[ago].total();
        c.fill_rect(Rect::new(x, base - 1.0, bw, 1.0), th.grid);
        if v > 0 {
            let h = ((base - top) * v as f32 / most as f32).max(3.0);
            let color = if ago == 0 { th.claude } else { th.claude.alpha(0.45) };
            c.pill(Rect::new(x, base - h, bw, h), color, Some((bw / 2.0).min(3.0)));
        }
        let day = (weekday + 7 - (ago as u32 % 7)) % 7;
        let ink = if ago == 0 { th.ink } else { th.ink3 };
        c.text((t.weekday_letter)(day), x + bw / 2.0, r.max_y() - 4.0, s(13.0).color(ink).center());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn costs_read_as_dollars() {
        let at = |cost, unpriced| dollars(&Count { cost, unpriced, ..Count::default() });
        assert_eq!(at(0.4249, 0), "$0.42");
        assert_eq!(at(129.4, 0), "$129");
        assert_eq!(at(1234.5, 0), "$1,235");
        assert_eq!(at(1_234_567.0, 0), "$1,234,567");
        assert_eq!(at(12.0, 5), "$12+");
    }
}
