//! The LLM serving widget: what the fleet's model servers do. The tokens
//! they generate per second, together, and over the last five minutes; the
//! tokens they read in; how long the first token takes; how much of the
//! prompts their caches served; the tokens they read in and wrote out since
//! they started; each server's model, requests and memory.
//! Requests waiting in a queue light the card's border.

use super::{Data, NARROW, ONE_ROW, TWO_ROWS, fit, pct, s, two_lines};
use crate::fleet::{Llm, Unit};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::Rgba;

/// Minutes the chart covers: the engine keeps one reading a second.
const CHART_MINUTES: u32 = 5;

/// The servers that answer, and their figures together.
struct Serving<'a> {
    servers: Vec<(&'a Unit, &'a Llm)>,
    /// One model's name, or the first and how many.
    title: String,
    generating: f64,
    prefilling: f64,
    running: u32,
    waiting: u32,
    ttft: Option<f64>,
    cache_hit: Option<f64>,
    /// The tokens read in and written out since the servers started.
    input: Option<f64>,
    output: Option<f64>,
}

impl Serving<'_> {
    fn active(&self) -> bool {
        self.generating > 0.0 || self.prefilling > 0.0 || self.running > 0
    }
}

/// The sum of the values there are; None without any.
fn sum(values: impl Iterator<Item = f64>) -> Option<f64> {
    values.reduce(|a, b| a + b)
}

fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = values.fold((0.0, 0), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n as f64)
}

fn serving<'a>(t: &Strings, d: &Data<'a>) -> Serving<'a> {
    let servers: Vec<(&Unit, &Llm)> =
        d.fleet.iter().flat_map(|f| f.units.iter()).filter(|u| u.online).flat_map(|u| u.llm.iter().map(move |l| (u, l))).collect();
    let mut names: Vec<&str> = Vec::new();
    for (_, l) in &servers {
        if !l.model.is_empty() && !names.contains(&l.model.as_str()) {
            names.push(&l.model);
        }
    }
    let title = match names.as_slice() {
        [] => t.local_model.to_string(),
        [one] => one.to_string(),
        [first, ..] => (t.more_models)(first, names.len()),
    };
    Serving {
        title,
        generating: servers.iter().map(|(_, l)| l.generating).sum(),
        prefilling: servers.iter().map(|(_, l)| l.prefilling).sum(),
        running: servers.iter().map(|(_, l)| l.running).sum(),
        waiting: servers.iter().map(|(_, l)| l.waiting).sum(),
        ttft: mean(servers.iter().filter_map(|(_, l)| l.ttft)),
        cache_hit: mean(servers.iter().filter_map(|(_, l)| l.cache_hit)),
        input: sum(servers.iter().filter_map(|(_, l)| l.prompt_total)),
        output: sum(servers.iter().filter_map(|(_, l)| l.generated_total)),
        servers,
    }
}

pub fn chrome(d: &Data, key: &mut String) {
    let waiting = d.fleet.iter().flat_map(|f| f.llm()).any(|l| l.waiting > 0);
    key.push(if waiting { 'q' } else { '.' });
}

/// Tokens per second: "42.3", "186", "9420", "12.8k".
fn rate(v: f64) -> String {
    if v < 99.95 {
        format!("{v:.1}")
    } else if v < 9999.5 {
        format!("{v:.0}")
    } else {
        format!("{:.1}k", v / 1000.0)
    }
}

/// A time in seconds, as a number and its unit: ("820", "ms"), ("1.4", "s").
fn seconds(v: f64) -> (String, &'static str) {
    if v < 0.9995 {
        (format!("{:.0}", v * 1000.0), "ms")
    } else if v < 9.95 {
        (format!("{v:.1}"), "s")
    } else {
        (format!("{v:.0}"), "s")
    }
}

/// The output's line, under the input's where the two do not fit on one.
const SECOND_LINE: f32 = 18.0;

