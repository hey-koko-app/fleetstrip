//! The pictures: this machine alone, this machine next to the fleet, and a
//! calibration picture, laid out for a 1920 x 400 panel, or for 400 x 1920
//! when the panel stands on its end; and this machine in a 400 x 400 square
//! for the floating window. In either theme and any language of `i18n`.

use crate::fleet::{Alert, Fleet, Llm, Unit};
use crate::i18n::Strings;
use crate::metrics::{History, LocalSnapshot};
use crate::render::{Align, Canvas, Rect, Style, Weight};
use crate::theme::{Rgba, Theme};
use crate::timefmt::LocalTime;
use std::collections::HashMap;

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 400;
const MARGIN: f32 = 16.0;
const GAP: f32 = 14.0;
const CARD_HEIGHT: f32 = 368.0;
pub const UNITS_PER_PAGE: usize = 5;
const PAGE_SECONDS: i64 = 10;
const GIB: f64 = 1_073_741_824.0;

/// With a fleet that has machines in it, a shared picture; otherwise this machine fills the screen.
pub fn draw(
    c: &mut Canvas,
    t: &Strings,
    local: &LocalSnapshot,
    fleet: Option<&Fleet>,
    history: &HashMap<String, History>,
    now: &LocalTime,
) {
    match (fleet, standing(c)) {
        (Some(f), false) if !f.units.is_empty() => draw_fleet(c, t, local, f, history, now),
        (Some(f), true) if !f.units.is_empty() => draw_fleet_standing(c, t, local, f, history, now),
        (_, false) => {
            c.begin("local");
            draw_local(c, t, local, now);
        }
        (_, true) => {
            c.begin("local standing");
            draw_local_standing(c, t, local, now);
        }
    }
}

/// Whether the picture is taller than wide: for a panel mounted on its end.
fn standing(c: &Canvas) -> bool {
    c.height() > c.width()
}

/// Names what decides the cards of a fleet picture: how many slots, and which
/// machines have their card's border lit by an alert.
fn fleet_layout(name: &str, slots: usize, shown: &[&Unit]) -> String {
    let mut layout = format!("{name} {slots}");
    for u in shown {
        layout.push(match (u.online, u.alert) {
            (false, _) | (true, Alert::None) => '.',
            (true, Alert::Warning) => 'w',
            (true, Alert::Critical) => 'c',
        });
    }
    layout
}

/// The units on the page shown now, and how many slots the page has.
fn page<'a>(fleet: &'a Fleet, now: &LocalTime) -> (Vec<&'a Unit>, usize) {
    let pages = fleet.units.len().div_ceil(UNITS_PER_PAGE);
    let page = if pages > 1 { (now.unix / PAGE_SECONDS) as usize % pages } else { 0 };
    let shown: Vec<&Unit> = fleet.units.iter().skip(page * UNITS_PER_PAGE).take(UNITS_PER_PAGE).collect();
    let slots = if pages > 1 { UNITS_PER_PAGE } else { shown.len() };
    (shown, slots)
}

// MARK: Formatting

fn pct(v: f64) -> String {
    format!("{v:.0}")
}

fn gb(bytes: f64) -> String {
    format!("{:.1}", bytes / GIB)
}

fn rate(b: f64) -> (String, &'static str) {
    if b >= 1e9 {
        (format!("{:.2}", b / 1e9), "GB/s")
    } else if b >= 1e8 {
        (format!("{:.0}", b / 1e6), "MB/s")
    } else if b >= 1e6 {
        (format!("{:.1}", b / 1e6), "MB/s")
    } else {
        (format!("{:.0}", b / 1e3), "KB/s")
    }
}

fn reading(v: f64, decimals: usize) -> String {
    if v > 0.0 { format!("{v:.decimals$}") } else { "—".into() }
}

/// Memory colour says how the system copes, not how full it is: macOS keeps memory full on purpose.
/// Returns the colour for words, and whether pressure is critical (Some(true)) or high (Some(false)).
fn memory_state(m: &LocalSnapshot, th: &Theme) -> (Rgba, Option<bool>) {
    if m.mem_pressure >= 4 {
        (th.critical_text, Some(true))
    } else if m.mem_pressure >= 2 {
        (th.warning_text, Some(false))
    } else {
        (th.memory, None)
    }
}

fn temperature_state(t: f64, th: &Theme) -> Option<Rgba> {
    if t >= 100.0 {
        Some(th.critical_text)
    } else if t >= 90.0 {
        Some(th.warning_text)
    } else {
        None
    }
}

fn s(size: f32) -> Style {
    Style::new(size)
}

// MARK: This machine alone

fn column(c: &mut Canvas, x: &mut f32, w: f32) -> Rect {
    let r = Rect::new(*x, MARGIN, w, CARD_HEIGHT);
    *x += w + GAP;
    c.plain_card(r);
    r
}

/// A card's title with a dot in the colour of what it shows; `pad` from the card's left edge.
fn heading(c: &mut Canvas, r: Rect, pad: f32, dot: Rgba, title: &str) {
    let l = r.x + pad;
    c.dot(l + 6.0, r.y + 30.0, 6.0, dot, false);
    c.text(title, l + 22.0, r.y + 38.0, s(24.0).semibold().color(c.theme().ink2));
}

