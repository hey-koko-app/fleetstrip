//! Widgets about the other machines.

use super::{Data, NARROW, ONE_ROW, pages, pct, reading, s, turn};
use crate::fleet::{Alert, Fleet, Llm, Unit};
use crate::i18n::Strings;
use crate::layout::GAP;
use crate::metrics::History;
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::{Rgba, Theme};

// MARK: The fleet's line

/// The LLM servers' figures, summed over the machines.
struct Serving {
    title: String,
    generating: f64,
    prefilling: f64,
    running: u32,
    waiting: u32,
}

fn serving(t: &Strings, llm: &[&Llm]) -> Option<Serving> {
    if llm.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = Vec::new();
    for l in llm {
        if !l.model.is_empty() && !names.contains(&l.model.as_str()) {
            names.push(&l.model);
        }
    }
    let title = match names.as_slice() {
        [] => t.local_model.to_string(),
        [one] => one.to_string(),
        [first, ..] => (t.more_models)(first, names.len()),
    };
    Some(Serving {
        title,
        generating: llm.iter().map(|l| l.generating).sum(),
        prefilling: llm.iter().map(|l| l.prefilling).sum(),
        running: llm.iter().map(|l| l.running).sum(),
        waiting: llm.iter().map(|l| l.waiting).sum(),
    })
}

fn tokens(v: f64) -> String {
    if v >= 100.0 { pct(v) } else { format!("{v:.1}") }
}