/// A count of tokens after its label: "In 2.73B", "输入 27.3 亿".
fn counted(t: &Strings, label: &str, v: f64) -> String {
    let (n, unit) = (t.token_count)(v.max(0.0) as u64);
    if unit.is_ascii() { format!("{label} {n}{unit}") } else { format!("{label} {n} {unit}") }
}

/// The tokens the servers read in and wrote out since they started, at (x, y):
/// "In 2.73B · Out 48.6M" in `max`; where that does not fit, the input there
/// and the output on the line below, in `below`. Gives the height that second
/// line takes, nought without one.
fn totals(c: &mut Canvas, t: &Strings, sv: &Serving, x: f32, y: f32, max: f32, below: f32) -> f32 {
    let th = c.theme();
    let st = s(13.0).semibold().color(th.ink2);
    let parts: Vec<String> =
        [(t.llm_input, sv.input), (t.llm_output, sv.output)].into_iter().filter_map(|(label, v)| Some(counted(t, label, v?))).collect();
    let one = parts.join(" · ");
    if parts.len() < 2 || c.text_width(&one, 13.0, Weight::Semibold) <= max {
        c.text_max(&one, x, y, st, max);
        return 0.0;
    }
    c.text_max(&parts[0], x, y, st, max);
    c.text_max(&parts[1], x, y + SECOND_LINE, st, below);
    // And room under it for the label of the chart's top line.
    SECOND_LINE + 4.0
}

/// The running and waiting requests, in the colour that says whether any wait; or idle.
fn requests(c: &Canvas, t: &Strings, sv: &Serving) -> (String, Rgba) {
    let th = c.theme();
    if sv.running + sv.waiting > 0 {
        ((t.requests)(sv.running, sv.waiting), if sv.waiting > 0 { th.warning_text } else { th.ink2 })
    } else {
        (t.idle.to_string(), th.ink3)
    }
}

/// The chart's top: a round number a little over its highest reading, and at
/// least 10 tokens a second, so that its lines can be labelled.
fn chart_top(d: &Data) -> f64 {
    round_up((d.llm_history.max() * 1.05).max(10.0))
}

/// The first of 1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a power of ten at
/// or above `v`: their halves are round too.
fn round_up(v: f64) -> f64 {
    let p = 10f64.powf(v.log10().floor());
    let steps = [1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0];
    steps.iter().map(|m| m * p).find(|top| *top >= v * (1.0 - 1e-9)).unwrap_or(10.0 * p)
}

/// A line's label: tokens a second, in thousands from 10,000.
fn tick(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{}k", v / 1000.0)
    } else if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// The chart in `r`, with lines at its top, middle and bottom, the top and
/// middle labelled with the tokens a second they stand for. The labels take up
/// to `spare` units left of `r`, and the chart's own left edge if they need more.
fn chart(c: &mut Canvas, d: &Data, r: Rect, spare: f32) {
    let th = c.theme();
    let top = chart_top(d);
    let labels = [(tick(top), 0.0), (tick(top / 2.0), 0.5)];
    let wide = labels.iter().map(|(text, _)| c.text_width(text, 12.0, Weight::Medium)).fold(0.0, f32::max);
    let shift = (wide + 6.0 - spare).max(0.0);
    let plot = Rect::new(r.x + shift, r.y, r.w - shift, r.h);
    for (text, at) in &labels {
        c.text(text, plot.x - 6.0, plot.y + plot.h * at + 4.0, s(12.0).color(th.ink3).right());
    }
    c.area(plot, d.llm_history, top, th.llm, 2.0, true);
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    let th = c.theme();
    let sv = serving(t, d);
    let lit = sv.waiting > 0;
    c.card(r, if lit { th.warning.alpha(0.8) } else { th.border }, if lit { 2.5 } else { 1.5 });
    if sv.servers.is_empty() {
        nothing(c, t, r);
        return;
    }
    if r.h < ONE_ROW {
        line(c, t, d, &sv, r);
    } else if r.w < NARROW {
        tile(c, t, d, &sv, r);
    } else if r.h < TWO_ROWS {
        card(c, t, d, &sv, r);
    } else {
        tall(c, t, d, &sv, r);
    }
}

