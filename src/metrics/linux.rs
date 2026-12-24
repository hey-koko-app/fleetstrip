//! Linux readings: /proc and /sys, and NVML for NVIDIA GPUs. Nothing here
//! needs to be root.

use super::nvml::Nvml;
use super::{CoreGroup, CoreKind, LocalSnapshot};
use crate::fleet::ssh::SPARK_EXTRA_WATTS;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// /proc/diskstats counts in these, whatever the disk's own are.
const SECTOR: u64 = 512;

pub struct Sampler {
    pub now: LocalSnapshot,
    nvml: Option<Nvml>,
    last_ticks: Vec<(u64, u64)>,
    /// The kinds of core, fastest first, with the CPUs of each.
    cores: Vec<(CoreKind, Vec<usize>)>,
    /// Files with the bytes received and sent by each network port, and the names of the disks.
    ports: Vec<[PathBuf; 2]>,
    disks: Vec<String>,
    /// Files with a temperature in thousandths of a degree, and with a fan's speed.
    chip_temps: Vec<PathBuf>,
    ssd_temps: Vec<PathBuf>,
    fans: Vec<PathBuf>,
    last_net: Option<(u64, u64)>,
    last_disk: Option<(u64, u64)>,
    last_time: Option<Instant>,
    count: u64,
}

impl Sampler {
    pub fn new() -> Self {
        let nvml = Nvml::open();
        let cpuinfo = text("/proc/cpuinfo");
        let gpu = nvml.as_ref().map(|n| n.name.trim_start_matches("NVIDIA ").to_string());
        let mut s = Self {
            now: LocalSnapshot {
                model: model(&text("/sys/class/dmi/id/sys_vendor"), &text("/sys/class/dmi/id/product_name"))
                    .or_else(|| Some(text("/proc/sys/kernel/hostname").trim().to_string()).filter(|h| !h.is_empty()))
                    .unwrap_or_else(|| "Linux".into()),
                chip: gpu.or_else(|| cpu_name(&cpuinfo)).unwrap_or_else(|| std::env::consts::ARCH.into()),
                gpu_cores: nvml.as_ref().map_or(0, |n| n.cores),
                ..Default::default()
            },
            nvml,
            last_ticks: Vec::new(),
            cores: core_kinds(&cpuinfo, |cpu| number(&format!("/sys/devices/system/cpu/cpu{cpu}/cpu_capacity")).unwrap_or(0)),
            ports: Vec::new(),
            disks: Vec::new(),
            chip_temps: Vec::new(),
            ssd_temps: Vec::new(),
            fans: Vec::new(),
            last_net: None,
            last_disk: None,
            last_time: None,
            count: 0,
        };
        s.sample();
        s
    }

    pub fn sample(&mut self) {
        let t = Instant::now();
        let dt = self.last_time.map(|l| t.duration_since(l).as_secs_f64().max(0.1)).unwrap_or(0.0);
        self.last_time = Some(t);
        // What there is to read changes rarely.
        if self.count % 30 == 0 {
            self.look_for_devices();
            if let Some((total, free)) = disk_space() {
                (self.now.disk_total, self.now.disk_free) = (total, free);
            }
        }
        self.sample_cpu();
        self.sample_gpu();
        let pressure = memory_pressure(&text("/proc/pressure/memory"));
        read_memory(&mut self.now, &text("/proc/meminfo"));
        self.now.mem_pressure = pressure;
        self.sample_network(dt);
        self.sample_disk_io(dt);
        if self.count % 5 == 0 {
            let hottest = |files: &[PathBuf]| files.iter().filter_map(number).max().unwrap_or(0) as f64 / 1000.0;
            self.now.chip_temp = hottest(&self.chip_temps);
            self.now.ssd_temp = hottest(&self.ssd_temps);
        }
        if self.count % 2 == 0 {
            self.now.fan = self.fans.iter().filter_map(number).max().unwrap_or(0) as f64;
        }
        let first = |s: &str| s.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        self.now.uptime = first(&text("/proc/uptime"));
        self.now.load_average = first(&text("/proc/loadavg"));
        if dt > 0.0 {
            let n = &mut self.now;
            n.cpu_history.add(n.cpu);
            n.gpu_history.add(n.gpu);
            n.down_history.add(n.net_down);
            n.up_history.add(n.net_up);
        }
        self.count += 1;
    }