/// How many machines answer and what they draw; with LLM servers, what those do.
pub fn summary(c: &mut Canvas, t: &Strings, fleet: Option<&Fleet>, r: Rect) {
    c.plain_card(r);
    let th = c.theme();
    let (l, right) = (r.x + 24.0, r.max_x() - 24.0);
    let Some(fleet) = fleet.filter(|f| !f.units.is_empty()) else {
        let y = if r.h < ONE_ROW { r.mid_y() + 9.0 } else { r.y + 42.0 };
        c.dot(l + 6.0, y - 9.0, 6.0, th.ink3, false);
        c.text_max(t.no_machines, l + 24.0, y, s(24.0).semibold().color(th.ink2), right - l - 24.0);
        return;
    };
    let llm: Vec<&Llm> = fleet.llm().collect();
    let serving = serving(t, &llm);
    let all_up = fleet.online_count() == fleet.units.len();
    let dot = if all_up { th.good } else { th.warning };
    if r.h < ONE_ROW && r.w >= 600.0 {
        // One line, the figures from the right.
        let y = r.mid_y() + 9.0;
        c.dot(l + 6.0, y - 9.0, 6.0, dot, true);
        let hx = l + 24.0 + c.text(&(t.online)(fleet.online_count(), fleet.units.len()), l + 24.0, y, s(24.0).semibold()) + 32.0;
        let mut hr = right;
        hr -= c.value(&pct(fleet.power()), "W", hr, y, 28.0, 19.0, th.ink, Align::Right) + 12.0;
        hr -= c.text(t.total_power, hr, y, s(20.0).color(th.ink2).right()) + 36.0;
        let Some(sv) = serving else { return };
        if sv.generating > 0.0 || sv.prefilling > 0.0 {
            hr -= c.value(&tokens(sv.generating), "tok/s", hr, y, 28.0, 19.0, th.ink, Align::Right) + 12.0;
            hr -= c.text(t.decode, hr, y, s(20.0).color(th.ink2).right()) + 28.0;
            if sv.prefilling > 0.0 && hr - hx > 420.0 {
                hr -= c.value(&pct(sv.prefilling), "tok/s", hr, y, 28.0, 19.0, th.ink, Align::Right) + 12.0;
                hr -= c.text(t.prefill, hr, y, s(20.0).color(th.ink2).right()) + 28.0;
            }
        } else if sv.running == 0 {
            hr -= c.text(t.idle, hr, y, s(22.0).color(th.ink3).right()) + 28.0;
        }
        if sv.running + sv.waiting > 0 && hr - hx > 300.0 {
            hr -= c.text(&(t.requests)(sv.running, sv.waiting), hr, y, s(20.0).color(th.ink2).right()) + 28.0;
        }
        c.text_max(&sv.title, hx, y, s(24.0).semibold(), (hr - hx).max(60.0));
        return;
    }

    // Narrow: the machines and their power on the first line.
    let y = if r.h < ONE_ROW { r.mid_y() + 9.0 } else { r.y + 40.0 };
    c.dot(l + 6.0, y - 9.0, 6.0, dot, true);
    let ow = c.text(&(t.online)(fleet.online_count(), fleet.units.len()), l + 24.0, y, s(24.0).semibold());
    let pw = c.value(&pct(fleet.power()), "W", right, y, 28.0, 19.0, th.ink, Align::Right);
    // The longer word for the power if it fits, else the shorter one, else the number alone.
    let room = right - pw - 12.0 - (l + 24.0 + ow + 20.0);
    if let Some(word) = [t.total_power, t.power].into_iter().find(|w| c.text_width(w, 20.0, Weight::Medium) <= room) {
        c.text(word, right - pw - 12.0, y, s(20.0).color(th.ink2).right());
    }
    if r.h < ONE_ROW {
        return;
    }
    c.rule(l, r.y + 60.0, right - l);
    let half = (right - l) / 2.0;
    let Some(sv) = serving else {
        // No LLM servers: how busy the GPUs are, and how full the memory is, across the machines.
        let online: Vec<&Unit> = fleet.units.iter().filter(|u| u.online).collect();
        let mean = |f: &dyn Fn(&Unit) -> Option<f64>| {
            let v: Vec<f64> = online.iter().filter_map(|u| f(u)).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
        };
        let stats = [(t.gpu_average, mean(&|u| u.gpu), th.gpu), (t.memory_average, mean(&|u| u.mem_percent()), th.memory)];
        for (i, (name, v, color)) in stats.into_iter().enumerate() {
            let x = l + half * i as f32;
            c.text(name, x, r.y + 100.0, s(18.0).color(th.ink2));
            c.value_fit(&v.map_or("—".into(), pct), "%", x, r.y + 138.0, &[(36.0, 20.0), (30.0, 17.0)], half - 12.0, th.ink, Align::Left);
            c.meter(Rect::new(x, r.y + 152.0, half - 24.0, 8.0), v, color);
        }
        return;
    };
    // The requests beside the model's name if both fit; the name comes first.
    let requests = (sv.running + sv.waiting > 0).then(|| (t.requests)(sv.running, sv.waiting));
    let title_w = c.text_width(&sv.title, 24.0, Weight::Semibold);
    let rw = requests.as_ref().map_or(0.0, |q| c.text_width(q, 18.0, Weight::Medium) + 16.0);
    if let Some(q) = requests.filter(|_| title_w + rw <= right - l) {
        c.text(&q, right, r.y + 94.0, s(18.0).color(th.ink2).right());
    }
    c.text_max(&sv.title, l, r.y + 94.0, s(24.0).semibold(), right - l);
    if sv.generating > 0.0 || sv.prefilling > 0.0 {
        let mut stats = vec![(t.decode, tokens(sv.generating))];
        if sv.prefilling > 0.0 {
            stats.push((t.prefill, pct(sv.prefilling)));
        }
        for (i, (name, v)) in stats.into_iter().enumerate() {
            let x = l + half * i as f32;
            c.text(name, x, r.y + 124.0, s(18.0).color(th.ink2));
            c.value_fit(&v, "tok/s", x, r.y + 156.0, &[(28.0, 19.0), (24.0, 17.0)], half - 12.0, th.ink, Align::Left);
        }
    } else {
        c.text(t.idle, l, r.y + 144.0, s(22.0).color(th.ink3));
    }
}

