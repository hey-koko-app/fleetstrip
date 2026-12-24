//! GPUs of any maker on Windows, by the counts its kernel keeps of them, which
//! Task Manager shows too, and which take no administrator.

use super::gpu::{OWN_MEMORY, Reading};
use std::time::Instant;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS, D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE,
    D3DKMT_QUERYSTATISTICS_QUERY_NODE, D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT, D3DKMT_QUERYSTATISTICS_RESULT, D3DKMT_QUERYSTATISTICS_SEGMENT, D3DKMT_QUERYSTATISTICS_TYPE, D3DKMTCloseAdapter,
    D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics, KMTQAITYPE_ADAPTERPERFDATA,
};
use windows_sys::Win32::Foundation::LUID;

pub struct Card {
    pub name: String,
    /// What the kernel calls it, until the system starts anew.
    id: LUID,
    memory_total: f64,
    /// How many engines it has, such as for 3D, for copying and for video, and stretches of memory.
    engines: u32,
    stretches: u32,
    /// How long each engine has run, in units of 100 ns.
    last: Option<(Instant, Vec<i64>)>,
}

impl Card {
    /// The card with the most memory of its own. None without any.
    pub fn open() -> Option<Self> {
        Self::list().into_iter().max_by(|a, b| a.memory_total.total_cmp(&b.memory_total))
    }

    /// The card of this name.
    pub fn called(name: &str) -> Option<Self> {
        Self::list().into_iter().find(|c| c.name == name)
    }

    fn list() -> Vec<Self> {
        let mut found: Vec<Self> = Vec::new();
        // SAFETY: valid objects; a description is plain data.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return found };
            for i in 0.. {
                let Ok(adapter) = factory.EnumAdapters1(i) else { break };
                let Ok(d) = adapter.GetDesc1() else { continue };
                let id = LUID { LowPart: d.AdapterLuid.LowPart, HighPart: d.AdapterLuid.HighPart };
                // The one drawn by the CPU, and one listed twice, for two screens.
                if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || found.iter().any(|c| (c.id.LowPart, c.id.HighPart) == (id.LowPart, id.HighPart)) {
                    continue;
                }
                let Some(about) = ask(id, D3DKMT_QUERYSTATISTICS_ADAPTER, 0) else { continue };
                let about = about.AdapterInformation;
                found.push(Self {
                    name: crate::platform::windows::text(&d.Description).trim().to_string(),
                    id,
                    memory_total: d.DedicatedVideoMemory as f64,
                    engines: about.NodeCount,
                    stretches: about.NbSegments,
                    last: None,
                });
            }
        }
        found
    }

    pub fn own_memory(&self) -> bool {
        self.memory_total >= OWN_MEMORY
    }

    pub fn read(&mut self) -> Reading {
        let now = Instant::now();
        // SAFETY: each answer is read as what was asked for.
        let ran: Vec<i64> = (0..self.engines).map(|n| ask(self.id, D3DKMT_QUERYSTATISTICS_NODE, n).map_or(0, |r| unsafe { r.NodeInformation.GlobalInformation.RunningTime })).collect();
        let mut r = Reading { unified: !self.own_memory(), ..self.sensors() };
        if let Some((then, before)) = &self.last {
            // As busy as its busiest engine, as Task Manager has it.
            let gone = now.duration_since(*then).as_secs_f64().max(0.001) * 1e7;
            r.usage = ran.iter().zip(before).map(|(is, was)| 100.0 * (is - was) as f64 / gone).fold(0.0, f64::max).min(100.0);
        }
        self.last = Some((now, ran));
        for n in 0..self.stretches {
            // SAFETY: as above.
            let Some(m) = ask(self.id, D3DKMT_QUERYSTATISTICS_SEGMENT, n).map(|r| unsafe { r.SegmentInformation }) else { continue };
            // What the GPU sees of the system's memory counts only where it has none of its own.
            if m.Aperture == 0 || r.unified {
                r.memory += m.BytesResident as f64;
            }
        }
        if !r.unified {
            r.memory_total = self.memory_total;
        }
        r
    }

    /// Its temperature and its fan's speed, as far as its driver tells. Of the
    /// power Windows knows only how much of the most it is, not the watts.
    pub fn sensors(&self) -> Reading {
        let mut of = D3DKMT_ADAPTER_PERFDATA::default();
        // SAFETY: an adapter opened and closed here, and as much room as said.
        let ok = unsafe {
            let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: self.id, hAdapter: 0 };
            if D3DKMTOpenAdapterFromLuid(&mut open) < 0 {
                return Reading::default();
            }
            let mut ask = D3DKMT_QUERYADAPTERINFO { hAdapter: open.hAdapter, Type: KMTQAITYPE_ADAPTERPERFDATA, pPrivateDriverData: (&raw mut of).cast(), PrivateDriverDataSize: size_of_val(&of) as u32 };
            let status = D3DKMTQueryAdapterInfo(&mut ask);
            D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter });
            status >= 0
        };
        // In tenths of a degree.
        let temperature = Some(of.Temperature as f64 / 10.0).filter(|t| ok && (1.0..150.0).contains(t)).unwrap_or(0.0);
        Reading { temperature, fan: if ok && of.FanRPM < 20_000 { of.FanRPM as f64 } else { 0.0 }, ..Default::default() }
    }
}

/// One of the kernel's counts for an adapter: of the whole, or of its part `n`.
fn ask(id: LUID, what: D3DKMT_QUERYSTATISTICS_TYPE, n: u32) -> Option<D3DKMT_QUERYSTATISTICS_RESULT> {
    let mut q = D3DKMT_QUERYSTATISTICS { Type: what, AdapterLuid: id, ..Default::default() };
    match what {
        D3DKMT_QUERYSTATISTICS_NODE => q.Anonymous.QueryNode = D3DKMT_QUERYSTATISTICS_QUERY_NODE { NodeId: n },
        D3DKMT_QUERYSTATISTICS_SEGMENT => q.Anonymous.QuerySegment = D3DKMT_QUERYSTATISTICS_QUERY_SEGMENT { SegmentId: n },
        _ => {}
    }
    // SAFETY: the question and the room for the answer are one structure.
    (unsafe { D3DKMTQueryStatistics(&raw mut q) } >= 0).then_some(q.QueryResult)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_there_is_can_be_read() {
        for mut c in Card::list() {
            c.read();
            std::thread::sleep(std::time::Duration::from_millis(300));
            let r = c.read();
            println!("{} ({} engines, own memory {}): {r:?}", c.name, c.engines, c.own_memory());
            assert!(!c.name.is_empty() && c.engines > 0);
            assert!((0.0..=100.0).contains(&r.usage) && r.temperature < 150.0);
            assert!(r.unified || (r.memory > 0.0 && r.memory <= r.memory_total));
        }
    }
}
