//! The sky over a place at a moment, worked out on this Mac: where the stars,
//! the sun, the moon and the bright planets stand, how much of the moon is
//! lit, and when its next new and full moons come.
//!
//! Positions are good to a small part of a degree, plenty for a chart: the sun
//! and the moon follow the low-precision formulas of the Astronomical Almanac,
//! the planets JPL's Keplerian elements (Standish and Williams), the moon's
//! phases Meeus's Astronomical Algorithms, chapter 49.

mod tables;

pub use tables::{CONSTELLATIONS, LINES, NAMED, STARS};

use std::f64::consts::{PI, TAU};

const DEG: f64 = PI / 180.0;
/// Unix time of J2000.0, 2000-01-01 12:00.
const J2000: f64 = 946_728_000.0;
/// Terrestrial time ahead of universal time in these years, near enough.
const DELTA_T: f64 = 69.0;
const SYNODIC_MONTH: f64 = 29.530_588_861;

type Vec3 = [f64; 3];

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: Vec3) -> Vec3 {
    let n = dot(a, a).sqrt();
    if n > 0.0 { [a[0] / n, a[1] / n, a[2] / n] } else { a }
}

/// The unit vector toward right ascension `ra` and declination `dec`, in radians.
fn toward(ra: f64, dec: f64) -> Vec3 {
    [dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin()]
}

/// From ecliptic longitude and latitude (radians) to the equator, with the obliquity `eps`.
fn from_ecliptic(lon: f64, lat: f64, eps: f64) -> Vec3 {
    let (x, y, z) = (lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
    [x, eps.cos() * y - eps.sin() * z, eps.sin() * y + eps.cos() * z]
}

/// Days since J2000.0 in terrestrial time, of a Unix time.
fn days(unix: f64) -> f64 {
    (unix + DELTA_T - J2000) / 86_400.0
}

/// A direction in the sky of a place: how far east, north and up it points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Local {
    pub east: f64,
    pub north: f64,
    pub up: f64,
}

impl Local {
    /// Degrees above the horizon.
    pub fn altitude(&self) -> f64 {
        self.up.clamp(-1.0, 1.0).asin() / DEG
    }

    /// Degrees from north, through east.
    pub fn azimuth(&self) -> f64 {
        self.east.atan2(self.north).rem_euclid(TAU) / DEG
    }

    /// Which of the eight points of the compass it is nearest: 0 north, 1 north-east, ... 7 north-west.
    pub fn compass(&self) -> usize {
        ((self.azimuth() + 22.5) / 45.0) as usize % 8
    }
}

/// The bright planets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Planet {
    Mercury,
    Venus,
    Mars,
    Jupiter,
    Saturn,
}

impl Planet {
    pub const ALL: [Planet; 5] = [Planet::Mercury, Planet::Venus, Planet::Mars, Planet::Jupiter, Planet::Saturn];
}

/// The moon's phases by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    New,
    WaxingCrescent,
    FirstQuarter,
    WaxingGibbous,
    Full,
    WaningGibbous,
    LastQuarter,
    WaningCrescent,
}

impl Phase {
    /// The phase for how far the moon is ahead of the sun along the ecliptic, in degrees:
    /// a new, quarter or full moon within half a day of the moment it is exact.
    pub fn of(elongation: f64) -> Phase {
        let e = elongation.rem_euclid(360.0);
        // The moon gains about 12.2 degrees on the sun a day.
        let near = |at: f64| (e - at + 180.0).rem_euclid(360.0) - 180.0;
        const HALF_DAY: f64 = 6.1;
        match e {
            _ if near(0.0).abs() < HALF_DAY => Phase::New,
            _ if near(90.0).abs() < HALF_DAY => Phase::FirstQuarter,
            _ if near(180.0).abs() < HALF_DAY => Phase::Full,
            _ if near(270.0).abs() < HALF_DAY => Phase::LastQuarter,
            e if e < 90.0 => Phase::WaxingCrescent,
            e if e < 180.0 => Phase::WaxingGibbous,
            e if e < 270.0 => Phase::WaningGibbous,
            _ => Phase::WaningCrescent,
        }
    }
}