fn draw_local(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime) {
    let mut x = MARGIN;
    let r = column(c, &mut x, 404.0);
    clock_card(c, t, m, now, r);
    let r = column(c, &mut x, 470.0);
    cpu_card(c, t, m, r);
    let r = column(c, &mut x, 300.0);
    gpu_card(c, t, m, r);
    let r = column(c, &mut x, 330.0);
    memory_card(c, t, m, r);
    let side = Rect::new(x, MARGIN, c.width() - MARGIN - x, 130.0);
    c.plain_card(side);
    readings_card(c, t, m, side);
    let low = Rect::new(x, side.max_y() + GAP, side.w, CARD_HEIGHT - side.h - GAP);
    c.plain_card(low);
    network_card(c, t, m, low);
}

/// The time and date, and which Mac this is. 368 units high.
fn clock_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime, r: Rect) {
    let th = c.theme();
    let clock = now.clock();
    let size = [128.0, 116.0, 104.0].into_iter().find(|&n| c.text_width(&clock, n, Weight::Bold) <= r.w - 32.0).unwrap_or(96.0);
    c.text(&clock, r.mid_x(), r.y + 140.0, s(size).bold().center());
    c.text(&(t.date_and_weekday)(now), r.mid_x(), r.y + 196.0, s(30.0).color(th.ink2).center());
    c.rule(r.x + 28.0, r.y + 228.0, r.w - 56.0);
    c.text_max(&m.model, r.mid_x(), r.y + 278.0, s(32.0).semibold().center(), r.w - 48.0);
    let memory = format!("{} · {} GB", m.chip, (m.mem_total / GIB).round() as u64);
    c.text_max(&memory, r.mid_x(), r.y + 312.0, s(22.0).color(th.ink2).center(), r.w - 48.0);
    c.text(&(t.uptime)(m.uptime), r.mid_x(), r.y + 344.0, s(22.0).color(th.ink3).center());
}

/// The CPU: its load now and over two minutes, and each core. Wide cards put
/// the chart beside the number, narrow ones under it.
fn cpu_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    let th = c.theme();
    let (l, w) = (r.x + 24.0, r.w - 48.0);
    heading(c, r, 24.0, th.cpu, t.cpu);
    c.text(&(t.load)(m.load_average), r.max_x() - 24.0, r.y + 38.0, s(20.0).color(th.ink3).right());
    c.value(&pct(m.cpu), "%", l, r.y + 108.0, 76.0, 38.0, th.ink, Align::Left);
    let bars_top = if w >= 400.0 {
        c.area(Rect::new(l + 180.0, r.y + 60.0, w - 180.0, 128.0), &m.cpu_history, 100.0, th.cpu, 2.5, true);
        c.text(t.last_two_minutes, l, r.y + 184.0, s(18.0).color(th.ink3));
        r.y + 212.0
    } else {
        c.area(Rect::new(l, r.y + 132.0, w, 112.0), &m.cpu_history, 100.0, th.cpu, 2.5, true);
        c.text(t.last_two_minutes, l, r.y + 270.0, s(18.0).color(th.ink3));
        r.y + 292.0
    };
    let cores: usize = m.groups.iter().map(|g| g.loads.len()).sum();
    if cores == 0 {
        return;
    }
    let (group_gap, bar_gap) = (22.0, 6.0);
    let groups = m.groups.len() as f32;
    let bar = (w - group_gap * (groups - 1.0) - bar_gap * (cores as f32 - groups)) / cores as f32;
    let bars_h = r.max_y() - 52.0 - bars_top;
    let mut bx = l;
    for g in &m.groups {
        let start = bx;
        for &load in &g.loads {
            let full = Rect::new(bx, bars_top, bar, bars_h);
            c.pill(full, th.cpu.alpha(0.16), Some(5.0));
            let h = full.h * load.min(100.0) as f32 / 100.0;
            if h >= 1.5 {
                c.pill(Rect::new(bx, full.max_y() - h, bar, h), th.cpu, Some(5.0));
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

/// The GPU: its load now and over two minutes, and the memory it holds.
fn gpu_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    let th = c.theme();
    let (l, w) = (r.x + 24.0, r.w - 48.0);
    heading(c, r, 24.0, th.gpu, t.gpu);
    if m.gpu_cores > 0 {
        c.text(&(t.cores)(m.gpu_cores), r.max_x() - 24.0, r.y + 38.0, s(20.0).color(th.ink3).right());
    }
    c.value(&pct(m.gpu), "%", l, r.y + 108.0, 76.0, 38.0, th.ink, Align::Left);
    c.area(Rect::new(l, r.y + 136.0, w, r.h - 200.0), &m.gpu_history, 100.0, th.gpu, 2.5, true);
    c.text(t.gpu_memory_in_use, l, r.max_y() - 24.0, s(20.0).color(th.ink2));
    c.text(&format!("{} GB", gb(m.gpu_memory)), r.max_x() - 24.0, r.max_y() - 24.0, s(20.0).semibold().right());
}

/// Memory: how full, how it is used, and how the system copes. 368 units high.
fn memory_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    let th = c.theme();
    let (l, w, right) = (r.x + 24.0, r.w - 48.0, r.max_x() - 24.0);
    let (state_color, state) = memory_state(m, th);
    heading(c, r, 24.0, th.memory, t.memory);
    if let Some(critical) = state {
        let word = if critical { t.pressure_critical } else { t.pressure_high };
        c.text(&format!("▲ {word}"), right, r.y + 38.0, s(20.0).semibold().color(state_color).right());
    }
    c.value(&pct(m.mem_percent()), "%", l, r.y + 108.0, 76.0, 38.0, th.ink, Align::Left);
    c.text(&gb(m.mem_used()), right, r.y + 80.0, s(24.0).semibold().right());
    c.text(&(t.total_memory)((m.mem_total / GIB).round() as u64), right, r.y + 108.0, s(20.0).color(th.ink3).right());
    let parts = [
        (t.mem_app, m.mem_app, th.memory),
        (t.mem_wired, m.mem_wired, th.memory_light),
        (t.mem_compressed, m.mem_compressed, th.memory_dark),
    ];
    let whole = Rect::new(l, r.y + 136.0, w, 24.0);
    let widths: Vec<(f32, Rgba)> = if m.mem_total > 0.0 {
        parts.iter().map(|p| (whole.w * (p.1 / m.mem_total) as f32, p.2)).collect()
    } else {
        Vec::new()
    };
    c.segmented(whole, 8.0, th.memory.alpha(0.14), &widths);
    let rows = parts.iter().copied().chain([(t.swap, m.swap, th.ink3)]);
    for (i, (name, bytes, dot)) in rows.enumerate() {
        let y = r.y + 204.0 + i as f32 * 46.0;
        if i < 3 {
            c.pill(Rect::new(l, y - 15.0, 14.0, 14.0), dot, Some(4.0));
        }
        c.text(name, l + 26.0, y, s(22.0).color(th.ink2));
        c.text(&format!("{} GB", gb(bytes)), right, y, s(22.0).semibold().right());
    }
}

/// Temperature, power and fan side by side. 130 units high.
fn readings_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    let th = c.theme();
    let stats = [
        (t.temperature, reading(m.chip_temp, 0), if m.chip_temp > 0.0 { "°C" } else { "" }, temperature_state(m.chip_temp, th)),
        (t.power, reading(m.power, if m.power < 10.0 { 1 } else { 0 }), if m.power > 0.0 { "W" } else { "" }, None),
        (t.fan, reading(m.fan, 0), if m.fan > 0.0 { t.rpm } else { "" }, None),
    ];
    let third = (r.w - 20.0) / 3.0;
    for (i, (name, v, unit, state)) in stats.iter().enumerate() {
        let cx = r.x + 10.0 + third * (i as f32 + 0.5);
        c.text(name, cx, r.y + 40.0, s(22.0).semibold().color(th.ink2).center());
        let sizes = [(42.0, 20.0), (36.0, 18.0), (32.0, 16.0), (28.0, 14.0)];
        c.value_fit(v, unit, cx, r.y + 96.0, &sizes, third - 6.0, state.unwrap_or(th.ink), Align::Center);
    }
}

