//! Draws one picture to a PNG without touching the panel, to check the layout:
//!
//! ```text
//! fleetstrip snapshot OUT.png [local|live|demo|demo-local|busy|many|few|calibration|square|demo-square]
//!                             [--lang en|zh-Hans] [--appearance light|dark] [--scale N]
//!                             [--vertical|--horizontal]
//! ```
//!
//! "local" and "live" use real readings (live also reads the fleet). "demo" and
//! "demo-local" are made of fixed sample data only, for the README; the others
//! mix this Mac's readings with invented machines. "square" and "demo-square"
//! draw the floating window's square picture. `--scale` draws at that many
//! pixels per unit, as the floating window does. `--vertical` draws the panel's
//! picture standing, 400 x 1920, as it is drawn for a panel mounted on its end,
//! before it is turned to be sent. Language, appearance and orientation default
//! to the settings file.

use crate::config::{Appearance, FleetSource, Language, Orientation, Store};
use crate::fleet::{Alert, Fleet, Llm, Unit, sparkdash, ssh};
use crate::metrics::{CoreGroup, CoreKind, History, LocalSnapshot, Sampler};
use crate::platform;
use crate::render::Canvas;
use crate::theme::Theme;
use crate::timefmt::LocalTime;
use crate::{output, screens};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub fn run(args: &[String]) -> Result<(), String> {
    let usage = "fleetstrip snapshot OUT.png [local|live|demo|demo-local|busy|many|few|calibration|square|demo-square] [--lang en|zh-Hans] [--appearance light|dark] [--scale N] [--vertical|--horizontal]";
    let settings = Store::open().current;
    let (mut language, mut appearance) = (settings.language, settings.appearance);
    let mut scale = 1.0f32;
    let mut vertical = settings.display.orientation == Orientation::Vertical;
    let mut positional = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--lang" => {
                language = match it.next().map(String::as_str) {
                    Some("en") => Language::En,
                    Some("zh-Hans") => Language::ZhHans,
                    _ => return Err(usage.into()),
                }
            }
            "--appearance" => {
                appearance = match it.next().map(String::as_str) {
                    Some("light") => Appearance::Light,
                    Some("dark") => Appearance::Dark,
                    _ => return Err(usage.into()),
                }
            }
            "--vertical" => vertical = true,
            "--horizontal" => vertical = false,
            "--scale" => {
                scale = it.next().and_then(|v| v.parse().ok()).filter(|v| (0.1..=4.0).contains(v)).ok_or(usage)?;
            }
            _ => positional.push(a.as_str()),
        }
    }
    let out = *positional.first().ok_or(usage)?;
    let mode = positional.get(1).copied().unwrap_or("live");
    let strings = language.resolve().strings();
    let theme = Theme::get(appearance.resolve(platform::system_dark));
    let mut fleet = None;
    let mut history = HashMap::new();
    let mut now = LocalTime::now();
    let mut local;
    match mode {
        "demo-local" => {
            local = demo_local();
            now = LocalTime { unix: 0, hour: 14, minute: 32, month: 12, day: 17, weekday: 4 };
        }
        "demo" | "demo-square" => {
            local = demo_local();
            let units = demo_fleet();
            for (n, u) in units.iter().enumerate() {
                history.insert(u.id.clone(), wave(n as f64 * 1.3, 9.0, u.gpu.unwrap_or(0.0)));
            }
            fleet = Some(Fleet { units });
            now = LocalTime { unix: 0, hour: 14, minute: 32, month: 12, day: 17, weekday: 4 };
        }
        "local" | "live" | "calibration" | "square" => {
            let machines = ssh::Client::new();
            if mode == "live" && settings.fleet_source() == FleetSource::Machines {
                machines.set(&settings.machines);
            }
            let mut sampler = Sampler::new();
            for _ in 0..3 {
                std::thread::sleep(Duration::from_secs(1));
                sampler.sample();
            }
            local = sampler.now().clone();
            if mode == "live" {
                match settings.fleet_source() {
                    FleetSource::Machines => {
                        machines.wait(Duration::from_secs(12));
                        for line in machines.report() {
                            println!("{line}");
                        }
                        fleet = machines.fleet();
                    }
                    FleetSource::SparkDash => {
                        let client = sparkdash::Client::idle(settings.sparkdash_address());
                        client.refresh(&sparkdash::agent());
                        fleet = client.fleet();
                        match &fleet {
                            Some(f) => println!("sparkDash: {}/{} online", f.online_count(), f.units.len()),
                            None => println!("sparkDash: not running"),
                        }
                    }
                    FleetSource::Off => println!("fleet: off"),
                }
            }
        }
        "busy" | "many" | "few" => {
            let mut sampler = Sampler::new();
            std::thread::sleep(Duration::from_secs(1));
            sampler.sample();
            local = sampler.now().clone();
            invent(&mut local);
            let all = demo_units();
            let units = match mode {
                "many" => all.iter().cloned().chain(all.iter().map(|u| Unit { id: format!("{}b", u.id), ..u.clone() })).collect(),
                "few" => all[..2].to_vec(),
                _ => all,
            };
            for (n, u) in units.iter().enumerate() {
                history.insert(u.id.clone(), wave(n as f64, 30.0, u.gpu.unwrap_or(0.0)));
            }
            fleet = Some(Fleet { units });
        }
        _ => return Err(usage.into()),
    }

    let square = mode.ends_with("square");
    let mut canvas = if square {
        Canvas::scaled(screens::SQUARE, screens::SQUARE, scale)?
    } else if vertical {
        Canvas::scaled(screens::HEIGHT, screens::WIDTH, scale)?
    } else {
        Canvas::scaled(screens::WIDTH, screens::HEIGHT, scale)?
    };
    canvas.set_theme(theme);
    let frame = |c: &mut Canvas| {
        if mode == "calibration" {
            screens::calibration(c, strings);
        } else if square {
            screens::square(c, strings, &local);
        } else {
            screens::draw(c, strings, &local, fleet.as_ref(), &history, &now);
        }
    };
    let t = Instant::now();
    frame(&mut canvas);
    let first = t.elapsed();
    // Again, with every glyph and card cached, as it is from the second frame on.
    let t = Instant::now();
    frame(&mut canvas);
    let cached = t.elapsed();
    canvas.pixmap.save_png(out).map_err(|e| e.to_string())?;
    let t = Instant::now();
    let (rgba, w, h) = output::orient(&canvas.pixmap, false, false, canvas.pixmap.height());
    let jpeg = output::jpeg(&rgba, w, h).map(|j| j.len()).unwrap_or(0);
    println!(
        "{w}x{h}, JPEG {jpeg} bytes; draw {:.1} ms first, {:.1} ms cached; encode {:.1} ms",
        first.as_secs_f64() * 1e3,
        cached.as_secs_f64() * 1e3,
        t.elapsed().as_secs_f64() * 1e3
    );
    Ok(())
}

