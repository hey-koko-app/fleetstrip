//! NVIDIA GPUs, read with the driver's own library, NVML, which is loaded only
//! where it is installed. Asking it takes far less than starting `nvidia-smi`.

use std::ffi::{CStr, c_char, c_int, c_uint, c_void};

type Device = *mut c_void;
/// NVML_SUCCESS; every other result is an error.
const SUCCESS: c_int = 0;
/// NVML_TEMPERATURE_GPU.
const DIE: c_int = 0;
/// The most processes on a GPU whose memory is counted.
const PROCESSES: usize = 256;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

/// nvmlProcessInfo_t, as the _v3 calls fill it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Process {
    pid: c_uint,
    used: u64,
    gpu_instance: c_uint,
    compute_instance: c_uint,
}

struct Calls {
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> c_int,
    temperature: unsafe extern "C" fn(Device, c_int, *mut c_uint) -> c_int,
    power: unsafe extern "C" fn(Device, *mut c_uint) -> c_int,
    memory: unsafe extern "C" fn(Device, *mut Memory) -> c_int,
    processes: Option<unsafe extern "C" fn(Device, *mut c_uint, *mut Process) -> c_int>,
}

pub struct Nvml {
    calls: Calls,
    devices: Vec<Device>,
    pub name: String,
    /// CUDA cores of all the GPUs; 0 if the library does not tell.
    pub cores: u32,
}

/// The GPUs together: the busiest, the hottest, the power and memory of all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub usage: f64,
    pub temperature: f64,
    pub watts: f64,
    /// Bytes in use, and all there are.
    pub memory: f64,
    pub memory_total: f64,
    /// The GPU has no memory of its own: it is the system's, as on a DGX Spark.
    pub unified: bool,
}

/// The library's function `name`, as the type `F`, which has to be its own.
unsafe fn call<F: Copy>(library: *mut c_void, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    // SAFETY: a library loaded; what is found is a function, taken as a pointer of the same size.
    unsafe {
        #[cfg(unix)]
        let f = libc::dlsym(library, name.as_ptr());
        #[cfg(windows)]
        let f = crate::platform::windows::address(library, name);
        (!f.is_null()).then(|| std::mem::transmute_copy::<*mut c_void, F>(&f))
    }
}

impl Nvml {
    /// None without the library, or without a GPU. It stays loaded once it is.
    pub fn open() -> Option<Self> {
        // SAFETY: the functions are declared as nvml.h has them, and get places of the right kind to write to.
        unsafe {
            #[cfg(unix)]
            let lib = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW);
            #[cfg(windows)]
            let lib = crate::platform::windows::library("nvml.dll")?;
            if lib.is_null() {
                return None;
            }
            let init: unsafe extern "C" fn() -> c_int = call(lib, c"nvmlInit_v2")?;
            let count: unsafe extern "C" fn(*mut c_uint) -> c_int = call(lib, c"nvmlDeviceGetCount_v2")?;
            let device: unsafe extern "C" fn(c_uint, *mut Device) -> c_int = call(lib, c"nvmlDeviceGetHandleByIndex_v2")?;
            let name: unsafe extern "C" fn(Device, *mut c_char, c_uint) -> c_int = call(lib, c"nvmlDeviceGetName")?;
            let cores: Option<unsafe extern "C" fn(Device, *mut c_uint) -> c_int> = call(lib, c"nvmlDeviceGetNumGpuCores");
            let calls = Calls {
                utilization: call(lib, c"nvmlDeviceGetUtilizationRates")?,
                temperature: call(lib, c"nvmlDeviceGetTemperature")?,
                power: call(lib, c"nvmlDeviceGetPowerUsage")?,
                memory: call(lib, c"nvmlDeviceGetMemoryInfo")?,
                processes: call(lib, c"nvmlDeviceGetComputeRunningProcesses_v3"),
            };
            let mut n = 0;
            if init() != SUCCESS || count(&mut n) != SUCCESS {
                return None;
            }
            let devices: Vec<Device> = (0..n)
                .filter_map(|i| {
                    let mut d = std::ptr::null_mut();
                    (device(i, &mut d) == SUCCESS).then_some(d)
                })
                .collect();
            let mut text = [0 as c_char; 96];
            if name(*devices.first()?, text.as_mut_ptr(), text.len() as c_uint) != SUCCESS {
                return None;
            }
            let total = devices.iter().filter_map(|&d| {
                let mut n = 0;
                (cores?(d, &mut n) == SUCCESS).then_some(n)
            });
            let cores = total.sum();
            Some(Self { calls, devices, name: CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned(), cores })
        }
    }

    pub fn read(&self) -> Reading {
        let mut all = Reading::default();
        for &d in &self.devices {
            // SAFETY: as in `open`, with a device the library gave.
            unsafe {
                let mut u = Utilization::default();
                if (self.calls.utilization)(d, &mut u) == SUCCESS {
                    all.usage = all.usage.max(u.gpu as f64);
                }
                let mut n = 0;
                if (self.calls.temperature)(d, DIE, &mut n) == SUCCESS {
                    all.temperature = all.temperature.max(n as f64);
                }
                // In milliwatts.
                if (self.calls.power)(d, &mut n) == SUCCESS {
                    all.watts += n as f64 / 1000.0;
                }
                let mut m = Memory::default();
                if (self.calls.memory)(d, &mut m) == SUCCESS && m.total > 0 {
                    all.memory += m.used as f64;
                    all.memory_total += m.total as f64;
                } else {
                    all.unified = true;
                    all.memory += self.held(d);
                }
            }
        }
        all
    }

    /// The memory the processes computing on `d` hold.
    fn held(&self, d: Device) -> f64 {
        let Some(processes) = self.calls.processes else { return 0.0 };
        let mut list = [Process::default(); PROCESSES];
        let mut n = PROCESSES as c_uint;
        // SAFETY: room for as many as said.
        if unsafe { processes(d, &mut n, list.as_mut_ptr()) } != SUCCESS {
            return 0.0;
        }
        // The largest number stands for memory not known.
        list[..(n as usize).min(PROCESSES)].iter().filter(|p| p.used != u64::MAX).map(|p| p.used as f64).sum()
    }
}