/// Network traffic over two minutes, and the disk. 224 units high.
fn network_card(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, r: Rect) {
    let th = c.theme();
    let (l, w, right) = (r.x + 24.0, r.w - 48.0, r.max_x() - 24.0);
    let label_w = [t.download, t.upload].iter().map(|n| c.text_width(n, 22.0, Weight::Medium)).fold(48.0, f32::max) + 14.0;
    let peak = m.down_history.max().max(m.up_history.max()).max(100_000.0);
    for (i, (name, v, h)) in [(t.download, m.net_down, &m.down_history), (t.upload, m.net_up, &m.up_history)].into_iter().enumerate() {
        let y = r.y + 46.0 + i as f32 * 48.0;
        let (n, unit) = rate(v);
        c.text(name, l, y, s(22.0).color(th.ink2));
        c.area(Rect::new(l + label_w, y - 28.0, w - label_w - 128.0, 32.0), h, peak, th.neutral, 2.0, false);
        c.value(&n, unit, right, y, 26.0, 17.0, th.ink, Align::Right);
    }
    c.rule(l, r.y + 116.0, w);
    c.text(t.disk, l, r.y + 154.0, s(22.0).color(th.ink2));
    c.text(&(t.disk_free)((m.disk_free / 1e9) as u64), right, r.y + 154.0, s(22.0).semibold().right());
    let full = m.disk_percent();
    c.meter(Rect::new(l, r.y + 170.0, w, 10.0), Some(full), if full >= 95.0 { th.critical } else { th.neutral });
    let (rd, wr) = (rate(m.disk_read), rate(m.disk_write));
    c.text(&format!("{} {} {}", t.disk_read, rd.0, rd.1), l, r.y + 208.0, s(18.0).color(th.ink3));
    c.text(&format!("{} {} {}", t.disk_write, wr.0, wr.1), right, r.y + 208.0, s(18.0).color(th.ink3).right());
}

// MARK: This machine next to the fleet

