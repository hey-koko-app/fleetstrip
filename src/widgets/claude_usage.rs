//! The Claude and Codex usage widgets: how much of the plan's limits is used,
//! as Claude Code's /usage and Codex show it. Each limit is a bar that fills
//! as it is used; a thin mark across the bar shows how much of its window has
//! gone by, so a bar that runs past its mark is using the limit faster than it
//! renews. Near a limit its bar turns amber, then red, and the card's border
//! with it.

use super::{Data, NARROW, ONE_ROW, fit, pct, s, two_lines};
use crate::claude_usage::{Level, Limit, Problem, Reading, Usage, Window};
use crate::i18n::Strings;
use crate::render::{Align, Canvas, Rect, Weight};
use crate::theme::Rgba;
use crate::timefmt::LocalTime;

/// A row of the list, at its smallest.
const ROW: f32 = 56.0;
/// Older than this, the card says how old.
const OLD: i64 = 5 * 60;
const STALE: i64 = 3600;

/// Whose usage a card shows, and how it says so.
struct Look<'a> {
    title: &'a str,
    /// The colour of its bars and of its mark.
    color: Rgba,
    /// Why there is nothing to show: no program, signed out, or no plan with limits.
    missing: &'a str,
    signed_out: &'a str,
    no_plan: &'a str,
}

fn claude<'a>(c: &Canvas, t: &'a Strings) -> Look<'a> {
    Look {
        title: t.claude_usage,
        color: c.theme().claude,
        missing: t.usage_no_claude,
        signed_out: t.usage_signed_out,
        no_plan: t.usage_no_plan,
    }
}

fn codex<'a>(c: &Canvas, t: &'a Strings) -> Look<'a> {
    Look {
        title: t.codex_usage,
        color: c.theme().codex,
        missing: t.usage_no_codex,
        signed_out: t.usage_codex_signed_out,
        no_plan: t.usage_codex_no_plan,
    }
}

fn level(reading: &Reading, now: i64) -> Level {
    reading.usage.as_ref().map_or(Level::Normal, |u| u.worst(now))
}

fn level_key(reading: &Reading, now: i64, key: &mut String) {
    key.push(match level(reading, now) {
        Level::Critical => 'c',
        Level::Warning => 'w',
        Level::Normal => '.',
    });
}

pub fn chrome(d: &Data, key: &mut String) {
    level_key(d.usage, d.now.unix, key);
}

pub fn codex_chrome(d: &Data, key: &mut String) {
    level_key(d.codex_usage, d.now.unix, key);
}

fn name(t: &Strings, w: &Window) -> String {
    match w {
        Window::Session => t.usage_session.into(),
        Window::Week => t.usage_week.into(),
        Window::WeekOf(model) => (t.usage_week_of)(model),
        Window::Span(minutes) => (t.usage_span)(*minutes),
    }
}

/// When the window starts again: the time of day, and the weekday if not
/// today; the date if not within the week.
fn resets(t: &Strings, l: &Limit, now: i64) -> String {
    let Some(at) = l.resets_at else { return String::new() };
    if l.reset(now) {
        return t.usage_renewed.into();
    }
    let (when, today) = (LocalTime::at(at), LocalTime::at(now));
    let time = if l.window == Window::Session || (when.month, when.day) == (today.month, today.day) {
        when.clock()
    } else if at - now < 6 * 86_400 {
        format!("{} {}", (t.weekday_short)(when.weekday), when.clock())
    } else {
        (t.date)(&when)
    };
    (t.usage_resets)(&time)
}

/// The colour of a limit's bar, and of its number.
fn colors(c: &Canvas, look: &Look, u: &Usage, used: f64) -> (Rgba, Rgba) {
    let th = c.theme();
    match u.level(used) {
        Level::Normal => (look.color, th.ink),
        Level::Warning => (th.warning, th.warning_text),
        Level::Critical => (th.critical, th.critical_text),
    }
}

/// A limit's bar, with the mark for how much of its window has gone by.
fn bar(c: &mut Canvas, r: Rect, l: &Limit, now: i64, color: Rgba) {
    c.meter(r, Some(l.used(now)), color);
    if let Some(f) = l.elapsed(now) {
        let x = (r.x + r.w * f as f32 - 1.0).clamp(r.x, r.max_x() - 2.0);
        c.fill_rect(Rect::new(x, r.y - 4.0, 2.0, r.h + 8.0), c.theme().ink.alpha(0.75));
    }
}

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    let look = claude(c, t);
    draw_reading(c, t, &look, d.usage, d.now.unix, r);
}

pub fn draw_codex(c: &mut Canvas, t: &Strings, d: &Data, r: Rect) {
    let look = codex(c, t);
    draw_reading(c, t, &look, d.codex_usage, d.now.unix, r);
}

