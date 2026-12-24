//! The GPU, whoever made it: NVIDIA's by its driver's own library, any other
//! by what the system tells of it.

#[cfg(target_os = "linux")]
use super::drm::Card;
use super::nvml::Nvml;
#[cfg(windows)]
use super::wddm::Card;

/// Less memory of its own than this, in bytes, is a part of the system's set
/// aside for a GPU that shares it: it does not tell how full the GPU's is.
pub const OWN_MEMORY: f64 = 2.0 * 1024.0 * 1024.0 * 1024.0;

/// What a GPU says of itself; several of NVIDIA's together: the busiest, the
/// hottest, the power and memory of all. 0 for what it does not tell.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// In percent.
    pub usage: f64,
    pub temperature: f64,
    pub watts: f64,
    /// Turns a minute of its fan.
    pub fan: f64,
    /// Bytes in use, and all there are.
    pub memory: f64,
    pub memory_total: f64,
    /// The GPU has no memory of its own: it is the system's, as on a DGX Spark, or in a laptop's chip.
    pub unified: bool,
}

pub enum Gpu {
    Nvidia(Nvml),
    Other(Card),
}

impl Gpu {
    /// NVIDIA's if there is one, else the one with the most memory. None without any.
    pub fn open() -> Option<Self> {
        Nvml::open().map(Self::Nvidia).or_else(|| Card::open().map(Self::Other))
    }

    /// What its maker calls it, whole.
    pub fn name(&self) -> &str {
        match self {
            Self::Nvidia(n) => &n.name,
            Self::Other(c) => &c.name,
        }
    }

    /// The name for the whole machine to go by; None for one that is a part of the CPU, which goes before it.
    pub fn chip(&self) -> Option<String> {
        match self {
            Self::Nvidia(n) => Some(n.name.trim_start_matches("NVIDIA ").to_string()),
            Self::Other(c) => c.own_memory().then(|| plain(&c.name)),
        }
    }

    /// CUDA cores; 0 for other makers', who count otherwise.
    pub fn cores(&self) -> u32 {
        match self {
            Self::Nvidia(n) => n.cores,
            Self::Other(_) => 0,
        }
    }

    pub fn read(&mut self) -> Reading {
        match self {
            Self::Nvidia(n) => n.read(),
            Self::Other(c) => c.read(),
        }
    }
}

/// A name without the marks of its trade: "Intel(R) Arc(TM) A770 Graphics" -> "Intel Arc A770 Graphics".
fn plain(name: &str) -> String {
    ["(R)", "(TM)", "(r)", "(tm)", "®", "™"].iter().fold(name.to_string(), |n, mark| n.replace(mark, "")).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a card's owner calls it: "NVIDIA GeForce RTX 5090" -> "RTX 5090",
/// "AMD Radeon RX 7900 XTX" -> "RX 7900 XTX", "Intel(R) Arc(TM) A770 Graphics" -> "Arc A770".
pub fn short(name: &str) -> String {
    let name = plain(name);
    let mut rest = name.as_str();
    for maker in ["NVIDIA ", "GeForce ", "AMD ", "Intel "] {
        rest = rest.strip_prefix(maker).unwrap_or(rest);
    }
    // "Radeon" alone, or before "Graphics" or "Pro", is all of the name.
    rest = rest.strip_prefix("Radeon ").filter(|r| r.starts_with("RX ")).unwrap_or(rest);
    let short = rest.strip_suffix(" Graphics").filter(|r| r.chars().any(|c| c.is_ascii_digit())).unwrap_or(rest);
    short.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_go_by_their_short_names() {
        let names = [
            ("NVIDIA GeForce RTX 5090", "RTX 5090"),
            ("NVIDIA RTX PRO 6000", "RTX PRO 6000"),
            ("AMD Radeon RX 7900 XTX", "RX 7900 XTX"),
            ("AMD Radeon Pro W7900", "Radeon Pro W7900"),
            ("AMD Radeon(TM) Graphics", "Radeon Graphics"),
            ("AMD Radeon(TM) 890M Graphics", "Radeon 890M"),
            ("Intel(R) Arc(TM) A770 Graphics", "Arc A770"),
            ("Intel(R) UHD Graphics 770", "UHD Graphics 770"),
        ];
        for (name, wanted) in names {
            assert_eq!(short(name), wanted);
        }
    }
}
