//! The sky over a place, now: a round chart of the whole sky above the
//! horizon, the zenith in the middle, north at the top and east on the left as
//! when looking up. It shows the stars, the constellations' figures, the Milky
//! Way, the moon in its phase, the bright planets and, by day, the sun, in a
//! sky as light or dark as it is there. Larger cards add the moon's phase, the
//! next full and new moons, when it gets dark and which planets are up.

use super::{Data, NARROW, TWO_ROWS, fit, s};
use crate::feeds::weather::{Forecast, Report};
use crate::i18n::Strings;
use crate::layout::{Fit, Kind};
use crate::render::{Align, Canvas, Rect, Style, Weight};
use crate::sky::{self, CONSTELLATIONS, LINES, Local, NAMED, Planet, STARS, Sky};
use crate::theme::Rgba;
use crate::timefmt::civil_from_days;
use std::f64::consts::FRAC_PI_2;
use tiny_skia::Pixmap;

pub fn draw(c: &mut Canvas, t: &Strings, d: &Data, city: &str, r: Rect) {
    c.plain_card(r);
    let city = city.trim();
    match d.weather.get(city) {
        Some(Report::Ready(f)) => card(c, t, d, f, r),
        Some(Report::Failed) => message(c, t, city, t.place_unavailable, r),
        Some(Report::NotFound) if city.is_empty() => message(c, t, city, t.set_sky_city, r),
        Some(Report::NotFound) => message(c, t, city, &(t.city_not_found)(city), r),
        _ => message(c, t, city, t.finding_place, r),
    }
}

/// The card's title and a word about why there is no sky to show.
fn message(c: &mut Canvas, t: &Strings, city: &str, words: &str, r: Rect) {
    let th = c.theme();
    let title = if city.is_empty() { (t.widget_name)(Kind::Sky) } else { city };
    c.text_max(title, r.x + 20.0, r.y + 34.0, s(20.0).semibold().color(th.ink2), r.w - 40.0);
    c.text_max(words, r.mid_x(), r.mid_y() + 16.0, s(17.0).color(th.ink3).center(), r.w - 32.0);
}

/// The round chart: its middle and radius on the canvas.
#[derive(Clone, Copy)]
struct Dome {
    cx: f32,
    cy: f32,
    r: f32,
}

impl Dome {
    /// Where a direction falls: the zenith in the middle and the horizon on
    /// the rim, evenly by angle in between (an all-sky camera's projection).
    fn point(&self, at: Local) -> (f32, f32) {
        let z = at.up.clamp(-1.0, 1.0).acos();
        let flat = (at.east * at.east + at.north * at.north).sqrt();
        let k = if flat > 1e-9 { self.r as f64 * z / FRAC_PI_2 / flat } else { 0.0 };
        (self.cx - (k * at.east) as f32, self.cy - (k * at.north) as f32)
    }

    /// The direction at (x, y), for a point inside the rim or a little beyond.
    fn direction(&self, x: f32, y: f32) -> Local {
        let (dx, dy) = ((self.cx - x) as f64, (self.cy - y) as f64);
        let rho = (dx * dx + dy * dy).sqrt();
        let z = rho / self.r as f64 * FRAC_PI_2;
        let k = if rho > 1e-9 { z.sin() / rho } else { 0.0 };
        Local { east: dx * k, north: dy * k, up: z.cos() }
    }

    fn rect(&self) -> Rect {
        Rect::new(self.cx - self.r, self.cy - self.r, 2.0 * self.r, 2.0 * self.r)
    }

    /// The part of the line from `a` to `b` inside the rim, if any.
    fn clip(&self, a: (f32, f32), b: (f32, f32)) -> Option<(f32, f32, f32, f32)> {
        let inside = |p: (f32, f32)| (p.0 - self.cx).powi(2) + (p.1 - self.cy).powi(2) <= self.r * self.r;
        let (ia, ib) = (inside(a), inside(b));
        if ia && ib {
            return Some((a.0, a.1, b.0, b.1));
        }
        // Where the line a + t (b - a) meets the rim.
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let (fx, fy) = (a.0 - self.cx, a.1 - self.cy);
        let (qa, qb, qc) = (dx * dx + dy * dy, 2.0 * (fx * dx + fy * dy), fx * fx + fy * fy - self.r * self.r);
        let disc = qb * qb - 4.0 * qa * qc;
        if qa <= 0.0 || disc < 0.0 {
            return None;
        }
        let (t0, t1) = ((-qb - disc.sqrt()) / (2.0 * qa), (-qb + disc.sqrt()) / (2.0 * qa));
        let (from, to) = (t0.max(0.0), t1.min(1.0));
        (from < to).then(|| (a.0 + dx * from, a.1 + dy * from, a.0 + dx * to, a.1 + dy * to))
    }
}

fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    let k = k.clamp(0.0, 1.0);
    Rgba { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k, a: a.a + (b.a - a.a) * k }
}

/// Along `keys` of (where, value), the value at `at`, straight between them.
fn along<T: Copy>(keys: &[(f64, T)], at: f64, between: impl Fn(T, T, f32) -> T) -> T {
    let last = keys.len() - 1;
    if at <= keys[0].0 {
        return keys[0].1;
    }
    for w in keys.windows(2) {
        if at <= w[1].0 {
            return between(w[0].1, w[1].1, ((at - w[0].0) / (w[1].0 - w[0].0)) as f32);
        }
    }
    keys[last].1
}

/// How the sky looks for the sun's altitude: at the zenith, at the horizon,
/// and how dark it is, from 0 by day to 1 at night.
struct Light {
    zenith: Rgba,
    horizon: Rgba,
    night: f32,
    /// The faintest magnitude seen.
    faintest: f64,
}

fn light(sun: f64) -> Light {
    let zenith = [(-18.0, 0x070B1A), (-12.0, 0x0C1631), (-6.0, 0x1A2D58), (0.0, 0x2F5A99), (8.0, 0x3D7BCB)];
    let horizon = [(-18.0, 0x101830), (-12.0, 0x1B2747), (-6.0, 0x3A4C77), (0.0, 0x8AA6CF), (8.0, 0xA9CBEB)];
    let colour = |keys: &[(f64, u32)]| {
        let keys: Vec<(f64, Rgba)> = keys.iter().map(|&(a, c)| (a, Rgba::hex(c))).collect();
        along(&keys, sun, mix)
    };
    Light {
        zenith: colour(&zenith),
        horizon: colour(&horizon),
        night: along(&[(-18.0, 1.0f32), (-6.0, 0.35), (0.0, 0.0)], sun, |a, b, k| a + (b - a) * k),
        faintest: along(&[(-18.0, 5.5), (-12.0, 4.2), (-6.0, 1.8), (0.0, -1.0)], sun, |a: f64, b, k| a + (b - a) * k as f64),
    }
}

/// How bright the Milky Way is toward galactic longitude `l` and latitude `b`
/// (degrees), from 0 to about 1: a band along the galaxy's plane, wider and
/// brighter toward its centre in Sagittarius, split by the dark Great Rift
/// from Cygnus to Scorpius.
fn milky_way(l: f64, b: f64) -> f64 {
    let toward_centre = ((l.to_radians() / 2.0).cos()).powi(2);
    let width = 5.0 + 7.0 * toward_centre;
    let band = (-(b / width).powi(2)).exp() * (0.45 + 0.55 * toward_centre);
    let l180 = if l > 180.0 { l - 360.0 } else { l };
    let bulge = 0.5 * (-(l180 / 22.0).powi(2) - (b / 11.0).powi(2)).exp();
    let rift = if (0.0..80.0).contains(&l) { 0.55 * (-((b - 1.5) / 2.5).powi(2)).exp() * (l / 80.0 * std::f64::consts::PI).sin() } else { 0.0 };
    ((band + bulge) * (1.0 - rift)).max(0.0)
}

