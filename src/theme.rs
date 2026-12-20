//! Colours, in a dark and a light theme. Each quantity keeps one hue on every
//! machine; state colours are always shown together with a word or an icon.
//! The series steps come from the validated default palette (light and dark are
//! stepped separately for their own surfaces, not flipped).

use tiny_skia::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    pub const fn hex(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 255) as f32 / 255.0,
            g: ((v >> 8) & 255) as f32 / 255.0,
            b: (v & 255) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    pub fn color(self) -> Color {
        Color::from_rgba(self.r, self.g, self.b, self.a.clamp(0.0, 1.0)).unwrap_or(Color::BLACK)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Dark,
    Light,
}

#[derive(Debug)]
pub struct Theme {
    pub mode: Mode,
    pub background_top: Rgba,
    pub background_bottom: Rgba,
    pub card_top: Rgba,
    pub card_bottom: Rgba,
    pub border: Rgba,
    /// The floating window's edge, a little stronger than a card's border so the
    /// window stands apart from whatever is behind it.
    pub outline: Rgba,
    pub grid: Rgba,
    /// Primary, secondary and tertiary text.
    pub ink: Rgba,
    pub ink2: Rgba,
    pub ink3: Rgba,
    pub cpu: Rgba,
    pub gpu: Rgba,
    pub memory: Rgba,
    pub memory_light: Rgba,
    pub memory_dark: Rgba,
    pub neutral: Rgba,
    pub good: Rgba,
    /// Claude's own colour, for its usage.
    pub claude: Rgba,
    /// Codex's: plain, as OpenAI's own marks are.
    pub codex: Rgba,
    /// What LLM servers generate.
    pub llm: Rgba,
    /// A clock's second hand, and what counts down the days.
    pub accent: Rgba,
    /// The sun, and the day it lights.
    pub sun: Rgba,
    /// The six bands of the air quality index, from good to hazardous.
    pub aqi: [Rgba; 6],
    /// Warning and critical marks (borders, dots); `*_text` for words in that state.
    pub warning: Rgba,
    pub warning_text: Rgba,
    pub critical: Rgba,
    pub critical_text: Rgba,
    /// How strongly live marks glow; a glow reads as a halo on a light surface.
    pub glow: f32,
}

pub static DARK: Theme = Theme {
    mode: Mode::Dark,
    background_top: Rgba::hex(0x0B0E14),
    background_bottom: Rgba::hex(0x05070A),
    card_top: Rgba::hex(0x171C25),
    card_bottom: Rgba::hex(0x10141B),
    border: Rgba::hex(0xFFFFFF).alpha(0.07),
    outline: Rgba::hex(0xFFFFFF).alpha(0.18),
    grid: Rgba::hex(0xFFFFFF).alpha(0.05),
    ink: Rgba::hex(0xF3F6FA),
    ink2: Rgba::hex(0xA3AEBD),
    ink3: Rgba::hex(0x6F7B8B),
    cpu: Rgba::hex(0x338CED),
    gpu: Rgba::hex(0xE76624),
    memory: Rgba::hex(0x00A888),
    memory_light: Rgba::hex(0x7FD9C6),
    memory_dark: Rgba::hex(0x0B6B59),
    neutral: Rgba::hex(0x8592A3),
    good: Rgba::hex(0x0AAC23),
    claude: Rgba::hex(0xD97757),
    codex: Rgba::hex(0xDCE1E8),
    llm: Rgba::hex(0xA585F5),
    accent: Rgba::hex(0xFF6A3D),
    sun: Rgba::hex(0xFFC24D),
    aqi: [
        Rgba::hex(0x46C267),
        Rgba::hex(0xF5CB4A),
        Rgba::hex(0xF39A3F),
        Rgba::hex(0xEE5D61),
        Rgba::hex(0xA66BDB),
        Rgba::hex(0xB0365A),
    ],
    warning: Rgba::hex(0xFBB315),
    warning_text: Rgba::hex(0xFBB315),
    critical: Rgba::hex(0xEB6263),
    critical_text: Rgba::hex(0xEB6263),
    glow: 0.55,
};

pub static LIGHT: Theme = Theme {
    mode: Mode::Light,
    background_top: Rgba::hex(0xEEF1F5),
    background_bottom: Rgba::hex(0xE3E7EC),
    card_top: Rgba::hex(0xFFFFFF),
    card_bottom: Rgba::hex(0xF4F6F9),
    border: Rgba::hex(0x0B0B0B).alpha(0.10),
    outline: Rgba::hex(0x0B0B0B).alpha(0.16),
    grid: Rgba::hex(0x0B0B0B).alpha(0.06),
    ink: Rgba::hex(0x191919),
    ink2: Rgba::hex(0x666666),
    ink3: Rgba::hex(0x7A7A7A),
    cpu: Rgba::hex(0x257DE0),
    gpu: Rgba::hex(0xF47230),
    memory: Rgba::hex(0x00B894),
    memory_light: Rgba::hex(0x7FD9C6),
    memory_dark: Rgba::hex(0x0B6B59),
    neutral: Rgba::hex(0x6B7685),
    good: Rgba::hex(0x0AAC23),
    claude: Rgba::hex(0xC6613F),
    codex: Rgba::hex(0x2E3238),
    llm: Rgba::hex(0x7B5BE0),
    accent: Rgba::hex(0xE8502A),
    sun: Rgba::hex(0xF0A30A),
    aqi: [
        Rgba::hex(0x34B357),
        Rgba::hex(0xF0BE1E),
        Rgba::hex(0xF08A24),
        Rgba::hex(0xE5484D),
        Rgba::hex(0x8E4EC6),
        Rgba::hex(0x8B1E3F),
    ],
    warning: Rgba::hex(0xFBB315),
    warning_text: Rgba::hex(0x8A5A00),
    critical: Rgba::hex(0xDC3C3D),
    critical_text: Rgba::hex(0xC62828),
    glow: 0.25,
};

impl Theme {
    pub fn get(mode: Mode) -> &'static Theme {
        match mode {
            Mode::Dark => &DARK,
            Mode::Light => &LIGHT,
        }
    }
}
