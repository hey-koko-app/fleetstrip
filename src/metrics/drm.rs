//! GPUs other than NVIDIA's on Linux, by what their drivers write under
//! /sys/class/drm, which anybody may read: AMD's (amdgpu) all there is, and of
//! Intel's (i915, xe) how busy they are, and what sensors they have.

use super::gpu::{OWN_MEMORY, Reading};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const AMD: &str = "0x1002";
const INTEL: &str = "0x8086";

/// Where the names of AMD's cards are listed, by libdrm, and those of all PCI devices.
const AMD_NAMES: &str = "/usr/share/libdrm/amdgpu.ids";
const PCI_NAMES: [&str; 2] = ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"];

pub struct Card {
    pub name: String,
    device: PathBuf,
    /// Its sensors, if it has any.
    sensors: Option<PathBuf>,
    memory_total: f64,
    /// Intel's do not say how busy they are, but how long each part has slept, in milliseconds.
    asleep: Vec<PathBuf>,
    last: Option<(Instant, Vec<u64>, Option<u64>)>,
}

fn text(path: impl AsRef<Path>) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_string())
}

fn number(path: impl AsRef<Path>) -> Option<f64> {
    text(path)?.parse().ok()
}

fn entries(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    all.sort();
    all
}

fn called(path: &Path, start: &str) -> bool {
    path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(start)).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

impl Card {
    /// The card with the most memory. None without any of AMD's or Intel's.
    pub fn open() -> Option<Self> {
        let names = |path: &str| fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let pci = || PCI_NAMES.iter().map(|p| names(p)).find(|t| !t.is_empty()).unwrap_or_default();
        Self::find(Path::new("/sys/class/drm"), &names(AMD_NAMES), pci)
    }

    fn find(drm: &Path, amd_names: &str, pci_names: impl FnOnce() -> String) -> Option<Self> {
        let cards = entries(drm).into_iter().filter(|p| called(p, "card")).filter_map(|p| Self::at(&p));
        let mut card = cards.max_by(|a, b| a.memory_total.total_cmp(&b.memory_total))?;
        let id = |name: &str| text(card.device.join(name)).unwrap_or_default().trim_start_matches("0x").to_lowercase();
        let (vendor, device, revision) = (id("vendor"), id("device"), id("revision"));
        let own = text(card.device.join("product_name")).filter(|n| !n.is_empty());
        let named = own.or_else(|| amd_name(amd_names, &device, &revision)).or_else(|| pci_name(&pci_names(), &vendor, &device));
        card.name = named.unwrap_or_else(|| if vendor == AMD[2..] { "AMD Radeon Graphics" } else { "Intel Graphics" }.into());
        Some(card)
    }

    fn at(card: &Path) -> Option<Self> {
        let device = card.join("device");
        let vendor = text(device.join("vendor"))?;
        let mut asleep = Vec::new();
        if vendor == INTEL {
            // By i915 and by xe, on kernels old and new.
            let of_i915 = entries(card.join("gt")).into_iter().map(|gt| gt.join("rc6_residency_ms"));
            let tiles = entries(&device).into_iter().filter(|p| called(p, "tile")).flat_map(entries);
            let of_xe = tiles.filter(|p| called(p, "gt")).map(|gt| gt.join("gtidle/idle_residency_ms"));
            asleep = of_i915.chain(of_xe).filter(|p| p.is_file()).collect();
            if asleep.is_empty() {
                asleep = vec![card.join("power/rc6_residency_ms")];
            }
        }
        let busy = device.join("gpu_busy_percent");
        if !(vendor == AMD && busy.is_file() || asleep.iter().any(|p| p.is_file())) {
            return None;
        }
        let sensors = entries(device.join("hwmon")).into_iter().next();
        let memory_total = number(device.join("mem_info_vram_total")).unwrap_or(0.0);
        Some(Self { name: String::new(), device, sensors, memory_total, asleep, last: None })
    }

    pub fn own_memory(&self) -> bool {
        self.memory_total >= OWN_MEMORY
    }

    pub fn read(&mut self) -> Reading {
        self.read_at(Instant::now())
    }

