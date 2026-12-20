//! The Claude Code and Codex widgets: the sessions or threads on this Mac,
//! which are working, and which have replied and wait for the user. A reply lights the card's border
//! and its row for half an hour at most, blinking for its first ten seconds.
//! A wave in the colour of work runs through the words of a session at work.

use super::{Data, NARROW, ONE_ROW, s};
use crate::claude::{Session, State};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::Rgba;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Height of a session's row in the list.
const ROW: f32 = 50.0;
/// How long a new reply blinks, in milliseconds.
const BLINK: i64 = 10_000;
/// The wave through a working session's words: how long it is, in layout
/// units, and how long it takes to move on by that much, in milliseconds.
const WAVE_LENGTH: f32 = 160.0;
const WAVE_PERIOD: i64 = 3_200;

/// How much of the colour of work a letter `x` units into a working session's
/// words takes at `moment`, from 0 to 1: a wave of it running left to right.
fn wave(x: f32, moment: i64) -> f32 {
    let phase = x / WAVE_LENGTH - moment.rem_euclid(WAVE_PERIOD) as f32 / WAVE_PERIOD as f32;
    0.5 + 0.5 * (TAU * phase).cos()
}

/// The words of a working session: `base` with the wave of the colour of work running through them.
fn waving(base: Rgba, work: Rgba, moment: i64) -> impl Fn(f32) -> Rgba {
    move |x| mix(base, work, wave(x, moment))
}

/// `from` taken `by` (0 to 1) of the way to `to`.
fn mix(from: Rgba, to: Rgba, by: f32) -> Rgba {
    let by = by.clamp(0.0, 1.0);
    let at = |a: f32, b: f32| a + (b - a) * by;
    Rgba { r: at(from.r, to.r), g: at(from.g, to.g), b: at(from.b, to.b), a: at(from.a, to.a) }
}

fn replied(sessions: &[Session]) -> usize {
    sessions.iter().filter(|s| s.state == State::Replied).count()
}

pub fn chrome(d: &Data, key: &mut String) {
    key.push(if replied(d.claude) > 0 { 'r' } else { '.' });
}

pub fn codex_chrome(d: &Data, key: &mut String) {
    key.push(if replied(d.codex) > 0 { 'r' } else { '.' });
}

/// Minutes and seconds, or hours, minutes and seconds.
fn elapsed(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The rows of a list of sessions in `r`, in order: replies, then those
/// working, then the rest, as many as fit. The line above them counts them all.
pub fn rows(sessions: &[Session], r: Rect) -> Vec<(usize, Rect)> {
    let cols = if r.w >= 600.0 { 2 } else { 1 };
    let (left, top) = (r.x + 10.0, r.y + 44.0);
    let col_w = (r.w - 20.0 - 12.0 * (cols as f32 - 1.0)) / cols as f32;
    let per_col = (((r.max_y() - 6.0 - top) / ROW).floor() as usize).max(1);
    let shown = sessions.len().min(cols * per_col);
    (0..shown).map(|i| (i, Rect::new(left + (col_w + 12.0) * (i % cols) as f32, top + ROW * (i / cols) as f32, col_w, ROW))).collect()
}

/// The session under (x, y) in a list drawn in `r`.
pub fn hit<'a>(sessions: &'a [Session], r: Rect, x: f32, y: f32) -> Option<&'a Session> {
    if r.h < ONE_ROW || r.w < NARROW {
        // A summary: the newest reply, if there is one.
        return sessions.first().filter(|s| s.state == State::Replied);
    }
    rows(sessions, r).into_iter().find(|(_, row)| x >= row.x && x < row.max_x() && y >= row.y && y < row.max_y()).and_then(|(i, _)| sessions.get(i))
}

/// A working session's mark: a quarter of a ring that turns once every four
/// seconds, smoothly while the picture is drawn often enough.
fn spinner(c: &mut Canvas, cx: f32, cy: f32, radius: f32, moment: i64) {
    let th = c.theme();
    c.ring(cx, cy, radius, 2.5, None, th.cpu);
    let start = -FRAC_PI_2 + TAU * moment.rem_euclid(4_000) as f32 / 4_000.0;
    c.arc_line(cx, cy, radius, start, start + FRAC_PI_2, 2.5, th.cpu);
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    draw_sessions(c, t, t.claude_code, d.claude, d, r);
}

pub fn draw_codex(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    draw_sessions(c, t, t.codex, d.codex, d, r);
}