// MARK: One machine

/// The colour for a GPU's temperature: warm from 85 °C, critical from 90 °C, as the alerts are.
fn gpu_temp_color(temp: f64, th: &Theme) -> Rgba {
    if temp >= 90.0 {
        th.critical_text
    } else if temp >= 85.0 {
        th.warning_text
    } else {
        th.ink
    }
}

fn alert_char(u: &Unit) -> char {
    match (u.online, u.alert) {
        (false, _) | (true, Alert::None) => '.',
        (true, Alert::Warning) => 'w',
        (true, Alert::Critical) => 'c',
    }
}

fn find<'a>(d: &Data<'a>, name: &str) -> Option<&'a Unit> {
    let name = name.trim();
    d.fleet?.units.iter().find(|u| u.name.eq_ignore_ascii_case(name) || u.id == name)
}

pub fn machine_chrome(d: &Data, name: &str, key: &mut String) {
    key.push(find(d, name).map_or('-', alert_char));
}

/// One machine of the fleet, by name.
pub fn machine(c: &mut Canvas, t: &Strings, d: &Data, name: &str, r: Rect) {
    match find(d, name) {
        Some(u) => card(c, t, u, d.history.get(&u.id), r),
        None => {
            c.plain_card(r);
            let th = c.theme();
            let l = r.x + 20.0;
            c.dot(l + 5.0, r.y + 31.0, 5.0, th.ink3, false);
            let title = if name.trim().is_empty() { t.machine } else { name.trim() };
            c.text_max(title, l + 20.0, r.y + 39.0, s(24.0).semibold().color(th.ink2), r.w - 60.0);
            let hint = if name.trim().is_empty() { t.choose_machine } else { t.not_found };
            c.text_max(hint, r.mid_x(), r.y + 39.0 + (r.h - 39.0) / 2.0, s(20.0).color(th.ink3).center(), r.w - 32.0);
        }
    }
}