    fn look_for_devices(&mut self) {
        // Physical ports only: what goes through a VPN or a bridge has passed them already.
        self.ports = entries("/sys/class/net")
            .into_iter()
            .filter(|p| p.join("device").exists())
            .map(|p| ["rx_bytes", "tx_bytes"].map(|f| p.join("statistics").join(f)))
            .collect();
        self.disks = entries("/sys/block").into_iter().filter(|p| p.join("device").exists()).filter_map(|p| name(&p)).collect();
        (self.chip_temps, self.ssd_temps, self.fans) = (Vec::new(), Vec::new(), Vec::new());
        for chip in entries("/sys/class/hwmon") {
            let kind = text(chip.join("name"));
            let kind = kind.trim();
            for file in entries(&chip) {
                let Some(f) = name(&file) else { continue };
                if f.starts_with("fan") && f.ends_with("_input") {
                    self.fans.push(file);
                } else if f.starts_with("temp") && f.ends_with("_input") {
                    if kind == "nvme" {
                        // The drive as a whole, and not the parts it also tells of.
                        if f == "temp1_input" {
                            self.ssd_temps.push(file);
                        }
                    } else if ["acpitz", "coretemp", "k10temp", "zenpower", "cpu_thermal"].iter().any(|c| kind.starts_with(c)) {
                        self.chip_temps.push(file);
                    }
                }
            }
        }
    }

    fn sample_cpu(&mut self) {
        let ticks = cpu_ticks(&text("/proc/stat"));
        let mut loads = vec![0.0; ticks.len()];
        let (mut busy_sum, mut all_sum) = (0.0, 0.0);
        if self.last_ticks.len() == ticks.len() {
            for (load, (&(busy, all), &(was_busy, was_all))) in loads.iter_mut().zip(ticks.iter().zip(&self.last_ticks)) {
                if all > was_all && busy >= was_busy {
                    let (b, a) = ((busy - was_busy) as f64, (all - was_all) as f64);
                    *load = (100.0 * b / a).min(100.0);
                    busy_sum += b;
                    all_sum += a;
                }
            }
        }
        self.last_ticks = ticks;
        self.now.cpu = if all_sum > 0.0 { (100.0 * busy_sum / all_sum).min(100.0) } else { 0.0 };
        self.now.groups = if self.cores.iter().map(|c| c.1.len()).sum::<usize>() == loads.len() {
            self.cores.iter().map(|(kind, cpus)| CoreGroup { kind: *kind, loads: cpus.iter().filter_map(|&i| loads.get(i).copied()).collect() }).collect()
        } else {
            vec![CoreGroup { kind: CoreKind::All, loads }]
        };
    }

    fn sample_gpu(&mut self) {
        let Some(nvml) = &self.nvml else { return };
        let r = nvml.read();
        self.now.gpu = r.usage.min(100.0);
        self.now.gpu_memory = r.memory;
        // The whole machine's as the fleet's Sparks are estimated; elsewhere what the GPUs draw.
        self.now.power = if r.unified && r.watts > 0.0 { r.watts + SPARK_EXTRA_WATTS } else { r.watts };
    }

    fn sample_network(&mut self, dt: f64) {
        let sum = |i: usize| self.ports.iter().filter_map(|p| number(&p[i])).sum::<u64>();
        let now = (sum(0), sum(1));
        (self.now.net_down, self.now.net_up) = rates(self.last_net, now, dt);
        self.last_net = Some(now);
    }

    fn sample_disk_io(&mut self, dt: f64) {
        let now = disk_bytes(&text("/proc/diskstats"), &self.disks);
        (self.now.disk_read, self.now.disk_write) = rates(self.last_disk, now, dt);
        self.last_disk = Some(now);
    }
}