fn draw_reading(c: &mut Canvas, t: &Strings, look: &Look, reading: &Reading, now: i64, r: Rect) {
    let th = c.theme();
    let (border, width) = match level(reading, now) {
        Level::Critical => (th.critical.alpha(0.8), 2.5),
        Level::Warning => (th.warning.alpha(0.8), 2.5),
        Level::Normal => (th.border, 1.5),
    };
    c.card(r, border, width);
    // Signed out, or without a plan, what was read before is not the user's usage now.
    let gone = matches!(reading.problem, Some(Problem::SignedOut | Problem::NoPlan));
    let Some(u) = reading.usage.as_ref().filter(|_| !gone) else {
        nothing_yet(c, t, look, reading.problem, r);
        return;
    };
    if r.h < ONE_ROW {
        let (l, right) = (r.x + 18.0, r.max_x() - 18.0);
        if r.w < NARROW {
            // The 5-hour window and the week, one above the other, without their resets.
            for (i, limit) in u.limits.iter().take(2).enumerate() {
                line(c, t, look, u, limit, now, l, right - l, r.y + 27.0 + 34.0 * i as f32);
            }
        } else {
            let w = (right - l - 24.0) / 2.0;
            for (i, limit) in u.limits.iter().take(2).enumerate() {
                cell(c, t, look, u, limit, now, l + (w + 24.0) * i as f32, w, r.y);
            }
        }
    } else if r.w < NARROW {
        tile(c, t, look, u, now, r);
    } else {
        list(c, t, look, u, reading.problem, now, r);
    }
}

/// A limit's name, with the agent's dot before the first limit's so the card
/// says whose limits these are. Returns where the name starts.
#[allow(clippy::too_many_arguments)]
fn label(c: &mut Canvas, t: &Strings, look: &Look, first: bool, limit: &Limit, x: f32, y: f32, size: f32, max: f32) -> f32 {
    let th = c.theme();
    let lx = if first {
        c.dot(x + 4.0, y - size * 0.36, 4.0, look.color, false);
        x + 14.0
    } else {
        x
    };
    c.text_max(&name(t, &limit.window), lx, y, s(size).color(th.ink2), max - (lx - x));
    lx
}

/// One limit in half a card one row high: its name and number, its bar, and when it resets.
#[allow(clippy::too_many_arguments)]
fn cell(c: &mut Canvas, t: &Strings, look: &Look, u: &Usage, limit: &Limit, now: i64, x: f32, w: f32, top: f32) {
    let th = c.theme();
    let used = limit.used(now);
    let (fill, ink) = colors(c, look, u, used);
    let vw = c.value(&pct(used), "%", x + w, top + 31.0, 24.0, 15.0, ink, Align::Right);
    label(c, t, look, std::ptr::eq(limit, &u.limits[0]), limit, x, top + 30.0, 17.0, w - vw - 8.0);
    bar(c, Rect::new(x, top + 41.0, w, 8.0), limit, now, fill);
    c.text_max(&resets(t, limit, now), x, top + 70.0, s(15.0).color(th.ink3), w);
}

/// One limit on a line, its bar under it: for a small card.
#[allow(clippy::too_many_arguments)]
fn line(c: &mut Canvas, t: &Strings, look: &Look, u: &Usage, limit: &Limit, now: i64, x: f32, w: f32, y: f32) {
    let used = limit.used(now);
    let (fill, ink) = colors(c, look, u, used);
    let vw = c.value(&pct(used), "%", x + w, y, 20.0, 13.0, ink, Align::Right);
    label(c, t, look, std::ptr::eq(limit, &u.limits[0]), limit, x, y - 1.0, 15.0, w - vw - 8.0);
    bar(c, Rect::new(x, y + 6.0, w, 6.0), limit, now, fill);
}

/// A square card: the first window big, the next under it.
fn tile(c: &mut Canvas, t: &Strings, look: &Look, u: &Usage, now: i64, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    let w = right - l;
    c.dot(l + 6.0, r.y + 30.0, 6.0, look.color, false);
    let size = fit(c, look.title, &[20.0, 18.0, 16.0], Weight::Semibold, w - 20.0);
    c.text_max(look.title, l + 20.0, r.y + 37.0, s(size).semibold().color(th.ink2), w - 20.0);
    let session = &u.limits[0];
    let used = session.used(now);
    let (fill, ink) = colors(c, look, u, used);
    let nw = c.value_fit(&pct(used), "%", l - 2.0, r.y + 96.0, &[(52.0, 24.0), (44.0, 20.0)], w, ink, Align::Left);
    bar(c, Rect::new(l, r.y + 110.0, w, 10.0), session, now, fill);
    // Which window the number is of: with when it resets, or beside the number.
    let (window, reset) = (name(t, &session.window), resets(t, session, now));
    let mut when = format!("{window} · {reset}");
    let mut size = fit(c, &when, &[15.0, 14.0, 13.0], Weight::Medium, w);
    if c.text_width(&when, size, Weight::Medium) > w {
        if c.text_width(&window, 15.0, Weight::Medium) <= w - nw - 8.0 {
            c.text(&window, right, r.y + 94.0, s(15.0).color(th.ink2).right());
        }
        (when, size) = (reset, 15.0);
    }
    let age = now - u.fetched / 1000;
    let (when, when_ink) = if age >= STALE { ((t.ago)(age), th.warning_text) } else { (when, th.ink3) };
    c.text_max(&when, l, r.y + 141.0, s(size).color(when_ink), w);
    if let Some(week) = u.limits.get(1) {
        let used = week.used(now);
        let ink = if u.level(used) == Level::Normal { th.ink2 } else { colors(c, look, u, used).1 };
        c.text_max(&format!("{} {}%", name(t, &week.window), pct(used)), l, r.y + 165.0, s(16.0).semibold().color(ink), w);
    }
}