fn wave(seed: f64, size: f64, last: f64) -> History {
    let mut h = History::default();
    for i in 0..119 {
        let i = i as f64;
        h.add((last + size * (i / 9.0 + seed).sin() + 8.0 * (i * 1.7 + seed).sin()).clamp(0.0, 100.0));
    }
    h.add(last);
    h
}

/// `wave` scaled from percent to another unit, such as bytes per second.
fn wave_of(seed: f64, size: f64, last: f64, scale: f64) -> History {
    let mut h = History::default();
    for v in wave(seed, size, last).values() {
        h.add(v * scale);
    }
    h
}

/// A Mac mini under light load. Sample data only: nothing is read from this machine.
fn demo_local() -> LocalSnapshot {
    const GIB: f64 = 1_073_741_824.0;
    LocalSnapshot {
        model: "Mac mini".into(),
        chip: "Apple M4 Pro".into(),
        uptime: 3.0 * 86_400.0 + 6.0 * 3_600.0,
        cpu: 23.0,
        gpu: 41.0,
        groups: vec![
            CoreGroup { kind: CoreKind::Performance, loads: vec![38.0, 31.0, 27.0, 22.0, 19.0, 15.0, 12.0, 9.0, 7.0, 6.0] },
            CoreGroup { kind: CoreKind::Efficiency, loads: vec![44.0, 36.0, 29.0, 21.0] },
        ],
        load_average: 3.12,
        gpu_cores: 20,
        gpu_memory: 6.4 * GIB,
        mem_total: 64.0 * GIB,
        mem_app: 26.0 * GIB,
        mem_wired: 6.5 * GIB,
        mem_compressed: 7.2 * GIB,
        swap: 0.0,
        mem_pressure: 1,
        net_down: 84_300_000.0,
        net_up: 12_600_000.0,
        disk_total: 2.0e12,
        disk_free: 1.24e12,
        disk_read: 41_000_000.0,
        disk_write: 9_800_000.0,
        chip_temp: 48.0,
        ssd_temp: 39.0,
        power: 32.0,
        fan: 1350.0,
        cpu_history: wave(1.0, 10.0, 23.0),
        gpu_history: wave(2.0, 14.0, 41.0),
        down_history: wave_of(3.0, 20.0, 84.0, 1_000_000.0),
        up_history: wave_of(4.0, 6.0, 12.6, 1_000_000.0),
    }
}