    fn read_at(&mut self, now: Instant) -> Reading {
        let sensor = |name: &str| self.sensors.as_ref().and_then(|s| number(s.join(name)));
        let of = |name: &str| number(self.device.join(name));
        // Every second or so, how much longer it slept and how much more it used.
        let asleep: Vec<u64> = self.asleep.iter().map(|p| number(p).unwrap_or(0.0) as u64).collect();
        let used = sensor("energy1_input").map(|e| e as u64);
        let (mut usage, mut watts) = (of("gpu_busy_percent").unwrap_or(0.0), sensor("power1_average").or_else(|| sensor("power1_input")).unwrap_or(0.0) / 1e6);
        if let Some((then, slept, energy)) = &self.last {
            let gone = now.duration_since(*then).as_secs_f64().max(0.001);
            let awake = asleep.iter().zip(slept).filter(|(is, was)| is >= was).map(|(is, was)| 100.0 - (is - was) as f64 / gone / 10.0);
            usage = awake.fold(usage, f64::max).clamp(0.0, 100.0);
            if let (0.0, Some(is), Some(was)) = (watts, used, energy) {
                // In millionths of a joule; the count may start over.
                watts = is.saturating_sub(*was) as f64 / 1e6 / gone;
            }
        }
        // Of the whole, or of the first part that has a sensor.
        let temperature = (1..=3).find_map(|n| sensor(&format!("temp{n}_input"))).unwrap_or(0.0) / 1000.0;
        let own = self.own_memory();
        let memory = of("mem_info_vram_used").unwrap_or(0.0) + if own { 0.0 } else { of("mem_info_gtt_used").unwrap_or(0.0) };
        let fan = sensor("fan1_input").unwrap_or(0.0);
        self.last = Some((now, asleep, used));
        Reading { usage, temperature, watts, fan, memory, memory_total: if own { self.memory_total } else { 0.0 }, unified: !own }
    }
}

/// A card's name in libdrm's list: "744C, C8, AMD Radeon RX 7900 XTX".
fn amd_name(list: &str, device: &str, revision: &str) -> Option<String> {
    let number = |s: &str| u32::from_str_radix(s.trim(), 16).ok();
    let wanted = (number(device)?, number(revision)?);
    list.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
        let mut parts = l.splitn(3, ',');
        let id = (number(parts.next()?)?, number(parts.next()?)?);
        (id == wanted).then(|| parts.next().map(|n| n.trim().to_string()))?
    })
}