/// The sky's own light as a small picture of the dome, drawn larger: its
/// colour from zenith to horizon, the glow where the sun has set or will
/// rise, and the Milky Way.
fn sky_picture(sky: &Sky, sun: Local, light: &Light) -> Option<Pixmap> {
    const N: u32 = 96;
    let mut pm = Pixmap::new(N, N)?;
    let dome = Dome { cx: N as f32 / 2.0, cy: N as f32 / 2.0, r: N as f32 / 2.0 };
    let glow = Rgba::hex(0xF2A15F);
    let sun_alt = sun.altitude();
    // Strongest with the sun at the horizon, gone with it high or deep down.
    let twilight = along(&[(-14.0, 0.0f32), (-4.0, 0.55), (2.0, 0.45), (12.0, 0.0)], sun_alt, |a, b, k| a + (b - a) * k);
    let milky = Rgba::hex(0xC9D4F2);
    let data = pm.data_mut();
    for y in 0..N {
        for x in 0..N {
            let at = dome.direction(x as f32 + 0.5, y as f32 + 0.5);
            let up = at.up.max(0.0) as f32;
            // The horizon's colour reaches up a third of the sky.
            let mut c = mix(light.horizon, light.zenith, (up / 0.6).powf(0.8));
            if twilight > 0.0 {
                let toward_sun = (at.east * sun.east + at.north * sun.north + at.up * sun.up).clamp(-1.0, 1.0).acos().to_degrees();
                let k = twilight * (-(toward_sun / 55.0).powi(2)).exp() as f32 * (1.0 - up).powi(3);
                c = mix(c, glow, k);
            }
            if light.night > 0.0 {
                let (l, b) = sky.galactic(at);
                let k = milky_way(l, b) as f32 * light.night.powi(2) * 0.22 * (0.4 + 0.6 * up.sqrt());
                c = mix(c, milky, k);
            }
            let i = ((y * N + x) * 4) as usize;
            data[i..i + 4].copy_from_slice(&[(c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8, 255]);
        }
    }
    Some(pm)
}

/// A star's colour from its colour index B-V: blue-white to orange.
fn star_colour(bv: f32) -> Rgba {
    let keys: Vec<(f64, Rgba)> = [(-0.3, 0x9BB2FF), (0.0, 0xC9D7FF), (0.3, 0xF2F4FF), (0.6, 0xFFF1DF), (0.9, 0xFFE1BD), (1.3, 0xFFCB92), (1.8, 0xFFB36B)]
        .iter()
        .map(|&(at, c)| (at, Rgba::hex(c)))
        .collect();
    along(&keys, bv as f64, mix)
}

fn planet_colour(p: Planet) -> Rgba {
    Rgba::hex(match p {
        Planet::Mercury => 0xD8CFC4,
        Planet::Venus => 0xFFF7DC,
        Planet::Mars => 0xFF9068,
        Planet::Jupiter => 0xF6E2BE,
        Planet::Saturn => 0xEBD69E,
    })
}

/// Names written on the chart, kept apart, each on a halo of the sky behind
/// it so that the figures' lines and the stars do not run through its letters.
struct Labels<'a> {
    /// Where each name went, and the places kept free of names.
    taken: Vec<Rect>,
    dome: Dome,
    /// The sky's own light, for the colour behind a name.
    sky: Option<&'a Pixmap>,
}

impl Labels<'_> {
    /// The halo's width around each letter.
    const HALO: f32 = 1.6;

    /// The sky's colour at (x, y), a little darker, for a halo there.
    fn behind(&self, x: f32, y: f32) -> Rgba {
        let night = Rgba::hex(0x070B1A);
        let Some(pm) = self.sky else { return night };
        let n = pm.width() as f32;
        let at = |v: f32, from: f32| ((v - from) / (2.0 * self.dome.r) * n).clamp(0.0, n - 1.0) as u32;
        let Some(p) = pm.pixel(at(x, self.dome.cx - self.dome.r), at(y, self.dome.cy - self.dome.r)) else { return night };
        let colour = Rgba { r: p.red() as f32 / 255.0, g: p.green() as f32 / 255.0, b: p.blue() as f32 / 255.0, a: 1.0 };
        mix(colour, Rgba::hex(0x000000), 0.25).alpha(0.6)
    }

    /// Writes `text` at (x, y) unless it would cover a name or a kept place; whether it did.
    fn put(&mut self, c: &mut Canvas, text: &str, x: f32, y: f32, st: Style) -> bool {
        let dome = self.dome;
        let w = c.text_width(text, st.size, st.weight);
        let left = match st.align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let r = Rect::new(left - 2.0, y - st.size * 0.82, w + 4.0, st.size * 1.04);
        let corners = [(r.x, r.y), (r.max_x(), r.y), (r.x, r.max_y()), (r.max_x(), r.max_y())];
        let inside = corners.iter().all(|&(px, py)| (px - dome.cx).powi(2) + (py - dome.cy).powi(2) < (dome.r - 3.0).powi(2));
        let free = self.taken.iter().all(|o| r.max_x() < o.x || o.max_x() < r.x || r.max_y() < o.y || o.max_y() < r.y);
        if inside && free {
            let halo = self.behind(r.mid_x(), r.mid_y());
            c.text_halo(text, x, y, st, halo, Self::HALO);
            self.taken.push(r);
        }
        inside && free
    }

    /// Writes a mark's name beside it, `gap` from its middle: on its right, else its left, above or below.
    fn beside(&mut self, c: &mut Canvas, text: &str, x: f32, y: f32, gap: f32, st: Style) -> bool {
        let size = st.size;
        let places = [
            (x + gap, y + size * 0.36, Align::Left),
            (x - gap, y + size * 0.36, Align::Right),
            (x, y - gap - 1.0, Align::Center),
            (x, y + gap + size * 0.75, Align::Center),
        ];
        places.into_iter().any(|(px, py, align)| self.put(c, text, px, py, st.align(align)))
    }

    /// Keeps a mark's place free of names.
    fn keep(&mut self, x: f32, y: f32, radius: f32) {
        self.taken.push(Rect::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius));
    }
}

