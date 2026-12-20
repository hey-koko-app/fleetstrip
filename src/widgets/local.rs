//! Widgets about this machine.

use super::{GIB, NARROW, ONE_ROW, TWO_ROWS, fit, gb, heading, memory_state, pct, rate, reading, s, temperature_state};
use crate::i18n::Strings;
use crate::metrics::{History, LocalSnapshot};
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::{Mode, Rgba};
use crate::timefmt::LocalTime;

const TILE_PAD: f32 = 20.0;
const BIG: [(f32, f32); 3] = [(60.0, 28.0), (52.0, 24.0), (44.0, 20.0)];

/// A two-by-two tile: a title, the value now and a small chart of the last two minutes.
fn tile(c: &mut Canvas, r: Rect, color: Rgba, name: &str, v: f64, history: &History) {
    let th = c.theme();
    let (l, w) = (r.x + TILE_PAD, r.w - 2.0 * TILE_PAD);
    heading(c, r, TILE_PAD, color, name);
    c.value_fit(&pct(v), "%", l, r.y + 100.0, &BIG, w, th.ink, Align::Left);
    c.area(Rect::new(l, r.y + 118.0, w, (r.h - 137.0).max(20.0)), history, 100.0, color, 2.5, true);
}

/// A wide card two cells high: a title, the value now and the chart beside it.
fn wide(c: &mut Canvas, r: Rect, color: Rgba, name: &str, note: &str, v: f64, history: &History) {
    let th = c.theme();
    let l = r.x + 24.0;
    heading(c, r, 24.0, color, name);
    if !note.is_empty() {
        c.text(note, r.max_x() - 24.0, r.y + 38.0, s(20.0).color(th.ink3).right());
    }
    let vw = c.value_fit(&pct(v), "%", l, r.y + 126.0, &[(64.0, 32.0), (56.0, 28.0)], 150.0, th.ink, Align::Left);
    let cx = l + vw.max(110.0) + 24.0;
    c.area(Rect::new(cx, r.y + 64.0, r.max_x() - 24.0 - cx, r.h - 88.0), history, 100.0, color, 2.5, true);
}

// MARK: Clock

/// The time; with room, the date; with a full card, which Mac this is.
pub fn clock(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let clock = now.clock();
    if r.h < ONE_ROW {
        let size = fit(c, &clock, &[56.0, 50.0, 44.0, 38.0], Weight::Bold, r.w - 32.0);
        c.text(&clock, r.mid_x(), r.mid_y() + size * 0.35, s(size).bold().center());
        return;
    }
    if r.h < TWO_ROWS {
        if r.w < NARROW {
            let size = fit(c, &clock, &[64.0, 56.0, 48.0], Weight::Bold, r.w - 28.0);
            c.text(&clock, r.mid_x(), r.y + 84.0, s(size).bold().center());
            c.text(&(t.date)(now), r.mid_x(), r.y + 124.0, s(24.0).semibold().center());
            c.text((t.weekday)(now), r.mid_x(), r.y + 154.0, s(20.0).color(th.ink2).center());
        } else {
            let (l, right) = (r.x + 24.0, r.max_x() - 24.0);
            let date = (t.date)(now);
            let weekday = (t.weekday)(now);
            let side = c.text_width(&date, 26.0, Weight::Semibold).max(c.text_width(weekday, 24.0, Weight::Medium));
            let size = fit(c, &clock, &[88.0, 80.0, 72.0, 64.0], Weight::Bold, right - l - side - 20.0);
            c.text(&clock, l - 3.0, r.mid_y() + size * 0.36, s(size).bold());
            c.text(&date, right, r.mid_y() - 4.0, s(26.0).semibold().right());
            c.text(weekday, right, r.mid_y() + 30.0, s(24.0).color(th.ink2).right());
        }
        return;
    }
    let size = fit(c, &clock, &[128.0, 116.0, 104.0, 96.0], Weight::Bold, r.w - 32.0);
    c.text(&clock, r.mid_x(), r.y + 140.0, s(size).bold().center());
    c.text(&(t.date_and_weekday)(now), r.mid_x(), r.y + 196.0, s(30.0).color(th.ink2).center());
    c.rule(r.x + 28.0, r.y + 228.0, r.w - 56.0);
    c.text_max(&m.model, r.mid_x(), r.y + 278.0, s(32.0).semibold().center(), r.w - 48.0);
    let memory = format!("{} · {} GB", m.chip, (m.mem_total / GIB).round() as u64);
    c.text_max(&memory, r.mid_x(), r.y + 312.0, s(22.0).color(th.ink2).center(), r.w - 48.0);
    c.text(&(t.uptime)(m.uptime), r.mid_x(), r.y + 344.0, s(22.0).color(th.ink3).center());
}