/// Four DGX Sparks serving a model and a PC with an RTX 5090, one of them hot.
fn demo_fleet() -> Vec<Unit> {
    // System power as sparkDash estimates it on a Spark: GPU + CPU + 20 W.
    let spark = |n: u32, role: &str, gpu: f64, temp: f64, power: f64, cpu: f64, mem: f64| Unit {
        id: format!("spark{n}"),
        name: format!("DGX-Spark{n}"),
        unified_memory: true,
        role: role.into(),
        online: true,
        gpu: Some(gpu),
        gpu_temp: Some(temp),
        gpu_power: Some(power),
        system_power: Some((power + 6.0 + cpu * 0.3 + 20.0).round()),
        cpu: Some(cpu),
        mem_used: Some(mem),
        mem_total: Some(124_608.0),
        ..Default::default()
    };
    let mut head = spark(0, "head", 92.0, 71.0, 108.0, 18.0, 98_304.0);
    head.llm = vec![Llm { model: "DeepSeek-V4.1-Flash".into(), generating: 186.4, prefilling: 9_420.0, running: 4, waiting: 1 }];
    let mut hot = spark(2, "worker", 95.0, 86.0, 114.0, 15.0, 101_400.0);
    hot.alert = Alert::Warning;
    let pc = Unit {
        id: "pc".into(),
        name: "RTX5090".into(),
        role: "standalone".into(),
        online: true,
        gpu: Some(64.0),
        gpu_temp: Some(58.0),
        gpu_power: Some(342.0),
        system_power: Some(436.0),
        cpu: Some(21.0),
        mem_used: Some(19_800.0),
        mem_total: Some(32_607.0),
        ..Default::default()
    };
    vec![
        head,
        spark(1, "worker", 88.0, 69.0, 104.0, 12.0, 96_200.0),
        hot,
        spark(3, "worker", 79.0, 64.0, 96.0, 10.0, 94_800.0),
        pc,
    ]
}

fn invent(m: &mut crate::metrics::LocalSnapshot) {
    m.cpu = 100.0;
    m.gpu = 100.0;
    m.net_down = 112_400_000.0;
    m.net_up = 118_000_000.0;
    m.mem_pressure = 2;
    m.chip_temp = 93.0;
    m.power = 142.0;
    m.fan = 4900.0;
    m.cpu_history = wave(1.0, 25.0, 70.0);
    m.gpu_history = wave(2.0, 20.0, 60.0);
}

fn demo_units() -> Vec<Unit> {
    let spark = |n: u32, role: &str, gpu: f64, temp: f64, power: f64, cpu: f64, mem: f64| Unit {
        id: format!("d{n}"),
        name: format!("DGX-Spark{n}"),
        unified_memory: true,
        role: role.into(),
        online: true,
        gpu: Some(gpu),
        gpu_temp: Some(temp),
        gpu_power: Some(power),
        cpu: Some(cpu),
        mem_used: Some(mem),
        mem_total: Some(124_608.0),
        ..Default::default()
    };
    let mut a = spark(0, "head", 100.0, 78.0, 118.0, 34.0, 118_721.0);
    a.llm = vec![Llm {
        model: "DeepSeek-V4.1-Flash-Instruct-Long-Name-FP8".into(),
        generating: 142.6,
        prefilling: 12_840.0,
        running: 3,
        waiting: 2,
    }];
    let mut b = spark(1, "worker", 96.0, 91.0, 112.0, 8.0, 115_214.0);
    b.alert = Alert::Critical;
    let mut c = spark(2, "worker", 41.0, 64.0, 71.0, 100.0, 121_900.0);
    c.alert = Alert::Warning;
    let d = Unit { id: "d3".into(), name: "DGX-Spark3".into(), unified_memory: true, role: "worker".into(), ..Default::default() };
    let e = Unit {
        id: "d4".into(),
        name: "RTX5090".into(),
        role: "standalone".into(),
        online: true,
        gpu: Some(3.0),
        gpu_temp: Some(28.0),
        gpu_power: Some(16.0),
        cpu: Some(0.0),
        mem_used: Some(1012.0),
        mem_total: Some(32_607.0),
        ..Default::default()
    };
    vec![a, b, c, d, e]
}