fn draw_fleet(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, fleet: &Fleet, history: &HashMap<String, History>, now: &LocalTime) {
    let th = c.theme();
    let (shown, slots) = page(fleet, now);
    c.begin(&fleet_layout("fleet", slots, &shown));

    // This machine
    let r = Rect::new(MARGIN, MARGIN, 480.0, CARD_HEIGHT);
    c.plain_card(r);
    let (l, right) = (r.x + 24.0, r.max_x() - 24.0);
    c.text(&now.clock(), l - 3.0, 104.0, s(88.0).bold());
    c.text(&(t.date)(now), right, 68.0, s(26.0).semibold().right());
    c.text((t.weekday)(now), right, 102.0, s(24.0).color(th.ink2).right());
    c.rule(l, 128.0, r.w - 48.0);
    let nw = c.text(&m.model, l, 168.0, s(26.0).semibold());
    let (state_color, state) = memory_state(m, th);
    let tag_w = match state {
        Some(critical) => {
            let word = if critical { t.memory_pressure_critical } else { t.memory_pressure_high };
            c.text(&format!("▲ {word}"), right, 168.0, s(20.0).semibold().color(state_color).right()) + 12.0
        }
        None => 0.0,
    };
    c.text_max(&m.chip, l + nw + 12.0, 168.0, s(20.0).color(th.ink3), (right - tag_w - l - nw - 12.0).max(0.0));
    let rows = [(t.cpu, m.cpu, th.cpu), (t.gpu, m.gpu, th.gpu), (t.memory, m.mem_percent(), th.memory)];
    // Meters start after the widest label, so longer words still fit.
    let label_w = rows.iter().map(|q| c.text_width(q.0, 24.0, Weight::Medium)).fold(60.0, f32::max) + 14.0;
    for (i, (name, v, col)) in rows.into_iter().enumerate() {
        let y = 214.0 + i as f32 * 46.0;
        c.text(name, l, y, s(24.0).color(th.ink2));
        c.meter(Rect::new(l + label_w, y - 15.0, r.w - 48.0 - label_w - 92.0, 12.0), Some(v), col);
        c.value(&pct(v), "%", right, y, 32.0, 20.0, th.ink, Align::Right);
    }
    c.rule(l, 328.0, r.w - 48.0);
    let (down, up) = (rate(m.net_down), rate(m.net_up));
    let foot = [
        (reading(m.chip_temp, 0), "°C", temperature_state(m.chip_temp, th), l, Align::Left),
        (reading(m.power, 0), "W", None, l + 84.0, Align::Left),
        (format!("↓ {}", down.0), down.1, None, l + 290.0, Align::Right),
        (format!("↑ {}", up.0), up.1, None, right, Align::Right),
    ];
    for (v, unit, state, x, align) in foot {
        c.value(&v, unit, x, 364.0, 24.0, 17.0, state.unwrap_or(th.ink), align);
    }

    // Summary line
    let x0 = r.max_x() + GAP;
    let total = c.width() - MARGIN - x0;
    let head = Rect::new(x0, MARGIN, total, 66.0);
    c.plain_card(head);
    let all_up = fleet.online_count() == fleet.units.len();
    let mut hx = head.x + 24.0;
    c.dot(hx + 6.0, 49.0, 6.0, if all_up { th.good } else { th.warning }, true);
    hx += 24.0;
    hx += c.text(&(t.online)(fleet.online_count(), fleet.units.len()), hx, 58.0, s(24.0).semibold()) + 32.0;
    let mut hr = head.max_x() - 24.0;
    hr -= c.value(&pct(fleet.power()), "W", hr, 58.0, 28.0, 19.0, th.ink, Align::Right) + 12.0;
    hr -= c.text(t.total_power, hr, 58.0, s(20.0).color(th.ink2).right()) + 36.0;
    let llm: Vec<_> = fleet.llm().collect();
    if !llm.is_empty() {
        let generating: f64 = llm.iter().map(|l| l.generating).sum();
        let prefilling: f64 = llm.iter().map(|l| l.prefilling).sum();
        let running: u32 = llm.iter().map(|l| l.running).sum();
        let waiting: u32 = llm.iter().map(|l| l.waiting).sum();
        if generating > 0.0 || prefilling > 0.0 {
            let g = if generating >= 100.0 { pct(generating) } else { format!("{generating:.1}") };
            hr -= c.value(&g, "tok/s", hr, 58.0, 28.0, 19.0, th.ink, Align::Right) + 12.0;
            hr -= c.text(t.decode, hr, 58.0, s(20.0).color(th.ink2).right()) + 28.0;
            if prefilling > 0.0 {
                hr -= c.value(&pct(prefilling), "tok/s", hr, 58.0, 28.0, 19.0, th.ink, Align::Right) + 12.0;
                hr -= c.text(t.prefill, hr, 58.0, s(20.0).color(th.ink2).right()) + 28.0;
            }
        } else if running == 0 {
            hr -= c.text(t.idle, hr, 58.0, s(22.0).color(th.ink3).right()) + 28.0;
        }
        if running + waiting > 0 {
            hr -= c.text(&(t.requests)(running, waiting), hr, 58.0, s(20.0).color(th.ink2).right()) + 28.0;
        }
        let mut names: Vec<&str> = Vec::new();
        for l in &llm {
            if !l.model.is_empty() && !names.contains(&l.model.as_str()) {
                names.push(&l.model);
            }
        }
        let title = match names.as_slice() {
            [] => t.local_model.to_string(),
            [one] => one.to_string(),
            [first, ..] => (t.more_models)(first, names.len()),
        };
        c.text_max(&title, hx, 58.0, s(24.0).semibold(), (hr - hx).max(60.0));
    }

    // One card per machine; more than five take turns.
    let slots = slots as f32;
    let y0 = head.max_y() + GAP;
    let w = (total - GAP * (slots - 1.0)) / slots;
    for (i, u) in shown.into_iter().enumerate() {
        let cell = Rect::new(x0 + (w + GAP) * i as f32, y0, w, MARGIN + CARD_HEIGHT - y0);
        draw_unit(c, t, u, history.get(&u.id), cell);
    }
}