// MARK: Analog clock

/// The time on a dial, the second hand turning each second. Large dials have
/// the date; a wide card has the time and the date beside the dial.
pub fn analog_clock(c: &mut Canvas, t: &Strings, now: &LocalTime, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    if r.w >= r.h * 1.6 {
        let radius = r.h / 2.0 - 12.0;
        let cx = r.x + 14.0 + radius;
        dial(c, cx, r.mid_y(), radius, now, None);
        let l = cx + radius + 26.0;
        let w = r.max_x() - 22.0 - l;
        let clock = now.clock();
        let size = fit(c, &clock, &[56.0, 50.0, 44.0], Weight::Bold, w);
        c.text(&clock, l - 2.0, r.mid_y() - 13.0, s(size).bold());
        c.text_max(&(t.date)(now), l, r.mid_y() + 23.0, s(24.0).semibold(), w);
        c.text_max((t.weekday)(now), l, r.mid_y() + 51.0, s(22.0).color(th.ink2), w);
        return;
    }
    let side = r.w.min(r.h);
    let radius = side / 2.0 - (side * 0.045).max(8.0);
    let date = (radius >= 100.0).then(|| ((t.weekday_short)(now.weekday).to_uppercase(), now.day.to_string()));
    dial(c, r.mid_x(), r.mid_y(), radius, now, date);
}