/// The sun, the moon or a planet as seen from the place.
#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub at: Local,
    /// Apparent magnitude.
    pub magnitude: f64,
}

/// The moon as seen from the place.
#[derive(Clone, Copy, Debug)]
pub struct Moon {
    pub at: Local,
    /// How much of its face is lit, from 0 to 1.
    pub lit: f64,
    /// How far it is ahead of the sun along the ecliptic, in degrees: 0 new, 90 first quarter, 180 full.
    pub elongation: f64,
    pub phase: Phase,
}

/// The sky of one place at one moment.
pub struct Sky {
    d: f64,
    /// East, north and up as unit vectors of the equator and equinox of J2000 ...
    j2000: [Vec3; 3],
    /// ... and of the date's.
    of_date: [Vec3; 3],
}

impl Sky {
    pub fn new(unix: f64, latitude: f64, longitude: f64) -> Sky {
        let d = days(unix);
        let ut = (unix - J2000) / 86_400.0;
        // Mean sidereal time at the place.
        let lst = (280.460_618_37 + 360.985_647_366_29 * ut + longitude).rem_euclid(360.0) * DEG;
        let lat = latitude * DEG;
        let up = [lat.cos() * lst.cos(), lat.cos() * lst.sin(), lat.sin()];
        let north = [-lat.sin() * lst.cos(), -lat.sin() * lst.sin(), lat.cos()];
        let east = [-lst.sin(), lst.cos(), 0.0];
        let of_date = [east, north, up];
        // Precession from J2000 to the date (IAU 1976): a vector of J2000 is
        // turned to the date's by P, so the date's axes are turned back by its transpose.
        let t = d / 36_525.0;
        let arcsec = DEG / 3600.0;
        let zeta = (2306.2181 * t + 0.30188 * t * t + 0.017998 * t * t * t) * arcsec;
        let z = (2306.2181 * t + 1.09468 * t * t + 0.018203 * t * t * t) * arcsec;
        let theta = (2004.3109 * t - 0.42665 * t * t - 0.041833 * t * t * t) * arcsec;
        // P turns about z by zeta, then x toward z by theta, then about z by z (Meeus 21.4).
        let rz = |v: Vec3, a: f64| [a.cos() * v[0] - a.sin() * v[1], a.sin() * v[0] + a.cos() * v[1], v[2]];
        let rxz = |v: Vec3, a: f64| [a.cos() * v[0] - a.sin() * v[2], v[1], a.sin() * v[0] + a.cos() * v[2]];
        let back = |v: Vec3| rz(rxz(rz(v, -z), -theta), -zeta);
        let j2000 = of_date.map(back);
        Sky { d, j2000, of_date }
    }

    fn local(frame: &[Vec3; 3], v: Vec3) -> Local {
        Local { east: dot(v, frame[0]), north: dot(v, frame[1]), up: dot(v, frame[2]) }
    }

    /// Where a star of right ascension `ra` and declination `dec` (J2000, degrees) stands.
    pub fn star(&self, ra: f64, dec: f64) -> Local {
        Self::local(&self.j2000, toward(ra * DEG, dec * DEG))
    }

    /// The direction `at` as a unit vector of the equator and equinox of J2000.
    pub fn j2000(&self, at: Local) -> [f64; 3] {
        let [e, n, u] = self.j2000;
        std::array::from_fn(|i| at.east * e[i] + at.north * n[i] + at.up * u[i])
    }