/// The moon as it looks: lit on the side facing the sun (`toward`, a unit
/// direction on the canvas), `lit` of its face from 0 to 1, the rest in `shadow`.
fn moon_face(c: &mut Canvas, x: f32, y: f32, radius: f32, lit: f32, toward: (f32, f32), shadow: Rgba) {
    c.dot(x, y, radius, shadow, false);
    let (cos, sin) = toward;
    let at = |px: f32, py: f32| (x + px * cos - py * sin, y + px * sin + py * cos);
    let steps = 24;
    let mut points = Vec::with_capacity(2 * steps + 2);
    // The lit edge, then the line between day and night back along a half ellipse.
    for i in 0..=steps {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
        points.push(at(radius * a.cos(), radius * a.sin()));
    }
    for i in 0..=steps {
        let a = std::f32::consts::FRAC_PI_2 - std::f32::consts::PI * i as f32 / steps as f32;
        points.push(at(radius * (1.0 - 2.0 * lit) * a.cos(), radius * a.sin()));
    }
    c.polygon(&points, Rgba::hex(0xF6F1E4));
}

/// The moon's phase as an icon, lit on the right while waxing and on the left while waning.
fn icon(c: &mut Canvas, x: f32, y: f32, radius: f32, moon: &sky::Moon) {
    let th = c.theme();
    let side = if moon.elongation < 180.0 { (1.0, 0.0) } else { (-1.0, 0.0) };
    moon_face(c, x, y, radius, moon.lit as f32, side, th.ink3.alpha(0.75));
    c.circle(x, y, radius, 1.0, th.border);
}

/// The canvas direction from the moon toward the sun, along the sky.
fn toward_sun(dome: &Dome, moon: Local, sun: Local) -> (f32, f32) {
    let along = sun.east * moon.east + sun.north * moon.north + sun.up * moon.up;
    let (e, n, u) = (sun.east - along * moon.east, sun.north - along * moon.north, sun.up - along * moon.up);
    let len = (e * e + n * n + u * u).sqrt();
    if len < 1e-9 {
        return (1.0, 0.0);
    }
    let step = 0.02 / len;
    let ahead = Local { east: moon.east + e * step, north: moon.north + n * step, up: moon.up + u * step };
    let (a, b) = (dome.point(moon), dome.point(ahead));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let d = (dx * dx + dy * dy).sqrt();
    if d < 1e-6 { (1.0, 0.0) } else { (dx / d, dy / d) }
}

/// The size of names on the chart.
const NAME: f32 = 12.5;