/// A dial of `radius` around (cx, cy), its hands showing `now`, and with
/// `date` (the weekday and the day) under the middle.
fn dial(c: &mut Canvas, cx: f32, cy: f32, radius: f32, now: &LocalTime, date: Option<(String, String)>) {
    use std::f32::consts::TAU;
    let th = c.theme();
    // Where `turn` round from twelve o'clock (0 to 1), at `length` from the middle, is.
    let at = |turn: f32, length: f32| (cx + length * (turn * TAU).sin(), cy - length * (turn * TAU).cos());
    let u = radius / 100.0;
    // The face: lifted off the card by a soft shadow, a little darker at its edge.
    let (shadow, middle, edge, rim, ink) = match th.mode {
        Mode::Dark => (Rgba::hex(0x000000).alpha(0.5), Rgba::hex(0x0F1218), Rgba::hex(0x0A0C10), Rgba::hex(0xFFFFFF).alpha(0.12), th.ink),
        Mode::Light => (Rgba::hex(0x1B2330).alpha(0.16), Rgba::hex(0xFFFFFF), Rgba::hex(0xF0F2F5), Rgba::hex(0x0B0B0B).alpha(0.07), Rgba::hex(0x15181D)),
    };
    let blur = (8.0 * u).max(5.0);
    c.shaded_dot(cx, cy + blur * 0.4, radius + blur, &[((radius - blur) / (radius + blur), shadow), (1.0, shadow.alpha(0.0))]);
    c.shaded_dot(cx, cy, radius, &[(0.0, middle), (0.7, middle), (1.0, edge)]);
    c.circle(cx, cy, radius - 0.5, 1.0, rim);
    for i in 0..60 {
        let (from, width, color) = if i % 5 == 0 { (0.87, (2.6 * u).max(2.0), ink) } else { (0.915, (1.1 * u).max(1.0), th.ink3) };
        let turn = i as f32 / 60.0;
        let ((x0, y0), (x1, y1)) = (at(turn, radius * from), at(turn, radius * 0.95));
        c.line(x0, y0, x1, y1, width, color);
    }
    // All twelve numbers on a large dial; on a small one, the four quarters, larger.
    let (hours, size): (&[u32], f32) =
        if radius >= 100.0 { (&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], 17.0 * u) } else { (&[3, 6, 9, 12], 21.0 * u) };
    for &h in hours {
        let (x, y) = at(h as f32 / 12.0, radius * 0.71);
        c.text(&h.to_string(), x, y + size * 0.36, s(size).color(ink).center());
    }
    if let Some((weekday, day)) = date {
        let size = (10.5 * u).clamp(13.0, 19.0);
        let gap = size * 0.3;
        let (ww, dw) = (c.text_width(&weekday, size, Weight::Semibold), c.text_width(&day, size, Weight::Semibold));
        let (l, y) = (cx - (ww + gap + dw) / 2.0, cy + 38.0 * u + size * 0.36);
        c.text(&weekday, l, y, s(size).semibold().color(th.second_hand));
        c.text(&day, l + ww + gap, y, s(size).semibold().color(ink));
    }
    // The hands, each with its shadow: hour and minute with a slim neck from the middle.
    let second = now.second as f32;
    let minute = now.minute as f32 + second / 60.0;
    let hour = (now.hour % 12) as f32 + minute / 60.0;
    // A soft shadow: two strokes, wider and fainter, a little below.
    let drop = (1.6 * u).max(1.0);
    let segment = |c: &mut Canvas, turn: f32, from: f32, to: f32, width: f32, color: Rgba| {
        let ((x0, y0), (x1, y1)) = (at(turn, radius * from), at(turn, radius * to));
        for (wider, a) in [(3.0 * u + 2.0, 0.25), (1.2 * u + 0.5, 0.45)] {
            c.line(x0, y0 + drop, x1, y1 + drop, width + wider, shadow.alpha(shadow.a * a));
        }
        c.line(x0, y0, x1, y1, width, color);
    };
    let neck = (2.4 * u).max(2.0);
    for (turn, length, width) in [(hour / 12.0, 0.52, (7.5 * u).max(5.0)), (minute / 60.0, 0.84, (5.4 * u).max(3.5))] {
        segment(c, turn, 0.0, 0.17, neck, ink);
        segment(c, turn, 0.17, length, width, ink);
    }
    c.dot(cx, cy, (5.0 * u).max(4.0), ink, false);
    let turn = second / 60.0;
    segment(c, turn + 0.5, 0.06, 0.20, (3.2 * u).max(2.5), th.second_hand);
    segment(c, turn, 0.0, 0.92, (1.3 * u).max(1.2), th.second_hand);
    c.dot(cx, cy, (3.4 * u).max(2.8), th.second_hand, false);
    c.dot(cx, cy, (1.3 * u).max(1.0), middle, false);
}

// MARK: CPU

