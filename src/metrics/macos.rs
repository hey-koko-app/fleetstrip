//! macOS readings: Mach host statistics, sysctl, the IOKit registry, the SMC and
//! the Apple Silicon temperature sensors. Nothing here needs administrator rights.

#![allow(deprecated)] // libc marks the Mach calls deprecated in favour of the mach2 crate.

use super::{CoreGroup, CoreKind, LocalSnapshot};
use crate::platform::macos::cf;
use crate::platform::macos::iokit::{self, Smc, Thermometers};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::time::Instant;

pub struct Sampler {
    pub now: LocalSnapshot,
    smc: Option<Smc>,
    thermometers: Option<Thermometers>,
    last_ticks: Vec<(u64, u64)>,
    last_net: Option<(u64, u64)>,
    /// Interface indexes of the physical network ports.
    ports: Vec<u32>,
    accelerators: Vec<iokit::Obj>,
    disks: Vec<iokit::Obj>,
    last_disk: Option<(u64, u64)>,
    last_time: Option<Instant>,
    count: u64,
    /// Cluster letter ("E", "P", "M") of each logical CPU.
    clusters: HashMap<usize, u8>,
    page_size: f64,
}

impl Sampler {
    pub fn new() -> Self {
        let mut s = Self {
            now: LocalSnapshot::default(),
            smc: Smc::open(),
            thermometers: Thermometers::open(),
            last_ticks: Vec::new(),
            last_net: None,
            ports: Vec::new(),
            accelerators: Vec::new(),
            disks: Vec::new(),
            last_disk: None,
            last_time: None,
            count: 0,
            clusters: read_clusters(),
            // SAFETY: plain query.
            page_size: unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64,
        };
        s.now.chip = sysctl_string("machdep.cpu.brand_string").unwrap_or_else(|| "Apple".into());
        s.now.model = product_name();
        s.now.mem_total = sysctl_value::<u64>("hw.memsize").unwrap_or(0) as f64;
        s.sample();
        s
    }

    pub fn sample(&mut self) {
        let t = Instant::now();
        let dt = self.last_time.map(|l| t.duration_since(l).as_secs_f64().max(0.1)).unwrap_or(0.0);
        self.last_time = Some(t);
        self.refresh_services();
        self.sample_cpu();
        self.sample_gpu();
        self.sample_memory();
        self.sample_network(dt);
        self.sample_disk_io(dt);
        // The temperature sensors take tens of milliseconds to read and change slowly.
        if self.count % 5 == 0 {
            if let Some(th) = &self.thermometers {
                self.now.chip_temp = th.chip();
                self.now.ssd_temp = th.ssd();
            }
        }
        if self.count % 2 == 0 {
            if let Some(smc) = &self.smc {
                self.now.power = smc.float("PSTR");
                self.now.fan = smc.float("F0Ac");
            }
        }
        if self.count % 30 == 0 {
            self.sample_disk_space();
        }
        if let Some(boot) = sysctl_value::<libc::timeval>("kern.boottime") {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            self.now.uptime = now - boot.tv_sec as f64;
        }
        let mut load = [0f64; 3];
        // SAFETY: the buffer holds three values.
        if unsafe { libc::getloadavg(load.as_mut_ptr(), 3) } == 3 {
            self.now.load_average = load[0];
        }
        if dt > 0.0 {
            let n = &mut self.now;
            n.cpu_history.add(n.cpu);
            n.gpu_history.add(n.gpu);
            n.down_history.add(n.net_down);
            n.up_history.add(n.net_up);
        }
        self.count += 1;
    }