/// The dot before the title: lit while the servers work.
fn mark(c: &mut Canvas, sv: &Serving, x: f32, y: f32, radius: f32) {
    let th = c.theme();
    let active = sv.active();
    c.dot(x, y, radius, if active { th.llm } else { th.ink3 }, active);
}

/// One row: the model and the requests, then the tokens per second and the chart.
fn line(c: &mut Canvas, t: &Strings, d: &Data, sv: &Serving, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
    mark(c, sv, l + 5.0, r.y + 24.0, 5.0);
    let (words, ink) = requests(c, t, sv);
    let rw = c.text(&words, right, r.y + 30.0, s(15.0).color(ink).right());
    c.text_max(&sv.title, l + 16.0, r.y + 30.0, s(18.0).semibold(), right - l - 16.0 - rw - 12.0);
    let vw = c.value(&rate(sv.generating), "tok/s", l, r.y + 68.0, 26.0, 14.0, th.ink, Align::Left);
    let x = l + vw + 20.0;
    c.area(Rect::new(x, r.y + 44.0, right - x, 28.0), d.llm_history, chart_top(d), th.llm, 1.5, false);
}

/// A square: the tokens per second big, the chart, the requests.
fn tile(c: &mut Canvas, t: &Strings, d: &Data, sv: &Serving, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let w = right - l;
    mark(c, sv, l + 6.0, r.y + 30.0, 6.0);
    let size = fit(c, t.llm_serving, &[20.0, 18.0, 16.0], Weight::Semibold, w - 20.0);
    c.text_max(t.llm_serving, l + 20.0, r.y + 37.0, s(size).semibold().color(th.ink2), w - 20.0);
    c.value_fit(&rate(sv.generating), "tok/s", l - 2.0, r.y + 90.0, &[(42.0, 16.0), (36.0, 14.0), (30.0, 13.0)], w, th.ink, Align::Left);
    c.area(Rect::new(l, r.y + 104.0, w, 34.0), d.llm_history, chart_top(d), th.llm, 1.5, false);
    let (words, ink) = if sv.running + sv.waiting > 0 { requests(c, t, sv) } else { (sv.title.clone(), th.ink3) };
    let size = fit(c, &words, &[16.0, 15.0, 14.0], Weight::Medium, w);
    c.text_max(&words, l, r.y + 163.0, s(size).color(ink), w);
}

/// Two rows: the figures on the left, the chart on the right.
fn card(c: &mut Canvas, t: &Strings, d: &Data, sv: &Serving, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    mark(c, sv, l + 5.0, r.y + 26.0, 5.0);
    let (words, ink) = requests(c, t, sv);
    let rw = c.text(&words, right, r.y + 32.0, s(15.0).color(ink).right());
    c.text_max(&sv.title, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2), right - l - 16.0 - rw - 12.0);
    let w = 150.0;
    c.text(t.decode, l, r.y + 64.0, s(15.0).color(th.ink2));
    c.value_fit(&rate(sv.generating), "tok/s", l - 2.0, r.y + 100.0, &[(40.0, 16.0), (34.0, 14.0), (28.0, 13.0)], w, th.ink, Align::Left);
    let prefill = format!("{} {} tok/s", t.prefill, rate(sv.prefilling));
    c.text_max(&prefill, l, r.y + 130.0, s(15.0).color(th.ink3), w);
    if let Some(v) = sv.ttft {
        let (n, unit) = seconds(v);
        c.text_max(&format!("{} {n} {unit}", t.llm_ttft), l, r.y + 156.0, s(15.0).color(th.ink3), w);
    }
    let x = l + w + 24.0;
    let mw = c.text(&(t.llm_minutes)(CHART_MINUTES), right, r.y + 64.0, s(13.0).color(th.ink3).right());
    let top = r.y + 76.0 + totals(c, t, sv, x, r.y + 64.0, right - x - mw - 10.0, right - x);
    chart(c, d, Rect::new(x, top, right - x, r.max_y() - 16.0 - top), 14.0);
}