/// The CPU: its load now and over two minutes, and with a full card each core.
/// Wide full cards put the chart beside the number, narrow ones under it.
pub fn cpu(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    if r.h < TWO_ROWS {
        if r.w < NARROW {
            tile(c, r, th.cpu, t.cpu, m.cpu, &m.cpu_history);
        } else {
            wide(c, r, th.cpu, t.cpu, &(t.load)(m.load_average), m.cpu, &m.cpu_history);
        }
        return;
    }
    let (l, w) = (r.x + 24.0, r.w - 48.0);
    heading(c, r, 24.0, th.cpu, t.cpu);
    c.text(&(t.load)(m.load_average), r.max_x() - 24.0, r.y + 38.0, s(20.0).color(th.ink3).right());
    c.value(&pct(m.cpu), "%", l, r.y + 108.0, 76.0, 38.0, th.ink, Align::Left);
    let bars_top = if w >= 400.0 {
        c.area(Rect::new(l + 180.0, r.y + 60.0, w - 180.0, 128.0), &m.cpu_history, 100.0, th.cpu, 2.5, true);
        c.text(t.last_two_minutes, l, r.y + 184.0, s(18.0).color(th.ink3));
        r.y + 212.0
    } else {
        let chart_h = ((r.h - 300.0) * 0.8 + 20.0).clamp(60.0, 180.0);
        c.area(Rect::new(l, r.y + 132.0, w, chart_h), &m.cpu_history, 100.0, th.cpu, 2.5, true);
        c.text(t.last_two_minutes, l, r.y + 158.0 + chart_h, s(18.0).color(th.ink3));
        r.y + 180.0 + chart_h
    };
    let cores: usize = m.groups.iter().map(|g| g.loads.len()).sum();
    if cores == 0 {
        return;
    }
    let (group_gap, bar_gap) = (22.0, if w / cores as f32 >= 16.0 { 6.0 } else { 4.0 });
    let groups = m.groups.len() as f32;
    let bar = (w - group_gap * (groups - 1.0) - bar_gap * (cores as f32 - groups)) / cores as f32;
    let bars_h = r.max_y() - 52.0 - bars_top;
    let mut bx = l;
    for g in &m.groups {
        let start = bx;
        for &load in &g.loads {
            let full = Rect::new(bx, bars_top, bar, bars_h);
            c.pill(full, th.cpu.alpha(0.16), Some(5.0f32.min(bar / 2.0)));
            let h = full.h * load.min(100.0) as f32 / 100.0;
            if h >= 1.5 {
                c.pill(Rect::new(bx, full.max_y() - h, bar, h), th.cpu, Some(5.0f32.min(bar / 2.0)));
            }
            bx += bar + bar_gap;
        }
        let wide = bx - bar_gap - start;
        let (name, short) = (t.core_kind)(g.kind);
        let label = if c.text_width(name, 18.0, Weight::Medium) <= wide + 14.0 { name } else { short };
        c.text(label, start + wide / 2.0, r.max_y() - 22.0, s(18.0).color(th.ink2).center());
        bx += group_gap - bar_gap;
    }
}

// MARK: GPU

/// The GPU: its load now and over two minutes, and with a full card the memory it holds.
pub fn gpu(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let cores = if m.gpu_cores > 0 { (t.cores)(m.gpu_cores) } else { String::new() };
    if r.h < TWO_ROWS {
        if r.w < NARROW {
            tile(c, r, th.gpu, t.gpu, m.gpu, &m.gpu_history);
        } else {
            wide(c, r, th.gpu, t.gpu, &cores, m.gpu, &m.gpu_history);
        }
        return;
    }
    let (l, w) = (r.x + 24.0, r.w - 48.0);
    heading(c, r, 24.0, th.gpu, t.gpu);
    if !cores.is_empty() {
        c.text(&cores, r.max_x() - 24.0, r.y + 38.0, s(20.0).color(th.ink3).right());
    }
    c.value(&pct(m.gpu), "%", l, r.y + 108.0, 76.0, 38.0, th.ink, Align::Left);
    c.area(Rect::new(l, r.y + 136.0, w, r.h - 200.0), &m.gpu_history, 100.0, th.gpu, 2.5, true);
    let held = format!("{} GB", gb(m.gpu_memory));
    let hw = c.text(&held, r.max_x() - 24.0, r.max_y() - 24.0, s(20.0).semibold().right());
    c.text_max(t.gpu_memory_in_use, l, r.max_y() - 24.0, s(20.0).color(th.ink2), w - hw - 12.0);
}

// MARK: Memory

/// The used part of memory as a bar split into its kinds.
fn memory_bar(c: &mut Canvas, m: &LocalSnapshot, bar: Rect, radius: f32) {
    let th = c.theme();
    let parts = [(m.mem_app, th.memory), (m.mem_wired, th.memory_light), (m.mem_compressed, th.memory_dark)];
    let widths: Vec<(f32, Rgba)> = if m.mem_total > 0.0 {
        parts.iter().map(|&(bytes, col)| (bar.w * (bytes / m.mem_total) as f32, col)).collect()
    } else {
        Vec::new()
    };
    c.segmented(bar, radius, th.memory.alpha(0.14), &widths);
}