    fn sample_cpu(&mut self) {
        let mut n: libc::natural_t = 0;
        let mut info: libc::processor_info_array_t = std::ptr::null_mut();
        let mut info_count: libc::mach_msg_type_number_t = 0;
        // SAFETY: the kernel allocates `info`; we free it below.
        let r = unsafe {
            libc::host_processor_info(libc::mach_host_self(), libc::PROCESSOR_CPU_LOAD_INFO, &mut n, &mut info, &mut info_count)
        };
        if r != libc::KERN_SUCCESS || info.is_null() {
            return;
        }
        let states = libc::CPU_STATE_MAX as usize;
        // SAFETY: the kernel returned n * CPU_STATE_MAX integers.
        let raw = unsafe { std::slice::from_raw_parts(info, n as usize * states) };
        let ticks: Vec<(u64, u64)> = (0..n as usize)
            .map(|i| {
                let v = |s: i32| raw[i * states + s as usize] as u32 as u64;
                let busy = v(libc::CPU_STATE_USER) + v(libc::CPU_STATE_SYSTEM) + v(libc::CPU_STATE_NICE);
                (busy, busy + v(libc::CPU_STATE_IDLE))
            })
            .collect();
        // SAFETY: freeing what host_processor_info allocated in our task.
        unsafe {
            libc::vm_deallocate(
                libc::mach_task_self(),
                info as libc::vm_address_t,
                info_count as libc::vm_size_t * std::mem::size_of::<libc::integer_t>(),
            )
        };

        let mut loads = vec![0.0; ticks.len()];
        let (mut busy_sum, mut all_sum) = (0.0, 0.0);
        if self.last_ticks.len() == ticks.len() {
            for (i, (&(busy, all), &(lb, la))) in ticks.iter().zip(&self.last_ticks).enumerate() {
                if all > la && busy >= lb {
                    let (b, a) = ((busy - lb) as f64, (all - la) as f64);
                    loads[i] = 100.0 * b / a;
                    busy_sum += b;
                    all_sum += a;
                }
            }
        }
        self.last_ticks = ticks;
        self.now.cpu = if all_sum > 0.0 { 100.0 * busy_sum / all_sum } else { 0.0 };

        // Fastest cluster first. With three kinds of core, "P" holds the super cores.
        let three = self.clusters.values().any(|&c| c == b'M');
        let kinds: &[(u8, CoreKind)] = if three {
            &[(b'P', CoreKind::Super), (b'M', CoreKind::Performance), (b'E', CoreKind::Efficiency)]
        } else {
            &[(b'P', CoreKind::Performance), (b'E', CoreKind::Efficiency)]
        };
        let mut groups: Vec<CoreGroup> = kinds
            .iter()
            .filter_map(|&(key, kind)| {
                let l: Vec<f64> = (0..loads.len()).filter(|i| self.clusters.get(i) == Some(&key)).map(|i| loads[i]).collect();
                (!l.is_empty()).then_some(CoreGroup { kind, loads: l })
            })
            .collect();
        if groups.iter().map(|g| g.loads.len()).sum::<usize>() != loads.len() {
            groups = vec![CoreGroup { kind: CoreKind::All, loads }];
        }
        self.now.groups = groups;
    }

    /// The GPU and disk services are looked up again only now and then; reading a
    /// property of a known service is much cheaper than searching the registry.
    fn refresh_services(&mut self) {
        if self.count % 30 == 0 {
            self.accelerators = iokit::services("IOAccelerator");
            self.disks = iokit::services("IOBlockStorageDriver");
        }
    }

    fn sample_gpu(&mut self) {
        let (mut use_, mut mem) = (0.0f64, 0.0);
        for g in &self.accelerators {
            if let Some(stats) = g.property("PerformanceStatistics") {
                use_ = use_.max(cf::to_f64(cf::get(stats.ptr(), "Device Utilization %")).unwrap_or(0.0));
                mem += cf::to_f64(cf::get(stats.ptr(), "In use system memory")).unwrap_or(0.0);
            }
            if self.now.gpu_cores == 0 {
                if let Some(c) = g.property("gpu-core-count").and_then(|c| cf::to_i64(c.ptr())) {
                    self.now.gpu_cores = c as u32;
                }
            }
        }
        self.now.gpu = use_.min(100.0);
        self.now.gpu_memory = mem;
    }