/// A device's name in the list of PCI's, where a card's own is in brackets:
/// "DG2 [Arc A770]" -> "Intel Arc A770".
fn pci_name(list: &str, vendor: &str, device: &str) -> Option<String> {
    let mut lines = list.lines().skip_while(|l| !l.starts_with(vendor)).skip(1).take_while(|l| l.starts_with('\t') || l.starts_with('#') || l.is_empty());
    let line = lines.find_map(|l| l.strip_prefix('\t')?.strip_prefix(device))?.trim();
    let name = line.split_once('[').and_then(|(_, n)| n.split_once(']')).map_or(line, |(n, _)| n);
    // Of several cards of one number, the first.
    let name = name.split('/').next().unwrap_or(name).trim();
    let maker = if vendor == &AMD[2..] { "AMD" } else { "Intel" };
    Some(if name.starts_with(maker) { name.to_string() } else { format!("{maker} {name}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A folder like /sys/class/drm, gone after the test.
    struct Drm(PathBuf);

    impl Drm {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("fleetstrip-drm-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn write(&self, files: &[(&str, &str)]) {
            for (path, text) in files {
                let path = self.0.join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, format!("{text}\n")).unwrap();
            }
        }
    }

    impl Drop for Drm {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn amd_cards_tell_all_there_is() {
        let drm = Drm::new("amd");
        drm.write(&[
            // A chip's own, with little memory set aside, and a card.
            ("card0/device/vendor", "0x1002"),
            ("card0/device/device", "0x13c0"),
            ("card0/device/gpu_busy_percent", "3"),
            ("card0/device/mem_info_vram_total", "536870912"),
            ("card1/device/vendor", "0x1002"),
            ("card1/device/device", "0x744c"),
            ("card1/device/revision", "0xc8"),
            ("card1/device/gpu_busy_percent", "87"),
            ("card1/device/mem_info_vram_total", "25753026560"),
            ("card1/device/mem_info_vram_used", "8589934592"),
            ("card1/device/mem_info_gtt_used", "1000000"),
            ("card1/device/hwmon/hwmon4/temp1_input", "61000"),
            ("card1/device/hwmon/hwmon4/temp2_input", "78000"),
            ("card1/device/hwmon/hwmon4/power1_average", "315000000"),
            ("card1/device/hwmon/hwmon4/fan1_input", "1450"),
            ("card1-DP-1/status", "connected"),
        ]);
        let names = "# List\n1.0.0\n744C,\tC4,\tAMD Radeon RX 7900 XT\n744C,\tC8,\tAMD Radeon RX 7900 XTX\n";
        let mut card = Card::find(&drm.0, names, String::new).unwrap();
        assert_eq!((card.name.as_str(), card.own_memory()), ("AMD Radeon RX 7900 XTX", true));
        let wanted = Reading { usage: 87.0, temperature: 61.0, watts: 315.0, fan: 1450.0, memory: 8589934592.0, memory_total: 25753026560.0, unified: false };
        assert_eq!(card.read(), wanted);
    }

    #[test]
    fn a_chips_own_gpu_shares_the_systems_memory() {
        let drm = Drm::new("apu");
        drm.write(&[
            ("card0/device/vendor", "0x1002"),
            ("card0/device/device", "0x150e"),
            ("card0/device/gpu_busy_percent", "12"),
            ("card0/device/mem_info_vram_total", "536870912"),
            ("card0/device/mem_info_vram_used", "300"),
            ("card0/device/mem_info_gtt_used", "700"),
        ]);
        let pci = "1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t150e  Strix [Radeon 880M / 890M]\n10de  NVIDIA Corporation\n\t150e  None of these\n";
        let mut card = Card::find(&drm.0, "", || pci.into()).unwrap();
        assert_eq!((card.name.as_str(), card.own_memory()), ("AMD Radeon 880M", false));
        let r = card.read();
        assert_eq!((r.usage, r.memory, r.memory_total, r.unified), (12.0, 1000.0, 0.0, true));
    }

    #[test]
    fn intels_are_busy_when_they_do_not_sleep() {
        let drm = Drm::new("intel");
        drm.write(&[
            ("card0/device/vendor", "0x8086"),
            ("card0/device/device", "0x56a0"),
            ("card0/gt/gt0/rc6_residency_ms", "10000"),
            ("card0/gt/gt1/rc6_residency_ms", "10000"),
            ("card0/device/hwmon/hwmon2/energy1_input", "5000000"),
        ]);
        let pci = "8086  Intel Corporation\n\t56a0  DG2 [Arc A770]\n\t\t8086 1020  A card of theirs\n";
        let mut card = Card::find(&drm.0, "", || pci.into()).unwrap();
        assert_eq!(card.name, "Intel Arc A770");
        let start = Instant::now();
        assert_eq!(card.read_at(start).usage, 0.0);
        drm.write(&[
            ("card0/gt/gt0/rc6_residency_ms", "10500"),
            ("card0/gt/gt1/rc6_residency_ms", "12000"),
            ("card0/device/hwmon/hwmon2/energy1_input", "95000000"),
        ]);
        let r = card.read_at(start + Duration::from_secs(2));
        assert_eq!((r.usage, r.watts), (75.0, 45.0));
        // By the xe driver.
        let drm = Drm::new("xe");
        drm.write(&[("card1/device/vendor", "0x8086"), ("card1/device/tile0/gt0/gtidle/idle_residency_ms", "0")]);
        let mut card = Card::find(&drm.0, "", String::new).unwrap();
        assert_eq!(card.name, "Intel Graphics");
        assert_eq!((card.read_at(start).usage, card.read_at(start + Duration::from_secs(1)).usage), (0.0, 100.0));
    }

    #[test]
    fn others_are_left_out() {
        let drm = Drm::new("others");
        assert!(Card::find(&drm.0, "", String::new).is_none());
        drm.write(&[("card0/device/vendor", "0x10de"), ("card1/device/vendor", "0x1002"), ("card2/device/vendor", "0x8086")]);
        assert!(Card::find(&drm.0, "", String::new).is_none());
    }
}
