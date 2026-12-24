//! Weather from Open-Meteo, which needs no key: the place is looked up by its
//! name with Open-Meteo's geocoding, then its forecast is read every 15 minutes.
//! Temperatures are kept in °C and turned to °F only when drawn.

use super::{Bell, encode, get};
use crate::i18n::Lang;
use crate::platform;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FRESH: Duration = Duration::from_secs(15 * 60);
const RETRY: Duration = Duration::from_secs(2 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);

/// What the sky does, from a WMO weather code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    MostlyClear,
    PartlyCloudy,
    Overcast,
    Fog,
    Drizzle,
    Rain,
    FreezingRain,
    Snow,
    Showers,
    SnowShowers,
    Thunder,
}

impl Sky {
    pub fn from_code(code: u8) -> Sky {
        match code {
            0 => Sky::Clear,
            1 => Sky::MostlyClear,
            2 => Sky::PartlyCloudy,
            45 | 48 => Sky::Fog,
            51 | 53 | 55 => Sky::Drizzle,
            56 | 57 | 66 | 67 => Sky::FreezingRain,
            61 | 63 | 65 => Sky::Rain,
            71 | 73 | 75 | 77 => Sky::Snow,
            80..=82 => Sky::Showers,
            85 | 86 => Sky::SnowShowers,
            95..=99 => Sky::Thunder,
            _ => Sky::Overcast,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    /// 0 to 23, in the place's own time.
    pub hour: u32,
    pub temp: f64,
    pub sky: Sky,
    pub day: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// 0 = Sunday.
    pub weekday: u32,
    pub high: f64,
    pub low: f64,
    pub sky: Sky,
}

/// When the sun rises and sets on a day, in seconds after the day's midnight
/// where it is; None for both on a day it does not rise or does not set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Days since 1970-01-01 of the day.
    pub day: i64,
    pub rise: Option<i64>,
    pub set: Option<i64>,
    /// How long the sun is up, in seconds: 0 all night, 86 400 all day.
    pub daylight: f64,
}

/// The weather at one place: now, the coming hours from this one on, and the days from today on.
#[derive(Clone, Debug, PartialEq)]
pub struct Forecast {
    /// The place as the geocoder names it, in the language asked for.
    pub place: String,
    /// Where it is, in degrees north and east.
    pub latitude: f64,
    pub longitude: f64,
    /// How many seconds the place's clocks are ahead of UTC.
    pub offset: i32,
    pub temp: f64,
    pub sky: Sky,
    pub day: bool,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
    /// Sunrise and sunset, from today on.
    pub suns: Vec<Sun>,
}

/// What a weather widget can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Loading,
    Ready(Forecast),
    /// No place of that name.
    NotFound,
    /// The forecast could not be read; it is tried again in a few minutes.
    Failed,
}

/// Reports by the city a widget names; "" is the place of this Mac's time zone.
pub type Book = HashMap<String, Report>;

/// The city of the system's time zone, such as "Chicago" for America/Chicago.
pub fn zone_city() -> Option<String> {
    let zone = std::env::var("TZ").ok().filter(|z| z.contains('/')).or_else(|| {
        #[cfg(windows)]
        return crate::platform::windows::time_zone();
        #[cfg(not(windows))]
        {
            let link = std::fs::read_link("/etc/localtime").ok()?;
            let s = link.to_string_lossy().into_owned();
            Some(s.split("zoneinfo/").nth(1)?.to_string())
        }
    })?;
    let city = zone.rsplit('/').next()?.replace('_', " ");
    (!zone.starts_with("Etc/") && !city.is_empty()).then_some(city)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    /// Its time zone, such as Asia/Shanghai, when the geocoder says.
    pub zone: Option<String>,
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

/// Keeps the forecasts of the places the layouts ask for, on its own thread.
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
            let _ = std::thread::Builder::new().name("weather".into()).spawn(move || run(shared, bell));
        }
        self.bell.ring();
    }

    pub fn book(&self) -> Book {
        let Ok(s) = self.shared.lock() else { return Book::new() };
        s.wanted
            .iter()
            .map(|c| (c.clone(), s.entries.get(c).map_or(Report::Loading, |e| e.report.clone())))
            .collect()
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
                // A forecast that failed to refresh keeps showing the last one until it is an hour old.
                let keep = matches!(report, Report::Failed)
                    && s.entries.get(city).is_some_and(|e| matches!(e.report, Report::Ready(_)) && e.fetched.elapsed() < FRESH * 4);
                if keep {
                    continue;
                }
                s.entries.insert(city.clone(), Entry { report, fetched: Instant::now(), lang });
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
                eprintln!("FleetStrip: weather: cannot look up {city:?}: {e}");
                return Report::Failed;
            }
        },
    };
    let Some(place) = place else { return Report::NotFound };
    match forecast(&place) {
        Ok(f) => Report::Ready(f),
        Err(e) => {
            eprintln!("FleetStrip: weather: no forecast for {}: {e}", place.name);
            Report::Failed
        }
    }
}