/// Memory: how full, how it is used, and how the system copes.
pub fn memory(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let (state_color, state) = memory_state(m, th);
    if r.h < TWO_ROWS && r.w < NARROW {
        // The number turns to the state colour, with a mark, under pressure.
        let (l, w, right) = (r.x + TILE_PAD, r.w - 2.0 * TILE_PAD, r.max_x() - TILE_PAD);
        heading(c, r, TILE_PAD, th.memory, t.memory);
        if state.is_some() {
            c.text("▲", right, r.y + 38.0, s(22.0).semibold().color(state_color).right());
        }
        let ink = if state.is_some() { state_color } else { th.ink };
        c.value_fit(&pct(m.mem_percent()), "%", l, r.y + 100.0, &BIG, w, ink, Align::Left);
        memory_bar(c, m, Rect::new(l, r.y + 116.0, w, 14.0), 6.0);
        let used = format!("{} / {} GB", gb(m.mem_used()), (m.mem_total / GIB).round() as u64);
        c.text_max(&used, l, r.y + 158.0, s(20.0).semibold().color(th.ink2), w);
        return;
    }
    let (l, w, right) = (r.x + 24.0, r.w - 48.0, r.max_x() - 24.0);
    heading(c, r, 24.0, th.memory, t.memory);
    if let Some(critical) = state {
        let word = if critical { t.pressure_critical } else { t.pressure_high };
        c.text(&format!("▲ {word}"), right, r.y + 38.0, s(20.0).semibold().color(state_color).right());
    }
    let (used, total) = (gb(m.mem_used()), (t.total_memory)((m.mem_total / GIB).round() as u64));
    let side = c.text_width(&used, 24.0, Weight::Semibold).max(c.text_width(&total, 20.0, Weight::Medium));
    c.value_fit(&pct(m.mem_percent()), "%", l, r.y + 108.0, &[(76.0, 38.0), (64.0, 32.0), (56.0, 28.0)], w - side - 12.0, th.ink, Align::Left);
    c.text(&used, right, r.y + 80.0, s(24.0).semibold().right());
    c.text(&total, right, r.y + 108.0, s(20.0).color(th.ink3).right());
    if r.h < TWO_ROWS {
        memory_bar(c, m, Rect::new(l, r.y + 128.0, w, 22.0), 8.0);
        return;
    }
    memory_bar(c, m, Rect::new(l, r.y + 136.0, w, 24.0), 8.0);
    let parts = [
        (t.mem_app, m.mem_app, Some(th.memory)),
        (t.mem_wired, m.mem_wired, Some(th.memory_light)),
        (t.mem_compressed, m.mem_compressed, Some(th.memory_dark)),
        (t.swap, m.swap, None),
    ];
    let step = ((r.h - 230.0) / 3.0).clamp(40.0, 56.0);
    for (i, (name, bytes, dot)) in parts.into_iter().enumerate() {
        let y = r.y + 204.0 + i as f32 * step;
        if let Some(dot) = dot {
            c.pill(Rect::new(l, y - 15.0, 14.0, 14.0), dot, Some(4.0));
        }
        c.text(name, l + 26.0, y, s(22.0).color(th.ink2));
        c.text(&format!("{} GB", gb(bytes)), right, y, s(22.0).semibold().right());
    }
}

// MARK: Temperature, power, fan

fn sensor_readings(t: &Strings, m: &LocalSnapshot, th: &crate::theme::Theme) -> [(&'static str, String, &'static str, Option<Rgba>); 3] {
    [
        (t.temperature, reading(m.chip_temp, 0), if m.chip_temp > 0.0 { "°C" } else { "" }, temperature_state(m.chip_temp, th)),
        (t.power, reading(m.power, if m.power < 10.0 { 1 } else { 0 }), if m.power > 0.0 { "W" } else { "" }, None),
        (t.fan, reading(m.fan, 0), if m.fan > 0.0 { t.rpm } else { "" }, None),
    ]
}