fn text(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn number(path: impl AsRef<Path>) -> Option<u64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn entries(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn name(path: &Path) -> Option<String> {
    Some(path.file_name()?.to_str()?.to_string())
}

/// Bytes a second each way; 0 when a port or a disk went, and its count with it.
fn rates(last: Option<(u64, u64)>, now: (u64, u64), dt: f64) -> (f64, f64) {
    let Some(last) = last.filter(|_| dt > 0.0) else { return (0.0, 0.0) };
    let rate = |was: u64, is: u64| if is >= was { (is - was) as f64 / dt } else { 0.0 };
    (rate(last.0, now.0), rate(last.1, now.1))
}

/// (busy, all) ticks of each CPU, by /proc/stat.
fn cpu_ticks(stat: &str) -> Vec<(u64, u64)> {
    stat.lines()
        .filter(|l| l.starts_with("cpu") && !l.starts_with("cpu "))
        .map(|l| {
            // user nice system idle iowait irq softirq steal; guests are counted in user already.
            let v: Vec<u64> = l.split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
            let all: u64 = v.iter().sum();
            let idle = v.get(3).unwrap_or(&0) + v.get(4).unwrap_or(&0);
            (all - idle, all)
        })
        .collect()
}

/// What Arm's cores are told apart by in /proc/cpuinfo, and how fast each is
/// said to be; a CPU without these has cores of one kind.
fn core_kinds(cpuinfo: &str, capacity: impl Fn(usize) -> u64) -> Vec<(CoreKind, Vec<usize>)> {
    let mut parts: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut cpu = 0;
    for l in cpuinfo.lines() {
        let Some((key, value)) = l.split_once(':') else { continue };
        match key.trim() {
            "processor" => cpu = value.trim().parse().unwrap_or(0),
            "CPU part" => parts.entry(value.trim().to_string()).or_default().push(cpu),
            _ => {}
        }
    }
    let mut kinds: Vec<Vec<usize>> = parts.into_values().collect();
    kinds.sort_by_key(|cpus| std::cmp::Reverse(cpus.iter().map(|&c| capacity(c)).max()));
    let names: &[CoreKind] = match kinds.len() {
        2 => &[CoreKind::Performance, CoreKind::Efficiency],
        3 => &[CoreKind::Super, CoreKind::Performance, CoreKind::Efficiency],
        _ => return vec![(CoreKind::All, kinds.into_iter().flatten().collect())],
    };
    names.iter().copied().zip(kinds).collect()
}

fn cpu_name(cpuinfo: &str) -> Option<String> {
    cpuinfo.lines().find_map(|l| l.strip_prefix("model name")).and_then(|l| l.split_once(':')).map(|(_, n)| n.trim().to_string())
}

/// "NVIDIA_DGX_Spark" by NVIDIA -> "DGX Spark". None for what boards say that nobody named.
fn model(vendor: &str, product: &str) -> Option<String> {
    let product = product.trim().replace('_', " ");
    let short = product.strip_prefix(vendor.trim()).unwrap_or(&product).trim();
    let unnamed = short.is_empty() || ["system product name", "to be filled", "default string"].iter().any(|u| short.to_lowercase().starts_with(u));
    (!unnamed).then(|| short.to_string())
}

/// Memory as `free` counts what is used: all but what is available. The
/// kernel's own stands where macOS has wired memory, and zswap's where it has compressed.
fn read_memory(now: &mut LocalSnapshot, meminfo: &str) {
    let kb = |key: &str| {
        let line = meminfo.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'));
        line.and_then(|l| l.split_whitespace().next()?.parse::<f64>().ok()).unwrap_or(0.0) * 1024.0
    };
    now.mem_total = kb("MemTotal");
    let used = (now.mem_total - kb("MemAvailable")).max(0.0);
    now.mem_compressed = kb("Zswap").min(used);
    now.mem_wired = (kb("SUnreclaim") + kb("KernelStack") + kb("PageTables")).min(used - now.mem_compressed);
    now.mem_app = used - now.mem_compressed - now.mem_wired;
    now.swap = (kb("SwapTotal") - kb("SwapFree")).max(0.0);
}

/// How the system copes, as macOS counts it: 1 normally, 2 when some programs
/// spend more than a tenth of their time waiting for memory, 4 when all do.
fn memory_pressure(pressure: &str) -> i32 {
    let waiting = |who: &str| {
        let line = pressure.lines().find_map(|l| l.strip_prefix(who));
        line.and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix("avg10="))?.parse::<f64>().ok()).unwrap_or(0.0)
    };
    if waiting("full") > 10.0 {
        4
    } else if waiting("some") > 10.0 {
        2
    } else {
        1
    }
}