/// Three rows or more: four figures, the chart, and a row per server.
fn tall(c: &mut Canvas, t: &Strings, d: &Data, sv: &Serving, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    mark(c, sv, l + 5.0, r.y + 26.0, 5.0);
    let (words, ink) = requests(c, t, sv);
    let rw = c.text(&words, right, r.y + 32.0, s(15.0).color(ink).right());
    c.text_max(t.llm_serving, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2), right - l - 16.0 - rw - 12.0);

    let dash = || ("—".to_string(), "");
    let figures = [
        (t.decode, (rate(sv.generating), "tok/s")),
        (t.prefill, (rate(sv.prefilling), "tok/s")),
        (t.llm_ttft, sv.ttft.map_or_else(dash, seconds)),
        (t.llm_cache, sv.cache_hit.map_or_else(dash, |h| (pct(h * 100.0), "%"))),
    ];
    let w = (right - l) / figures.len() as f32;
    for (i, (label, (number, unit))) in figures.into_iter().enumerate() {
        let x = l + w * i as f32;
        c.text_max(label, x, r.y + 66.0, s(13.0).color(th.ink3), w - 8.0);
        c.value_fit(&number, unit, x, r.y + 94.0, &[(24.0, 13.0), (20.0, 12.0), (17.0, 11.0)], w - 8.0, th.ink, Align::Left);
    }

    // On the right, clear of the label of the chart's top line; the tokens in and out on the left.
    let mw = c.text(&(t.llm_minutes)(CHART_MINUTES), right, r.y + 122.0, s(13.0).color(th.ink3).right());
    let top = r.y + 132.0 + totals(c, t, sv, l, r.y + 122.0, right - l - mw - 10.0, right - l);
    // The servers' rows at the bottom, as many as fit beside a chart at least this tall; the chart takes the rest.
    const ROW: f32 = 46.0;
    const LOWEST_CHART: f32 = 58.0;
    let room = r.max_y() - 6.0 - top - 14.0;
    let rows = (((room - LOWEST_CHART) / ROW).floor().max(0.0) as usize).min(sv.servers.len());
    let chart_h = room - ROW * rows as f32;
    chart(c, d, Rect::new(l, top, right - l, chart_h), 0.0);
    for (i, (unit, llm)) in sv.servers.iter().take(rows).enumerate() {
        let y = top + chart_h + 14.0 + ROW * i as f32;
        server(c, t, unit, llm, Rect::new(l, y, right - l, ROW - 2.0));
    }
}

/// One server: its model and what it generates; its machine, requests and memory.
fn server(c: &mut Canvas, t: &Strings, unit: &Unit, llm: &Llm, r: Rect) {
    let th = c.theme();
    let active = llm.generating > 0.0 || llm.prefilling > 0.0 || llm.running > 0;
    c.dot(r.x + 4.0, r.y + 13.0, 4.0, if active { th.llm } else { th.ink3 }, false);
    let gw = c.text(&format!("{} tok/s", rate(llm.generating)), r.max_x(), r.y + 18.0, s(16.0).semibold().right());
    c.text_max(&llm.model, r.x + 14.0, r.y + 18.0, s(16.0).semibold(), r.w - 14.0 - gw - 10.0);
    let memory = match (llm.kv_cache, llm.context) {
        (Some(kv), _) => (t.llm_kv)(&format!("{}%", pct(kv * 100.0))),
        (None, Some(n)) if n > 0.0 => {
            let (n, unit) = (t.token_count)(n as u64);
            (t.llm_context)(&if unit.is_ascii() { format!("{n}{unit}") } else { format!("{n} {unit}") })
        }
        _ => String::new(),
    };
    let mw = if memory.is_empty() { 0.0 } else { c.text(&memory, r.max_x(), r.y + 38.0, s(13.0).color(th.ink3).right()) + 10.0 };
    let mut place = unit.name.clone();
    if llm.running + llm.waiting > 0 {
        place = format!("{place} · {}", (t.requests)(llm.running, llm.waiting));
    }
    let ink = if llm.waiting > 0 { th.warning_text } else { th.ink3 };
    c.text_max(&place, r.x + 14.0, r.y + 38.0, s(13.0).color(ink), r.w - 14.0 - mw);
}