    /// The sun's direction from the earth's centre (equator of date), its
    /// ecliptic longitude (degrees) and its distance in au.
    fn sun_vector(&self) -> (Vec3, f64, f64) {
        let n = self.d;
        let l = 280.460 + 0.985_647_4 * n;
        let g = (357.528 + 0.985_600_3 * n) * DEG;
        let lon = (l + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()) * DEG;
        let eps = (23.439 - 0.000_000_4 * n) * DEG;
        let r = 1.000_14 - 0.016_71 * g.cos() - 0.000_14 * (2.0 * g).cos();
        (from_ecliptic(lon, 0.0, eps), lon / DEG, r)
    }

    /// The moon's direction from the earth's centre (equator of date), its
    /// ecliptic longitude (degrees) and its distance in earth radii.
    fn moon_vector(&self) -> (Vec3, f64, f64) {
        let t = self.d / 36_525.0;
        let s = |a: f64, b: f64| ((a + b * t) * DEG).sin();
        let c = |a: f64, b: f64| ((a + b * t) * DEG).cos();
        let lon = 218.32 + 481_267.881 * t + 6.29 * s(135.0, 477_198.87) - 1.27 * s(259.3, -413_335.36)
            + 0.66 * s(235.7, 890_534.22)
            + 0.21 * s(269.9, 954_397.74)
            - 0.19 * s(357.5, 35_999.05)
            - 0.11 * s(186.5, 966_404.03);
        let lat = 5.13 * s(93.3, 483_202.02) + 0.28 * s(228.2, 960_400.89) - 0.28 * s(318.3, 6_003.15) - 0.17 * s(217.6, -407_332.21);
        let parallax = 0.9508 + 0.0518 * c(135.0, 477_198.87) + 0.0095 * c(259.3, -413_335.36) + 0.0078 * c(235.7, 890_534.22)
            + 0.0028 * c(269.9, 954_397.74);
        let eps = (23.439 - 0.000_000_4 * self.d) * DEG;
        (from_ecliptic(lon * DEG, lat * DEG, eps), lon, 1.0 / (parallax * DEG).sin())
    }

    pub fn sun(&self) -> Body {
        Body { at: Self::local(&self.of_date, self.sun_vector().0), magnitude: -26.7 }
    }

    pub fn moon(&self) -> Moon {
        let (v, lon, distance) = self.moon_vector();
        // Seen from the place, not the earth's centre: up to a degree lower.
        let up = self.of_date[2];
        let seen = unit(std::array::from_fn(|i| v[i] * distance - up[i]));
        let (sun, sun_lon, sun_au) = self.sun_vector();
        let elongation = (lon - sun_lon).rem_euclid(360.0);
        // The phase angle, sun-moon-earth, from the angle between them seen from the earth.
        let psi = dot(sun, v).clamp(-1.0, 1.0).acos();
        let (r, delta) = (sun_au * 149_597_870.7, distance * 6378.14);
        let i = (r * psi.sin()).atan2(delta - r * psi.cos());
        Moon { at: Self::local(&self.of_date, seen), lit: (1.0 + i.cos()) / 2.0, elongation, phase: Phase::of(elongation) }
    }

    pub fn planet(&self, p: Planet) -> Body {
        let t = self.d / 36_525.0;
        let earth = heliocentric(&EARTH, t);
        let here = heliocentric(elements(p), t);
        let v: Vec3 = std::array::from_fn(|i| here[i] - earth[i]);
        let (r, delta, sun_distance) = (dot(here, here).sqrt(), dot(v, v).sqrt(), dot(earth, earth).sqrt());
        // From the ecliptic of J2000 to its equator.
        let eps = 23.439_28 * DEG;
        let eq = unit([v[0], eps.cos() * v[1] - eps.sin() * v[2], eps.sin() * v[1] + eps.cos() * v[2]]);
        let i = ((r * r + delta * delta - sun_distance * sun_distance) / (2.0 * r * delta)).clamp(-1.0, 1.0).acos() / DEG;
        let k = 5.0 * (r * delta).log10();
        let magnitude = match p {
            Planet::Mercury => -0.42 + k + 0.0380 * i - 0.000_273 * i * i + 0.000_002 * i * i * i,
            Planet::Venus => -4.40 + k + 0.0009 * i + 0.000_239 * i * i - 0.000_000_65 * i * i * i,
            Planet::Mars => -1.52 + k + 0.016 * i,
            Planet::Jupiter => -9.40 + k + 0.005 * i,
            // Its rings, which add up to a magnitude, left out.
            Planet::Saturn => -8.88 + k,
        };
        Body { at: Self::local(&self.j2000, eq), magnitude }
    }

