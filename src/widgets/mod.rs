//! The widgets. Each draws its card into the rectangle its cells cover, in a
//! form made for that size: the same widget is a small tile, a wide card or a
//! full-height card depending on where it is put.

mod air;
mod calendar;
mod claude;
mod claude_tokens;
mod claude_usage;
mod fleet;
mod llm;
mod lunar;
mod media;
mod local;
mod sky;
mod stocks;
mod sun;
mod time;
mod weather;

use crate::feeds;
use crate::fleet::Fleet;
use crate::i18n::Strings;
use crate::layout::Widget;
use crate::metrics::{History, LocalSnapshot};
use crate::render::{Canvas, Rect, Style, Weight};
use crate::theme::{Rgba, Theme};
use crate::timefmt::LocalTime;
use std::collections::HashMap;

/// Below this height a card is one row of cells.
const ONE_ROW: f32 = 130.0;
/// Below this height, two rows.
const TWO_ROWS: f32 = 236.0;
/// Below this width, two columns.
const NARROW: f32 = 300.0;
/// Pages of machines or quotes that do not all fit take turns this often.
const PAGE_SECONDS: i64 = 10;
/// How long turning to the next page takes, in milliseconds.
const TURN_MS: i64 = 600;
const GIB: f64 = 1_073_741_824.0;

/// Everything widgets show.
pub struct Data<'a> {
    pub local: &'a LocalSnapshot,
    pub fleet: Option<&'a Fleet>,
    /// GPU load over two minutes, by machine.
    pub history: &'a HashMap<String, History>,
    /// Tokens the fleet's LLM servers generated per second, over five minutes.
    pub llm_history: &'a History,
    pub now: &'a LocalTime,
    /// The moment drawn, in Unix milliseconds, for what moves within a second.
    pub moment: i64,
    pub weather: &'a feeds::weather::Book,
    pub air: &'a feeds::air::Book,
    pub quotes: &'a feeds::stocks::Book,
    pub fahrenheit: bool,
    /// Rising prices in red and falling ones in green, as in China; otherwise the other way round.
    pub red_rises: bool,
    /// The Claude Code sessions on this Mac, replies first.
    pub claude: &'a [crate::claude::Session],
    /// How much of the Claude plan's limits is used.
    pub usage: &'a crate::claude_usage::Reading,
    /// The tokens Claude Code used on this Mac, once counted.
    pub tokens: Option<&'a crate::claude_tokens::Stats>,
    /// The same of Codex: its threads, its plan's usage, its tokens.
    pub codex: &'a [crate::claude::Session],
    pub codex_usage: &'a crate::claude_usage::Reading,
    pub codex_tokens: Option<&'a crate::claude_tokens::Stats>,
    /// What each media widget on show shows now.
    pub media: &'a crate::media::Book,
    /// The pixels per unit those pictures are made for, whatever the canvas has.
    pub media_scale: f32,
    /// The time in the places clocks show, by the place each names.
    pub zones: &'a crate::zones::Book,
    /// The day weeks start on, as the system's region has it: 0 for Sunday, 1 for Monday.
    pub week_start: u32,
}

/// Adds to `key` what, besides the layout, decides how a widget's cards look:
/// borders lit by alerts, and how a group of machines is split into cards.
/// `pinned` are the machines other widgets of the layout show.
pub fn chrome(w: &Widget, d: &Data, pinned: &[&str], r: Rect, key: &mut String) {
    match w {
        Widget::Machine { name } => fleet::machine_chrome(d, name, key),
        Widget::Machines => fleet::machines_chrome(d, pinned, r, key),
        Widget::Claude => claude::chrome(d, key),
        Widget::Llm => llm::chrome(d, key),
        Widget::ClaudeUsage => claude_usage::chrome(d, key),
        Widget::Codex => claude::codex_chrome(d, key),
        Widget::CodexUsage => claude_usage::codex_chrome(d, key),
        _ => {}
    }
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, w: &Widget, pinned: &[&str], r: Rect) {
    let m = d.local;
    match w {
        Widget::Clock => local::clock(c, t, m, d.now, r),
        Widget::AnalogClock { city } => time::analog_clock(c, t, d, city, r),
        Widget::WorldClock { cities } => time::world_clock(c, t, d, cities, r),
        Widget::Countdown { title, date } => time::countdown(c, t, d, title, date, r),
        Widget::Calendar => calendar::draw(c, t, d, r),
        Widget::Lunar => lunar::draw(c, t, d, r),
        Widget::Sky { city } => sky::draw(c, t, d, city, r),
        Widget::Cpu => local::cpu(c, t, m, r),
        Widget::Gpu => local::gpu(c, t, m, r),
        Widget::Memory => local::memory(c, t, m, r),
        Widget::Sensors => local::sensors(c, t, m, r),
        Widget::Network => local::network(c, t, m, r),
        Widget::Disk => local::disk(c, t, m, r),
        Widget::ThisMac => local::this_mac(c, t, m, d.now, r),
        Widget::Fleet => fleet::summary(c, t, d.fleet, r),
        Widget::Machine { name } => fleet::machine(c, t, d, name, r),
        Widget::Machines => fleet::machines(c, t, d, pinned, r),
        Widget::Llm => llm::draw(c, t, d, r),
        Widget::Weather { city, unit } => weather::draw(c, t, &Data { fahrenheit: unit.or(d.fahrenheit), ..*d }, city, r),
        Widget::Sun { city } => sun::draw(c, t, d, city, r),
        Widget::AirQuality { city } => air::draw(c, t, d, city, r),
        Widget::Stocks { symbols } => stocks::draw(c, t, d, symbols, r),
        Widget::Claude => claude::draw(c, t, d, r),
        Widget::ClaudeUsage => claude_usage::draw(c, t, d, r),
        Widget::ClaudeTokens => claude_tokens::draw(c, t, d, r),
        Widget::Codex => claude::draw_codex(c, t, d, r),
        Widget::CodexUsage => claude_usage::draw_codex(c, t, d, r),
        Widget::CodexTokens => claude_tokens::draw_codex(c, t, d, r),
        Widget::Media { .. } => media::draw(c, t, d, w, r),
    }
}