/// Bytes read from and written to `disks` since the system started.
fn disk_bytes(diskstats: &str, disks: &[String]) -> (u64, u64) {
    let mut sum = (0, 0);
    for l in diskstats.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() > 9 && disks.iter().any(|d| d == f[2]) {
            sum.0 += f[5].parse::<u64>().unwrap_or(0) * SECTOR;
            sum.1 += f[9].parse::<u64>().unwrap_or(0) * SECTOR;
        }
    }
    sum
}

/// (total, free) bytes of the file system the user's files are on.
fn disk_space() -> Option<(f64, f64)> {
    let home = std::env::var("HOME").ok().and_then(|h| std::ffi::CString::new(h).ok()).filter(|h| !h.is_empty());
    let path = home.unwrap_or_else(|| c"/".into());
    // SAFETY: a valid path, and statvfs is plain data.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut s) != 0 {
            return None;
        }
        let block = s.f_frsize as f64;
        Some((s.f_blocks as f64 * block, s.f_bavail as f64 * block))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpus_are_read_without_their_sum() {
        let stat = "cpu  9 9 9 9 9 9 9 9 0 0\ncpu0 10 1 5 100 20 1 2 3 4 0\ncpu1 0 0 0 50 0 0 0 0 0 0\nintr 5\n";
        assert_eq!(cpu_ticks(stat), [(22, 142), (0, 50)]);
    }

    #[test]
    fn cores_are_grouped_by_kind_the_fastest_first() {
        let info = "processor\t: 0\nCPU part\t: 0xd87\n\nprocessor\t: 1\nCPU part\t: 0xd85\n\nprocessor\t: 2\nCPU part\t: 0xd87\n";
        let kinds = core_kinds(info, |c| if c == 1 { 1024 } else { 718 });
        assert_eq!(kinds, [(CoreKind::Performance, vec![1]), (CoreKind::Efficiency, vec![0, 2])]);
        assert_eq!(core_kinds("processor : 0\nmodel name : AMD Ryzen 9\n", |_| 0), [(CoreKind::All, vec![])]);
        assert_eq!(cpu_name("processor : 0\nmodel name\t: AMD Ryzen 9\n").as_deref(), Some("AMD Ryzen 9"));
    }

    #[test]
    fn a_machine_goes_by_its_product_name() {
        assert_eq!(model("NVIDIA\n", "NVIDIA_DGX_Spark\n").as_deref(), Some("DGX Spark"));
        assert_eq!(model("ASUS", "System Product Name"), None);
        assert_eq!(model("", ""), None);
    }

    #[test]
    fn used_memory_is_all_but_the_available() {
        let mut m = LocalSnapshot::default();
        read_memory(&mut m, "MemTotal: 1000 kB\nMemFree: 1 kB\nMemAvailable: 400 kB\nSwapTotal: 50 kB\nSwapFree: 20 kB\nKernelStack: 10 kB\nPageTables: 20 kB\nSUnreclaim: 70 kB\n");
        assert_eq!((m.mem_used(), m.mem_wired, m.mem_app, m.swap), (600.0 * 1024.0, 100.0 * 1024.0, 500.0 * 1024.0, 30.0 * 1024.0));
    }

    #[test]
    fn pressure_is_how_long_programs_wait() {
        let of = |some: &str, full: &str| memory_pressure(&format!("some avg10={some} avg60=0.00 avg300=0.00 total=1\nfull avg10={full} avg60=0.00 avg300=0.00 total=1\n"));
        assert_eq!((of("0.00", "0.00"), of("12.50", "3.00"), of("40.00", "30.00"), memory_pressure("")), (1, 2, 4, 1));
    }

    #[test]
    fn only_whole_disks_are_counted() {
        let stats = " 259 0 nvme0n1 10 0 8 1 20 0 16 1 0 1 1\n 259 1 nvme0n1p1 10 0 8 1 20 0 16 1 0 1 1\n";
        assert_eq!(disk_bytes(stats, &["nvme0n1".into()]), (8 * 512, 16 * 512));
        assert_eq!(rates(Some((0, 100)), (50, 0), 0.5), (100.0, 0.0));
    }
}