/// The chip's temperature, the power drawn and the fan, side by side or one under the other.
pub fn sensors(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let stats = sensor_readings(t, m, th);
    if r.w < NARROW {
        let (l, right) = (r.x + TILE_PAD, r.max_x() - TILE_PAD);
        let step = (r.h - 20.0) / 3.0;
        let sizes = [(34.0, 16.0), (30.0, 15.0), (26.0, 14.0), (22.0, 12.0)];
        for (i, (name, v, unit, state)) in stats.iter().enumerate() {
            let y = r.y + 10.0 + step * (i as f32 + 0.5) + 10.0;
            if i > 0 {
                c.rule(l, r.y + 10.0 + step * i as f32, right - l);
            }
            let label = c.text(name, l, y, s(20.0).color(th.ink2));
            c.value_fit(v, unit, right, y, &sizes, right - l - label - 10.0, state.unwrap_or(th.ink), Align::Right);
        }
        return;
    }
    let third = (r.w - 20.0) / 3.0;
    let low = r.h < ONE_ROW;
    let (label_y, value_y) = if low { (r.y + 30.0, r.y + 66.0) } else { (r.mid_y() - 25.0, r.mid_y() + 31.0) };
    let sizes: &[(f32, f32)] =
        if low { &[(32.0, 16.0), (28.0, 14.0), (24.0, 12.0)] } else { &[(42.0, 20.0), (36.0, 18.0), (32.0, 16.0), (28.0, 14.0)] };
    for (i, (name, v, unit, state)) in stats.iter().enumerate() {
        let cx = r.x + 10.0 + third * (i as f32 + 0.5);
        c.text(name, cx, label_y, s(if low { 18.0 } else { 22.0 }).semibold().color(th.ink2).center());
        c.value_fit(v, unit, cx, value_y, sizes, third - 6.0, state.unwrap_or(th.ink), Align::Center);
    }
}

// MARK: Network and disk

/// Network traffic over two minutes; three rows high, the disk under it.
pub fn network(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let peak = m.down_history.max().max(m.up_history.max()).max(100_000.0);
    let rows = [(t.download, "↓", m.net_down, &m.down_history), (t.upload, "↑", m.net_up, &m.up_history)];
    if r.w < NARROW {
        let (l, right) = (r.x + TILE_PAD, r.max_x() - TILE_PAD);
        heading(c, r, TILE_PAD, th.neutral, t.network);
        for (i, (_, arrow, v, _)) in rows.iter().enumerate() {
            let y = r.y + 82.0 + i as f32 * 36.0;
            let (n, unit) = rate(*v);
            c.text(arrow, l, y, s(22.0).semibold().color(th.ink2));
            c.value_fit(&n, unit, right, y, &[(26.0, 16.0), (22.0, 14.0)], right - l - 24.0, th.ink, Align::Right);
        }
        c.area(Rect::new(l, r.y + 132.0, right - l, (r.h - 150.0).max(16.0)), &m.down_history, peak, th.neutral, 2.0, false);
        return;
    }
    let (l, w, right) = (r.x + 24.0, r.w - 48.0, r.max_x() - 24.0);
    let label_w = [t.download, t.upload].iter().map(|n| c.text_width(n, 22.0, Weight::Medium)).fold(48.0, f32::max) + 14.0;
    let with_disk = r.h >= TWO_ROWS;
    let (first, step, chart_h) = if with_disk { (r.y + 52.0, 56.0, 36.0) } else { (r.mid_y() - 22.0, 64.0, 44.0) };
    for (i, (name, _, v, h)) in rows.iter().enumerate() {
        let y = first + i as f32 * step;
        let (n, unit) = rate(*v);
        c.text(name, l, y, s(22.0).color(th.ink2));
        c.area(Rect::new(l + label_w, y - chart_h + 4.0, w - label_w - 128.0, chart_h), h, peak, th.neutral, 2.0, false);
        c.value(&n, unit, right, y, 26.0, 17.0, th.ink, Align::Right);
    }
    if !with_disk {
        return;
    }
    let y = (r.y + 140.0).max(r.max_y() - 118.0);
    c.rule(l, y, w);
    disk_lines(c, t, m, l, right, y + 44.0, y + 90.0);
}

