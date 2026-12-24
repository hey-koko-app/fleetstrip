//! Windows readings: the kernel's own counts, the network ports and disks, and
//! NVML for NVIDIA GPUs or the kernel's counts for others. Nothing here needs
//! an administrator. Windows tells the temperature of the CPU and the speed of
//! its fans to drivers only, so those shown are the GPU's.

use super::gpu::Gpu;
use super::wddm::Card;
use super::{CoreGroup, CoreKind, LocalSnapshot, model, rates};
use crate::platform::windows::{Handle, registry_text, wide};
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessorPerformanceInformation};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_ROW2};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY, STORAGE_TEMPERATURE_DATA_DESCRIPTOR, STORAGE_TEMPERATURE_INFO,
    StorageDeviceTemperatureProperty,
};
use windows_sys::Win32::System::Memory::{CreateMemoryResourceNotification, LowMemoryResourceNotification, QueryMemoryResourceNotification};
use windows_sys::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW, K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;

/// The most CPUs Windows tells of at once: those of one processor group.
const CPUS: usize = 64;
/// How many disks are looked for.
const DISKS: usize = 16;

pub struct Sampler {
    pub now: LocalSnapshot,
    gpu: Option<Gpu>,
    /// The same GPU, for the speed of its fan, which NVML does not tell.
    card: Option<Card>,
    last_ticks: Vec<(u64, u64)>,
    disks: Vec<Handle>,
    /// Signalled while Windows is short of memory.
    low_memory: Option<Handle>,
    last_net: Option<(u64, u64)>,
    last_disk: Option<(u64, u64)>,
    last_time: Option<Instant>,
    count: u64,
}

impl Sampler {
    pub fn new() -> Self {
        let gpu = Gpu::open();
        let card = gpu.as_ref().filter(|g| matches!(g, Gpu::Nvidia(_))).and_then(|g| Card::called(g.name()));
        let bios = |name| registry_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", name).unwrap_or_default();
        let cpu = registry_text(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString");
        let chip = gpu.as_ref().and_then(Gpu::chip);
        // SAFETY: makes a handle, closed when it goes.
        let low = unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) };
        let mut s = Self {
            now: LocalSnapshot {
                model: model(&bios("SystemManufacturer"), &bios("SystemProductName"))
                    .or_else(|| std::env::var("COMPUTERNAME").ok().filter(|n| !n.is_empty()))
                    .unwrap_or_else(|| "Windows".into()),
                chip: chip.or(cpu).unwrap_or_else(|| std::env::consts::ARCH.into()),
                gpu_cores: gpu.as_ref().map_or(0, Gpu::cores),
                ..Default::default()
            },
            gpu,
            card,
            last_ticks: Vec::new(),
            disks: Vec::new(),
            low_memory: (!low.is_null()).then_some(Handle(low)),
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
            self.disks = (0..DISKS).filter_map(disk).collect();
            if let Some((total, free)) = disk_space() {
                (self.now.disk_total, self.now.disk_free) = (total, free);
            }
        }
        self.sample_cpu(dt);
        self.sample_gpu();
        self.sample_memory();
        let now = network_bytes();
        (self.now.net_down, self.now.net_up) = rates(self.last_net, now, dt);
        self.last_net = Some(now);
        let now = self.disks.iter().filter_map(disk_bytes).fold((0, 0), |sum, d| (sum.0 + d.0, sum.1 + d.1));
        (self.now.disk_read, self.now.disk_write) = rates(self.last_disk, now, dt);
        self.last_disk = Some(now);
        if self.count % 5 == 0 {
            self.now.ssd_temp = self.disks.iter().filter_map(disk_temperature).fold(0.0, f64::max);
        }
        // SAFETY: only reads a counter.
        self.now.uptime = unsafe { GetTickCount64() } as f64 / 1000.0;
        if dt > 0.0 {
            let n = &mut self.now;
            n.cpu_history.add(n.cpu);
            n.gpu_history.add(n.gpu);
            n.down_history.add(n.net_down);
            n.up_history.add(n.net_up);
        }
        self.count += 1;
    }

    fn sample_cpu(&mut self, dt: f64) {
        let ticks = cpu_ticks();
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
        self.now.load_average = averaged(self.now.load_average, loads.iter().sum::<f64>() / 100.0, dt);
        self.now.groups = vec![CoreGroup { kind: CoreKind::All, loads }];
    }

    fn sample_gpu(&mut self) {
        let Some(gpu) = &mut self.gpu else { return };
        let r = gpu.read();
        self.now.read_gpu(gpu.name(), &r);
        self.now.power = r.watts;
        self.now.chip_temp = r.temperature;
        if self.count % 2 == 0 {
            self.now.fan = self.card.as_ref().map_or(r.fan, |c| c.sensors().fan);
        }
    }

    /// Memory in use as Task Manager counts it. What the kernel cannot page out stands where macOS has wired memory.
    fn sample_memory(&mut self) {
        let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let mut kernel = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
        let mut in_use = 0usize;
        let mut low = 0;
        // SAFETY: each writes to a place of the size said; the callback adds to `in_use` before it returns.
        unsafe {
            if GlobalMemoryStatusEx(&mut memory) == 0 || K32GetPerformanceInfo(&mut kernel, kernel.cb) == 0 {
                return;
            }
            K32EnumPageFilesW(Some(add_page_file), (&raw mut in_use).cast());
            if let Some(l) = &self.low_memory {
                QueryMemoryResourceNotification(l.0, &mut low);
            }
        }
        let used = memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys) as f64;
        let n = &mut self.now;
        n.mem_total = memory.ullTotalPhys as f64;
        n.mem_wired = ((kernel.KernelNonpaged * kernel.PageSize) as f64).min(used);
        n.mem_app = used - n.mem_wired;
        n.swap = (in_use * kernel.PageSize) as f64;
        n.mem_pressure = if low != 0 { 2 } else { 1 };
    }
}