/// A machine's card in the form its size calls for.
fn card(c: &mut Canvas, t: &Strings, u: &Unit, history: Option<&History>, r: Rect) {
    if r.h < 236.0 || r.w < 230.0 {
        compact(c, t, u, r);
    } else if r.w >= 1.25 * r.h {
        low(c, t, u, history, r);
    } else {
        tall(c, t, u, history, r);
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
    // Small cards keep the name whole and leave alerts to the border.
    let small = r.w < 230.0;
    let name = s(if small { 20.0 } else { 24.0 }).semibold();

    if !u.online {
        c.text_max(&u.name, l + 20.0, y + 39.0, name.color(th.ink2), r.w - 54.0);
        c.text(t.offline, r.mid_x(), offline_y, s(if small { 32.0 } else { 40.0 }).semibold().color(th.ink3).center());
        return false;
    }
    let (tag, tag_color) = match u.alert {
        _ if small => ("", th.ink3),
        Alert::Critical => (t.critical, alert_text),
        Alert::Warning => (t.warning, alert_text),
        Alert::None if u.is_head() && r.w >= NARROW - 80.0 => (t.head_node, th.ink3),
        Alert::None => ("", th.ink3),
    };
    let tw = if tag.is_empty() { 0.0 } else { c.text(tag, right, y + 38.0, s(18.0).color(tag_color).right()) + 10.0 };
    c.text_max(&u.name, l + 20.0, y + 39.0, name, right - l - 20.0 - tw);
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

/// Memory and CPU as two labelled bars, from `y` (the first label's baseline).
fn memory_and_cpu(c: &mut Canvas, t: &Strings, u: &Unit, l: f32, right: f32, y: f32, gap: f32) {
    let th = c.theme();
    c.text(if u.unified_memory { t.memory } else { t.vram }, l, y, s(20.0).color(th.ink2));
    if let (Some(used), Some(all)) = (u.mem_used, u.mem_total) {
        c.text(&format!("{} / {} GB", pct(used / 1024.0), pct(all / 1024.0)), right, y, s(20.0).semibold().right());
    }
    c.meter(Rect::new(l, y + 9.0, right - l, 8.0), u.mem_percent(), th.memory);
    c.text(t.cpu, l, y + gap, s(20.0).color(th.ink2));
    if let Some(cpu) = u.cpu {
        c.text(&format!("{}%", pct(cpu)), right, y + gap, s(20.0).semibold().right());
    }
    c.meter(Rect::new(l, y + gap + 9.0, right - l, 8.0), u.cpu, th.cpu);
}

/// A machine in a tall card: the GPU ring with its temperature and power and
/// chart, then memory and CPU.
fn tall(c: &mut Canvas, t: &Strings, u: &Unit, history: Option<&History>, r: Rect) {
    let th = c.theme();
    if !unit_card(c, t, u, r, r.y + r.h * 0.59) {
        return;
    }
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    // Made for 288 units high: a lower card moves up, a higher one opens up.
    let k = r.h - 288.0;
    let y = r.y + if k < 0.0 { k * 0.6 } else { k * 0.2 };

    gpu_ring(c, t, u, l + 56.0, y + 122.0);
    let sx = l + 132.0;
    let temp = u.gpu_temp.unwrap_or(0.0);
    c.text(t.temperature, sx, y + 86.0, s(18.0).color(th.ink2));
    c.value(&reading(temp, 0), if u.gpu_temp.is_some() { "°C" } else { "" }, sx, y + 116.0, 30.0, 18.0, gpu_temp_color(temp, th), Align::Left);
    c.text(if u.system_power.is_some() { t.system_power } else { t.gpu_power }, sx, y + 146.0, s(18.0).color(th.ink2));
    let power = u.power().unwrap_or(0.0);
    c.value(&reading(power, 0), if u.power().is_some() { "W" } else { "" }, sx, y + 176.0, 30.0, 18.0, th.ink, Align::Left);
    // The GPU chart beside the figures if the card is wide enough, else under them if it is high enough.
    let beside = Rect::new(sx + 110.0, y + 72.0, right - sx - 110.0, 102.0 + k.max(0.0) * 0.6);
    let under = Rect::new(l, y + 206.0, right - l, r.max_y() - 112.0 - (y + 206.0));
    let chart = if beside.w > 110.0 { Some(beside) } else { Some(under).filter(|u| u.h >= 50.0) };
    if let (Some(chart), Some(h)) = (chart, history) {
        c.area(chart, h, 100.0, th.gpu, 2.5, true);
    }
    memory_and_cpu(c, t, u, l, right, r.max_y() - 76.0, 41.0);
}

/// A machine needs this much height in a low card; any more goes to its GPU chart.
const LOW: f32 = 240.0;

/// A machine in a wide, low card: the GPU ring, its temperature and power
/// beside it, memory and CPU under those, and the GPU chart below if there is room.
fn low(c: &mut Canvas, t: &Strings, u: &Unit, history: Option<&History>, r: Rect) {
    let th = c.theme();
    if !unit_card(c, t, u, r, r.y + 28.0 + r.h / 2.0) {
        return;
    }
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let chart_h = r.h - LOW - 20.0;
    // Without a chart the card's body sits a little lower, nearer its middle.
    let y = if chart_h >= 60.0 { r.y } else { r.y + ((r.h - LOW) / 2.0).clamp(0.0, 16.0) };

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
        c.area(Rect::new(l, r.y + LOW, right - l, chart_h), h, 100.0, th.gpu, 2.5, true);
    }
}

/// A machine in a small card: the GPU's load in a ring, its temperature and power, and memory.
fn compact(c: &mut Canvas, t: &Strings, u: &Unit, r: Rect) {
    let th = c.theme();
    if !unit_card(c, t, u, r, r.mid_y() + 30.0) {
        return;
    }
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let (cx, cy) = (l + 34.0, r.y + 96.0);
    c.ring(cx, cy, 32.0, 9.0, u.gpu, th.gpu);
    let g = u.gpu.map_or("—".to_string(), pct);
    c.value(&g, if u.gpu.is_some() { "%" } else { "" }, cx, cy + 7.0, 22.0, 12.0, th.ink, Align::Center);
    let sx = cx + 48.0;
    let temp = u.gpu_temp.unwrap_or(0.0);
    let sizes = [(24.0, 15.0), (20.0, 13.0), (18.0, 12.0)];
    let room = right - sx;
    c.value_fit(&reading(temp, 0), if u.gpu_temp.is_some() { "°C" } else { "" }, sx, cy - 6.0, &sizes, room, gpu_temp_color(temp, th), Align::Left);
    let power = u.power().unwrap_or(0.0);
    c.value_fit(&reading(power, 0), if u.power().is_some() { "W" } else { "" }, sx, cy + 24.0, &sizes, room, th.ink, Align::Left);
    let y = (r.max_y() - 22.0).max(cy + 46.0);
    c.meter(Rect::new(l, y, right - l, 8.0), u.mem_percent(), th.memory);
}

// MARK: The other machines

/// How a group of machines is split into cards: the machines no other widget
/// shows, and where the cards of a page go.
fn slots<'a>(d: &Data<'a>, pinned: &[&str], r: Rect) -> (Vec<&'a Unit>, Vec<Rect>) {
    let Some(fleet) = d.fleet else { return (Vec::new(), Vec::new()) };
    let units: Vec<&Unit> = fleet.units.iter().filter(|u| !pinned.iter().any(|p| u.name.eq_ignore_ascii_case(p) || u.id == *p)).collect();
    if units.is_empty() {
        return (units, Vec::new());
    }
    // Full cards where they fit, else small ones.
    let (min_w, min_h) = if r.w >= 230.0 && r.h >= 236.0 { (230.0, 236.0) } else { (150.0, 150.0) };
    let fit = |len: f32, min: f32| (((len + GAP) / (min + GAP)).floor() as usize).max(1);
    let (mut cols, mut rows) = (fit(r.w, min_w), fit(r.h, min_h));
    let per_page = cols * rows;
    // With a single page, fewer machines get larger cards.
    if units.len() < per_page {
        let n = units.len();
        if rows == 1 {
            cols = n;
        } else if cols == 1 {
            rows = n;
        } else {
            rows = n.div_ceil(cols);
        }
    }
    let w = (r.w - GAP * (cols as f32 - 1.0)) / cols as f32;
    let h = (r.h - GAP * (rows as f32 - 1.0)) / rows as f32;
    let cells = (0..per_page.min(units.len()))
        .map(|i| {
            let (col, row) = (i % cols, i / cols);
            let x0 = (r.x + (w + GAP) * col as f32).round();
            let y0 = (r.y + (h + GAP) * row as f32).round();
            let x1 = (r.x + (w + GAP) * col as f32 + w).round();
            let y1 = (r.y + (h + GAP) * row as f32 + h).round();
            Rect::new(x0, y0, x1 - x0, y1 - y0)
        })
        .collect();
    (units, cells)
}