/// The card of an agent called `title`, with its `sessions`.
fn draw_sessions(c: &mut Canvas, t: &Strings, title: &str, sessions: &[Session], d: &Data, r: Rect) {
    let th = c.theme();
    let waiting = replied(sessions);
    let working = sessions.iter().filter(|s| s.state == State::Working).count();
    let lit = waiting > 0;
    c.card(r, if lit { th.warning.alpha(0.8) } else { th.border }, if lit { 2.5 } else { 1.5 });
    let now = d.now.unix * 1000;
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let newest = sessions.first().filter(|s| s.state == State::Replied);

    if r.h < ONE_ROW {
        // One row: the counts, and the newest reply.
        c.text(title, l, r.y + 30.0, s(18.0).semibold().color(th.ink2));
        c.text(&(t.claude_sessions)(sessions.len()), right, r.y + 30.0, s(15.0).color(th.ink3).right());
        let y = r.y + 64.0;
        let mut x = l;
        if waiting > 0 {
            c.dot(x + 6.0, y - 7.0, 6.0, th.warning, true);
            x += 18.0 + c.text(&(t.claude_waiting)(waiting), x + 18.0, y, s(21.0).semibold().color(th.warning_text)) + 18.0;
        }
        if working > 0 {
            spinner(c, x + 7.0, y - 7.0, 7.0, d.moment);
            let ink = waving(th.ink, th.cpu, d.moment);
            x += 20.0 + c.text_max_by(&(t.claude_working)(working), x + 20.0, y, s(21.0).semibold(), right - x - 20.0, &ink) + 18.0;
        }
        if waiting + working == 0 {
            let word = if sessions.is_empty() { t.claude_none } else { t.claude_all_idle };
            c.text_max(word, l, y, s(19.0).color(th.ink3), right - l);
        } else if let Some(n) = newest {
            c.text_max(&n.name, x, y, s(18.0).color(th.ink2), right - x);
        }
        return;
    }

    if r.w < NARROW {
        // A tile: how many wait, big.
        let dot = if waiting > 0 { th.warning } else if working > 0 { th.cpu } else { th.ink3 };
        c.dot(l + 6.0, r.y + 30.0, 6.0, dot, waiting > 0);
        c.text_max(title, l + 20.0, r.y + 37.0, s(20.0).semibold().color(th.ink2), r.w - 52.0);
        let ink = if waiting > 0 { th.warning_text } else { th.ink3 };
        let nw = c.text(&waiting.to_string(), l - 2.0, r.y + 98.0, s(56.0).semibold().color(ink));
        // Beside the number if it fits, else under it.
        let label = t.claude_waiting_for_you;
        if c.text_width(label, 17.0, Weight::Medium) <= right - l - nw - 10.0 {
            c.text(label, l + nw + 10.0, r.y + 96.0, s(17.0).color(th.ink2));
        } else {
            c.text_max(label, l, r.y + 124.0, s(16.0).color(th.ink2), right - l);
        }
        match newest {
            Some(n) => {
                c.text_max(&n.name, l, r.y + 156.0, s(17.0).semibold(), right - l);
            }
            None => {
                let (line, work) = if working > 0 { ((t.claude_working)(working), th.cpu) } else { ((t.claude_sessions)(sessions.len()), th.ink3) };
                c.text_max_by(&line, l, r.y + 156.0, s(16.0), right - l, &waving(th.ink3, work, d.moment));
            }
        }
        return;
    }

    // A list: a line of counts, then a row per session.
    c.text(title, l, r.y + 32.0, s(19.0).semibold().color(th.ink2));
    let mut counts = Vec::new();
    if waiting > 0 {
        counts.push((t.claude_waiting)(waiting));
    }
    if working > 0 {
        counts.push((t.claude_working)(working));
    }
    // The whole count too when some sessions are not listed, if it fits.
    let room = right - l - c.text_width(title, 19.0, Weight::Semibold) - 16.0;
    let mut line = counts.join(" · ");
    if counts.is_empty() || rows(sessions, r).len() < sessions.len() {
        counts.push((t.claude_sessions)(sessions.len()));
        let whole = counts.join(" · ");
        if line.is_empty() || c.text_width(&whole, 15.0, Weight::Medium) <= room {
            line = whole;
        }
    }
    c.text_max(&line, right, r.y + 32.0, s(15.0).color(if waiting > 0 { th.warning_text } else { th.ink3 }).right(), room);
    if sessions.is_empty() {
        c.text(t.claude_none, r.mid_x(), r.mid_y() + 20.0, s(18.0).color(th.ink3).center());
        return;
    }
    for (i, row) in rows(sessions, r) {
        session_row(c, t, &sessions[i], row, now, d.moment);
    }
}