/// "41.85, -87.65" as a latitude and a longitude.
fn coordinates(s: &str) -> Option<(f64, f64)> {
    let (a, b) = s.split_once(',')?;
    let (lat, lon) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// Finds a place by name, or by coordinates written as "latitude, longitude".
/// Ok(None) when there is no such place.
pub(crate) fn locate(city: &str, lang: Lang) -> Result<Option<Place>, String> {
    let name = match city.trim() {
        "" => zone_city().ok_or("no city given, and the time zone names none")?,
        c => c.to_string(),
    };
    if let Some((latitude, longitude)) = coordinates(&name) {
        return Ok(Some(Place { name, latitude, longitude, zone: None }));
    }
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        results: Vec<Found>,
    }
    #[derive(Deserialize)]
    struct Found {
        name: String,
        latitude: f64,
        longitude: f64,
        #[serde(default)]
        timezone: Option<String>,
    }
    // The geocoder knows places by their own name: "Springfield, IL" is looked up as "Springfield".
    let query = name.split(',').next().unwrap_or(&name).trim();
    // It finds names only in the language asked for and English: a name written
    // in Chinese is looked for in Chinese too, whatever the language shown.
    let mut languages = vec![if lang.is_chinese() { "zh" } else { "en" }];
    if !query.is_ascii() && !lang.is_chinese() {
        languages.push("zh");
    }
    // It knows Chinese names in Simplified characters: one written in Traditional ones is looked for as both.
    let mut queries = vec![query.to_string()];
    queries.extend(platform::chinese_as(query, false).filter(|q| q != query));
    for language in languages {
        for query in &queries {
            let url = format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language={language}&format=json", encode(query));
            let reply: Reply = serde_json::from_slice(&get(&url, TIMEOUT)?).map_err(|e| e.to_string())?;
            if let Some(f) = reply.results.into_iter().next() {
                // Its Chinese names are in Simplified characters too.
                let name = match lang {
                    Lang::ZhHant => platform::chinese_as(&f.name, true).unwrap_or(f.name),
                    _ => f.name,
                };
                return Ok(Some(Place { name, latitude: f.latitude, longitude: f.longitude, zone: f.timezone }));
            }
        }
    }
    Ok(None)
}

/// A city's name as the geocoder gives it in `lang`, and its time zone.
/// Ok(None) when there is no such place, or the geocoder knows no zone for it.
pub fn find_zone(city: &str, lang: Lang) -> Result<Option<(String, String)>, String> {
    Ok(locate(city, lang)?.and_then(|p| Some((p.name, p.zone?))))
}