pub fn machines_chrome(d: &Data, pinned: &[&str], r: Rect, key: &mut String) {
    let (units, cells) = slots(d, pinned, r);
    match pages(units.len(), cells.len(), d) {
        // While a page turns its cards move, drawn each time: none are kept.
        (_, Some(_)) => key.push('~'),
        (first, None) => {
            for (u, cell) in units.iter().skip(first).zip(&cells) {
                key.push_str(&format!("{:.0},{:.0},{:.0},{:.0}", cell.x, cell.y, cell.w, cell.h));
                key.push(alert_char(u));
            }
        }
    }
}

/// The machines no other widget of the layout shows, one card each; more than
/// fit take turns.
pub fn machines(c: &mut Canvas, t: &Strings, d: &Data, pinned: &[&str], r: Rect) {
    let (units, cells) = slots(d, pinned, r);
    if units.is_empty() {
        c.plain_card(r);
        let th = c.theme();
        let word = if d.fleet.is_some_and(|f| !f.units.is_empty()) { t.no_other_machines } else { t.no_machines };
        c.text_max(word, r.mid_x(), r.mid_y() + 8.0, s(22.0).color(th.ink3).center(), r.w - 32.0);
        return;
    }
    let page = |c: &mut Canvas, first: usize| {
        for (u, cell) in units.iter().skip(first).zip(&cells) {
            card(c, t, u, d.history.get(&u.id), *cell);
        }
    };
    match pages(units.len(), cells.len(), d) {
        (first, Some((before, k))) => turn(c, r, k, |c| page(c, before), |c| page(c, first)),
        (first, None) => page(c, first),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::{Fleet, Unit};
    use crate::layout::Board;
    use crate::timefmt::LocalTime;
    use std::collections::HashMap;

    /// Four Sparks and a PC in the six by three cards of the fleet desktop:
    /// two at a time, every one of them in turn, and never one alone.
    #[test]
    fn every_machine_takes_its_turn_and_no_page_has_a_gap() {
        let names = ["DGX-Spark0", "DGX-Spark1", "DGX-Spark2", "DGX-Spark3", "RTX5090"];
        let units = names.iter().map(|n| Unit { id: n.to_string(), name: n.to_string(), online: true, ..Default::default() }).collect();
        let fleet = Fleet { units };
        let (local, history, weather, quotes) = (Default::default(), HashMap::new(), HashMap::new(), HashMap::new());
        let r = Board::Strip.rect([4, 1], [6, 3]);
        let mut seen = Vec::new();
        // Pages a few seconds into each turn, then three moments of turning to the third.
        let moments = (5..60).step_by(10).map(|s| (s, s * 1000)).chain([(20, 20_000), (20, 20_300), (20, 20_700)]);
        let mut turns = Vec::new();
        for (unix, moment) in moments {
            let now = LocalTime { unix, year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0, weekday: 4, offset: 0 };
            let d = Data {
                local: &local,
                fleet: Some(&fleet),
                history: &history,
                llm_history: &crate::metrics::History::default(),
                now: &now,
                moment,
                weather: &weather,
                air: &HashMap::new(),
                quotes: &quotes,
                fahrenheit: false,
                red_rises: false,
                claude: &[],
                usage: &crate::claude_usage::Reading::default(),
                tokens: None,
                codex: &[],
                codex_usage: &crate::claude_usage::Reading::default(),
                codex_tokens: None,
                media: &crate::media::Book::new(),
                media_scale: 1.0,
                zones: &crate::zones::Book::new(),
                week_start: 1,
            };
            let (units, cells) = slots(&d, &[], r);
            let (first, turning) = pages(units.len(), cells.len(), &d);
            let shown: Vec<&str> = units.iter().skip(first).zip(&cells).map(|(u, _)| u.name.as_str()).collect();
            assert_eq!(shown.len(), 2, "{shown:?}");
            seen.push(shown.join(" "));
            turns.push(turning);
        }
        assert_eq!(
            seen[..3],
            ["DGX-Spark0 DGX-Spark1", "DGX-Spark2 DGX-Spark3", "DGX-Spark3 RTX5090"],
        );
        // Half way through the turn, from the page before; not at its very start, nor once it is done.
        assert!(turns[..6].iter().all(Option::is_none));
        assert_eq!(turns[6], None);
        assert!(matches!(turns[7], Some((2, k)) if (0.4..0.6).contains(&k)), "{:?}", turns[7]);
        assert_eq!(turns[8], None);
    }
}