/// Draws the chart of the sky into `dome`; `names` writes the planets',
/// bright stars' and constellations' names on it.
fn chart(c: &mut Canvas, t: &Strings, sky: &Sky, dome: Dome, names: bool) {
    let sun = sky.sun().at;
    let light = light(sun.altitude());
    let picture = sky_picture(sky, sun, &light);
    if let Some(picture) = &picture {
        c.picture(dome.rect(), dome.r, picture, Fit::Stretch, 1.0);
    }
    // The horizon's ring, setting the sky apart from a card of the same dark.
    c.circle(dome.cx, dome.cy, dome.r, 1.0, c.theme().border);
    // The size of marks follows the chart's, within limits.
    let scale = (dome.r / 150.0).clamp(0.6, 1.2);
    let night = light.night;
    let ink = Rgba::hex(0xE4ECFF);
    let mut labels = Labels { taken: Vec::new(), dome, sky: picture.as_ref() };

    // The constellations' figures, faint, under the stars.
    let mut lines = Vec::new();
    for line in LINES.iter() {
        let points: Vec<Local> = line.iter().map(|&(ra, dec)| sky.star(ra as f64 / 100.0, dec as f64 / 100.0)).collect();
        for w in points.windows(2) {
            if w[0].up < 0.0 && w[1].up < 0.0 {
                continue;
            }
            if let Some(l) = dome.clip(dome.point(w[0]), dome.point(w[1])) {
                lines.push(l);
            }
        }
    }
    let small = dome.r < 100.0;
    let line_alpha = (0.10 + 0.20 * night) * if small { 0.75 } else { 1.0 };
    c.lines(&lines, 0.9 * scale.max(0.8), Rgba::hex(0x9DB8EC).alpha(line_alpha));

    // The stars, as bright as the sky lets them be: by day only the brightest, faintly.
    let faintest = if night > 0.0 { light.faintest.min(if small { 4.6 } else { 5.5 }) } else { 1.5 };
    let shown = |mag: f64| ((light.faintest - mag) / 1.5).clamp(0.0, 1.0) as f32;
    // In groups of one colour and brightness, each filled at once.
    let mut groups: Vec<Vec<(f32, f32, f32)>> = vec![Vec::new(); 5 * 4];
    let mut bright = Vec::new();
    for &(ra, dec, mag, bv) in STARS.iter() {
        let mag = mag as f64 / 100.0;
        if mag > faintest {
            break;
        }
        let at = sky.star(ra as f64 / 100.0, dec as f64 / 100.0);
        if at.up <= 0.0 {
            continue;
        }
        let (x, y) = dome.point(at);
        let radius = (1.9 - 0.30 * mag as f32).max(0.5) * scale;
        let strength = if night > 0.0 { shown(mag).max(0.12) } else { 0.22 };
        let colour = ((bv as f32 / 100.0 + 0.2) / 0.4).clamp(0.0, 4.0) as usize;
        let level = ((strength * 4.0).ceil() as usize).clamp(1, 4) - 1;
        groups[colour * 4 + level].push((x, y, radius));
        if mag < 1.6 && night > 0.3 {
            bright.push((x, y, radius, star_colour(bv as f32 / 100.0)));
        }
        if mag < 2.5 && names {
            labels.keep(x, y, radius + 0.5);
        }
    }
    for (x, y, radius, colour) in bright {
        c.shaded_dot(x, y, radius * 3.5, &[(0.0, colour.alpha(0.30 * night)), (1.0, colour.alpha(0.0))]);
    }
    for (i, dots) in groups.iter().enumerate() {
        if !dots.is_empty() {
            let colour = star_colour(-0.1 + 0.4 * (i / 4) as f32);
            c.dots(dots, colour.alpha(0.25 + 0.75 * ((i % 4) as f32 + 1.0) / 4.0));
        }
    }

    // The sun by day, the planets and the moon, whose place is kept free of
    // names before the planets are named; a disc that would cross the rim is
    // drawn just inside it.
    let within = |p: (f32, f32), radius: f32| {
        let (dx, dy) = (p.0 - dome.cx, p.1 - dome.cy);
        let (d, most) = ((dx * dx + dy * dy).sqrt(), dome.r - radius - 1.0);
        if d > most && d > 0.0 { (dome.cx + dx * most / d, dome.cy + dy * most / d) } else { p }
    };
    let moon = sky.moon();
    let moon_radius = (dome.r * 0.065).max(5.0);
    let moon_at = (moon.at.up > -0.005).then(|| within(dome.point(moon.at), moon_radius));
    if let Some((x, y)) = moon_at {
        labels.keep(x, y, moon_radius + 3.0);
    }
    if sun.up > -0.01 {
        let radius = (dome.r * 0.055).max(4.0);
        let (x, y) = within(dome.point(sun), radius);
        c.shaded_dot(x, y, radius * 3.0, &[(0.0, Rgba::hex(0xFFE08A).alpha(0.55)), (1.0, Rgba::hex(0xFFE08A).alpha(0.0))]);
        c.dot(x, y, radius, Rgba::hex(0xFFD45E), false);
        labels.keep(x, y, radius * 1.5);
    }
    for p in Planet::ALL {
        let b = sky.planet(p);
        if b.at.up <= 0.0 || b.magnitude > light.faintest.max(1.0) {
            continue;
        }
        let (x, y) = dome.point(b.at);
        let radius = (2.4 - 0.30 * b.magnitude as f32).clamp(1.6, 3.6) * scale;
        let colour = planet_colour(p);
        c.shaded_dot(x, y, radius * 3.0, &[(0.0, colour.alpha(0.35)), (1.0, colour.alpha(0.0))]);
        c.dot(x, y, radius, colour, false);
        if names {
            labels.beside(c, (t.planet)(p), x, y, radius + 4.0, s(NAME).semibold().color(colour));
        }
        labels.keep(x, y, radius + 1.0);
    }
    if let Some((x, y)) = moon_at {
        let radius = moon_radius;
        if night > 0.0 {
            c.shaded_dot(x, y, radius * 3.2, &[(0.0, Rgba::hex(0xF6F1E4).alpha(0.28 * night * moon.lit as f32)), (1.0, Rgba::hex(0xF6F1E4).alpha(0.0))]);
        }
        // By day its dark part is the sky's own blue.
        let shadow = Rgba::hex(0x252B38).alpha(night.sqrt());
        moon_face(c, x, y, radius, moon.lit as f32, toward_sun(&dome, moon.at, sun), shadow);
    }

    // The points of the compass on the rim, then names where there is room.
    let size = if dome.r < 90.0 { 9.5 } else { 12.0 };
    let edge = ink.alpha(0.75);
    for (i, (dx, dy, align)) in [(0.0, -1.0, Align::Center), (-1.0, 0.0, Align::Left), (0.0, 1.0, Align::Center), (1.0, 0.0, Align::Right)].into_iter().enumerate() {
        let (x, y) = (dome.cx + dx * (dome.r - 5.0), dome.cy + dy * (dome.r - size * 0.5 - 4.0) + size * 0.36);
        c.text(t.compass[i * 2], x, y, s(size).color(edge).align(align));
        labels.keep(x, y - size * 0.36, size);
    }
    if !names {
        return;
    }
    // Bright stars' names in white, beside them; the constellations' in
    // blue, where their figures are, or a line above or below.
    let star_ink = Rgba::hex(0xF2F5FF).alpha(0.7 + 0.25 * night);
    for &(star, english, chinese) in NAMED.iter() {
        let (ra, dec, mag, _) = STARS[star as usize];
        let at = sky.star(ra as f64 / 100.0, dec as f64 / 100.0);
        if at.up < 0.05 || (mag as f64 / 100.0) > light.faintest - 0.5 || night < 0.3 {
            continue;
        }
        let (x, y) = dome.point(at);
        let radius = (1.9 - 0.30 * mag as f32 / 100.0).max(0.5) * scale;
        labels.beside(c, (t.named)(english, chinese), x, y, radius + 4.0, s(NAME - 0.5).color(star_ink));
    }
    let figure_ink = Rgba::hex(0x9FBAF2).alpha(0.55 + 0.35 * night);
    for &(latin, chinese, ra, dec, rank) in CONSTELLATIONS.iter() {
        if rank > 1 || night < 0.3 {
            continue;
        }
        let at = sky.star(ra as f64 / 100.0, dec as f64 / 100.0);
        if at.up < 0.1 {
            continue;
        }
        let (x, y) = dome.point(at);
        let st = s(NAME).color(figure_ink).center();
        let name = (t.named)(latin, chinese);
        let _ = [0.0, -NAME, NAME].into_iter().any(|dy| labels.put(c, name, x, y + dy, st));
    }
}

