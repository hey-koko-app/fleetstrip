//! The panels known: how each USB ID is talked to, and what the two bytes a
//! panel names itself with, its model and kind, say about it. As observed, and
//! as listed by others who drive these panels: see docs/protocol.md.

use super::MAX_JPEG;

/// How a panel is talked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    /// JPEG pictures in numbered chunks over bulk endpoints, each picture acknowledged.
    Ly,
    /// The same with small differences.
    Ly1,
    /// Whole pictures over a bulk endpoint, after a header of 64 bytes.
    Bulk,
    /// Whole pictures as HID reports, after a header of 20 bytes.
    Hid,
    /// Whole pictures of a fixed size after a header of 16 bytes, each acknowledged.
    F5,
}

/// The panels looked for, by USB vendor and product.
pub const KNOWN: [(u16, u16, Wire); 7] = [
    (0x0416, 0x5408, Wire::Ly),
    (0x0416, 0x5409, Wire::Ly1),
    (0x0416, 0x5302, Wire::Hid),
    (0x0416, 0x5406, Wire::F5),
    (0x0418, 0x5303, Wire::F5),
    (0x0418, 0x5304, Wire::F5),
    (0x87AD, 0x70DB, Wire::Bulk),
];

/// How a panel takes its pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Jpeg,
    /// Two bytes a pixel: five bits of red, six of green, five of blue.
    Rgb565 { big_endian: bool },
}

/// How many pictures a second a panel is sent while one moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pace {
    /// While a video plays or a picture fades into the next.
    pub video: u32,
    /// The same with every picture in full colour resolution.
    pub sharp: u32,
    /// While another desktop comes in.
    pub slide: u32,
}

impl Pace {
    /// What the 11.3" panel manages: it decodes about 26 pictures a second with
    /// colour at half resolution, and 13 in full. Also for panels not measured.
    pub const USUAL: Pace = Pace { video: 20, sharp: 10, slide: 25 };
}

/// What a panel says about itself, and what follows from that.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub wire: Wire,
    /// 69 is the Trofeo Vision 11.3".
    pub model: u8,
    /// Which kind of the model, such as how the panel sits in its case.
    pub kind: u8,
    /// Hex digits; None when the panel gives none.
    pub serial: Option<String>,
    /// Width and height of the panel lying, in pixels.
    pub size: (u32, u32),
    pub encoding: Encoding,
    /// How far a picture is turned clockwise, in degrees, for the panel to show it upright.
    pub turn: u32,
}

impl Identity {
    /// The panel of this model and kind, None if it is not one known. `reported`
    /// is the size the panel itself gives, for models not known that give one.
    pub fn of(wire: Wire, model: u8, kind: u8, serial: Option<String>, reported: Option<(u32, u32)>) -> Option<Identity> {
        let size = match wire {
            // The models that go by number are few here; any other is a square of 480.
            Wire::Ly | Wire::Ly1 | Wire::Bulk => wide(model, kind)
                .or(match model {
                    5 | 50 => Some((320, 240)),
                    32 => Some((320, 320)),
                    _ => None,
                })
                .or(reported)
                .unwrap_or((480, 480)),
            Wire::Hid | Wire::F5 => wide(model, kind).or_else(|| small(model))?,
        };
        let jpeg = match wire {
            Wire::Ly | Wire::Ly1 | Wire::Bulk => !matches!(model, 32 | 50),
            Wire::Hid => wide(model, kind).is_some() || (model == 54 && kind != 4),
            Wire::F5 => false,
        };
        let encoding = if jpeg {
            Encoding::Jpeg
        } else {
            let big_endian = matches!(model, 32 | 49 | 100..=102) || (model == 50 && wire == Wire::Bulk);
            Encoding::Rgb565 { big_endian }
        };
        Some(Identity { wire, model, kind, serial, size, encoding, turn: turn(size, jpeg, model, kind) })
    }

    /// The product's name where the model says it, else the panel's size.
    pub fn name(&self) -> String {
        let (w, h) = self.size;
        match (self.model, self.wire) {
            (69, Wire::Ly) if self.kind == 2 => "Trofeo Vision 11.3\"".into(),
            (65, Wire::Ly) => "Trofeo Vision 9.16\"".into(),
            (128, Wire::Hid) => format!("Trofeo Vision {w} × {h}"),
            _ => format!("LCD {w} × {h}"),
        }
    }

    /// The part of the panel a picture shows on, in pixels: all of it, but for
    /// the 11.3", whose glass shows 400 of the 440 rows it takes.
    pub fn picture(&self) -> (u32, u32) {
        if self.shows_400_rows() { (1920, 400) } else { self.size }
    }

    /// How often it is sent pictures while one moves. The 1280 x 480 one takes
    /// about 54 a second with colour at half resolution, and 30 in full.
    pub fn pace(&self) -> Pace {
        match (self.wire, self.size) {
            (Wire::Hid, (1280, 480)) => Pace { video: 30, sharp: 20, slide: 40 },
            _ => Pace::USUAL,
        }
    }

    /// The most bytes of a picture that are over in `ms` milliseconds: HID panels are sent 512 bytes every 125 microseconds.
    /// Others are faster than what they show.
    pub fn most_in(&self, ms: u64) -> usize {
        match self.wire {
            Wire::Hid => (ms as usize * 4096 * 93 / 100).min(MAX_JPEG),
            _ => MAX_JPEG,
        }
    }

