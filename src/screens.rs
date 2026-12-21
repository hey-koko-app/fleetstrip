//! The pictures: the widgets of a layout on their grid, what the layout
//! editor shows over them, and a calibration picture. In either theme and any
//! language of `i18n`.

use crate::i18n::Strings;
use crate::layout::{self, Board, Placed, Widget};
use crate::render::{Canvas, Rect, Style, Weight};
use crate::widgets::{self, Data};
use std::hash::{DefaultHasher, Hash, Hasher};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 400;
/// Side of the square picture, in the strip's units: at the same scale both
/// show text at the same size.
pub const SQUARE: u32 = 400;

fn s(size: f32) -> Style {
    Style::new(size)
}

/// Whether the picture is taller than wide: for a panel mounted on its end.
fn standing(c: &Canvas) -> bool {
    c.height() > c.width()
}

/// The widgets of `items`, each in its cells.
pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, board: Board, items: &[Placed]) {
    let placed = layout::arrange(board, items);
    let pinned: Vec<&str> = placed
        .iter()
        .filter_map(|(p, _)| match &p.widget {
            Widget::Machine { name } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    // Cards are redrawn only when the layout, or what decides their borders, changes.
    let mut hasher = DefaultHasher::new();
    items.hash(&mut hasher);
    let mut key = format!("{board:?} {:x}", hasher.finish());
    for (p, r) in &placed {
        key.push(' ');
        widgets::chrome(&p.widget, d, &pinned, *r, &mut key);
    }
    c.begin(&key);
    for (p, r) in placed {
        widgets::draw(c, t, d, &p.widget, &pinned, r);
    }
}

// MARK: Editing

/// What the mouse is over in the layout editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Widget(usize),
    /// The handle on a widget's corner.
    Handle(usize),
    /// The button in a widget's top-right corner that removes it.
    Close(usize),
    Cell([u8; 2]),
}

/// What the layout editor shows: the layout being changed, what the mouse is
/// over, and the widget being moved or resized.
#[derive(Clone, Debug, PartialEq)]
pub struct EditView {
    pub board: Board,
    /// The desktop whose layout this is, by its place in the list.
    pub desktop: usize,
    pub items: Vec<Placed>,
    pub selected: Option<usize>,
    pub hover: Option<Hover>,
    /// Where the widget at this index would go, at what size, and whether it fits there.
    pub ghost: Option<(usize, [u8; 2], [u8; 2], bool)>,
}

/// Over the widgets: the free cells, a handle on each widget's corner to
/// resize it, the edge of what the mouse is over, and where a widget being
/// dragged would land.
pub fn overlay(c: &mut Canvas, view: &EditView) {
    let th = c.theme();
    let board = view.board;
    let (cols, rows) = board.grid();
    let accent = th.cpu;
    for y in 0..rows {
        for x in 0..cols {
            if layout::widget_at(&view.items, [x, y]).is_none() {
                let r = board.rect([x, y], [1, 1]);
                if view.hover == Some(Hover::Cell([x, y])) {
                    c.pill(r, accent.alpha(0.12), Some(16.0));
                    c.outline(r, 16.0, accent, 1.5);
                } else {
                    c.outline(r, 16.0, th.ink3.alpha(0.45), 1.5);
                }
            }
        }
    }
    for (i, p) in view.items.iter().enumerate() {
        let r = board.rect(p.at, p.size);
        if !board.holds(p.at, p.size) {
            continue;
        }
        let hovered = matches!(view.hover, Some(Hover::Widget(h) | Hover::Handle(h) | Hover::Close(h)) if h == i);
        if view.selected == Some(i) {
            c.outline(r, 22.0, accent, 3.0);
        } else if hovered {
            c.outline(r, 22.0, accent, 1.5);
        }
        // The corner handle, larger under the mouse.
        let big = view.hover == Some(Hover::Handle(i));
        let (hx, hy) = (r.max_x() - 13.0, r.max_y() - 13.0);
        c.dot(hx, hy, if big { 13.0 } else { 10.0 }, th.card_bottom, false);
        c.dot(hx, hy, if big { 10.0 } else { 7.0 }, accent, false);
        // Under the mouse, a button to remove it, as large as the handle;
        // larger and red under the mouse itself.
        if hovered {
            let (cx, cy) = crate::editor::close_button(r);
            let on = view.hover == Some(Hover::Close(i));
            let (fill, mark) = if on { (th.critical, crate::theme::Rgba::hex(0xFFFFFF)) } else { (th.ink3, th.card_bottom) };
            c.dot(cx, cy, if on { 13.0 } else { 10.0 }, th.card_bottom, false);
            c.dot(cx, cy, if on { 10.0 } else { 7.0 }, fill, false);
            let k = if on { 3.5 } else { 2.5 };
            c.line(cx - k, cy - k, cx + k, cy + k, 1.5, mark);
            c.line(cx - k, cy + k, cx + k, cy - k, 1.5, mark);
        }
    }
    if let Some((i, at, size, ok)) = view.ghost {
        if let Some(p) = view.items.get(i) {
            let from = board.rect(p.at, p.size);
            c.pill(from, th.background_bottom.alpha(0.6), Some(22.0));
            let to = board.rect(at, size);
            let color = if ok { accent } else { th.critical };
            c.pill(to, color.alpha(0.16), Some(22.0));
            c.outline(to, 22.0, color, 3.0);
        }
    }
}

// MARK: Desktops

/// Over a picture with no widgets: how to add some.
pub fn empty(c: &mut Canvas, t: &Strings) {
    let th = c.theme();
    let (w, h) = (c.width(), c.height());
    let lines = wrap(c, t.desktop_empty, 24.0, Weight::Medium, w - 2.0 * layout::MARGIN - 64.0);
    let top = h / 2.0 - (lines.len() as f32 - 1.0) * 16.0 + 8.0;
    for (i, line) in lines.iter().enumerate() {
        c.text(line, w / 2.0, top + i as f32 * 32.0, s(24.0).color(th.ink3).center());
    }
}

/// The name of the desktop just switched to, over a dot for each desktop with
/// its own lit, in a pill at the bottom of the picture. `opacity` from 1 to 0
/// as it fades out.
pub fn toast(c: &mut Canvas, name: &str, index: usize, count: usize, opacity: f32) {
    let th = c.theme();
    let fade = |color: crate::theme::Rgba| color.alpha(color.a * opacity.clamp(0.0, 1.0));
    let (w, h) = (c.width(), c.height());
    let (dot, gap, pad) = (5.0, 18.0, 30.0);
    let dots = count.max(1) as f32 * gap - gap + dot * 2.0;
    let widest = w - 2.0 * layout::MARGIN - 2.0 * pad;
    let text = c.text_width(name, 30.0, Weight::Bold).min(widest);
    let (pw, ph) = (text.max(dots).max(140.0) + 2.0 * pad, 96.0);
    let r = Rect::new((w - pw) / 2.0, h - layout::MARGIN - 20.0 - ph, pw, ph);
    // A soft shadow, so it stands apart from the cards under it.
    for (grow, a) in [(10.0, 0.08), (6.0, 0.12), (3.0, 0.16)] {
        c.pill(Rect::new(r.x - grow, r.y - grow + 4.0, r.w + 2.0 * grow, r.h + 2.0 * grow), fade(crate::theme::Rgba::hex(0x000000).alpha(a)), Some(28.0 + grow));
    }
    c.pill(r, fade(th.card_top), Some(28.0));
    c.outline(r, 28.0, fade(th.outline), 1.5);
    c.text_max(name, r.mid_x(), r.y + 46.0, s(30.0).bold().color(fade(th.ink)).center(), widest);
    let left = r.mid_x() - dots / 2.0 + dot;
    for i in 0..count {
        let lit = i == index;
        let color = if lit { th.ink } else { th.ink3.alpha(th.ink3.a * 0.6) };
        c.dot(left + i as f32 * gap, r.y + 72.0, if lit { dot + 0.5 } else { dot }, fade(color), false);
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
    use crate::metrics::LocalSnapshot;
    use crate::timefmt::LocalTime;
    use std::collections::HashMap;

    #[test]
    fn every_widget_draws_at_every_size_it_offers() {
        let Ok(mut c) = Canvas::new(WIDTH, HEIGHT) else { return };
        let (local, history, weather, quotes) = (LocalSnapshot::default(), HashMap::new(), HashMap::new(), HashMap::new());
        let now = LocalTime { unix: 0, year: 2026, month: 12, day: 17, hour: 9, minute: 5, second: 0, weekday: 4, offset: 0 };
        let d = Data {
            local: &local,
            fleet: None,
            history: &history,
            llm_history: &crate::metrics::History::default(),
            now: &now,
            moment: 0,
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
            zones: &crate::zones::Book::new(),
        };
        let t = crate::i18n::Lang::En.strings();
        let kinds = layout::Kind::LOCAL.iter().chain(&layout::Kind::FLEET).chain(&layout::Kind::OTHER);
        for kind in kinds {
            for &size in kind.sizes().offered() {
                if Board::Strip.holds([0, 0], size) {
                    draw(&mut c, t, &d, Board::Strip, &[Placed::new(kind.widget(), [0, 0], size)]);
                }
            }
        }
        // The usage, read, with one limit nearly reached.
        use crate::claude_usage::{Limit, Reading, Usage, Window};
        let limits = vec![
            Limit { window: Window::Session, percent: 95.0, resets_at: Some(3600) },
            Limit { window: Window::Week, percent: 40.0, resets_at: Some(86_400 * 3) },
            Limit { window: Window::WeekOf("Opus".into()), percent: 80.0, resets_at: None },
        ];
        let usage = Reading { usage: Some(Usage { limits, fetched: 0, warning: 75.0, critical: 90.0 }), problem: None };
        // And the tokens, counted.
        use crate::claude_tokens::{Count, Stats};
        let day = Count { input: 10, output: 1_500_000, cache_write: 5_000_000, cache_read: 290_000_000, cost: 129.0, unpriced: 0 };
        let tokens = Stats { days: [day; crate::claude_tokens::DAYS], month: day, models: vec![("claude-opus-5-5".into(), day)] };
        // Codex's, with a window of 30 days.
        let month = vec![Limit { window: Window::Span(43_200), percent: 3.0, resets_at: Some(86_400 * 20) }];
        let codex_usage = Reading { usage: Some(Usage { limits: month, fetched: 0, warning: 75.0, critical: 90.0 }), problem: None };
        let d = Data { usage: &usage, tokens: Some(&tokens), codex_usage: &codex_usage, codex_tokens: Some(&tokens), ..d };
        use layout::Kind::{ClaudeTokens, ClaudeUsage, CodexTokens, CodexUsage};
        for kind in [ClaudeUsage, ClaudeTokens, CodexUsage, CodexTokens] {
            for &size in kind.sizes().offered() {
                draw(&mut c, t, &d, Board::Strip, &[Placed::new(kind.widget(), [0, 0], size)]);
            }
        }
    }

    #[test]
    fn a_desktops_name_shows_on_every_picture() {
        for board in Board::ALL {
            let (w, h) = board.size();
            let Ok(mut c) = Canvas::new(w, h) else { return };
            toast(&mut c, "A desktop whose name is far too long for the square window", 2, 5, 0.5);
            toast(&mut c, "", 0, 1, 1.0);
            empty(&mut c, crate::i18n::Lang::ZhHans.strings());
        }
    }
}