    fn sample_memory(&mut self) {
        // SAFETY: vm_statistics64 is plain data; the count is its size in integers.
        let mut vm: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut n = (std::mem::size_of::<libc::vm_statistics64>() / std::mem::size_of::<libc::integer_t>()) as u32;
        let r = unsafe {
            libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, &mut vm as *mut _ as *mut libc::integer_t, &mut n)
        };
        if r == libc::KERN_SUCCESS {
            let page = self.page_size;
            self.now.mem_app = (vm.internal_page_count as f64 - vm.purgeable_count as f64).max(0.0) * page;
            self.now.mem_wired = vm.wire_count as f64 * page;
            self.now.mem_compressed = vm.compressor_page_count as f64 * page;
        }
        if let Some(swap) = sysctl_value::<libc::xsw_usage>("vm.swapusage") {
            self.now.swap = swap.xsu_used as f64;
        }
        if let Some(level) = sysctl_value::<i32>("kern.memorystatus_vm_pressure_level") {
            self.now.mem_pressure = level;
        }
    }

    /// Physical ports only ("en…"): VPN and bridge traffic already passes through them.
    /// Each port is asked for its own counters; dumping every interface (there are
    /// dozens of virtual ones) costs far more.
    fn sample_network(&mut self, dt: f64) {
        if self.count % 30 == 0 {
            self.ports = physical_ports();
        }
        let (mut down, mut up) = (0u64, 0u64);
        for &index in &self.ports {
            let mut mib = [libc::CTL_NET, libc::PF_LINK, libc::NETLINK_GENERIC, libc::IFMIB_IFDATA, index as i32, libc::IFDATA_GENERAL];
            // SAFETY: ifmibdata is plain data and the buffer is exactly one of it.
            let mut data: libc::ifmibdata = unsafe { std::mem::zeroed() };
            let mut len = std::mem::size_of::<libc::ifmibdata>();
            let r = unsafe {
                libc::sysctl(mib.as_mut_ptr(), 6, &mut data as *mut _ as *mut _, &mut len, std::ptr::null_mut(), 0)
            };
            if r == 0 {
                down += data.ifmd_data.ifi_ibytes;
                up += data.ifmd_data.ifi_obytes;
            }
        }
        if let (Some((ld, lu)), true) = (self.last_net, dt > 0.0) {
            self.now.net_down = if down >= ld { (down - ld) as f64 / dt } else { 0.0 };
            self.now.net_up = if up >= lu { (up - lu) as f64 / dt } else { 0.0 };
        }
        self.last_net = Some((down, up));
    }

    fn sample_disk_io(&mut self, dt: f64) {
        let (mut r, mut w) = (0u64, 0u64);
        for d in &self.disks {
            if let Some(s) = d.property("Statistics") {
                r += cf::to_i64(cf::get(s.ptr(), "Bytes (Read)")).unwrap_or(0).max(0) as u64;
                w += cf::to_i64(cf::get(s.ptr(), "Bytes (Write)")).unwrap_or(0).max(0) as u64;
            }
        }
        if let (Some((lr, lw)), true) = (self.last_disk, dt > 0.0) {
            self.now.disk_read = if r >= lr { (r - lr) as f64 / dt } else { 0.0 };
            self.now.disk_write = if w >= lw { (w - lw) as f64 / dt } else { 0.0 };
        }
        self.last_disk = Some((r, w));
    }

    /// The figure Finder shows: free space including what macOS can purge on demand.
    fn sample_disk_space(&mut self) {
        // This runs off the main thread, which has no autorelease pool of its own.
        if let Some((total, free)) = objc2::rc::autoreleasepool(|_| disk_space()) {
            self.now.disk_total = total;
            self.now.disk_free = free;
        }
    }
}