    /// Whether the panel answers each picture, so that one it no longer shows is noticed.
    pub fn acknowledges(&self) -> bool {
        !matches!(self.wire, Wire::Hid | Wire::Bulk)
    }

    /// Whether it is the panel whose picture height the settings can change.
    pub fn shows_400_rows(&self) -> bool {
        self.size == (1920, 440)
    }
}

/// The size of the panels that take JPEG pictures on any wire.
fn wide(model: u8, kind: u8) -> Option<(u32, u32)> {
    Some(match (model, kind) {
        (1, 48) | (63 | 64, _) => (1600, 720),
        (1, 49) | (65 | 66, _) => (1920, 462),
        (69, _) => (1920, 440),
        (68 | 128, _) => (1280, 480),
        (10 | 16, _) => (960, 540),
        (13 | 17 | 18, _) => (960, 320),
        (9 | 11 | 20, _) => (854, 480),
        (12, _) => (800, 480),
        (7 | 14, _) => (640, 480),
        (15, _) => (640, 172),
        _ => return None,
    })
}

/// The size of the small panels on coolers.
fn small(model: u8) -> Option<(u32, u32)> {
    Some(match model {
        5 | 49..=53 | 58 => (320, 240),
        36 | 37 => (240, 240),
        54 => (360, 360),
        60 => (320, 176),
        72 | 129 => (480, 480),
        32 | 100..=102 => (320, 320),
        _ => return None,
    })
}

/// How far the picture is turned for a panel of this size and kind.
fn turn(size: (u32, u32), jpeg: bool, model: u8, kind: u8) -> u32 {
    match size {
        (w, h) if w == h => if model == 6 { 180 } else { 0 },
        _ if !jpeg => 90,
        (1280, 480) if kind == 2 => 90,
        (1600, 720) if kind != 3 => 180,
        (1920, 440 | 462) if !(2..=4).contains(&kind) => 180,
        (960, 320) if kind > 4 => 180,
        (960, 540) if matches!(kind, 5 | 7) => 180,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(wire: Wire, model: u8, kind: u8) -> Identity {
        Identity::of(wire, model, kind, None, None).expect("known")
    }

    #[test]
    fn the_two_panels_seen_are_what_they_are() {
        let long = panel(Wire::Ly, 69, 2);
        assert_eq!((long.size, long.picture(), long.encoding, long.turn), ((1920, 440), (1920, 400), Encoding::Jpeg, 0));
        assert_eq!(long.name(), "Trofeo Vision 11.3\"");
        let short = panel(Wire::Hid, 128, 1);
        assert_eq!((short.size, short.picture(), short.encoding, short.turn), ((1280, 480), (1280, 480), Encoding::Jpeg, 0));
        assert_eq!(short.name(), "Trofeo Vision 1280 × 480");
    }

    #[test]
    fn pictures_that_move_keep_to_what_the_panel_takes() {
        let (long, short) = (panel(Wire::Ly, 69, 2), panel(Wire::Hid, 128, 1));
        assert_eq!((long.pace(), panel(Wire::Hid, 36, 0).pace()), (Pace::USUAL, Pace::USUAL));
        assert_eq!(short.pace().slide, 40);
        assert_eq!((long.most_in(25), short.most_in(25), short.most_in(1000)), (MAX_JPEG, 95_232, MAX_JPEG));
    }

    #[test]
    fn a_model_means_its_size_and_encoding() {
        let little = Encoding::Rgb565 { big_endian: false };
        let big = Encoding::Rgb565 { big_endian: true };
        for (wire, model, kind, size, encoding, turn) in [
            (Wire::Ly, 65, 5, (1920, 462), Encoding::Jpeg, 180),
            (Wire::Bulk, 1, 48, (1600, 720), Encoding::Jpeg, 180),
            (Wire::Bulk, 5, 0, (320, 240), Encoding::Jpeg, 0),
            (Wire::Bulk, 6, 0, (480, 480), Encoding::Jpeg, 180),
            (Wire::Bulk, 11, 5, (854, 480), Encoding::Jpeg, 0),
            (Wire::Bulk, 32, 0, (320, 320), big, 0),
            (Wire::Bulk, 50, 0, (320, 240), big, 90),
            (Wire::Hid, 58, 0, (320, 240), little, 90),
            (Wire::Hid, 36, 0, (240, 240), little, 0),
            (Wire::Hid, 54, 1, (360, 360), Encoding::Jpeg, 0),
            (Wire::Hid, 54, 4, (360, 360), little, 0),
            (Wire::Hid, 128, 2, (1280, 480), Encoding::Jpeg, 90),
            (Wire::F5, 53, 0, (320, 240), little, 90),
            (Wire::F5, 100, 0, (320, 320), big, 0),
        ] {
            let p = panel(wire, model, kind);
            assert_eq!((p.size, p.encoding, p.turn), (size, encoding, turn), "{wire:?} {model} {kind}");
        }
    }

    #[test]
    fn a_model_not_known_is_not_guessed_at_where_it_cannot_be() {
        assert_eq!(Identity::of(Wire::Hid, 200, 0, None, None), None);
        assert_eq!(Identity::of(Wire::Ly, 90, 0, None, Some((1000, 300))).unwrap().size, (1000, 300));
        assert_eq!(Identity::of(Wire::Bulk, 90, 0, None, None).unwrap().size, (480, 480));
    }
}