/// A machine's card with its name and tag drawn. Returns false, with the card
/// finished, for a machine that is offline. `offline_y` is where that word goes.
fn unit_card(c: &mut Canvas, t: &Strings, u: &Unit, r: Rect, offline_y: f32) -> bool {
    let th = c.theme();
    let (alert_mark, alert_text) = match u.alert {
        Alert::Critical => (th.critical, th.critical_text),
        _ => (th.warning, th.warning_text),
    };
    let alerting = u.alert != Alert::None;
    let border = if u.online && alerting { alert_mark.alpha(0.8) } else { th.border };
    c.card(r, border, if alerting { 2.5 } else { 1.5 });
    let (l, right, y) = (r.x + 20.0, r.max_x() - 20.0, r.y);
    c.dot(l + 5.0, y + 31.0, 5.0, if u.online { th.good } else { th.ink3 }, u.online);

    if !u.online {
        c.text_max(&u.name, l + 20.0, y + 39.0, s(24.0).semibold().color(th.ink2), r.w - 60.0);
        c.text(t.offline, r.mid_x(), offline_y, s(40.0).semibold().color(th.ink3).center());
        return false;
    }
    let (tag, tag_color) = match u.alert {
        Alert::Critical => (t.critical, alert_text),
        Alert::Warning => (t.warning, alert_text),
        Alert::None if u.is_head() => (t.head_node, th.ink3),
        Alert::None => ("", th.ink3),
    };
    let tw = if tag.is_empty() { 0.0 } else { c.text(tag, right, y + 38.0, s(18.0).color(tag_color).right()) + 10.0 };
    c.text_max(&u.name, l + 20.0, y + 39.0, s(24.0).semibold(), right - l - 20.0 - tw);
    true
}

/// The GPU's load in a ring centred on (cx, cy).
fn gpu_ring(c: &mut Canvas, t: &Strings, u: &Unit, cx: f32, cy: f32) {
    let th = c.theme();
    c.ring(cx, cy, 49.0, 13.0, u.gpu, th.gpu);
    match u.gpu {
        Some(g) => {
            let size = if g >= 99.5 { 28.0 } else { 32.0 };
            c.value(&pct(g), "%", cx, cy + 8.0, size, 15.0, th.ink, Align::Center);
        }
        None => {
            c.text("—", cx, cy + 8.0, s(34.0).semibold().color(th.ink3).center());
        }
    }
    c.text(t.gpu, cx, cy + 30.0, s(16.0).semibold().color(th.ink2).center());
}

/// The colour for a GPU's temperature, as sparkDash warns of it.
fn gpu_temp_color(temp: f64, th: &Theme) -> Rgba {
    if temp >= 90.0 {
        th.critical_text
    } else if temp >= 85.0 {
        th.warning_text
    } else {
        th.ink
    }
}

fn draw_unit(c: &mut Canvas, t: &Strings, u: &Unit, history: Option<&History>, r: Rect) {
    let th = c.theme();
    if !unit_card(c, t, u, r, r.y + 170.0) {
        return;
    }
    let (l, right, y) = (r.x + 20.0, r.max_x() - 20.0, r.y);

    // GPU
    gpu_ring(c, t, u, l + 56.0, y + 122.0);
    let sx = l + 132.0;
    let temp = u.gpu_temp.unwrap_or(0.0);
    let temp_color = gpu_temp_color(temp, th);
    c.text(t.temperature, sx, y + 86.0, s(18.0).color(th.ink2));
    c.value(&reading(temp, 0), if u.gpu_temp.is_some() { "°C" } else { "" }, sx, y + 116.0, 30.0, 18.0, temp_color, Align::Left);
    c.text(if u.system_power.is_some() { t.system_power } else { t.gpu_power }, sx, y + 146.0, s(18.0).color(th.ink2));
    let power = u.power().unwrap_or(0.0);
    c.value(&reading(power, 0), if u.power().is_some() { "W" } else { "" }, sx, y + 176.0, 30.0, 18.0, th.ink, Align::Left);
    let chart = Rect::new(sx + 110.0, y + 72.0, right - sx - 110.0, 102.0);
    if let Some(h) = history.filter(|_| chart.w > 110.0) {
        c.area(chart, h, 100.0, th.gpu, 2.5, true);
    }

    // Memory and CPU
    c.text(if u.unified_memory { t.memory } else { t.vram }, l, y + 212.0, s(20.0).color(th.ink2));
    if let (Some(used), Some(all)) = (u.mem_used, u.mem_total) {
        c.text(&format!("{} / {} GB", pct(used / 1024.0), pct(all / 1024.0)), right, y + 212.0, s(20.0).semibold().right());
    }
    c.meter(Rect::new(l, y + 221.0, right - l, 8.0), u.mem_percent(), th.memory);
    c.text(t.cpu, l, y + 253.0, s(20.0).color(th.ink2));
    if let Some(cpu) = u.cpu {
        c.text(&format!("{}%", pct(cpu)), right, y + 253.0, s(20.0).semibold().right());
    }
    c.meter(Rect::new(l, y + 262.0, right - l, 8.0), u.cpu, th.cpu);
}

// MARK: Standing on end

/// A card the width of the picture, below the last; `y` moves past it.
fn row(c: &mut Canvas, y: &mut f32, h: f32) -> Rect {
    let r = Rect::new(MARGIN, *y, c.width() - 2.0 * MARGIN, h);
    *y += h + GAP;
    c.plain_card(r);
    r
}

/// This machine alone, its cards one above the other.
fn draw_local_standing(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime) {
    // The CPU card takes what the others leave.
    let (clock, gpu, memory, readings, network) = (368.0, 308.0, 368.0, 130.0, 224.0);
    let cpu = c.height() - 2.0 * MARGIN - 5.0 * GAP - (clock + gpu + memory + readings + network);
    let mut y = MARGIN;
    let r = row(c, &mut y, clock);
    clock_card(c, t, m, now, r);
    let r = row(c, &mut y, cpu);
    cpu_card(c, t, m, r);
    let r = row(c, &mut y, gpu);
    gpu_card(c, t, m, r);
    let r = row(c, &mut y, memory);
    memory_card(c, t, m, r);
    let r = row(c, &mut y, readings);
    readings_card(c, t, m, r);
    let r = row(c, &mut y, network);
    network_card(c, t, m, r);
}