extern "system" fn add_page_file(sum: *mut std::ffi::c_void, file: *mut ENUM_PAGE_FILE_INFORMATION, _name: *const u16) -> i32 {
    // SAFETY: `sum` is the count `sample_memory` passed, and `file` what Windows tells of.
    unsafe { *sum.cast::<usize>() += (*file).TotalInUse };
    1
}

/// Windows counts no load. This is how many CPUs were busy, averaged over a
/// minute the way Unix averages its own, without what waits for a CPU.
fn averaged(before: f64, busy: f64, dt: f64) -> f64 {
    let keep = (-dt / 60.0).exp();
    before * keep + busy * (1.0 - keep)
}

/// (busy, all) time of each CPU.
fn cpu_ticks() -> Vec<(u64, u64)> {
    let mut cpus = [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); CPUS];
    let mut size = 0;
    // SAFETY: as much room as said.
    let status = unsafe { NtQuerySystemInformation(SystemProcessorPerformanceInformation, cpus.as_mut_ptr().cast(), size_of_val(&cpus) as u32, &mut size) };
    if status < 0 {
        return Vec::new();
    }
    // The kernel's time has the idle time in it.
    let ticks = |c: &SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION| {
        let all = (c.KernelTime + c.UserTime) as u64;
        (all.saturating_sub(c.IdleTime as u64), all)
    };
    cpus.iter().take(size as usize / size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>()).map(ticks).collect()
}

/// Bytes received and sent by the physical ports: what goes through a VPN or a virtual switch has passed them already.
fn network_bytes() -> (u64, u64) {
    /// HardwareInterface, and FilterInterface: a layer over a port, which counts the same bytes again.
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    let mut table = null_mut();
    // SAFETY: the table has as many rows as it says, and is freed after it is read.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return (0, 0);
        }
        let rows: &[MIB_IF_ROW2] = std::slice::from_raw_parts((&raw const (*table).Table).cast(), (*table).NumEntries as usize);
        let ports = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE);
        let sum = ports.fold((0, 0), |sum, r| (sum.0 + r.InOctets, sum.1 + r.OutOctets));
        FreeMibTable(table.cast());
        sum
    }
}

/// The disk of this number, to ask about only: that takes no rights.
fn disk(number: usize) -> Option<Handle> {
    let path = wide(format!(r"\\.\PhysicalDrive{number}"));
    // SAFETY: a valid path.
    let file = unsafe { CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
    (file != INVALID_HANDLE_VALUE).then_some(Handle(file))
}

/// Bytes read from and written to a disk since the system started.
fn disk_bytes(disk: &Handle) -> Option<(u64, u64)> {
    let (mut p, mut size) = (DISK_PERFORMANCE::default(), 0);
    // SAFETY: an open disk, and as much room as said.
    let ok = unsafe { DeviceIoControl(disk.0, IOCTL_DISK_PERFORMANCE, null(), 0, (&raw mut p).cast(), size_of_val(&p) as u32, &mut size, null_mut()) };
    (ok != 0).then_some((p.BytesRead as u64, p.BytesWritten as u64))
}

/// A disk's temperature in degrees Celsius, where it tells: NVMe ones do.
fn disk_temperature(disk: &Handle) -> Option<f64> {
    /// The descriptor with room for more sensors after its one.
    #[repr(C)]
    struct Told {
        first: STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
        _more: [STORAGE_TEMPERATURE_INFO; 15],
    }
    let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceTemperatureProperty, QueryType: PropertyStandardQuery, ..Default::default() };
    let mut size = 0;
    // SAFETY: an open disk, a question and as much room as said; an answer is plain numbers.
    let told = unsafe {
        let mut told: Told = std::mem::zeroed();
        let ok = DeviceIoControl(disk.0, IOCTL_STORAGE_QUERY_PROPERTY, (&raw const query).cast(), size_of_val(&query) as u32, (&raw mut told).cast(), size_of_val(&told) as u32, &mut size, null_mut());
        (ok != 0 && told.first.InfoCount > 0).then_some(told)?
    };
    // The first is of the drive as a whole.
    Some(told.first.TemperatureInfo[0].Temperature as f64).filter(|t| (1.0..150.0).contains(t))
}

/// (total, free) bytes of the disk the user's files are on.
fn disk_space() -> Option<(f64, f64)> {
    let home = crate::config::home().unwrap_or_else(|| r"C:\".into());
    let (mut free, mut total) = (0, 0);
    // SAFETY: a valid path, and places for two numbers.
    let ok = unsafe { GetDiskFreeSpaceExW(wide(home).as_ptr(), &mut free, &mut total, null_mut()) };
    (ok != 0).then_some((total as f64, free as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_load_nears_the_cpus_busy() {
        let minute = (0..60).fold(0.0, |load, _| averaged(load, 8.0, 1.0));
        assert!((minute - 8.0 * (1.0 - (-1.0f64).exp())).abs() < 1e-9);
        assert_eq!(averaged(3.0, 8.0, 0.0), 3.0);
    }

    #[test]
    fn this_machine_is_read() {
        let mut s = Sampler::new();
        std::thread::sleep(std::time::Duration::from_millis(200));
        s.sample();
        let n = &s.now;
        assert!(n.mem_total > 1e9 && n.mem_used() > 0.0 && n.mem_used() < n.mem_total);
        assert!(n.disk_total > n.disk_free && n.disk_free > 0.0);
        assert!((0.0..=100.0).contains(&n.cpu) && !n.groups[0].loads.is_empty());
        assert!(n.uptime > 0.0 && !n.model.is_empty() && !n.chip.is_empty());
    }
}