fn session_row(c: &mut Canvas, t: &Strings, session: &Session, row: Rect, now: i64, moment: i64) {
    let th = c.theme();
    let (cx, cy) = (row.x + 18.0, row.mid_y());
    let (time, time_ink, tag, tag_ink) = match session.state {
        State::Working => (elapsed(now - session.since), th.cpu, t.claude_at_work, th.cpu),
        State::Replied => ((t.ago)((now - session.since) / 1000), th.warning_text, t.claude_new_reply, th.warning_text),
        State::Idle => ((t.ago)((now - session.since) / 1000), th.ink3, "", th.ink3),
    };
    match session.state {
        State::Replied => {
            let fresh = now - session.since < BLINK && (now / 1000) % 2 == 0;
            c.pill(row.inset(0.0, 3.0), th.warning.alpha(if fresh { 0.30 } else { 0.13 }), Some(12.0));
            c.dot(cx, cy, 6.0, th.warning, true);
        }
        State::Working => spinner(c, cx, cy, 7.0, moment),
        State::Idle => c.dot(cx, cy, 4.5, th.ink3.alpha(0.7), false),
    }
    let (x, right) = (row.x + 36.0, row.max_x() - 12.0);
    let tw = c.text(&time, right, row.y + 22.0, s(15.0).semibold().color(time_ink).align(Align::Right));
    let (title, work) = match session.state {
        State::Idle => (th.ink2, th.ink2),
        State::Working => (th.ink, th.cpu),
        State::Replied => (th.ink, th.ink),
    };
    c.text_max_by(&session.name, x, row.y + 22.0, s(18.0).semibold(), right - tw - 10.0 - x, &waving(title, work, moment));
    let gw = if tag.is_empty() { 0.0 } else { c.text(tag, right, row.y + 41.0, s(13.0).semibold().color(tag_ink).right()) + 10.0 };
    let place = format!("{} · {}", session.folder(), (t.source)(&session.source));
    c.text_max(&place, x, row.y + 41.0, s(13.0).color(th.ink3), right - gw - x);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::Source;

    fn session(n: usize) -> Session {
        Session {
            id: n.to_string(),
            pid: 1,
            name: format!("s{n}"),
            cwd: "/x".into(),
            source: Source::Terminal,
            state: State::Idle,
            since: 0,
        }
    }

    #[test]
    fn lists_show_as_many_as_fit() {
        let r = Rect::new(0.0, 0.0, 367.0, 177.0);
        let few: Vec<Session> = (0..2).map(session).collect();
        assert_eq!(rows(&few, r).len(), 2);
        let many: Vec<Session> = (0..9).map(session).collect();
        assert_eq!(rows(&many, r).len(), 2);
        assert_eq!(rows(&many, Rect::new(0.0, 0.0, 367.0, 368.0)).len(), 6);
        // Wide cards have two columns.
        let wide = rows(&many, Rect::new(0.0, 0.0, 747.0, 177.0));
        assert_eq!(wide.len(), 4);
        assert!(wide[1].1.x > wide[0].1.x);
    }

    #[test]
    fn a_click_finds_its_row() {
        let r = Rect::new(0.0, 0.0, 367.0, 272.0);
        let all: Vec<Session> = (0..3).map(session).collect();
        let second = rows(&all, r)[1].1;
        assert_eq!(hit(&all, r, second.mid_x(), second.mid_y()).map(|s| s.id.as_str()), Some("1"));
        assert!(hit(&all, r, 5.0, 5.0).is_none());
    }

    #[test]
    fn a_wave_runs_through_working_words() {
        // At its crest where it starts, half way to the next a quarter wave on.
        assert!((wave(0.0, 0) - 1.0).abs() < 1e-6);
        assert!((wave(WAVE_LENGTH / 4.0, 0) - 0.5).abs() < 1e-6);
        assert!(wave(WAVE_LENGTH / 2.0, 0) < 1e-6);
        // A moment on, the crest has moved right.
        assert!((wave(WAVE_LENGTH / 4.0, WAVE_PERIOD / 4) - 1.0).abs() < 1e-6);
        assert!((wave(0.0, WAVE_PERIOD) - 1.0).abs() < 1e-6);
        let (ink, work) = (Rgba::hex(0x000000), Rgba::hex(0xFFFFFF));
        assert_eq!(mix(ink, work, 0.0), ink);
        assert_eq!(mix(ink, work, 1.0), work);
        assert!((mix(ink, work, 0.5).r - 0.5).abs() < 1e-6);
    }

    #[test]
    fn times_read_as_a_clock() {
        assert_eq!(elapsed(65_000), "1:05");
        assert_eq!(elapsed(3_725_000), "1:02:05");
        assert_eq!(elapsed(-5), "0:00");
    }
}