/// A wide card: a row per limit, as many as fit.
#[allow(clippy::too_many_arguments)]
fn list(c: &mut Canvas, t: &Strings, look: &Look, u: &Usage, problem: Option<Problem>, now: i64, r: Rect) {
    let th = c.theme();
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    c.dot(l + 5.0, r.y + 26.0, 5.0, look.color, false);
    let tw = c.text(look.title, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2));
    let age = now - u.fetched / 1000;
    if age >= OLD || problem.is_some() {
        let ink = if age >= STALE { th.warning_text } else { th.ink3 };
        c.text_max(&(t.ago)(age), right, r.y + 32.0, s(15.0).color(ink).right(), right - l - tw - 30.0);
    }
    let (top, bottom) = (r.y + 48.0, r.max_y() - 12.0);
    let fit = (((bottom - top) / ROW).floor() as usize).max(1);
    let shown = &u.limits[..u.limits.len().min(fit)];
    let pitch = ((bottom - top) / shown.len() as f32).min(84.0);
    let big = pitch >= 76.0;
    let (label, number, unit, thick) = if big { (21.0, 32.0, 19.0, 12.0) } else { (19.0, 26.0, 16.0, 10.0) };
    for (i, limit) in shown.iter().enumerate() {
        let base = top + pitch * i as f32 + if big { 32.0 } else { 26.0 };
        let used = limit.used(now);
        let (fill, ink) = colors(c, look, u, used);
        let vw = c.value(&pct(used), "%", right, base + 2.0, number, unit, ink, Align::Right);
        let room = right - vw - 12.0;
        let nw = c.text_max(&name(t, &limit.window), l, base, s(label).semibold(), room - l);
        c.text_max(&resets(t, limit, now), l + nw + 10.0, base, s(15.0).color(th.ink3), room - l - nw - 10.0);
        bar(c, Rect::new(l, base + 11.0, right - l, thick), limit, now, fill);
    }
    // What the mark on the bars means, where there is room.
    let used_to = top + pitch * shown.len() as f32;
    if bottom - used_to >= 36.0 {
        let y = r.max_y() - 22.0;
        c.fill_rect(Rect::new(l, y - 14.0, 2.0, 18.0), th.ink.alpha(0.75));
        c.text_max(t.usage_mark, l + 12.0, y, s(14.0).color(th.ink3), right - l - 12.0);
    }
}

/// No usage to show: why, under the card's name.
fn nothing_yet(c: &mut Canvas, t: &Strings, look: &Look, problem: Option<Problem>, r: Rect) {
    let th = c.theme();
    let why = match problem {
        None => t.usage_waiting,
        Some(Problem::NotFound) => look.missing,
        Some(Problem::SignedOut) => look.signed_out,
        Some(Problem::NoPlan) => look.no_plan,
        Some(Problem::Failed) => t.usage_failed,
    };
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    c.dot(l + 5.0, r.y + 26.0, 5.0, look.color, false);
    c.text_max(look.title, l + 16.0, r.y + 32.0, s(19.0).semibold().color(th.ink2), right - l - 16.0);
    if r.h < ONE_ROW {
        let size = fit(c, why, &[16.0, 15.0, 14.0], Weight::Medium, right - l);
        c.text_max(why, l, r.y + 64.0, s(size).color(th.ink3), right - l);
        return;
    }
    // On two lines if one is too narrow.
    let size = 16.0;
    let lines = two_lines(c, why, size, right - l);
    let y = r.mid_y() + 12.0 - 11.0 * (lines.len() as f32 - 1.0);
    for (i, line) in lines.into_iter().enumerate() {
        c.text_max(line, r.mid_x(), y + 22.0 * i as f32, s(size).color(th.ink3).center(), right - l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resets_say_the_day_when_not_today() {
        let t = crate::i18n::Lang::En.strings();
        let now = 1_797_644_925;
        let session = Limit { window: Window::Session, percent: 10.0, resets_at: Some(now + 3600) };
        assert!(resets(t, &session, now).starts_with("resets "));
        assert_eq!(resets(t, &session, now).len(), "resets 00:00".len());
        let week = Limit { window: Window::Week, percent: 10.0, resets_at: Some(now + 3 * 86_400) };
        let day = (t.weekday_short)(LocalTime::at(now + 3 * 86_400).weekday);
        assert!(resets(t, &week, now).contains(day));
        assert_eq!(resets(t, &week, now + 4 * 86_400), "renewed");
        // Further than a week: the date.
        let month = Limit { window: Window::Span(43_200), percent: 0.0, resets_at: Some(now + 20 * 86_400) };
        assert_eq!(resets(t, &month, now), format!("resets {}", (t.date)(&LocalTime::at(now + 20 * 86_400))));
    }
}