/// The disk: how much is free above a bar of how full it is, then reading and
/// writing; `top` and `bottom` are the two lines' baselines.
fn disk_lines(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, l: f32, right: f32, top: f32, bottom: f32) {
    let th = c.theme();
    c.text(t.disk, l, top, s(22.0).color(th.ink2));
    c.text(&(t.disk_free)((m.disk_free / 1e9) as u64), right, top, s(22.0).semibold().right());
    let full = m.disk_percent();
    let bar_y = top + (bottom - top) * 0.36;
    c.meter(Rect::new(l, bar_y, right - l, 10.0), Some(full), if full >= 95.0 { th.critical } else { th.neutral });
    let (rd, wr) = (rate(m.disk_read), rate(m.disk_write));
    c.text(&format!("{} {} {}", t.disk_read, rd.0, rd.1), l, bottom, s(18.0).color(th.ink3));
    c.text(&format!("{} {} {}", t.disk_write, wr.0, wr.1), right, bottom, s(18.0).color(th.ink3).right());
}

/// The disk: free space, how full, reading and writing.
pub fn disk(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    if r.h < ONE_ROW {
        let (l, right) = (r.x + 24.0, r.max_x() - 24.0);
        c.text(t.disk, l, r.y + 30.0, s(20.0).color(th.ink2));
        c.text(&(t.disk_free)((m.disk_free / 1e9) as u64), right, r.y + 30.0, s(20.0).semibold().right());
        let full = m.disk_percent();
        c.meter(Rect::new(l, r.y + 40.0, right - l, 8.0), Some(full), if full >= 95.0 { th.critical } else { th.neutral });
        let (rd, wr) = (rate(m.disk_read), rate(m.disk_write));
        c.text(&format!("{} {} {}", t.disk_read, rd.0, rd.1), l, r.y + 70.0, s(17.0).color(th.ink3));
        c.text(&format!("{} {} {}", t.disk_write, wr.0, wr.1), right, r.y + 70.0, s(17.0).color(th.ink3).right());
        return;
    }
    let (l, w) = (r.x + TILE_PAD, r.w - 2.0 * TILE_PAD);
    heading(c, r, TILE_PAD, th.neutral, t.disk);
    let full = m.disk_percent();
    c.value_fit(&pct(full), "%", l, r.y + 100.0, &BIG, w, if full >= 95.0 { th.critical_text } else { th.ink }, Align::Left);
    c.meter(Rect::new(l, r.y + 116.0, w, 10.0), Some(full), if full >= 95.0 { th.critical } else { th.neutral });
    c.text_max(&(t.disk_free)((m.disk_free / 1e9) as u64), l, r.y + 158.0, s(20.0).semibold().color(th.ink2), w);
}

// MARK: This Mac, next to the fleet

/// The rows of load bars this machine's card shows.
fn load_rows(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, l: f32, w: f32, first: f32) {
    let th = c.theme();
    let rows = [(t.cpu, m.cpu, th.cpu), (t.gpu, m.gpu, th.gpu), (t.memory, m.mem_percent(), th.memory)];
    // Meters start after the widest label, so longer words still fit.
    let label_w = rows.iter().map(|q| c.text_width(q.0, 24.0, Weight::Medium)).fold(60.0, f32::max) + 14.0;
    for (i, (name, v, col)) in rows.into_iter().enumerate() {
        let y = first + i as f32 * 46.0;
        c.text(name, l, y, s(24.0).color(th.ink2));
        c.meter(Rect::new(l + label_w, y - 15.0, w - label_w - 92.0, 12.0), Some(v), col);
        c.value(&pct(v), "%", l + w, y, 32.0, 20.0, th.ink, Align::Right);
    }
}