/// No server answers: say so, and where servers are set up.
fn nothing(c: &mut Canvas, t: &Strings, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    c.dot(l + 5.0, r.y + 26.0, 5.0, th.ink3, false);
    c.text_max(t.llm_serving, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2), right - l - 16.0);
    if r.h < ONE_ROW {
        let size = fit(c, t.llm_none, &[16.0, 15.0, 14.0], Weight::Medium, right - l);
        c.text_max(t.llm_none, l, r.y + 64.0, s(size).color(th.ink3), right - l);
        return;
    }
    // What is wrong, then where to set it right, each on two lines if one is too narrow.
    let (said, hint) = (two_lines(c, t.llm_none, 17.0, right - l), two_lines(c, t.llm_hint, 14.0, right - l));
    let height = 22.0 * said.len() as f32 + 6.0 + 18.0 * hint.len() as f32;
    let mut y = r.mid_y() + 12.0 - height / 2.0 + 14.0;
    for line in said {
        c.text_max(line, r.mid_x(), y, s(17.0).color(th.ink2).center(), right - l);
        y += 22.0;
    }
    y += 4.0;
    for line in hint {
        c.text_max(line, r.mid_x(), y, s(14.0).color(th.ink3).center(), right - l);
        y += 18.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chart_tops_at_a_round_number() {
        assert_eq!(round_up(10.0), 10.0);
        assert_eq!(round_up(11.0), 12.0);
        assert_eq!(round_up(186.4 * 1.05), 200.0);
        assert_eq!(round_up(201.0), 250.0);
        assert_eq!(round_up(95.0), 100.0);
        assert_eq!(round_up(1_300.0), 1_500.0);
        assert_eq!(round_up(9_000.0), 10_000.0);
        assert_eq!([tick(250.0), tick(125.0), tick(7.5), tick(1_500.0), tick(25_000.0)], ["250", "125", "7.5", "1500", "25k"]);
    }

    #[test]
    fn figures_read_short() {
        assert_eq!(rate(42.34), "42.3");
        assert_eq!(rate(186.4), "186");
        assert_eq!(rate(9420.0), "9420");
        assert_eq!(rate(12_840.0), "12.8k");
        assert_eq!(seconds(0.82), ("820".into(), "ms"));
        assert_eq!(seconds(1.43), ("1.4".into(), "s"));
        assert_eq!(seconds(12.4), ("12".into(), "s"));
    }

    #[test]
    fn token_counts_follow_their_label() {
        let (en, zh) = (&crate::i18n::EN, &crate::i18n::ZH_HANS);
        assert_eq!(counted(en, en.llm_input, 2_731_000_000.0), "In 2.73B");
        assert_eq!(counted(en, en.llm_output, 48_600_000.0), "Out 48.6M");
        assert_eq!(counted(zh, zh.llm_input, 2_731_000_000.0), "输入 27.3 亿");
        assert_eq!(counted(zh, zh.llm_output, 48_600_000.0), "输出 4860 万");
        assert_eq!(sum([1.0, 2.5].into_iter()), Some(3.5));
        assert_eq!(sum(std::iter::empty()), None);
    }
}
