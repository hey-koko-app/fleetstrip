//! Draws one picture to a PNG without touching the panel, to check the layout:
//!
//! ```text
//! fleetstrip snapshot OUT.png [local|live|busy|many|few|calibration]
//!                             [--lang en|zh-Hans] [--appearance light|dark]
//! ```
//!
//! "local" and "live" use real readings (live also reads sparkDash); the others
//! use invented machines. Language and appearance default to the settings file.

use crate::config::{Appearance, Language, Store};
use crate::fleet::{Alert, Fleet, Llm, Unit, sparkdash};
use crate::metrics::{History, Sampler};
use crate::platform;
use crate::render::Canvas;
use crate::theme::Theme;
use crate::timefmt::LocalTime;
use crate::{output, screens};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub fn run(args: &[String]) -> Result<(), String> {
    let usage = "fleetstrip snapshot OUT.png [local|live|busy|many|few|calibration] [--lang en|zh-Hans] [--appearance light|dark]";
    let settings = Store::open().current;
    let (mut language, mut appearance) = (settings.language, settings.appearance);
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
            _ => positional.push(a.as_str()),
        }
    }
    let out = *positional.first().ok_or(usage)?;
    let mode = positional.get(1).copied().unwrap_or("live");
    let strings = language.resolve().strings();
    let theme = Theme::get(appearance.resolve(platform::system_dark));
    let mut sampler = Sampler::new();
    let mut fleet = None;
    let mut history = HashMap::new();
    let mut local;
    match mode {
        "local" | "live" | "calibration" => {
            for _ in 0..3 {
                std::thread::sleep(Duration::from_secs(1));
                sampler.sample();
            }
            local = sampler.now().clone();
            if mode == "live" {
                let client = sparkdash::Client::idle(settings.sparkdash_address());
                client.refresh(&sparkdash::agent());
                fleet = client.fleet();
                match &fleet {
                    Some(f) => println!("sparkDash: {}/{} online", f.online_count(), f.units.len()),
                    None => println!("sparkDash: not running"),
                }
            }
        }
        "busy" | "many" | "few" => {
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

    let mut canvas = Canvas::new(screens::WIDTH, screens::HEIGHT)?;
    canvas.set_theme(theme);
    let frame = |c: &mut Canvas| {
        if mode == "calibration" {
            screens::calibration(c, strings);
        } else {
            screens::draw(c, strings, &local, fleet.as_ref(), &history, &LocalTime::now());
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
    let (rgba, w, h) = output::orient(&canvas.pixmap, false, screens::HEIGHT);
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