/// The time, which Mac this is, and its load, in one card. Wide cards put the
/// date beside the time; narrow ones the temperature and power.
pub fn this_mac(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let (l, right, w) = (r.x + 24.0, r.max_x() - 24.0, r.w - 48.0);
    let (state_color, state) = memory_state(m, th);
    if r.w >= 440.0 {
        c.text(&now.clock(), l - 3.0, r.y + 88.0, s(88.0).bold());
        c.text(&(t.date)(now), right, r.y + 52.0, s(26.0).semibold().right());
        c.text((t.weekday)(now), right, r.y + 86.0, s(24.0).color(th.ink2).right());
        c.rule(l, r.y + 112.0, w);
        let nw = c.text_max(&m.model, l, r.y + 152.0, s(26.0).semibold(), w * 0.6);
        let tag_w = match state {
            Some(critical) => {
                let word = if critical { t.memory_pressure_critical } else { t.memory_pressure_high };
                c.text(&format!("▲ {word}"), right, r.y + 152.0, s(20.0).semibold().color(state_color).right()) + 12.0
            }
            None => 0.0,
        };
        c.text_max(&m.chip, l + nw + 12.0, r.y + 152.0, s(20.0).color(th.ink3), (right - tag_w - l - nw - 12.0).max(0.0));
        load_rows(c, t, m, l, w, r.y + 198.0);
        c.rule(l, r.max_y() - 56.0, w);
        // Temperature and power from the left, upload from the right, download between them.
        let y = r.max_y() - 20.0;
        let (down, up) = (rate(m.net_down), rate(m.net_up));
        let (down, up) = ((format!("↓ {}", down.0), down.1), (format!("↑ {}", up.0), up.1));
        c.value(&reading(m.chip_temp, 0), "°C", l, y, 24.0, 17.0, temperature_state(m.chip_temp, th).unwrap_or(th.ink), Align::Left);
        let power_end = l + 84.0 + c.value(&reading(m.power, 0), "W", l + 84.0, y, 24.0, 17.0, th.ink, Align::Left);
        let up_start = right - c.value(&up.0, up.1, right, y, 24.0, 17.0, th.ink, Align::Right);
        let down_w = c.value_width(&down.0, down.1, 24.0, 17.0);
        let x = power_end + ((up_start - power_end - down_w) / 2.0).max(8.0) + down_w;
        c.value(&down.0, down.1, x, y, 24.0, 17.0, th.ink, Align::Right);
        return;
    }
    // Narrow: the temperature and power beside the time, the date under it.
    let extra = (r.h - 416.0).max(0.0);
    c.text(&now.clock(), l - 3.0, r.y + 92.0, s(80.0).bold());
    let temp_color = temperature_state(m.chip_temp, th).unwrap_or(th.ink);
    c.value(&reading(m.chip_temp, 0), "°C", right, r.y + 52.0, 28.0, 18.0, temp_color, Align::Right);
    c.value(&reading(m.power, 0), "W", right, r.y + 92.0, 28.0, 18.0, th.ink, Align::Right);
    c.text(&(t.date_and_weekday)(now), l, r.y + 132.0, s(24.0).color(th.ink2));
    c.rule(l, r.y + 156.0 + extra * 0.3, w);
    let y = r.y + 196.0 + extra * 0.4;
    let tag_w = match state {
        Some(critical) => {
            let word = if critical { t.pressure_critical } else { t.pressure_high };
            c.text(&format!("▲ {word}"), right, y, s(20.0).semibold().color(state_color).right()) + 12.0
        }
        None => 0.0,
    };
    let nw = c.text_max(&m.model, l, y, s(26.0).semibold(), w - tag_w);
    // The chip whole, or not at all.
    if c.text_width(&m.chip, 20.0, Weight::Medium) <= w - tag_w - nw - 12.0 {
        c.text(&m.chip, l + nw + 12.0, y, s(20.0).color(th.ink3));
    }
    load_rows(c, t, m, l, w, r.y + 242.0 + extra * 0.5);
    // The network under the rest, if the card is tall enough.
    if r.h >= 410.0 {
        c.rule(l, r.y + 360.0 + extra * 0.8, w);
        let (down, up) = (rate(m.net_down), rate(m.net_up));
        let y = r.y + 396.0 + extra;
        c.value(&format!("↓ {}", down.0), down.1, l, y, 24.0, 17.0, th.ink, Align::Left);
        c.value(&format!("↑ {}", up.0), up.1, right, y, 24.0, 17.0, th.ink, Align::Right);
    }
}