/// (total, available for important use) bytes of the data volume.
fn disk_space() -> Option<(f64, f64)> {
    use objc2_foundation::{NSArray, NSNumber, NSString, NSURL};
    use objc2_foundation::{NSURLVolumeAvailableCapacityForImportantUsageKey, NSURLVolumeTotalCapacityKey};
    let url = NSURL::fileURLWithPath(&NSString::from_str("/System/Volumes/Data"));
    // SAFETY: the keys are framework constants.
    let (total_key, free_key) = unsafe { (NSURLVolumeTotalCapacityKey, NSURLVolumeAvailableCapacityForImportantUsageKey) };
    let keys = NSArray::from_slice(&[total_key, free_key]);
    let values = url.resourceValuesForKeys_error(&keys).ok()?;
    let read = |k: &NSString| values.objectForKey(k).and_then(|v| v.downcast::<NSNumber>().ok()).map(|n| n.as_f64());
    Some((read(total_key)?, read(free_key)?))
}

/// Interface indexes of the "en…" ports (Ethernet, Wi-Fi, Thunderbolt Ethernet).
fn physical_ports() -> Vec<u32> {
    let mut out = Vec::new();
    // SAFETY: the list is terminated by an entry with index 0 and freed below.
    unsafe {
        let list = libc::if_nameindex();
        if list.is_null() {
            return out;
        }
        let mut p = list;
        while (*p).if_index != 0 && !(*p).if_name.is_null() {
            if CStr::from_ptr((*p).if_name).to_bytes().starts_with(b"en") {
                out.push((*p).if_index);
            }
            p = p.add(1);
        }
        libc::if_freenameindex(list);
    }
    out
}

/// E (efficiency), P (performance) or M (with three kinds) per logical CPU.
fn read_clusters() -> HashMap<usize, u8> {
    let mut out = HashMap::new();
    let Some(cpus) = iokit::entry("IODeviceTree:/cpus") else { return out };
    for e in cpus.children("IODeviceTree") {
        let Some(letter) = e.property("cluster-type").and_then(|d| cf::to_bytes(d.ptr())).and_then(|d| d.first().copied())
        else {
            continue;
        };
        let id = e.property("logical-cpu-id").and_then(|v| {
            cf::to_i64(v.ptr()).map(|n| n as usize).or_else(|| cf::to_bytes(v.ptr()).and_then(|d| d.first().map(|&b| b as usize)))
        });
        if let Some(id) = id {
            out.insert(id, letter);
        }
    }
    out
}

/// "Mac mini (2026)" -> "Mac mini".
fn product_name() -> String {
    iokit::entry("IODeviceTree:/product")
        .and_then(|e| e.property("product-name"))
        .and_then(|d| cf::to_bytes(d.ptr()))
        .map(|d| {
            let end = d.iter().position(|&b| b == 0).unwrap_or(d.len());
            let s = String::from_utf8_lossy(&d[..end]).into_owned();
            s.split(" (").next().unwrap_or(&s).to_string()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into())
}

fn sysctl_value<T: Copy>(name: &str) -> Option<T> {
    let n = CString::new(name).ok()?;
    let mut v = std::mem::MaybeUninit::<T>::zeroed();
    let mut size = std::mem::size_of::<T>();
    // SAFETY: the buffer is exactly one T.
    let r = unsafe { libc::sysctlbyname(n.as_ptr(), v.as_mut_ptr() as *mut _, &mut size, std::ptr::null_mut(), 0) };
    (r == 0 && size == std::mem::size_of::<T>()).then(|| unsafe { v.assume_init() })
}

fn sysctl_string(name: &str) -> Option<String> {
    let n = CString::new(name).ok()?;
    let mut size = 0usize;
    // SAFETY: first call asks for the size.
    if unsafe { libc::sysctlbyname(n.as_ptr(), std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) } != 0 || size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size];
    if unsafe { libc::sysctlbyname(n.as_ptr(), buf.as_mut_ptr() as *mut _, &mut size, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}
