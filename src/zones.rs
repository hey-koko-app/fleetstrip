//! The time in other places. A place is named as a person would: a city, or
//! a time zone's own name such as Asia/Tokyo. Its time zone is found without
//! the network where it can be: a zone by its name, a well-known city in
//! English or Chinese (Beijing, 北京), or a city a zone is named after
//! (Tokyo, New York); else Open-Meteo's geocoding is asked, once. The time
//! there is worked out each second from the zone's rules, which the system keeps.

use crate::feeds::weather;
use crate::i18n::Lang;
use crate::platform;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(2 * 60);

/// A place's name to show, and how many seconds its clocks are ahead of UTC now.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub offset: i32,
}

/// What a clock of a place can show.
#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Looking,
    Ready(Place),
    /// No place or time zone of that name.
    NotFound,
    /// It could not be looked up; it is tried again in a few minutes.
    Failed,
}

/// Reports by the place each widget names; "" is this Mac's.
pub type Book = HashMap<String, Report>;

enum Lookup {
    Searching,
    Found { name: String, zone: String },
    NotFound,
    Failed(Instant),
}

/// Finds places' time zones, looking up on a thread of its own those it does not know.
#[derive(Default)]
pub struct Client {
    found: Arc<Mutex<HashMap<(String, Lang), Lookup>>>,
}

impl Client {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the clocks of `places` show at `unix`, with names in `lang`.
    pub fn book(&self, places: &[String], lang: Lang, unix: i64) -> Book {
        places.iter().map(|p| (p.clone(), self.report(p, lang, unix))).collect()
    }

    fn report(&self, place: &str, lang: Lang, unix: i64) -> Report {
        if place.trim().is_empty() {
            let name = weather::zone_city().map(|c| translate(&c, lang)).unwrap_or_default();
            return Report::Ready(Place { name, offset: crate::timefmt::LocalTime::at(unix).offset });
        }
        let (name, zone) = match self.zone(place.trim(), lang) {
            Ok(found) => found,
            Err(report) => return report,
        };
        match platform::utc_offset(&zone, unix) {
            Some(offset) => Report::Ready(Place { name, offset }),
            None => Report::NotFound,
        }
    }

    /// The name to show and the time zone of `place`, or what to report until they are known.
    fn zone(&self, place: &str, lang: Lang) -> Result<(String, String), Report> {
        if let Some(found) = offline(place, lang) {
            return Ok(found);
        }
        let key = (place.to_string(), lang);
        let Ok(mut found) = self.found.lock() else { return Err(Report::Failed) };
        match found.get(&key) {
            Some(Lookup::Found { name, zone }) => return Ok((name.clone(), zone.clone())),
            Some(Lookup::NotFound) => return Err(Report::NotFound),
            Some(Lookup::Searching) => return Err(Report::Looking),
            Some(Lookup::Failed(at)) if at.elapsed() < RETRY => return Err(Report::Failed),
            _ => {}
        }
        found.insert(key.clone(), Lookup::Searching);
        let shared = self.found.clone();
        let started = std::thread::Builder::new().name("zones".into()).spawn(move || {
            let lookup = match weather::find_zone(&key.0, key.1) {
                Ok(Some((name, zone))) => Lookup::Found { name, zone },
                Ok(None) => Lookup::NotFound,
                Err(e) => {
                    eprintln!("FleetStrip: world clock: cannot look up {:?}: {e}", key.0);
                    Lookup::Failed(Instant::now())
                }
            };
            if let Ok(mut f) = shared.lock() {
                f.insert(key, lookup);
            }
        });
        if started.is_err() {
            found.insert((place.to_string(), lang), Lookup::Failed(Instant::now()));
            return Err(Report::Failed);
        }
        Err(Report::Looking)
    }
}