const THIS_MAC_STANDING: f32 = 416.0;
/// The fleet's line, and its height with the LLM lines under it.
const SUMMARY: f32 = 66.0;
const SUMMARY_LLM: f32 = 214.0;
/// A machine's card needs this much; any more goes to its GPU chart.
const UNIT_STANDING: f32 = 240.0;

/// This machine on top, the fleet's line, then one card per machine.
fn draw_fleet_standing(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, fleet: &Fleet, history: &HashMap<String, History>, now: &LocalTime) {
    let (shown, slots) = page(fleet, now);
    let llm: Vec<&Llm> = fleet.llm().collect();
    let name = if llm.is_empty() { "fleet standing" } else { "fleet standing llm" };
    c.begin(&fleet_layout(name, slots, &shown));
    let mut y = MARGIN;
    let r = row(c, &mut y, THIS_MAC_STANDING);
    this_mac_standing(c, t, m, now, r);
    let r = row(c, &mut y, if llm.is_empty() { SUMMARY } else { SUMMARY_LLM });
    summary_standing(c, t, fleet, &llm, r);

    let slots = slots as f32;
    let h = (c.height() - MARGIN - y - GAP * (slots - 1.0)) / slots;
    for (i, u) in shown.into_iter().enumerate() {
        let cell = Rect::new(MARGIN, y + (h + GAP) * i as f32, c.width() - 2.0 * MARGIN, h);
        draw_unit_standing(c, t, u, history.get(&u.id), cell);
    }
}

/// The time, which Mac this is, and its load, in one card.
fn this_mac_standing(c: &mut Canvas, t: &Strings, m: &LocalSnapshot, now: &LocalTime, r: Rect) {
    let th = c.theme();
    let (l, right, w) = (r.x + 24.0, r.max_x() - 24.0, r.w - 48.0);
    c.text(&now.clock(), l - 3.0, r.y + 92.0, s(80.0).bold());
    let temp_color = temperature_state(m.chip_temp, th).unwrap_or(th.ink);
    c.value(&reading(m.chip_temp, 0), "°C", right, r.y + 52.0, 28.0, 18.0, temp_color, Align::Right);
    c.value(&reading(m.power, 0), "W", right, r.y + 92.0, 28.0, 18.0, th.ink, Align::Right);
    c.text(&(t.date_and_weekday)(now), l, r.y + 132.0, s(24.0).color(th.ink2));
    c.rule(l, r.y + 156.0, w);

    let y = r.y + 196.0;
    let (state_color, state) = memory_state(m, th);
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
    let rows = [(t.cpu, m.cpu, th.cpu), (t.gpu, m.gpu, th.gpu), (t.memory, m.mem_percent(), th.memory)];
    let label_w = rows.iter().map(|q| c.text_width(q.0, 24.0, Weight::Medium)).fold(60.0, f32::max) + 14.0;
    for (i, (name, v, col)) in rows.into_iter().enumerate() {
        let y = r.y + 242.0 + i as f32 * 46.0;
        c.text(name, l, y, s(24.0).color(th.ink2));
        c.meter(Rect::new(l + label_w, y - 15.0, w - label_w - 92.0, 12.0), Some(v), col);
        c.value(&pct(v), "%", right, y, 32.0, 20.0, th.ink, Align::Right);
    }
    c.rule(l, r.y + 360.0, w);
    let (down, up) = (rate(m.net_down), rate(m.net_up));
    c.value(&format!("↓ {}", down.0), down.1, l, r.y + 396.0, 24.0, 17.0, th.ink, Align::Left);
    c.value(&format!("↑ {}", up.0), up.1, right, r.y + 396.0, 24.0, 17.0, th.ink, Align::Right);
}

/// How many machines answer and what they draw; under it, what the LLM servers do.
fn summary_standing(c: &mut Canvas, t: &Strings, fleet: &Fleet, llm: &[&Llm], r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 24.0, r.max_x() - 24.0);
    let all_up = fleet.online_count() == fleet.units.len();
    c.dot(l + 6.0, r.y + 33.0, 6.0, if all_up { th.good } else { th.warning }, true);
    let ow = c.text(&(t.online)(fleet.online_count(), fleet.units.len()), l + 24.0, r.y + 42.0, s(24.0).semibold());
    let pw = c.value(&pct(fleet.power()), "W", right, r.y + 42.0, 28.0, 19.0, th.ink, Align::Right);
    // The longer word for the power if it fits, else the shorter one, else the number alone.
    let room = right - pw - 12.0 - (l + 24.0 + ow + 20.0);
    if let Some(word) = [t.total_power, t.power].into_iter().find(|w| c.text_width(w, 20.0, Weight::Medium) <= room) {
        c.text(word, right - pw - 12.0, r.y + 42.0, s(20.0).color(th.ink2).right());
    }
    if llm.is_empty() {
        return;
    }
    c.rule(l, r.y + 62.0, right - l);
    let mut names: Vec<&str> = Vec::new();
    for x in llm {
        if !x.model.is_empty() && !names.contains(&x.model.as_str()) {
            names.push(&x.model);
        }
    }
    let title = match names.as_slice() {
        [] => t.local_model.to_string(),
        [one] => one.to_string(),
        [first, ..] => (t.more_models)(first, names.len()),
    };
    c.text_max(&title, l, r.y + 98.0, s(24.0).semibold(), right - l);

    // Generating and reading in, each a word over its number.
    let generating: f64 = llm.iter().map(|x| x.generating).sum();
    let prefilling: f64 = llm.iter().map(|x| x.prefilling).sum();
    let running: u32 = llm.iter().map(|x| x.running).sum();
    let waiting: u32 = llm.iter().map(|x| x.waiting).sum();
    let half = (right - l) / 2.0;
    if generating > 0.0 || prefilling > 0.0 {
        let g = if generating >= 100.0 { pct(generating) } else { format!("{generating:.1}") };
        let mut stats = vec![(t.decode, g)];
        if prefilling > 0.0 {
            stats.push((t.prefill, pct(prefilling)));
        }
        for (i, (name, v)) in stats.into_iter().enumerate() {
            let x = l + half * i as f32;
            c.text(name, x, r.y + 130.0, s(18.0).color(th.ink2));
            c.value_fit(&v, "tok/s", x, r.y + 162.0, &[(28.0, 19.0), (24.0, 17.0)], half - 12.0, th.ink, Align::Left);
        }
    } else if running == 0 {
        c.text(t.idle, l, r.y + 150.0, s(22.0).color(th.ink3));
    }
    if running + waiting > 0 {
        c.text(&(t.requests)(running, waiting), l, r.y + 194.0, s(20.0).color(th.ink2));
    }
}

