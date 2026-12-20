//! Air quality from Open-Meteo's air quality service, which needs no key: the
//! place is looked up as the weather's is, then its air is read every half
//! hour. The index is the US EPA's AQI, whose six bands China's index shares.

use super::weather::{Place, locate, wall_seconds};
use super::{Bell, get};
use crate::i18n::Lang;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(2 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);

/// The air at one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Air {
    /// The place as the geocoder names it.
    pub place: String,
    /// How many seconds the place's clocks are ahead of UTC.
    pub offset: i32,
    /// The air quality index now.
    pub aqi: f64,
    /// Particles and gases now, in µg/m³.
    pub pm2_5: Option<f64>,
    pub pm10: Option<f64>,
    pub ozone: Option<f64>,
    pub nitrogen_dioxide: Option<f64>,
    /// The index each hour from a day ago to a day ahead: (seconds since
    /// 1970-01-01 00:00 as clocks where it is read, index).
    pub hours: Vec<(i64, f64)>,
}

/// What an air quality widget can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Loading,
    Ready(Air),
    NotFound,
    Failed,
}

/// Reports by the city a widget names; "" is the place of this Mac's time zone.
pub type Book = HashMap<String, Report>;

/// The six bands of the index, from good to hazardous: 0 to 5.
pub fn level(aqi: f64) -> usize {
    match aqi {
        a if a <= 50.0 => 0,
        a if a <= 100.0 => 1,
        a if a <= 150.0 => 2,
        a if a <= 200.0 => 3,
        a if a <= 300.0 => 4,
        _ => 5,
    }
}

struct Entry {
    report: Report,
    fetched: Instant,
    lang: Lang,
}

#[derive(Default)]
struct Shared {
    wanted: Vec<String>,
    lang: Option<Lang>,
    entries: HashMap<String, Entry>,
}

/// Keeps the air of the places the layouts ask for, on its own thread.
pub struct Client {
    shared: Arc<Mutex<Shared>>,
    bell: Bell,
    started: bool,
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

impl Client {
    pub fn new() -> Self {
        Self { shared: Arc::default(), bell: Bell::default(), started: false }
    }

    /// The places to keep, by the city each widget names, and the language of their names.
    pub fn set(&mut self, mut cities: Vec<String>, lang: Lang) {
        cities.sort();
        cities.dedup();
        {
            let Ok(mut s) = self.shared.lock() else { return };
            if s.wanted == cities && s.lang == Some(lang) {
                return;
            }
            s.wanted = cities;
            s.lang = Some(lang);
            if s.wanted.is_empty() {
                s.entries.clear();
                return;
            }
        }
        if !self.started {
            self.started = true;
            let (shared, bell) = (self.shared.clone(), self.bell.clone());
            let _ = std::thread::Builder::new().name("air".into()).spawn(move || run(shared, bell));
        }
        self.bell.ring();
    }

    pub fn book(&self) -> Book {
        let Ok(s) = self.shared.lock() else { return Book::new() };
        s.wanted.iter().map(|c| (c.clone(), s.entries.get(c).map_or(Report::Loading, |e| e.report.clone()))).collect()
    }
}

fn run(shared: Arc<Mutex<Shared>>, bell: Bell) {
    let mut places: HashMap<(String, Lang), Option<Place>> = HashMap::new();
    loop {
        let (wanted, lang) = match shared.lock() {
            Ok(s) => (s.wanted.clone(), s.lang.unwrap_or(Lang::En)),
            Err(_) => return,
        };
        for city in &wanted {
            let due = shared.lock().map_or(false, |s| match s.entries.get(city) {
                None => true,
                Some(e) => {
                    let ok = matches!(e.report, Report::Ready(_) | Report::NotFound);
                    e.lang != lang || e.fetched.elapsed() >= if ok { FRESH } else { RETRY }
                }
            });
            if !due {
                continue;
            }
            let report = fetch(city, lang, &mut places);
            if let Ok(mut s) = shared.lock() {
                // Air that failed to refresh keeps showing as it was until it is two hours old.
                let keep = matches!(report, Report::Failed)
                    && s.entries.get(city).is_some_and(|e| matches!(e.report, Report::Ready(_)) && e.fetched.elapsed() < FRESH * 4);
                if !keep {
                    s.entries.insert(city.clone(), Entry { report, fetched: Instant::now(), lang });
                }
            }
        }
        if let Ok(mut s) = shared.lock() {
            let wanted = s.wanted.clone();
            s.entries.retain(|c, _| wanted.contains(c));
        }
        bell.wait(Duration::from_secs(30));
    }
}

fn fetch(city: &str, lang: Lang, places: &mut HashMap<(String, Lang), Option<Place>>) -> Report {
    let key = (city.to_string(), lang);
    let place = match places.get(&key) {
        Some(p) => p.clone(),
        None => match locate(city, lang) {
            Ok(p) => {
                places.insert(key, p.clone());
                p
            }
            Err(e) => {
                eprintln!("FleetStrip: air: cannot look up {city:?}: {e}");
                return Report::Failed;
            }
        },
    };
    let Some(place) = place else { return Report::NotFound };
    match air(&place) {
        Ok(a) => Report::Ready(a),
        Err(e) => {
            eprintln!("FleetStrip: air: none for {}: {e}", place.name);
            Report::Failed
        }
    }
}

fn air(place: &Place) -> Result<Air, String> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        utc_offset_seconds: i32,
        current: Current,
        hourly: Hourly,
    }
    #[derive(Deserialize)]
    struct Current {
        us_aqi: Option<f64>,
        pm2_5: Option<f64>,
        pm10: Option<f64>,
        ozone: Option<f64>,
        nitrogen_dioxide: Option<f64>,
    }
    #[derive(Deserialize)]
    struct Hourly {
        time: Vec<String>,
        us_aqi: Vec<Option<f64>>,
    }
    let url = format!(
        "https://air-quality-api.open-meteo.com/v1/air-quality?latitude={:.4}&longitude={:.4}\
         &current=us_aqi,pm2_5,pm10,ozone,nitrogen_dioxide&hourly=us_aqi&timezone=auto&past_hours=24&forecast_hours=25",
        place.latitude, place.longitude
    );
    let r: Reply = serde_json::from_slice(&get(&url, TIMEOUT)?).map_err(|e| e.to_string())?;
    let c = r.current;
    let hours = r.hourly.time.iter().zip(&r.hourly.us_aqi).filter_map(|(t, a)| Some((wall_seconds(t)?, (*a)?))).collect();
    Ok(Air {
        place: place.name.clone(),
        offset: r.utc_offset_seconds,
        aqi: c.us_aqi.ok_or("no index for now")?,
        pm2_5: c.pm2_5,
        pm10: c.pm10,
        ozone: c.ozone,
        nitrogen_dioxide: c.nitrogen_dioxide,
        hours,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_falls_in_six_bands() {
        assert_eq!([0.0, 50.0, 51.0, 100.0, 150.0, 151.0, 200.0, 256.0, 301.0, 500.0].map(level), [0, 0, 1, 1, 2, 3, 3, 4, 5, 5]);
    }
}