/// Well-known cities, in English and in Chinese, with their time zones: those
/// no zone is named after, and those that are, for their Chinese names.
pub(crate) const CITIES: &[(&str, &str, &str)] = &[
    ("Beijing", "北京", "Asia/Shanghai"),
    ("Shanghai", "上海", "Asia/Shanghai"),
    ("Shenzhen", "深圳", "Asia/Shanghai"),
    ("Guangzhou", "广州", "Asia/Shanghai"),
    ("Hangzhou", "杭州", "Asia/Shanghai"),
    ("Nanjing", "南京", "Asia/Shanghai"),
    ("Suzhou", "苏州", "Asia/Shanghai"),
    ("Wuhan", "武汉", "Asia/Shanghai"),
    ("Chengdu", "成都", "Asia/Shanghai"),
    ("Chongqing", "重庆", "Asia/Shanghai"),
    ("Tianjin", "天津", "Asia/Shanghai"),
    ("Xi'an", "西安", "Asia/Shanghai"),
    ("Hong Kong", "香港", "Asia/Hong_Kong"),
    ("Macau", "澳门", "Asia/Macau"),
    ("Taipei", "台北", "Asia/Taipei"),
    ("Tokyo", "东京", "Asia/Tokyo"),
    ("Osaka", "大阪", "Asia/Tokyo"),
    ("Seoul", "首尔", "Asia/Seoul"),
    ("Singapore", "新加坡", "Asia/Singapore"),
    ("Bangkok", "曼谷", "Asia/Bangkok"),
    ("Mumbai", "孟买", "Asia/Kolkata"),
    ("New Delhi", "新德里", "Asia/Kolkata"),
    ("Bangalore", "班加罗尔", "Asia/Kolkata"),
    ("Kolkata", "加尔各答", "Asia/Kolkata"),
    ("Kathmandu", "加德满都", "Asia/Kathmandu"),
    ("Dubai", "迪拜", "Asia/Dubai"),
    ("Moscow", "莫斯科", "Europe/Moscow"),
    ("London", "伦敦", "Europe/London"),
    ("Paris", "巴黎", "Europe/Paris"),
    ("Berlin", "柏林", "Europe/Berlin"),
    ("Munich", "慕尼黑", "Europe/Berlin"),
    ("Frankfurt", "法兰克福", "Europe/Berlin"),
    ("Amsterdam", "阿姆斯特丹", "Europe/Amsterdam"),
    ("Zurich", "苏黎世", "Europe/Zurich"),
    ("Geneva", "日内瓦", "Europe/Zurich"),
    ("Rome", "罗马", "Europe/Rome"),
    ("Madrid", "马德里", "Europe/Madrid"),
    ("Stockholm", "斯德哥尔摩", "Europe/Stockholm"),
    ("New York", "纽约", "America/New_York"),
    ("Boston", "波士顿", "America/New_York"),
    ("Washington", "华盛顿", "America/New_York"),
    ("Atlanta", "亚特兰大", "America/New_York"),
    ("Miami", "迈阿密", "America/New_York"),
    ("Toronto", "多伦多", "America/Toronto"),
    ("Chicago", "芝加哥", "America/Chicago"),
    ("Houston", "休斯顿", "America/Chicago"),
    ("Dallas", "达拉斯", "America/Chicago"),
    ("Austin", "奥斯汀", "America/Chicago"),
    ("Denver", "丹佛", "America/Denver"),
    ("Phoenix", "凤凰城", "America/Phoenix"),
    ("Los Angeles", "洛杉矶", "America/Los_Angeles"),
    ("San Francisco", "旧金山", "America/Los_Angeles"),
    ("San Jose", "圣何塞", "America/Los_Angeles"),
    ("San Diego", "圣迭戈", "America/Los_Angeles"),
    ("Seattle", "西雅图", "America/Los_Angeles"),
    ("Vancouver", "温哥华", "America/Vancouver"),
    ("Mexico City", "墨西哥城", "America/Mexico_City"),
    ("São Paulo", "圣保罗", "America/Sao_Paulo"),
    ("Sydney", "悉尼", "Australia/Sydney"),
    ("Melbourne", "墨尔本", "Australia/Melbourne"),
    ("Auckland", "奥克兰", "Pacific/Auckland"),
    ("Honolulu", "檀香山", "Pacific/Honolulu"),
];

/// A city's name as `lang` writes it, where the list of well-known cities has it.
fn translate(city: &str, lang: Lang) -> String {
    match well_known(city) {
        Some((en, zh, _)) => (lang.strings().named)(en, zh).to_string(),
        None => city.to_string(),
    }
}