/// A machine in a wide, low card: the GPU ring, its temperature and power
/// beside it, memory and CPU under those, and the GPU chart below if there is room.
fn draw_unit_standing(c: &mut Canvas, t: &Strings, u: &Unit, history: Option<&History>, r: Rect) {
    let th = c.theme();
    if !unit_card(c, t, u, r, r.y + 28.0 + r.h / 2.0) {
        return;
    }
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let chart_h = r.h - UNIT_STANDING - 20.0;
    // Without a chart the card's body sits a little lower, nearer its middle.
    let y = if chart_h >= 60.0 { r.y } else { r.y + ((r.h - UNIT_STANDING) / 2.0).clamp(0.0, 16.0) };

    gpu_ring(c, t, u, l + 56.0, y + 134.0);
    let sx = l + 132.0;
    let half = (right - sx) / 2.0;
    let temp = u.gpu_temp.unwrap_or(0.0);
    c.text(t.temperature, sx, y + 84.0, s(18.0).color(th.ink2));
    let temp_unit = if u.gpu_temp.is_some() { "°C" } else { "" };
    c.value(&reading(temp, 0), temp_unit, sx, y + 114.0, 30.0, 18.0, gpu_temp_color(temp, th), Align::Left);
    let power_name = if u.system_power.is_some() { t.system_power } else { t.gpu_power };
    c.text(power_name, sx + half, y + 84.0, s(18.0).color(th.ink2));
    let power = u.power().unwrap_or(0.0);
    c.value(&reading(power, 0), if u.power().is_some() { "W" } else { "" }, sx + half, y + 114.0, 30.0, 18.0, th.ink, Align::Left);

    c.text(if u.unified_memory { t.memory } else { t.vram }, sx, y + 154.0, s(18.0).color(th.ink2));
    if let (Some(used), Some(all)) = (u.mem_used, u.mem_total) {
        c.text(&format!("{} / {} GB", pct(used / 1024.0), pct(all / 1024.0)), right, y + 154.0, s(20.0).semibold().right());
    }
    c.meter(Rect::new(sx, y + 163.0, right - sx, 8.0), u.mem_percent(), th.memory);
    c.text(t.cpu, sx, y + 196.0, s(18.0).color(th.ink2));
    if let Some(cpu) = u.cpu {
        c.text(&format!("{}%", pct(cpu)), right, y + 196.0, s(20.0).semibold().right());
    }
    c.meter(Rect::new(sx, y + 205.0, right - sx, 8.0), u.cpu, th.cpu);

    if let Some(h) = history.filter(|_| chart_h >= 60.0) {
        c.area(Rect::new(l, r.y + UNIT_STANDING, right - l, chart_h), h, 100.0, th.gpu, 2.5, true);
    }
}

// MARK: This machine in a square

/// Side of the square picture, in the strip's units: at the same scale both
/// show text at the same size.
pub const SQUARE: u32 = 400;
const TILE: f32 = (SQUARE as f32 - 2.0 * MARGIN - GAP) / 2.0;
const TILE_PAD: f32 = 20.0;