/// The session a click at (x, y) is on, in a Claude Code or Codex widget drawn in `r`.
pub fn claude_session_at<'a>(sessions: &'a [crate::claude::Session], r: Rect, x: f32, y: f32) -> Option<&'a crate::claude::Session> {
    claude::hit(sessions, r, x, y)
}

// MARK: Shared by the widgets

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

/// A card's title with a dot in the colour of what it shows; `pad` from the card's left edge.
fn heading(c: &mut Canvas, r: Rect, pad: f32, dot: Rgba, title: &str) {
    let l = r.x + pad;
    c.dot(l + 6.0, r.y + 30.0, 6.0, dot, false);
    c.text_max(title, l + 22.0, r.y + 38.0, s(24.0).semibold().color(c.theme().ink2), r.w - 2.0 * pad - 22.0);
}

/// `text` as it fits in `max`: one line, or two split where the longer of
/// them is shortest: at a space, or in text without spaces such as Chinese,
/// between any two characters.
fn two_lines<'t>(c: &mut Canvas, text: &'t str, size: f32, max: f32) -> Vec<&'t str> {
    if c.text_width(text, size, Weight::Medium) <= max {
        return vec![text];
    }
    // (where the first line ends, where the second starts)
    let mut splits: Vec<(usize, usize)> = text.match_indices(' ').map(|(i, _)| (i, i + 1)).collect();
    if splits.is_empty() {
        splits = text.char_indices().skip(1).map(|(i, _)| (i, i)).collect();
    }
    let longer = |c: &mut Canvas, (end, start): (usize, usize)| {
        c.text_width(&text[..end], size, Weight::Medium).max(c.text_width(&text[start..], size, Weight::Medium))
    };
    match splits.into_iter().map(|s| (longer(c, s), s)).min_by(|a, b| a.0.total_cmp(&b.0)) {
        Some((_, (end, start))) => vec![&text[..end], &text[start..]],
        None => vec![text],
    }
}

/// The first of `sizes` at which `text` is no wider than `max`, else the last.
fn fit(c: &mut Canvas, text: &str, sizes: &[f32], weight: Weight, max: f32) -> f32 {
    sizes.iter().copied().find(|&n| c.text_width(text, n, weight) <= max).or(sizes.last().copied()).unwrap_or(20.0)
}

/// Of `n` items shown `per_page` at a time, the pages taking turns, the first
/// shown now. The last page ends with the last item and is filled out with
/// the ones before it, so that no page has a gap.
fn first_shown(n: usize, per_page: usize, now: &LocalTime) -> usize {
    let per_page = per_page.max(1);
    if n <= per_page {
        return 0;
    }
    let page = now.unix.div_euclid(PAGE_SECONDS).rem_euclid(n.div_ceil(per_page) as i64) as usize;
    (page * per_page).min(n - per_page)
}

/// Like `first_shown`, and while the page is being turned to: the first item
/// of the page before, and how far the turn has gone, from 0 to 1, easing in and out.
fn pages(n: usize, per_page: usize, d: &Data) -> (usize, Option<(usize, f32)>) {
    let first = first_shown(n, per_page, d.now);
    // At the very moment of a page's turn, as a picture made for that second is, the page itself.
    let since = d.moment - d.now.unix.div_euclid(PAGE_SECONDS) * PAGE_SECONDS * 1000;
    if since <= 0 || since >= TURN_MS {
        return (first, None);
    }
    let before = first_shown(n, per_page, &LocalTime { unix: d.now.unix - PAGE_SECONDS, ..*d.now });
    if before == first {
        return (first, None);
    }
    let p = since as f32 / TURN_MS as f32;
    let eased = if p < 0.5 { 4.0 * p * p * p } else { 1.0 - (2.0 - 2.0 * p).powi(3) / 2.0 };
    (first, Some((before, eased)))
}

/// Turns from one page to the next, `k` of the way: the page `before` draws
/// slides out to the left as the one `after` draws comes in from the right,
/// both cut to `r`. Asks for the next picture soon, until the turn is done.
fn turn(c: &mut Canvas, r: Rect, k: f32, before: impl FnOnce(&mut Canvas), after: impl FnOnce(&mut Canvas)) {
    let span = r.w + crate::layout::GAP;
    c.keep_moving();
    c.layer(r, -k * span, before);
    c.layer(r, (1.0 - k) * span, after);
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

    #[test]
    fn pages_take_turns() {
        let at = |unix| LocalTime { unix, year: 1970, month: 1, day: 1, hour: 0, minute: 0, second: 0, weekday: 4, offset: 0 };
        assert_eq!(first_shown(5, 5, &at(25)), 0);
        assert_eq!(first_shown(3, 5, &at(15)), 0);
        // Five machines two at a time: 1-2, 3-4, then 4-5 rather than 5 alone.
        let firsts: Vec<usize> = (0..4).map(|i| first_shown(5, 2, &at(i * 10 + 3))).collect();
        assert_eq!(firsts, [0, 2, 3, 0]);
        assert_eq!(first_shown(7, 5, &at(5)), 0);
        assert_eq!(first_shown(7, 5, &at(15)), 2);
        assert_eq!(first_shown(4, 1, &at(35)), 3);
    }
}