/// Days since 1970-01-01 of a date written "YYYY-MM-DD".
fn day_number(date: &str) -> Option<i64> {
    let mut parts = date.get(..10)?.split('-').map(|p| p.parse::<u32>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    Some(crate::timefmt::days_from_civil(y as i32, m, d))
}

/// The weekday (0 = Sunday) of a date written "YYYY-MM-DD".
fn weekday(date: &str) -> Option<u32> {
    Some((day_number(date)? + 4).rem_euclid(7) as u32)
}

/// Seconds since 1970-01-01 00:00, as clocks where it is read, of a time written "YYYY-MM-DDTHH:MM".
pub(crate) fn wall_seconds(time: &str) -> Option<i64> {
    let (h, m) = (time.get(11..13)?.parse::<i64>().ok()?, time.get(14..16)?.parse::<i64>().ok()?);
    Some(day_number(time)? * 86_400 + h * 3600 + m * 60)
}

/// The day's sunrise and sunset as Open-Meteo writes them, in the place's own time.
fn sun(date: &str, rise: Option<&str>, set: Option<&str>, daylight: Option<f64>) -> Option<Sun> {
    let day = day_number(date)?;
    let daylight = daylight.unwrap_or(0.0);
    // On a day the sun stays up or down, both are written as the day's midnight.
    let up_and_down = daylight > 0.0 && daylight < 86_399.0;
    let at = |t: Option<&str>| t.and_then(wall_seconds).map(|w| w - day * 86_400).filter(|_| up_and_down);
    Some(Sun { day, rise: at(rise), set: at(set), daylight })
}

fn forecast(place: &Place) -> Result<Forecast, String> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(default)]
        utc_offset_seconds: i32,
        current: Current,
        hourly: Hourly,
        daily: Daily,
    }
    #[derive(Deserialize)]
    struct Current {
        temperature_2m: f64,
        weather_code: u8,
        is_day: u8,
    }
    #[derive(Deserialize)]
    struct Hourly {
        time: Vec<String>,
        temperature_2m: Vec<Option<f64>>,
        weather_code: Vec<Option<u8>>,
        is_day: Vec<Option<u8>>,
    }
    #[derive(Deserialize)]
    struct Daily {
        time: Vec<String>,
        weather_code: Vec<Option<u8>>,
        temperature_2m_max: Vec<Option<f64>>,
        temperature_2m_min: Vec<Option<f64>>,
        #[serde(default)]
        sunrise: Vec<Option<String>>,
        #[serde(default)]
        sunset: Vec<Option<String>>,
        #[serde(default)]
        daylight_duration: Vec<Option<f64>>,
    }
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current=temperature_2m,weather_code,is_day&hourly=temperature_2m,weather_code,is_day\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,daylight_duration\
         &timezone=auto&forecast_days=7&forecast_hours=25",
        place.latitude, place.longitude
    );
    let r: Reply = serde_json::from_slice(&get(&url, TIMEOUT)?).map_err(|e| e.to_string())?;
    let h = &r.hourly;
    let hours = (0..h.time.len())
        .filter_map(|i| {
            Some(Hour {
                hour: h.time[i].get(11..13)?.parse().ok()?,
                temp: (*h.temperature_2m.get(i)?)?,
                sky: Sky::from_code((*h.weather_code.get(i)?)?),
                day: h.is_day.get(i).copied().flatten().unwrap_or(1) == 1,
            })
        })
        .collect();
    let d = &r.daily;
    let days = (0..d.time.len())
        .filter_map(|i| {
            Some(Day {
                weekday: weekday(&d.time[i])?,
                high: (*d.temperature_2m_max.get(i)?)?,
                low: (*d.temperature_2m_min.get(i)?)?,
                sky: Sky::from_code((*d.weather_code.get(i)?)?),
            })
        })
        .collect();
    let text = |v: &[Option<String>], i: usize| v.get(i).cloned().flatten();
    let suns = (0..d.time.len())
        .filter_map(|i| {
            let (rise, set) = (text(&d.sunrise, i), text(&d.sunset, i));
            sun(&d.time[i], rise.as_deref(), set.as_deref(), d.daylight_duration.get(i).copied().flatten())
        })
        .collect();
    Ok(Forecast {
        place: place.name.clone(),
        latitude: place.latitude,
        longitude: place.longitude,
        offset: r.utc_offset_seconds,
        temp: r.current.temperature_2m,
        sky: Sky::from_code(r.current.weather_code),
        day: r.current.is_day == 1,
        hours,
        days,
        suns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_of_dates() {
        assert_eq!(weekday("1970-01-01"), Some(4));
        assert_eq!(weekday("2026-12-18"), Some(5));
        assert_eq!(weekday("2000-02-29"), Some(2));
        assert_eq!(weekday("2026-1"), None);
    }

    #[test]
    fn sunrise_and_sunset_are_read() {
        let day = crate::timefmt::days_from_civil(2026, 12, 20);
        let beijing = sun("2026-12-20", Some("2026-12-20T07:31"), Some("2026-12-20T16:52"), Some(33_620.0));
        assert_eq!(beijing, Some(Sun { day, rise: Some(7 * 3600 + 31 * 60), set: Some(16 * 3600 + 52 * 60), daylight: 33_620.0 }));
        let polar = sun("2026-12-20", Some("2026-12-20T00:00"), Some("2026-12-20T00:00"), Some(0.0));
        assert_eq!(polar, Some(Sun { day, rise: None, set: None, daylight: 0.0 }));
        assert_eq!(wall_seconds("1970-01-02T01:30"), Some(86_400 + 5400));
    }

    #[test]
    fn codes_name_the_sky() {
        assert_eq!(Sky::from_code(0), Sky::Clear);
        assert_eq!(Sky::from_code(63), Sky::Rain);
        assert_eq!(Sky::from_code(96), Sky::Thunder);
        assert_eq!(Sky::from_code(42), Sky::Overcast);
    }

    #[test]
    fn coordinates_are_read_as_a_place() {
        assert_eq!(coordinates("41.85, -87.65"), Some((41.85, -87.65)));
        assert_eq!(coordinates("Springfield, IL"), None);
        assert_eq!(coordinates("95, 0"), None);
    }
}