/// This machine alone, in four tiles: CPU, GPU, memory, and temperature, power and fan.
pub fn square(c: &mut Canvas, t: &Strings, m: &LocalSnapshot) {
    let th = c.theme();
    c.begin("square");
    let tile = |col: f32, row: f32| Rect::new(MARGIN + col * (TILE + GAP), MARGIN + row * (TILE + GAP), TILE, TILE);
    let big = [(60.0, 28.0), (52.0, 24.0), (44.0, 20.0)];

    for (r, color, name, v, history) in [
        (tile(0.0, 0.0), th.cpu, t.cpu, m.cpu, &m.cpu_history),
        (tile(1.0, 0.0), th.gpu, t.gpu, m.gpu, &m.gpu_history),
    ] {
        c.plain_card(r);
        let (l, w) = (r.x + TILE_PAD, r.w - 2.0 * TILE_PAD);
        heading(c, r, TILE_PAD, color, name);
        c.value_fit(&pct(v), "%", l, r.y + 100.0, &big, w, th.ink, Align::Left);
        c.area(Rect::new(l, r.y + 118.0, w, 40.0), history, 100.0, color, 2.5, true);
    }

    // Memory: the number turns to the state colour, with a mark, under pressure.
    let r = tile(0.0, 1.0);
    c.plain_card(r);
    let (l, w, right) = (r.x + TILE_PAD, r.w - 2.0 * TILE_PAD, r.max_x() - TILE_PAD);
    let (state_color, state) = memory_state(m, th);
    heading(c, r, TILE_PAD, th.memory, t.memory);
    if state.is_some() {
        c.text("▲", right, r.y + 38.0, s(22.0).semibold().color(state_color).right());
    }
    let ink = if state.is_some() { state_color } else { th.ink };
    c.value_fit(&pct(m.mem_percent()), "%", l, r.y + 100.0, &big, w, ink, Align::Left);
    let bar = Rect::new(l, r.y + 116.0, w, 14.0);
    let parts = [(m.mem_app, th.memory), (m.mem_wired, th.memory_light), (m.mem_compressed, th.memory_dark)];
    let widths: Vec<(f32, Rgba)> = if m.mem_total > 0.0 {
        parts.iter().map(|&(bytes, col)| (bar.w * (bytes / m.mem_total) as f32, col)).collect()
    } else {
        Vec::new()
    };
    c.segmented(bar, 6.0, th.memory.alpha(0.14), &widths);
    let used = format!("{} / {} GB", gb(m.mem_used()), (m.mem_total / GIB).round() as u64);
    c.text_max(&used, l, r.y + 158.0, s(20.0).semibold().color(th.ink2), w);

    // Temperature, power, fan
    let r = tile(1.0, 1.0);
    c.plain_card(r);
    let (l, right) = (r.x + TILE_PAD, r.max_x() - TILE_PAD);
    let rows = [
        (t.temperature, reading(m.chip_temp, 0), if m.chip_temp > 0.0 { "°C" } else { "" }, temperature_state(m.chip_temp, th)),
        (t.power, reading(m.power, if m.power < 10.0 { 1 } else { 0 }), if m.power > 0.0 { "W" } else { "" }, None),
        (t.fan, reading(m.fan, 0), if m.fan > 0.0 { t.rpm } else { "" }, None),
    ];
    let sizes = [(34.0, 16.0), (30.0, 15.0), (26.0, 14.0), (22.0, 12.0)];
    for (i, (name, v, unit, state)) in rows.iter().enumerate() {
        let y = r.y + 50.0 + i as f32 * 52.0;
        if i > 0 {
            c.rule(l, y - 34.0, right - l);
        }
        let label = c.text(name, l, y, s(20.0).color(th.ink2));
        c.value_fit(v, unit, right, y, &sizes, right - l - label - 10.0, state.unwrap_or(th.ink), Align::Right);
    }
}

// MARK: Calibration

/// Shows whether the panel displays the whole picture and which way is up.
pub fn calibration(c: &mut Canvas, t: &Strings) {
    let th = c.theme();
    c.end_layout();
    c.background();
    let (w, h) = (c.width(), c.height());
    for (i, col) in [th.critical, th.warning, th.good].into_iter().enumerate() {
        let d = i as f32 * 10.0 + 2.0;
        c.stroke_rect(Rect::new(d, d, w - d * 2.0, h - d * 2.0), col, 4.0);
    }
    c.text(t.calibration_up, w / 2.0, 110.0, s(40.0).bold().color(th.ink2).center());
    let size_text = format!("{} × {}", w as u32, h as u32);
    if standing(c) {
        // Too narrow for the hint on one line: it is broken, round the middle.
        let lines = wrap(c, t.calibration_hint, 40.0, Weight::Bold, w - 80.0);
        let top = h / 2.0 - (lines.len() as f32 - 1.0) * 26.0;
        for (i, line) in lines.iter().enumerate() {
            c.text(line, w / 2.0, top + i as f32 * 52.0, s(40.0).bold().center());
        }
        c.text(&size_text, w / 2.0, top + lines.len() as f32 * 52.0 + 40.0, s(36.0).color(th.ink2).center());
        return;
    }
    let size = [64.0, 56.0, 48.0, 40.0]
        .into_iter()
        .find(|&size| c.text_width(t.calibration_hint, size, Weight::Bold) <= w - 160.0)
        .unwrap_or(36.0);
    c.text(t.calibration_hint, w / 2.0, 220.0, s(size).bold().center());
    c.text(&size_text, w / 2.0, 300.0, s(36.0).color(th.ink2).center());
}

/// `text` in lines no wider than `max`: broken at spaces, and between any two
/// characters of a word too wide by itself, as Chinese is written.
fn wrap(c: &mut Canvas, text: &str, size: f32, weight: Weight, max: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if c.text_width(&joined, size, weight) <= max {
            line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        for ch in word.chars() {
            line.push(ch);
            if line.chars().count() > 1 && c.text_width(&line, size, weight) > max {
                line.pop();
                lines.push(std::mem::replace(&mut line, ch.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_pick_a_readable_unit() {
        assert_eq!(rate(512.0), ("1".into(), "KB/s"));
        assert_eq!(rate(2_500_000.0), ("2.5".into(), "MB/s"));
        assert_eq!(rate(112_400_000.0), ("112".into(), "MB/s"));
        assert_eq!(rate(1_250_000_000.0), ("1.25".into(), "GB/s"));
    }

    #[test]
    fn missing_readings_show_a_dash() {
        assert_eq!(reading(0.0, 0), "—");
        assert_eq!(reading(8.26, 1), "8.3");
    }
}