/// "18:05" of a Unix time where clocks are `offset` seconds ahead of UTC.
fn clock(unix: f64, offset: i32) -> String {
    let m = (unix as i64 + offset as i64).rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// What the side of a larger card says: the moon's phase and light, its next
/// full and new moons, when it gets dark, and the planets up.
struct Facts {
    phase: String,
    lit: String,
    /// (name, "12/24", "in 4 days"), the sooner first.
    moons: [(String, String, String); 2],
    dark: String,
    planets: Vec<(Planet, String)>,
}

fn facts(t: &Strings, sky: &Sky, unix: f64, f: &Forecast) -> Facts {
    let moon = sky.moon();
    let day = |at: f64| (at as i64 + f.offset as i64).div_euclid(86_400);
    let when = |at: f64| {
        let (_, month, d) = civil_from_days(day(at));
        (format!("{month}/{d}"), (t.days_away)(day(at) - day(unix)))
    };
    let (full, new) = (sky::next_moon_phase(unix, true), sky::next_moon_phase(unix, false));
    let mut moons = [(t.full_moon, when(full), full), (t.new_moon, when(new), new)];
    moons.sort_by(|a, b| a.2.total_cmp(&b.2));
    let (lat, lon) = (f.latitude, f.longitude);
    let altitude = |at: f64| sky::sun_altitude(at, lat, lon);
    const DARK: f64 = -18.0;
    let dark = if altitude(unix) < DARK {
        sky::crossing(altitude, unix, 24.0, DARK, true).map_or_else(|| t.never_light.to_string(), |at| (t.dark_until)(&clock(at, f.offset)))
    } else {
        sky::crossing(altitude, unix, 24.0, DARK, false).map_or_else(|| t.never_dark.to_string(), |at| (t.dark_at)(&clock(at, f.offset)))
    };
    let mut planets: Vec<(f64, Planet, String)> = Planet::ALL
        .iter()
        .map(|&p| (p, sky.planet(p)))
        .filter(|(_, b)| b.at.up > 0.0)
        .map(|(p, b)| (b.magnitude, p, t.compass[b.at.compass()].to_string()))
        .collect();
    planets.sort_by(|a, b| a.0.total_cmp(&b.0));
    Facts {
        phase: (t.moon_phase)(moon.phase).to_string(),
        lit: (t.moon_lit)(moon.lit * 100.0),
        moons: moons.map(|(name, (date, away), _)| (name.to_string(), date, away)),
        dark,
        planets: planets.into_iter().map(|(_, p, dir)| (p, dir)).collect(),
    }
}

fn card(c: &mut Canvas, t: &Strings, d: &Data, f: &Forecast, r: Rect) {
    let th = c.theme();
    let unix = (d.now.wall_seconds() - d.now.offset as i64) as f64;
    let sky = Sky::new(unix, f.latitude, f.longitude);
    let moon = sky.moon();
    if r.h < TWO_ROWS && r.w < NARROW {
        let radius = (r.w.min(r.h) / 2.0 - 9.0).max(10.0);
        chart(c, t, &sky, Dome { cx: r.mid_x(), cy: r.mid_y(), r: radius }, false);
        return;
    }
    if r.h >= TWO_ROWS && r.w < 2.0 * NARROW {
        // The chart as large as the card, the place and the moon's light in two corners.
        let radius = r.w.min(r.h) / 2.0 - 14.0;
        let dome = Dome { cx: r.mid_x(), cy: r.mid_y(), r: radius };
        chart(c, t, &sky, dome, true);
        c.text_max(&f.place, r.x + 16.0, r.y + 26.0, s(14.0).semibold().color(th.ink2), r.w * 0.24);
        let (mx, my) = (r.max_x() - 22.0, r.y + 21.0);
        icon(c, mx, my, 7.0, &moon);
        c.text(&format!("{:.0}%", moon.lit * 100.0), mx - 12.0, my + 5.0, s(13.0).color(th.ink2).right());
        return;
    }
    let facts = facts(t, &sky, unix, f);
    let radius = r.h / 2.0 - 10.0;
    let dome = Dome { cx: r.x + 10.0 + radius, cy: r.mid_y(), r: radius };
    chart(c, t, &sky, dome, r.h >= TWO_ROWS);
    let x = dome.cx + radius + 18.0;
    let w = r.max_x() - 18.0 - x;
    if r.h < TWO_ROWS {
        c.text_max(&f.place, x, r.y + 30.0, s(15.0).semibold().color(th.ink2), w);
        icon(c, x + 11.0, r.y + 58.0, 11.0, &moon);
        let size = fit(c, &facts.phase, &[19.0, 17.0, 15.0], Weight::Semibold, w - 30.0);
        c.text_max(&facts.phase, x + 30.0, r.y + 64.0, s(size).semibold(), w - 30.0);
        c.text_max(&facts.lit, x, r.y + 92.0, s(14.0).color(th.ink2), w);
        let (name, _, away) = &facts.moons[0];
        c.text_max(&format!("{name} · {away}"), x, r.y + 114.0, s(14.0).color(th.ink2), w);
        let planets: Vec<&str> = facts.planets.iter().map(|(p, _)| (t.planet)(*p)).collect();
        let line = if planets.is_empty() { t.no_planets.to_string() } else { planets.join(" · ") };
        c.text_max(&line, x, r.y + 136.0, s(14.0).color(th.ink2), w);
        return;
    }
    c.dot(x + 6.0, r.y + 30.0, 6.0, th.accent, false);
    c.text_max(&f.place, x + 22.0, r.y + 38.0, s(22.0).semibold().color(th.ink2), w - 22.0);
    icon(c, x + 22.0, r.y + 92.0, 21.0, &moon);
    let size = fit(c, &facts.phase, &[24.0, 21.0, 18.0], Weight::Semibold, w - 58.0);
    c.text_max(&facts.phase, x + 58.0, r.y + 90.0, s(size).semibold(), w - 58.0);
    c.text_max(&facts.lit, x + 58.0, r.y + 113.0, s(15.0).color(th.ink2), w - 58.0);
    c.rule(x, r.y + 138.0, w);
    for (i, (name, date, away)) in facts.moons.iter().enumerate() {
        let y = r.y + 168.0 + i as f32 * 28.0;
        c.text(name, x, y, s(16.0).semibold());
        c.text_max(&format!("{date} · {away}"), x + w, y, s(16.0).color(th.ink2).right(), w * 0.7);
    }
    c.text_max(&facts.dark, x, r.y + 224.0, s(16.0).color(th.ink2), w);
    c.rule(x, r.y + 240.0, w);
    if facts.planets.is_empty() {
        c.text_max(t.no_planets, x, r.y + 270.0, s(15.0).color(th.ink3), w);
        return;
    }
    // The planets up, the brightest first, each with where to look.
    let mut px = x;
    for (p, dir) in &facts.planets {
        let name = (t.planet)(*p);
        let need = c.text_width(name, 16.0, Weight::Semibold) + c.text_width(dir, 14.0, Weight::Medium) + 34.0;
        if px + need > x + w + 12.0 {
            break;
        }
        c.dot(px + 5.0, r.y + 264.0, 5.0, planet_colour(*p), false);
        c.circle(px + 5.0, r.y + 264.0, 5.0, 1.0, th.border);
        let used = c.text(name, px + 15.0, r.y + 270.0, s(16.0).semibold());
        let dir_used = c.text(dir, px + 19.0 + used, r.y + 270.0, s(14.0).color(th.ink2));
        px += 19.0 + used + dir_used + 16.0;
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chart_puts_the_zenith_in_the_middle_and_the_horizon_on_the_rim() {
        let dome = Dome { cx: 100.0, cy: 100.0, r: 80.0 };
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(dome.point(Local { east: 0.0, north: 0.0, up: 1.0 }), (100.0, 100.0)));
        // North at the top, east on the left, as when looking up.
        assert!(near(dome.point(Local { east: 0.0, north: 1.0, up: 0.0 }), (100.0, 20.0)));
        assert!(near(dome.point(Local { east: 1.0, north: 0.0, up: 0.0 }), (20.0, 100.0)));
        // Halfway up the sky, halfway out.
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!(near(dome.point(Local { east: 0.0, north: -h, up: h }), (100.0, 140.0)));
        // And back.
        for &(x, y) in &[(100.0, 140.0), (61.0, 77.0), (150.0, 160.0)] {
            assert!(near(dome.point(dome.direction(x, y)), (x, y)), "{x} {y}");
        }
    }

    #[test]
    fn says_when_it_gets_dark() {
        let place = |latitude: f64, longitude: f64, offset: i32| Forecast {
            place: String::new(),
            latitude,
            longitude,
            offset,
            temp: 0.0,
            sky: crate::feeds::weather::Sky::Clear,
            day: true,
            hours: Vec::new(),
            days: Vec::new(),
            suns: Vec::new(),
        };
        let at = |y: i32, m: u32, d: u32, h: i64| (crate::timefmt::days_from_civil(y, m, d) * 86_400 + h * 3600) as f64;
        let t = &crate::i18n::EN;
        let says = |f: &Forecast, unix: f64| facts(t, &Sky::new(unix, f.latitude, f.longitude), unix, f).dark;
        // Chicago on a December afternoon (UTC-6), and in the small hours.
        let chicago = place(41.88, -87.63, -6 * 3600);
        assert_eq!(says(&chicago, at(2026, 12, 17, 21)), "Dark at 18:01");
        assert!(says(&chicago, at(2026, 12, 18, 8)).starts_with("Dark until 05:"));
        // Helsinki at midsummer, and the North Pole at midwinter.
        assert_eq!(says(&place(60.17, 24.94, 3 * 3600), at(2026, 6, 21, 18)), t.never_dark);
        assert_eq!(says(&place(89.9, 0.0, 0), at(2026, 12, 21, 12)), t.never_light);
    }

    #[test]
    fn lines_are_cut_at_the_horizon() {
        let dome = Dome { cx: 0.0, cy: 0.0, r: 10.0 };
        assert_eq!(dome.clip((0.0, 0.0), (5.0, 0.0)), Some((0.0, 0.0, 5.0, 0.0)));
        assert_eq!(dome.clip((0.0, 0.0), (20.0, 0.0)), Some((0.0, 0.0, 10.0, 0.0)));
        assert_eq!(dome.clip((-20.0, 0.0), (20.0, 0.0)), Some((-10.0, 0.0, 10.0, 0.0)));
        assert_eq!(dome.clip((-20.0, 15.0), (20.0, 15.0)), None);
    }
}