    /// Galactic longitude and latitude (degrees) of the direction `at`.
    pub fn galactic(&self, at: Local) -> (f64, f64) {
        let v = self.j2000(at);
        let pole = toward(192.859_48 * DEG, 27.128_25 * DEG);
        let centre = toward(266.404_99 * DEG, -28.936_17 * DEG);
        let y = cross(pole, centre);
        let b = dot(v, pole).clamp(-1.0, 1.0).asin() / DEG;
        let l = dot(v, y).atan2(dot(v, centre)).rem_euclid(TAU) / DEG;
        (l, b)
    }
}

/// Keplerian elements and their rates per century (JPL, Standish and
/// Williams, 3000 BC to AD 3000): a (au), e, I, L, long. of perihelion, long.
/// of node (degrees), and for Jupiter and Saturn the terms b, c, s, f added to M.
struct Elements {
    now: [f64; 6],
    rate: [f64; 6],
    extra: [f64; 4],
}

const EARTH: Elements = Elements {
    now: [1.000_000_18, 0.016_731_63, -0.000_543_46, 100.466_915_72, 102.930_058_85, -5.112_603_89],
    rate: [-0.000_000_03, -0.000_036_61, -0.013_371_78, 35_999.373_063_29, 0.317_952_60, -0.241_238_56],
    extra: [0.0; 4],
};

fn elements(p: Planet) -> &'static Elements {
    const MERCURY: Elements = Elements {
        now: [0.387_098_43, 0.205_636_61, 7.005_594_32, 252.251_667_24, 77.457_718_95, 48.339_618_19],
        rate: [0.000_000_00, 0.000_021_23, -0.005_901_58, 149_472.674_866_23, 0.159_400_13, -0.122_141_82],
        extra: [0.0; 4],
    };
    const VENUS: Elements = Elements {
        now: [0.723_321_02, 0.006_763_99, 3.397_775_45, 181.979_708_50, 131.767_557_13, 76.672_614_96],
        rate: [-0.000_000_26, -0.000_051_07, 0.000_434_94, 58_517.815_602_60, 0.056_796_48, -0.272_741_74],
        extra: [0.0; 4],
    };
    const MARS: Elements = Elements {
        now: [1.523_712_43, 0.093_365_11, 1.851_818_69, -4.568_131_64, -23.917_447_84, 49.713_209_84],
        rate: [0.000_000_97, 0.000_091_49, -0.007_247_57, 19_140.299_342_43, 0.452_236_25, -0.268_524_31],
        extra: [0.0; 4],
    };
    const JUPITER: Elements = Elements {
        now: [5.202_480_19, 0.048_535_90, 1.298_614_16, 34.334_791_52, 14.274_952_44, 100.292_826_54],
        rate: [-0.000_028_64, 0.000_180_26, -0.003_226_99, 3_034.903_717_57, 0.181_991_96, 0.130_246_19],
        extra: [-0.000_124_52, 0.060_640_60, -0.356_354_38, 38.351_250_00],
    };
    const SATURN: Elements = Elements {
        now: [9.541_498_83, 0.055_508_25, 2.494_241_02, 50.075_713_29, 92.861_360_63, 113.639_987_02],
        rate: [-0.000_030_65, -0.000_320_44, 0.004_519_69, 1_222.114_947_24, 0.541_794_78, -0.250_150_02],
        extra: [0.000_258_99, -0.134_344_69, 0.873_201_47, 38.351_250_00],
    };
    match p {
        Planet::Mercury => &MERCURY,
        Planet::Venus => &VENUS,
        Planet::Mars => &MARS,
        Planet::Jupiter => &JUPITER,
        Planet::Saturn => &SATURN,
    }
}