/// The well-known city called `name`, in English or in Chinese, Simplified or Traditional.
fn well_known(name: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    CITIES.iter().find(|(en, zh, _)| same(en, name) || *zh == name || crate::i18n::traditional(zh) == name)
}

/// Whether two names of a place are the same, whatever their case and
/// whether words are joined by spaces or underscores, as zones write them.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim().replace('_', " ").to_lowercase();
    plain(a) == plain(b)
}

/// The city a zone is named after: Tokyo for Asia/Tokyo, Buenos Aires for America/Argentina/Buenos_Aires.
fn city_of(zone: &str) -> String {
    zone.rsplit('/').next().unwrap_or(zone).replace('_', " ")
}

/// The time zones the system lists, one for each region.
fn zones() -> &'static [String] {
    static ZONES: OnceLock<Vec<String>> = OnceLock::new();
    ZONES.get_or_init(|| {
        let text = std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").unwrap_or_default();
        text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').nth(2)).map(str::to_string).collect()
    })
}

/// A place found without the network: (its name to show, its time zone).
fn offline(place: &str, lang: Lang) -> Option<(String, String)> {
    if place.contains('/') || ["UTC", "GMT"].iter().any(|z| z.eq_ignore_ascii_case(place)) {
        let zone = if place.contains('/') { place.to_string() } else { place.to_uppercase() };
        platform::utc_offset(&zone, 0)?;
        return Some((translate(&city_of(&zone), lang), zone));
    }
    if let Some((en, zh, zone)) = well_known(place) {
        return Some(((lang.strings().named)(en, zh).to_string(), zone.to_string()));
    }
    let zone = zones().iter().find(|z| same(&city_of(z), place))?;
    Some((city_of(zone), zone.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_found_without_the_network() {
        assert_eq!(offline("Beijing", Lang::En), Some(("Beijing".into(), "Asia/Shanghai".into())));
        assert_eq!(offline("beijing", Lang::ZhHans), Some(("北京".into(), "Asia/Shanghai".into())));
        assert_eq!(offline("北京", Lang::En), Some(("Beijing".into(), "Asia/Shanghai".into())));
        assert_eq!(offline("new york", Lang::En), Some(("New York".into(), "America/New_York".into())));
        assert_eq!(translate("Chicago", Lang::ZhHans), "芝加哥");
        assert_eq!(translate("Ulaanbaatar", Lang::ZhHans), "Ulaanbaatar");
        assert_eq!(offline("Springfield", Lang::En), None);
        // In Traditional Chinese, either way round.
        assert_eq!(offline("Tokyo", Lang::ZhHant), Some(("東京".into(), "Asia/Tokyo".into())));
        assert_eq!(offline("東京", Lang::ZhHans), Some(("东京".into(), "Asia/Tokyo".into())));
        assert_eq!(translate("台北", Lang::ZhHant), "台北");
        assert_eq!(translate("Chicago", Lang::ZhHant), "芝加哥");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn zones_are_found_by_their_names() {
        assert_eq!(offline("Asia/Tokyo", Lang::ZhHans), Some(("东京".into(), "Asia/Tokyo".into())));
        assert_eq!(offline("utc", Lang::En), Some(("UTC".into(), "UTC".into())));
        assert_eq!(offline("Asia/Atlantis", Lang::En), None);
        assert_eq!(offline("Ulaanbaatar", Lang::En), Some(("Ulaanbaatar".into(), "Asia/Ulaanbaatar".into())));
        assert_eq!(platform::utc_offset("Asia/Kathmandu", 1_800_000_000), Some(5 * 3600 + 45 * 60));
        // Chicago keeps daylight saving time in July, not in January.
        let july = crate::timefmt::days_from_civil(2027, 7, 1) * 86_400;
        let january = crate::timefmt::days_from_civil(2027, 1, 1) * 86_400;
        assert_eq!(platform::utc_offset("America/Chicago", july), Some(-5 * 3600));
        assert_eq!(platform::utc_offset("America/Chicago", january), Some(-6 * 3600));
    }
}
