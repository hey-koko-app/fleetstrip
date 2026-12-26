//! The media widget: pictures taking turns, each fading into the next, and
//! videos playing, filling the card or whole inside it.

use super::{Data, ONE_ROW, fit, s, two_lines};
use crate::i18n::Strings;
use crate::layout::Widget;
use crate::media::{Problem, Want};
use crate::render::{Canvas, Rect, Weight};
use std::time::Instant;

/// The card's corners, as `Canvas::card` rounds them.
const RADIUS: f32 = 22.0;

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, w: &Widget, r: Rect) {
    let th = c.theme();
    c.plain_card(r);
    let Some(want) = Want::of(w, r, d.media_scale) else { return };
    let showing = d.media.get(&want);
    if let Some(frame) = showing.and_then(|s| s.frame.clone()) {
        let fading = showing.and_then(|s| Some((s.previous.clone()?, s.fading(Instant::now())?)));
        if let Some((before, f)) = fading {
            c.picture(r, RADIUS, &before, want.fit, 1.0);
            c.picture(r, RADIUS, &frame, want.fit, f);
        } else {
            c.picture(r, RADIUS, &frame, want.fit, 1.0);
        }
        // The card's edge over the picture, as round every other card's.
        c.outline(r, RADIUS, th.border, 1.5);
        return;
    }
    let hint = if crate::floating::supported() { t.media_choose_hint } else { t.media_path_hint };
    let (said, hint) = match showing.and_then(|s| s.problem) {
        None if want.path.is_empty() => (t.media_not_chosen, hint),
        None => (t.media_loading, ""),
        Some(Problem::NotChosen) => (t.media_not_chosen, hint),
        Some(Problem::NotFound) => (t.media_not_found, ""),
        Some(Problem::Nothing) => (t.media_nothing, ""),
        Some(Problem::Unsupported) => (t.media_unsupported, t.media_unsupported_hint),
        Some(Problem::Unreadable) => (t.media_unreadable, ""),
    };
    let (l, right) = (r.x + 20.0, r.max_x() - 20.0);
    if r.h < ONE_ROW {
        let size = fit(c, said, &[16.0, 15.0, 14.0], Weight::Medium, right - l);
        c.text_max(said, l, r.mid_y() + 6.0, s(size).color(th.ink3), right - l);
        return;
    }
    // A picture frame's mark, then what is wrong, on two lines if one is too narrow.
    let (cx, cy) = (r.mid_x(), r.mid_y() - 22.0);
    let frame = Rect::new(cx - 18.0, cy - 13.0, 36.0, 26.0);
    c.outline(frame, 4.0, th.ink3, 2.0);
    c.polygon(&[(frame.x + 6.0, frame.max_y() - 5.0), (frame.x + 15.0, frame.y + 11.0), (frame.x + 22.0, frame.max_y() - 5.0)], th.ink3);
    c.dot(frame.max_x() - 9.0, frame.y + 8.0, 3.0, th.ink3, false);
    let mut y = cy + 40.0;
    for line in two_lines(c, said, 16.0, right - l) {
        c.text_max(line, r.mid_x(), y, s(16.0).color(th.ink2).center(), right - l);
        y += 21.0;
    }
    for line in if hint.is_empty() { Vec::new() } else { two_lines(c, hint, 13.0, right - l) } {
        c.text_max(line, r.mid_x(), y + 2.0, s(13.0).color(th.ink3).center(), right - l);
        y += 17.0;
    }
}