/// Where a planet is, from the sun, on the ecliptic and equinox of J2000 (au),
/// `t` centuries after J2000.
fn heliocentric(el: &Elements, t: f64) -> Vec3 {
    let [a, e, i, l, peri, node] = std::array::from_fn(|k| el.now[k] + el.rate[k] * t);
    let [b, c, s, f] = el.extra;
    let omega = peri - node;
    let m = (l - peri + b * t * t + c * (f * t * DEG).cos() + s * (f * t * DEG).sin()).rem_euclid(360.0);
    let m = if m > 180.0 { m - 360.0 } else { m } * DEG;
    // Kepler's equation, by Newton's method.
    let mut ea = m + e * m.sin();
    for _ in 0..8 {
        ea -= (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
    }
    let (x, y) = (a * (ea.cos() - e), a * (1.0 - e * e).sqrt() * ea.sin());
    let (w, n, i) = (omega * DEG, node * DEG, i * DEG);
    [
        (w.cos() * n.cos() - w.sin() * n.sin() * i.cos()) * x + (-w.sin() * n.cos() - w.cos() * n.sin() * i.cos()) * y,
        (w.cos() * n.sin() + w.sin() * n.cos() * i.cos()) * x + (-w.sin() * n.sin() + w.cos() * n.cos() * i.cos()) * y,
        w.sin() * i.sin() * x + w.cos() * i.sin() * y,
    ]
}

/// The Unix time of the new moon (`full` false) or full moon numbered `k`,
/// counted from the new moon of 2000-01-06 (Meeus, chapter 49, without the
/// planetary terms, which move it by under half a minute).
fn moon_phase_at(k: f64, full: bool) -> f64 {
    let k = if full { k.floor() + 0.5 } else { k.floor() };
    let t = k / 1236.85;
    let jde = 2_451_550.097_66 + SYNODIC_MONTH * k + 0.000_154_37 * t * t - 0.000_000_150 * t * t * t + 0.000_000_000_73 * t.powi(4);
    let e = 1.0 - 0.002_516 * t - 0.000_007_4 * t * t;
    let m = (2.5534 + 29.105_356_70 * k - 0.000_001_4 * t * t - 0.000_000_11 * t * t * t) * DEG;
    let mp = (201.5643 + 385.816_935_28 * k + 0.010_758_2 * t * t + 0.000_012_38 * t * t * t - 0.000_000_058 * t.powi(4)) * DEG;
    let f = (160.7108 + 390.670_502_84 * k - 0.001_611_8 * t * t - 0.000_002_27 * t * t * t + 0.000_000_011 * t.powi(4)) * DEG;
    let om = (124.7746 - 1.563_755_88 * k + 0.002_067_2 * t * t + 0.000_002_15 * t * t * t) * DEG;
    let sin = f64::sin;
    let (first, second) = if full { (-0.40614, 0.17302) } else { (-0.40720, 0.17241) };
    let (third, fourth, fifth) = if full { (0.01614, 0.01043, 0.00734) } else { (0.01608, 0.01039, 0.00739) };
    let sixth = if full { -0.00515 } else { -0.00514 };
    let seventh = if full { 0.00209 } else { 0.00208 };
    let correction = first * sin(mp) + second * e * sin(m) + third * sin(2.0 * mp) + fourth * sin(2.0 * f) + fifth * e * sin(mp - m)
        + sixth * e * sin(mp + m)
        + seventh * e * e * sin(2.0 * m)
        - 0.00111 * sin(mp - 2.0 * f)
        - 0.00057 * sin(mp + 2.0 * f)
        + 0.00056 * e * sin(2.0 * mp + m)
        - 0.00042 * sin(3.0 * mp)
        + 0.00042 * e * sin(m + 2.0 * f)
        + 0.00038 * e * sin(m - 2.0 * f)
        - 0.00024 * e * sin(2.0 * mp - m)
        - 0.00017 * sin(om)
        - 0.00007 * sin(mp + 2.0 * m)
        + 0.00004 * sin(2.0 * mp - 2.0 * f)
        + 0.00004 * sin(3.0 * m)
        + 0.00003 * sin(mp + m - 2.0 * f)
        + 0.00003 * sin(2.0 * mp + 2.0 * f)
        - 0.00003 * sin(mp + m + 2.0 * f)
        + 0.00003 * sin(mp - m + 2.0 * f)
        - 0.00002 * sin(mp - m - 2.0 * f)
        - 0.00002 * sin(3.0 * mp + m)
        + 0.00002 * sin(4.0 * mp);
    (jde + correction - 2_440_587.5) * 86_400.0 - DELTA_T
}

/// The Unix time of the first new moon (`full` false) or full moon after `unix`.
pub fn next_moon_phase(unix: f64, full: bool) -> f64 {
    let k = ((unix - J2000) / 86_400.0 - 5.6) / SYNODIC_MONTH;
    (k.floor() as i64 - 1..k.floor() as i64 + 3)
        .map(|k| moon_phase_at(k as f64, full))
        .find(|&at| at > unix)
        .unwrap_or(unix)
}

/// The first moment after `from`, up to `hours` later, at which `altitude`
/// (degrees, of a Unix time) rises above `level` (`rising`) or sinks below it.
pub fn crossing(altitude: impl Fn(f64) -> f64, from: f64, hours: f64, level: f64, rising: bool) -> Option<f64> {
    let above = |t: f64| altitude(t) > level;
    let step = 600.0;
    let mut t = from;
    let mut was = above(t);
    while t < from + hours * 3600.0 {
        let next = t + step;
        let is = above(next);
        if is != was && is == rising {
            let (mut lo, mut hi) = (t, next);
            for _ in 0..12 {
                let mid = (lo + hi) / 2.0;
                if above(mid) == was { lo = mid } else { hi = mid }
            }
            return Some(hi);
        }
        (t, was) = (next, is);
    }
    None
}

/// Degrees the sun stands above the horizon of a place at `unix`.
pub fn sun_altitude(unix: f64, latitude: f64, longitude: f64) -> f64 {
    Sky::new(unix, latitude, longitude).sun().at.altitude()
}

/// How long the sun is up at `latitude` (degrees) on the day of `unix`, best
/// the place's noon, in seconds: from when the top of its disc rises to when
/// it sets, the air's bending of its light counted; 0 all night, 86 400 all day.
pub fn day_length(unix: f64, latitude: f64) -> f64 {
    let (sun, _, _) = Sky::new(unix, latitude, 0.0).sun_vector();
    let declination = sun[2].clamp(-1.0, 1.0).asin();
    let (lat, horizon) = (latitude * DEG, -0.833 * DEG);
    let cos = (horizon.sin() - lat.sin() * declination.sin()) / (lat.cos() * declination.cos());
    cos.clamp(-1.0, 1.0).acos() / PI * 86_400.0
}

/// Degrees the moon stands above the horizon of a place at `unix` (its centre).
pub fn moon_altitude(unix: f64, latitude: f64, longitude: f64) -> f64 {
    Sky::new(unix, latitude, longitude).moon().at.altitude()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> f64 {
        (crate::timefmt::days_from_civil(y, mo, d) * 86_400 + (h * 3600 + mi * 60) as i64) as f64
    }

    #[test]
    fn the_tables_hold_the_sky() {
        assert_eq!(CONSTELLATIONS.len(), 89);
        assert!(STARS.len() > 2800);
        // Sirius first, as the brightest.
        assert_eq!(NAMED[0].1, "Sirius");
        assert_eq!(STARS[NAMED[0].0 as usize].2, -144);
        assert!(STARS.windows(2).all(|w| w[0].2 <= w[1].2));
    }

    #[test]
    fn the_pole_star_stands_at_the_latitude() {
        let polaris = STARS[NAMED.iter().find(|n| n.1 == "Polaris").unwrap().0 as usize];
        for hour in 0..24 {
            let sky = Sky::new(unix(2026, 12, 20, hour, 0), 41.88, -87.63);
            let at = sky.star(polaris.0 as f64 / 100.0, polaris.1 as f64 / 100.0);
            assert!((at.altitude() - 41.88).abs() < 1.0, "{}", at.altitude());
            assert!(at.azimuth() < 2.0 || at.azimuth() > 358.0, "{}", at.azimuth());
        }
    }

    #[test]
    fn moon_phases_name_the_month() {
        assert_eq!(Phase::of(1.0), Phase::New);
        assert_eq!(Phase::of(358.0), Phase::New);
        assert_eq!(Phase::of(40.0), Phase::WaxingCrescent);
        assert_eq!(Phase::of(92.0), Phase::FirstQuarter);
        assert_eq!(Phase::of(140.0), Phase::WaxingGibbous);
        assert_eq!(Phase::of(183.0), Phase::Full);
        assert_eq!(Phase::of(230.0), Phase::WaningGibbous);
        assert_eq!(Phase::of(268.0), Phase::LastQuarter);
        assert_eq!(Phase::of(300.0), Phase::WaningCrescent);
    }

    /// The lunar months of the Chinese calendar begin on the day of the new
    /// moon in China (UTC+8): the new moons worked out here fall on those days.
    #[test]
    fn new_moons_begin_the_lunar_months() {
        let (mut months, mut wrong) = (0, Vec::new());
        let mut at = unix(1901, 2, 1, 0, 0);
        while at < unix(2099, 12, 1, 0, 0) {
            let new = next_moon_phase(at, false);
            let china = new + 8.0 * 3600.0;
            let day = (china / 86_400.0).floor() as i64;
            months += 1;
            if crate::lunar::lunar(day).map(|d| d.day) != Some(1) {
                wrong.push((crate::timefmt::civil_from_days(day), (china.rem_euclid(86_400.0) / 60.0).round()));
            }
            at = new + 86_400.0;
        }
        assert!(months > 2440, "{months}");
        // Only new moons within minutes of midnight may land on the next or the day before.
        assert!(wrong.iter().all(|&(_, minute)| !(10.0..=1430.0).contains(&minute)), "{wrong:?}");
    }

    #[test]
    fn full_moons_fall_between_new_moons() {
        let mut at = unix(2026, 1, 1, 0, 0);
        for _ in 0..30 {
            let new = next_moon_phase(at, false);
            let full = next_moon_phase(new, true);
            let lag = (full - new) / 86_400.0;
            assert!((13.5..16.0).contains(&lag), "{lag}");
            // At the full moon the moon is opposite the sun, and lit whole.
            let moon = Sky::new(full, 0.0, 0.0).moon();
            assert!((moon.elongation - 180.0).abs() < 1.0, "{}", moon.elongation);
            assert!(moon.lit > 0.99, "{}", moon.lit);
            at = full;
        }
    }

    /// Against JPL's DE421 ephemeris (as Skyfield reads it): altitude and
    /// azimuth in degrees, seen from Chicago on 2025-12-17 19:33:20 UTC and
    /// from Shanghai on 2027-01-15 08:00 UTC.
    #[test]
    fn agrees_with_the_jpl_ephemeris() {
        let near = |at: Local, alt: f64, az: f64| {
            let (a, z) = (at.altitude(), at.azimuth());
            // On the sky, not in azimuth alone, which spreads near the zenith.
            let gap = ((a - alt).powi(2) + ((z - az + 180.0).rem_euclid(360.0) - 180.0).powi(2) * (alt * DEG).cos().powi(2)).sqrt();
            assert!(gap < 0.3, "({a:.2}, {z:.2}) is not ({alt}, {az})");
        };
        let sky = Sky::new(1_766_000_000.0, 41.88, -87.63);
        near(sky.sun().at, 20.24, 205.99);
        near(sky.moon().at, 5.39, 227.53);
        near(sky.planet(Planet::Venus).at, 18.67, 210.76);
        near(sky.planet(Planet::Mars).at, 21.28, 199.86);
        near(sky.planet(Planet::Jupiter).at, -26.41, 357.35);
        near(sky.planet(Planet::Saturn).at, 15.99, 110.61);
        assert!((sky.moon().lit - 0.048).abs() < 0.005);
        let sky = Sky::new(1_800_000_000.0, 31.23, 121.47);
        near(sky.sun().at, 12.82, 235.21);
        near(sky.moon().at, 62.83, 133.68);
        near(sky.planet(Planet::Saturn).at, 57.63, 154.69);
        near(sky.planet(Planet::Venus).at, -25.2, 262.77);
        assert!((sky.moon().lit - 0.446).abs() < 0.005);
        // The full moon of 2026-01-03, 10:03 UTC, to the minute or two.
        assert!((next_moon_phase(1_767_000_000.0, true) - 1_767_434_575.0).abs() < 120.0);
    }

    #[test]
    fn the_sun_sets_and_rises() {
        // Chicago on 2026-12-17: sunrise 07:14 and sunset 16:21 local (UTC-6), the sun's
        // upper edge at the horizon, 50 arcminutes below the centre with refraction.
        let (lat, lon) = (41.88, -87.63);
        let midnight = unix(2026, 12, 17, 6, 0);
        let rise = crossing(|t| sun_altitude(t, lat, lon), midnight, 24.0, -0.833, true).unwrap();
        let set = crossing(|t| sun_altitude(t, lat, lon), midnight, 24.0, -0.833, false).unwrap();
        let local = |t: f64| ((t - midnight) / 60.0).round();
        assert!((local(rise) - (7.0 * 60.0 + 14.0)).abs() <= 2.0, "{}", local(rise));
        assert!((local(set) - (16.0 * 60.0 + 21.0)).abs() <= 2.0, "{}", local(set));
    }

    #[test]
    fn days_are_as_long_as_from_sunrise_to_sunset() {
        let (lat, lon) = (41.88, -87.63);
        let noon = |y: i32, m: u32, d: u32| unix(y, m, d, 18, 0);
        for (m, d) in [(3, 20), (6, 21), (9, 22), (12, 17)] {
            let midnight = unix(2026, m, d, 6, 0);
            let rise = crossing(|t| sun_altitude(t, lat, lon), midnight, 24.0, -0.833, true).unwrap();
            let set = crossing(|t| sun_altitude(t, lat, lon), midnight, 24.0, -0.833, false).unwrap();
            let length = day_length(noon(2026, m, d), lat);
            assert!((length - (set - rise)).abs() < 120.0, "{m}/{d}: {length} against {}", set - rise);
        }
        // Chicago at midwinter and midsummer, a little over twelve hours on the
        // equator, and the North Pole's day and night.
        assert!((day_length(noon(2026, 12, 21), lat) / 60.0 - (9.0 * 60.0 + 8.0)).abs() < 3.0);
        assert!((day_length(noon(2026, 6, 21), lat) / 60.0 - (15.0 * 60.0 + 15.0)).abs() < 3.0);
        assert!((day_length(noon(2026, 3, 1), 0.0) / 60.0 - (12.0 * 60.0 + 7.0)).abs() < 3.0);
        assert_eq!(day_length(noon(2026, 6, 21), 89.9), 86_400.0);
        assert_eq!(day_length(noon(2026, 12, 21), 89.9), 0.0);
    }
}

