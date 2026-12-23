//! Every word the user sees, per language. Code and logs stay in English;
//! the panel, the menu, the settings window and the settings file speak the
//! user's language.
//!
//! To add a language: add a variant to `Lang`, a `Strings` table, and a match
//! arm in `Lang::strings` and `Lang::from_tag`.

use crate::claude::Source;
use crate::config::TemperatureUnit;
use crate::feeds::weather::Sky;
use crate::layout::{Board, Fit, Kind, Preset, Speed};
use crate::lunar::{Festival, LunarDate};
use crate::sky::{Phase, Planet};
use crate::metrics::CoreKind;
use crate::timefmt::LocalTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    En,
    ZhHans,
    ZhHant,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::ZhHans, Lang::ZhHant];

    pub fn strings(self) -> &'static Strings {
        match self {
            Lang::En => &EN,
            Lang::ZhHans => &ZH_HANS,
            Lang::ZhHant => &ZH_HANT,
        }
    }

    /// A BCP 47 tag such as "zh-Hans-CN" or "en-US", or a locale such as
    /// "zh_TW.UTF-8". None for languages we do not have.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let t = tag.to_ascii_lowercase().replace('_', "-");
        let mut parts = t.split(['.', '@']).next().unwrap_or_default().split('-');
        match parts.next()? {
            "en" => Some(Lang::En),
            language @ ("zh" | "yue") => {
                let rest: Vec<&str> = parts.collect();
                let traditional = if rest.contains(&"hant") {
                    true
                } else if rest.contains(&"hans") {
                    false
                } else {
                    // Cantonese, and Chinese in Taiwan, Hong Kong and Macau, are written in Traditional characters.
                    language == "yue" || rest.iter().any(|p| matches!(*p, "tw" | "hk" | "mo"))
                };
                Some(if traditional { Lang::ZhHant } else { Lang::ZhHans })
            }
            _ => None,
        }
    }

    /// Whether it is Chinese, in either script.
    pub fn is_chinese(self) -> bool {
        matches!(self, Lang::ZhHans | Lang::ZhHant)
    }

    /// The first supported language in the user's preference order, else English.
    pub fn from_preferences<S: AsRef<str>>(preferred: &[S]) -> Lang {
        preferred.iter().find_map(|t| Lang::from_tag(t.as_ref())).unwrap_or(Lang::En)
    }

    /// The language's own name, as shown where the language is chosen.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::ZhHans => "简体中文",
            Lang::ZhHant => "繁體中文",
        }
    }
}

pub struct Strings {
    // Panel: this machine
    pub cpu: &'static str,
    pub gpu: &'static str,
    pub memory: &'static str,
    pub vram: &'static str,
    pub load: fn(f64) -> String,
    pub last_two_minutes: &'static str,
    pub cores: fn(u32) -> String,
    pub core_kind: fn(CoreKind) -> (&'static str, &'static str),
    pub gpu_memory_in_use: &'static str,
    pub total_memory: fn(u64) -> String,
    pub mem_app: &'static str,
    pub mem_wired: &'static str,
    pub mem_compressed: &'static str,
    pub swap: &'static str,
    pub pressure_high: &'static str,
    pub pressure_critical: &'static str,
    pub memory_pressure_high: &'static str,
    pub memory_pressure_critical: &'static str,
    pub temperature: &'static str,
    pub power: &'static str,
    pub fan: &'static str,
    pub rpm: &'static str,
    pub download: &'static str,
    pub upload: &'static str,
    pub disk: &'static str,
    pub disk_free: fn(u64) -> String,
    pub disk_read: &'static str,
    pub disk_write: &'static str,
    pub date: fn(&LocalTime) -> String,
    pub weekday: fn(&LocalTime) -> &'static str,
    pub date_and_weekday: fn(&LocalTime) -> String,
    /// A date with its year and weekday (0 = Sunday): "Fri, Jan 1, 2027".
    pub full_date: fn(i32, u32, u32, u32) -> String,

    // Clocks of other places
    /// The name of this Mac's place when its time zone names no city.
    pub here: &'static str,
    /// Under this Mac's own clock in a world clock.
    pub local_time: &'static str,
    /// How a place's day and time differ from here: days ahead (-1, 0, 1), minutes ahead.
    pub time_difference: fn(i64, i32) -> String,
    /// The same, shorter: the minutes ahead alone.
    pub hours_difference: fn(i32) -> String,
    pub zone_looking: &'static str,
    pub zone_failed: fn(&str) -> String,

    // Countdown
    pub countdown: &'static str,
    pub new_year: fn(i32) -> String,
    pub happy_new_year: &'static str,
    pub countdown_today: &'static str,
    /// The unit after a number of days to come, and of days gone.
    pub days_unit: fn(i64) -> &'static str,
    pub days_ago_unit: fn(i64) -> &'static str,
    /// How much of a year has gone, in percent.
    pub year_gone: fn(i32, f64) -> String,
    pub bad_date: fn(&str) -> String,

    // Chinese calendar
    /// A lunar date: "冬月十二", "11th Month, Day 12"; and its month and its day alone.
    pub lunar_date: fn(&LunarDate) -> String,
    pub lunar_month: fn(&LunarDate) -> String,
    pub lunar_day: fn(u32) -> String,
    /// A lunar year by its stem, branch and animal: "丙午马年", "Year of the Horse".
    pub lunar_year: fn(i32) -> String,
    /// The 24 solar terms, from Minor Cold (in January) to the Winter Solstice.
    pub solar_term: fn(usize) -> &'static str,
    pub festival: fn(Festival) -> &'static str,
    /// When something comes, in days from today: "Today", "Tomorrow", "in 3 days".
    pub days_away: fn(i64) -> String,
    pub lunar_beyond: &'static str,

    // The calendar
    /// "December 2026", "2026 年 12 月"; and the month alone, "December", "12 月".
    pub month_year: fn(i32, u32) -> String,
    pub month_name: fn(u32) -> String,
    /// Whether a calendar writes each day's lunar date, festival or solar term under it.
    pub calendar_lunar: bool,
    /// A festival kept on the same day every year, such as New Year's Day, for a calendar to name.
    pub holiday: fn(u32, u32) -> Option<&'static str>,

    // The night sky
    /// Of a name given in English and in Chinese, the one to show: a star's, a constellation's.
    pub named: fn(&'static str, &'static str) -> &'static str,
    pub planet: fn(Planet) -> &'static str,
    pub moon_phase: fn(Phase) -> &'static str,
    /// The eight points of the compass, from north through east.
    pub compass: [&'static str; 8],
    /// How much of the moon is lit, in percent: "82% lit".
    pub moon_lit: fn(f64) -> String,
    pub full_moon: &'static str,
    pub new_moon: &'static str,
    /// When the sky is next fully dark, and when it is light again: "Dark at 18:05".
    pub dark_at: fn(&str) -> String,
    pub dark_until: fn(&str) -> String,
    /// For a night at midsummer, far north or south, that never gets fully dark,
    /// and for a day in the polar night that never gets light.
    pub never_dark: &'static str,
    pub never_light: &'static str,
    pub no_planets: &'static str,
    pub finding_place: &'static str,
    pub place_unavailable: &'static str,
    pub set_sky_city: &'static str,
    pub uptime: fn(f64) -> String,

    // Panel: the fleet
    pub online: fn(usize, usize) -> String,
    pub total_power: &'static str,
    /// A machine's whole-system power, and its GPU's when that is all there is.
    pub system_power: &'static str,
    pub gpu_power: &'static str,
    pub prefill: &'static str,
    pub decode: &'static str,
    pub idle: &'static str,
    pub requests: fn(u32, u32) -> String,
    pub local_model: &'static str,
    pub more_models: fn(&str, usize) -> String,
    pub head_node: &'static str,
    pub critical: &'static str,
    pub warning: &'static str,
    pub offline: &'static str,
    pub network: &'static str,
    pub gpu_average: &'static str,
    pub memory_average: &'static str,
    pub no_machines: &'static str,
    pub no_other_machines: &'static str,
    pub machine: &'static str,
    pub choose_machine: &'static str,
    pub not_found: &'static str,

    // Panel: weather
    pub weather: &'static str,
    pub weather_loading: &'static str,
    pub weather_unavailable: &'static str,
    pub sunrise: &'static str,
    pub sunset: &'static str,
    /// How long the sun is up.
    pub daylight: &'static str,
    /// A length of time, in hours and minutes.
    pub duration: fn(i64) -> String,
    /// How long until something, in hours and minutes.
    pub in_duration: fn(i64) -> String,
    /// How much longer (or, below 0, shorter) tomorrow's daylight is, in seconds.
    pub daylight_change: fn(i64) -> String,
    pub polar_night: &'static str,
    pub midnight_sun: &'static str,
    pub air_loading: &'static str,
    pub air_unavailable: &'static str,
    /// The six bands of the air quality index, from good to hazardous.
    pub aqi_level: fn(usize) -> &'static str,
    pub aqi_past: &'static str,
    pub aqi_next: &'static str,
    pub city_not_found: fn(&str) -> String,
    /// Today's highest and lowest temperature.
    pub high_low: fn(&str, &str) -> String,
    pub sky: fn(Sky) -> &'static str,
    pub now: &'static str,
    pub hour: fn(u32) -> String,
    pub today: &'static str,
    pub weekday_short: fn(u32) -> &'static str,

    // Panel: Claude Code
    pub claude_code: &'static str,
    pub claude_sessions: fn(usize) -> String,
    pub claude_waiting: fn(usize) -> String,
    pub claude_working: fn(usize) -> String,
    pub claude_waiting_for_you: &'static str,
    pub claude_none: &'static str,
    pub claude_all_idle: &'static str,
    pub claude_at_work: &'static str,
    pub claude_new_reply: &'static str,
    /// How long ago, from seconds.
    pub ago: fn(i64) -> String,
    pub source: fn(&Source) -> String,
    /// A notification's text, after the session's name as its title.
    pub claude_replied: fn(&str) -> String,

    // Panel: Codex
    pub codex: &'static str,
    /// A notification's text, after the thread's name as its title.
    pub codex_replied: fn(&str) -> String,

    // Panel: Claude usage
    pub claude_usage: &'static str,
    /// The 5-hour window, the week, and the week of one model.
    pub usage_session: &'static str,
    pub usage_week: &'static str,
    pub usage_week_of: fn(&str) -> String,
    /// When a window starts again, from a time such as "22:30" or "Tue 23:00".
    pub usage_resets: fn(&str) -> String,
    /// A window that has started again since it was read.
    pub usage_renewed: &'static str,
    pub usage_waiting: &'static str,
    pub usage_no_claude: &'static str,
    pub usage_signed_out: &'static str,
    pub usage_no_plan: &'static str,
    pub usage_failed: &'static str,
    /// What the mark across a bar shows.
    pub usage_mark: &'static str,
    /// A window of another length, from its minutes.
    pub usage_span: fn(u32) -> String,

    // Panel: Codex usage
    pub codex_usage: &'static str,
    pub usage_no_codex: &'static str,
    pub usage_codex_signed_out: &'static str,
    pub usage_codex_no_plan: &'static str,

    // Panel: LLM serving
    pub llm_serving: &'static str,
    pub llm_none: &'static str,
    pub llm_hint: &'static str,
    pub llm_ttft: &'static str,
    pub llm_cache: &'static str,
    /// How full the KV cache is, from a percent such as "63%".
    pub llm_kv: fn(&str) -> String,
    /// The tokens in the running requests' context, from a number such as "41.2 万".
    pub llm_context: fn(&str) -> String,
    /// Over what the chart is drawn.
    pub llm_minutes: fn(u32) -> String,
    /// All the tokens the servers read in and wrote out since they started.
    pub llm_total: &'static str,

    // Panel: pictures and videos
    pub media_not_chosen: &'static str,
    pub media_choose_hint: &'static str,
    pub media_loading: &'static str,
    pub media_not_found: &'static str,
    pub media_nothing: &'static str,
    pub media_unsupported: &'static str,
    pub media_unsupported_hint: &'static str,
    pub media_unreadable: &'static str,

    // Panel: Claude tokens
    pub claude_tokens: &'static str,
    pub codex_tokens: &'static str,
    pub tokens_today: &'static str,
    pub tokens_week: &'static str,
    pub tokens_month: &'static str,
    pub tokens_input: &'static str,
    pub tokens_output: &'static str,
    pub tokens_cache_write: &'static str,
    pub tokens_cache_read: &'static str,
    /// What the tokens would cost at API prices, from an amount such as "$12".
    pub tokens_at_api: fn(&str) -> String,
    /// The same, as a label under the amount.
    pub tokens_api: &'static str,
    pub tokens_counting: &'static str,
    /// A number of tokens, short: the number and its unit, such as ("152", "万") or ("1.52", "M").
    pub token_count: fn(u64) -> (String, &'static str),
    /// A weekday in one letter or character, 0 = Sunday.
    pub weekday_letter: fn(u32) -> &'static str,

    // Calibration picture
    pub calibration_up: &'static str,
    pub calibration_hint: &'static str,

    // Menu
    /// The menu's line on the panel: how it is, then its name and serial number, as below.
    pub panel_line: fn(&str) -> String,
    pub panel_connected: &'static str,
    pub panel_serial: fn(&str) -> String,
    pub panel_searching: &'static str,
    pub machines_connecting: &'static str,
    pub machines_online: fn(usize, usize) -> String,
    /// Opens the settings window.
    pub settings: &'static str,
    pub quit: &'static str,

    // Settings window
    /// What a control is for, before it: "Language:".
    pub field: fn(&str) -> String,
    /// The tabs, besides the floating window's.
    pub settings_general: &'static str,
    pub settings_panel: &'static str,
    pub settings_desktops: &'static str,
    pub settings_notifications: &'static str,
    pub show_calibration: &'static str,
    pub orientation: &'static str,
    pub horizontal: &'static str,
    pub vertical: &'static str,
    pub rotate: &'static str,
    pub brightness_title: &'static str,
    pub floating_window: &'static str,
    /// What the floating window shows, and its choices.
    pub window_show: &'static str,
    pub window_off: &'static str,
    pub window_strip: &'static str,
    pub window_square: &'static str,
    pub window_opacity: &'static str,
    /// The tool tip on the floating window's resize button, given the sizes it offers.
    pub window_resize_tip: fn(&[u32]) -> String,
    pub appearance: &'static str,
    pub language: &'static str,
    /// The two fonts, the choice of one not listed, and a dialog for it.
    pub font_chinese_title: &'static str,
    pub font_latin_title: &'static str,
    pub font_other: &'static str,
    pub font_message: &'static str,
    pub font_not_found: fn(&str) -> String,
    pub match_system: &'static str,
    /// A weather widget's choice of unit: as the system's region has it, °C or °F.
    pub temperature_unit: &'static str,
    pub temperature_unit_name: fn(TemperatureUnit) -> &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    /// Opens the settings file; and what else is in it.
    pub edit_settings: &'static str,
    pub edit_settings_note: &'static str,
    pub start_at_login: &'static str,

    // Menu: editing layouts
    pub edit_layout: &'static str,
    pub done_editing: &'static str,
    pub edit_hint: &'static str,
    /// The gallery's title, and the button and the menu's item that open it.
    pub add_widget: &'static str,
    /// What to do in it, and what it says when there is no room for a widget.
    pub gallery_hint: &'static str,
    pub gallery_no_room: &'static str,
    pub widget_name: fn(Kind) -> &'static str,
    pub widgets_this_mac: &'static str,
    pub widgets_fleet: &'static str,
    pub widgets_more: &'static str,
    pub size: &'static str,
    pub remove: &'static str,
    pub show_machine: &'static str,
    pub set_city: &'static str,
    pub set_symbols: &'static str,
    pub media_choose: &'static str,
    pub media_choose_message: &'static str,
    pub media_choose_button: &'static str,
    /// The submenu for how long each picture shows, and its choices.
    pub media_each: &'static str,
    pub media_seconds: fn(u32) -> String,
    /// The submenu for how pictures fill their card, and its choices.
    pub media_fit: &'static str,
    pub media_fit_name: fn(Fit) -> &'static str,
    pub media_shuffle: &'static str,
    /// The submenu for how fast videos and moving pictures play, and its choices.
    pub media_speed: &'static str,
    pub media_speed_name: fn(Speed) -> String,
    pub editing_board: &'static str,
    pub board_name: fn(Board) -> &'static str,
    /// The submenu that puts a picture's layout back, and its choices: a built-in layout, or empty (None).
    pub reset_layout: &'static str,
    pub reset_to: fn(Option<Preset>) -> &'static str,
    pub city_title: &'static str,
    pub city_message: &'static str,
    /// The title asking for the city of a widget, by its name.
    pub city_for: fn(&str) -> String,
    pub clock_city_title: &'static str,
    pub clock_city_message: &'static str,
    pub set_cities: &'static str,
    pub cities_title: &'static str,
    pub cities_message: &'static str,
    pub set_countdown_title: &'static str,
    pub countdown_title_title: &'static str,
    pub countdown_title_message: &'static str,
    pub set_countdown_date: &'static str,
    pub countdown_date_title: &'static str,
    pub countdown_date_message: &'static str,
    pub symbols_title: &'static str,
    pub symbols_message: &'static str,
    pub ok: &'static str,
    pub cancel: &'static str,

    // Menu: desktops
    pub desktop: &'static str,
    pub previous_desktop: &'static str,
    pub next_desktop: &'static str,
    /// The desktop chosen falls back to this one while no machine answers.
    pub desktop_falling_back: fn(&str) -> String,
    pub new_desktop: &'static str,
    /// Desktops taking turns: how often ("Off", "Every 5 Minutes").
    pub rotation: &'static str,
    pub rotation_every: fn(u32) -> String,
    /// What the checkbox before a desktop in the settings window's list says.
    pub takes_turns: &'static str,
    /// Under that list.
    pub desktops_note: &'static str,
    /// What the arrows beside a desktop's name do.
    pub move_up: &'static str,
    pub move_down: &'static str,
    /// What the name and the bin of one of FleetStrip's own desktops say, which cannot be renamed or deleted.
    pub builtin_desktop: &'static str,
    pub duplicate_desktop: &'static str,
    pub rename_desktop: &'static str,
    pub delete_desktop: &'static str,
    pub move_desktop_left: &'static str,
    pub move_desktop_right: &'static str,
    /// The submenu for the desktop shown while no machine answers, and its choice of none.
    pub desktop_fallback: &'static str,
    pub desktop_fallback_none: &'static str,
    pub desktop_name_title: &'static str,
    pub new_desktop_message: &'static str,
    pub rename_desktop_message: &'static str,
    pub delete_desktop_title: fn(&str) -> String,
    pub delete_desktop_message: &'static str,
    pub delete: &'static str,
    /// A new desktop's name until the user gives one.
    pub desktop_numbered: fn(usize) -> String,
    /// The name of a copy of a desktop.
    pub desktop_copy: fn(&str) -> String,
    /// On a picture of a desktop with no widgets.
    pub desktop_empty: &'static str,

    // Settings window: Claude Code and Codex
    pub claude_notify: &'static str,
    pub claude_sound: &'static str,
    pub codex_notify: &'static str,
    pub codex_sound: &'static str,

    // Panel errors
    pub err_busy: &'static str,
    pub err_no_endpoints: &'static str,
    pub err_bad_reply: &'static str,
    pub err_no_reply: &'static str,
    pub err_too_large: &'static str,
    pub err_usb: fn(&str) -> String,

    /// Comment at the top of the settings file.
    pub settings_header: &'static str,
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONTHS_FULL: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS_EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
/// A name the tables write in Simplified Chinese, as Traditional Chinese writes it: 东京 as 東京.
pub fn traditional(zh: &'static str) -> &'static str {
    TRADITIONAL_NAMES.binary_search_by_key(&zh, |&(s, _)| s).map_or(zh, |i| TRADITIONAL_NAMES[i].1)
}

/// The names the tables of cities, stars, constellations and fonts write in
/// Simplified Chinese, as Traditional Chinese writes them, where it writes them
/// otherwise; sorted. 仙后座 is listed as it is: the system's own tables would
/// write it 仙後座.
const TRADITIONAL_NAMES: [(&str, &str); 96] = [
    ("东京", "東京"), ("乌鸦座", "烏鴉座"), ("五车二", "五車二"), ("亚特兰大", "亞特蘭大"), ("人马座", "人馬座"), ("仙后座", "仙后座"),
    ("休斯顿", "休斯頓"), ("伦敦", "倫敦"), ("六分仪座", "六分儀座"), ("兰亭黑", "蘭亭黑"), ("冬青黑体", "冬青黑體"), ("凤凰城", "鳳凰城"),
    ("凤凰座", "鳳凰座"), ("剑鱼座", "劍魚座"), ("加尔各答", "加爾各答"), ("加德满都", "加德滿都"), ("北极星", "北極星"), ("北落师门", "北落師門"),
    ("半人马座", "半人馬座"), ("华盛顿", "華盛頓"), ("南极座", "南極座"), ("南门二", "南門二"), ("南鱼座", "南魚座"), ("参宿七", "參宿七"),
    ("参宿四", "參宿四"), ("双子座", "雙子座"), ("双鱼座", "雙魚座"), ("后发座", "后髮座"), ("圆体", "圓體"), ("圆规座", "圓規座"),
    ("圣何塞", "聖何塞"), ("圣保罗", "聖保羅"), ("圣迭戈", "聖迭戈"), ("墨尔本", "墨爾本"), ("多伦多", "多倫多"), ("天坛座", "天壇座"),
    ("天炉座", "天爐座"), ("天猫座", "天貓座"), ("天蝎座", "天蠍座"), ("天鸽座", "天鴿座"), ("天鹅座", "天鵝座"), ("天鹤座", "天鶴座"),
    ("天鹰座", "天鷹座"), ("天龙座", "天龍座"), ("奥克兰", "奧克蘭"), ("奥斯汀", "奧斯汀"), ("孟买", "孟買"), ("宋体", "宋體"),
    ("宝瓶座", "寶瓶座"), ("小狮座", "小獅座"), ("小马座", "小馬座"), ("广州", "廣州"), ("手札体", "手札體"), ("斯德哥尔摩", "斯德哥爾摩"),
    ("日内瓦", "日內瓦"), ("旧金山", "舊金山"), ("时钟座", "時鐘座"), ("显微镜座", "顯微鏡座"), ("望远镜座", "望遠鏡座"), ("杜鹃座", "杜鵑座"),
    ("楷体", "楷體"), ("武汉", "武漢"), ("毕宿五", "畢宿五"), ("法兰克福", "法蘭克福"), ("波士顿", "波士頓"), ("洛杉矶", "洛杉磯"),
    ("温哥华", "溫哥華"), ("澳门", "澳門"), ("狮子座", "獅子座"), ("猎户座", "獵戶座"), ("猎犬座", "獵犬座"), ("班加罗尔", "班加羅爾"),
    ("纽约", "紐約"), ("织女星", "織女星"), ("绘架座", "繪架座"), ("网罟座", "網罟座"), ("罗盘座", "羅盤座"), ("罗马", "羅馬"),
    ("翩翩体", "翩翩體"), ("苍蝇座", "蒼蠅座"), ("苏州", "蘇州"), ("苏黎世", "蘇黎世"), ("苹方", "蘋方"), ("蝎虎座", "蠍虎座"),
    ("西雅图", "西雅圖"), ("轩辕十四", "軒轅十四"), ("达拉斯", "達拉斯"), ("迈阿密", "邁阿密"), ("重庆", "重慶"), ("长蛇座", "長蛇座"),
    ("飞马座", "飛馬座"), ("飞鱼座", "飛魚座"), ("首尔", "首爾"), ("马德里", "馬德里"), ("马腹一", "馬腹一"), ("鲸鱼座", "鯨魚座"),
];

const WEEKDAYS_ZH: [&str; 7] = ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"];

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Sizes in percent, as "75% · 50% · 25%".
fn percents(sizes: &[u32]) -> String {
    sizes.iter().map(|n| format!("{n}%")).collect::<Vec<_>>().join(" · ")
}

/// `n` in the largest of `units` (scale, name) it reaches, to three
/// significant figures: 1.52, 15.2, 152 (and 1520 when the next unit is ten
/// thousand times larger). Below the second unit, the whole number.
fn short_count(n: u64, units: &[(f64, &'static str)]) -> (String, &'static str) {
    let v = n as f64;
    let mut i = units.iter().rposition(|&(scale, _)| v >= scale).unwrap_or(0);
    // 999.96 thousand reads as 1.00 million.
    if let Some(&(next, _)) = units.get(i + 1) {
        if v / units[i].0 >= next / units[i].0 - 0.5 {
            i += 1;
        }
    }
    if i == 0 {
        return (n.to_string(), units[0].1);
    }
    let x = v / units[i].0;
    let number = if x < 9.995 {
        format!("{x:.2}")
    } else if x < 99.95 {
        format!("{x:.1}")
    } else {
        format!("{x:.0}")
    };
    (number, units[i].1)
}

/// (days, hours, minutes) of a duration in seconds.
/// Hours ahead, written "+14h" with `unit` "h", or "+5:45" for a part of an hour.
fn hours_ahead(minutes: i32, unit: &str) -> String {
    let sign = if minutes < 0 { "−" } else { "+" };
    let m = minutes.unsigned_abs();
    if m % 60 == 0 { format!("{sign}{}{unit}", m / 60) } else { format!("{sign}{}:{:02}", m / 60, m % 60) }
}

fn split(seconds: f64) -> (u64, u64, u64) {
    let m = (seconds.max(0.0) as u64) / 60;
    (m / 1440, m / 60 % 24, m % 60)
}

pub static EN: Strings = Strings {
    cpu: "CPU",
    gpu: "GPU",
    memory: "Memory",
    vram: "VRAM",
    load: |v| format!("Load {v:.2}"),
    last_two_minutes: "Last 2 min",
    cores: |n| format!("{n} cores"),
    core_kind: |k| match k {
        CoreKind::Super => ("Super", "Super"),
        CoreKind::Performance => ("Performance", "Perf"),
        CoreKind::Efficiency => ("Efficiency", "Eff"),
        CoreKind::All => ("Cores", "Cores"),
    },
    gpu_memory_in_use: "Memory in use",
    total_memory: |gb| format!("of {gb} GB"),
    mem_app: "App",
    mem_wired: "Wired",
    mem_compressed: "Compressed",
    swap: "Swap",
    pressure_high: "High pressure",
    pressure_critical: "Critical",
    memory_pressure_high: "Memory pressure high",
    memory_pressure_critical: "Memory critical",
    temperature: "Temp",
    power: "Power",
    fan: "Fan",
    rpm: "rpm",
    download: "Down",
    upload: "Up",
    disk: "Disk",
    disk_free: |gb| format!("{gb} GB free"),
    disk_read: "Read",
    disk_write: "Write",
    date: |t| format!("{} {}", MONTHS[(t.month as usize + 11) % 12], t.day),
    weekday: |t| WEEKDAYS_EN[t.weekday as usize % 7],
    date_and_weekday: |t| format!("{}, {} {}", WEEKDAYS_EN[t.weekday as usize % 7], MONTHS[(t.month as usize + 11) % 12], t.day),
    full_date: |y, m, d, w| format!("{}, {} {d}, {y}", &WEEKDAYS_EN[w as usize % 7][..3], MONTHS[(m as usize + 11) % 12]),
    here: "Here",
    local_time: "Local time",
    time_difference: |days, minutes| {
        let day = match days {
            d if d < 0 => "Yesterday",
            0 => "Today",
            _ => "Tomorrow",
        };
        if minutes == 0 { format!("{day}, same time") } else { format!("{day}, {}", hours_ahead(minutes, "h")) }
    },
    hours_difference: |minutes| if minutes == 0 { "Same time".into() } else { hours_ahead(minutes, "h") },
    zone_looking: "Looking up…",
    zone_failed: |c| format!("Can't look up {c}"),
    countdown: "Countdown",
    new_year: |y| format!("New Year {y}"),
    happy_new_year: "Happy New Year",
    countdown_today: "Today",
    days_unit: |n| if n == 1 { "day" } else { "days" },
    days_ago_unit: |n| if n == 1 { "day ago" } else { "days ago" },
    year_gone: |y, p| format!("{p:.0}% of {y} gone"),
    bad_date: |d| format!("Can't read the date {d}"),
    lunar_date: |d| format!("{}, {}", (EN.lunar_month)(d), (EN.lunar_day)(d.day)),
    lunar_month: |d| {
        let n = d.month;
        let suffix = match n {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        };
        format!("{}{n}{suffix} Month", if d.leap { "Leap " } else { "" })
    },
    lunar_day: |n| format!("Day {n}"),
    lunar_year: |y| format!("Year of the {}", ["Rat", "Ox", "Tiger", "Rabbit", "Dragon", "Snake", "Horse", "Goat", "Monkey", "Rooster", "Dog", "Pig"][crate::lunar::stem_and_branch(y).1]),
    solar_term: |k| {
        [
            "Minor Cold",
            "Major Cold",
            "Start of Spring",
            "Rain Water",
            "Awakening of Insects",
            "Spring Equinox",
            "Pure Brightness",
            "Grain Rain",
            "Start of Summer",
            "Grain Buds",
            "Grain in Ear",
            "Summer Solstice",
            "Minor Heat",
            "Major Heat",
            "Start of Autumn",
            "End of Heat",
            "White Dew",
            "Autumn Equinox",
            "Cold Dew",
            "Frost's Descent",
            "Start of Winter",
            "Minor Snow",
            "Major Snow",
            "Winter Solstice",
        ][k % 24]
    },
    festival: |f| match f {
        Festival::NewYearsEve => "New Year's Eve",
        Festival::SpringFestival => "Spring Festival",
        Festival::Lantern => "Lantern Festival",
        Festival::Qingming => "Qingming",
        Festival::DragonBoat => "Dragon Boat Festival",
        Festival::Qixi => "Qixi",
        Festival::MidAutumn => "Mid-Autumn Festival",
        Festival::DoubleNinth => "Double Ninth",
        Festival::Laba => "Laba",
    },
    days_away: |n| match n {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        n => format!("in {n} days"),
    },
    lunar_beyond: "Beyond the lunar tables",
    month_year: |y, m| format!("{} {y}", MONTHS_FULL[(m as usize + 11) % 12]),
    month_name: |m| MONTHS_FULL[(m as usize + 11) % 12].to_string(),
    calendar_lunar: false,
    holiday: |_, _| None,
    named: |en, _| en,
    planet: |p| match p {
        Planet::Mercury => "Mercury",
        Planet::Venus => "Venus",
        Planet::Mars => "Mars",
        Planet::Jupiter => "Jupiter",
        Planet::Saturn => "Saturn",
    },
    moon_phase: |p| match p {
        Phase::New => "New Moon",
        Phase::WaxingCrescent => "Waxing Crescent",
        Phase::FirstQuarter => "First Quarter",
        Phase::WaxingGibbous => "Waxing Gibbous",
        Phase::Full => "Full Moon",
        Phase::WaningGibbous => "Waning Gibbous",
        Phase::LastQuarter => "Last Quarter",
        Phase::WaningCrescent => "Waning Crescent",
    },
    compass: ["N", "NE", "E", "SE", "S", "SW", "W", "NW"],
    moon_lit: |p| format!("{p:.0}% lit"),
    full_moon: "Full moon",
    new_moon: "New moon",
    dark_at: |t| format!("Dark at {t}"),
    dark_until: |t| format!("Dark until {t}"),
    never_dark: "Not fully dark tonight",
    never_light: "No daylight today",
    no_planets: "No planets up",
    finding_place: "Finding the place…",
    place_unavailable: "Can't find the place now",
    set_sky_city: "Set a city for the sky",
    uptime: |s| match split(s) {
        (0, 0, m) => format!("Up {m} min"),
        (0, h, m) => format!("Up {}, {m} min", plural(h, "hour", "hours")),
        (d, h, _) => format!("Up {}, {}", plural(d, "day", "days"), plural(h, "hour", "hours")),
    },

    online: |on, all| format!("{on}/{all} online"),
    total_power: "Total power",
    system_power: "System",
    gpu_power: "GPU power",
    prefill: "Prefill",
    decode: "Decode",
    idle: "Idle",
    requests: |running, waiting| {
        let r = plural(running as u64, "request", "requests");
        if waiting > 0 { format!("{r} · {waiting} queued") } else { r }
    },
    local_model: "Local model",
    more_models: |first, n| format!("{first} + {} more", n - 1),
    head_node: "Head",
    critical: "▲ Crit",
    warning: "▲ Warn",
    offline: "Offline",
    network: "Network",
    gpu_average: "GPU, average",
    memory_average: "Memory, average",
    no_machines: "No machines",
    no_other_machines: "No other machines",
    machine: "Machine",
    choose_machine: "Right-click to choose a machine",
    not_found: "Not found",

    weather: "Weather",
    weather_loading: "Getting the weather…",
    weather_unavailable: "Weather unavailable",
    sunrise: "Sunrise",
    sunset: "Sunset",
    daylight: "Daylight",
    duration: |s| {
        let m = (s + 30) / 60;
        if m >= 60 { format!("{} h {} m", m / 60, m % 60) } else { format!("{m} min") }
    },
    in_duration: |s| {
        let m = (s + 59) / 60;
        if m >= 60 { format!("in {} h {} m", m / 60, m % 60) } else { format!("in {m} min") }
    },
    daylight_change: |s| {
        let (n, longer) = (s.unsigned_abs(), s > 0);
        let amount = if n >= 60 { format!("{} min {} s", n / 60, n % 60) } else { format!("{n} s") };
        match (n, longer) {
            (0, _) => "Tomorrow: as long as today".into(),
            (_, true) => format!("Tomorrow: {amount} longer"),
            (_, false) => format!("Tomorrow: {amount} shorter"),
        }
    },
    polar_night: "Polar night",
    midnight_sun: "Midnight sun",
    air_loading: "Getting the air quality…",
    air_unavailable: "Air quality unavailable",
    aqi_level: |n| ["Good", "Moderate", "Unhealthy for some", "Unhealthy", "Very unhealthy", "Hazardous"][n.min(5)],
    aqi_past: "Past 24 h",
    aqi_next: "Next 24 h",
    city_not_found: |c| if c.is_empty() { "Set a city for the weather".into() } else { format!("No place called {c}") },
    high_low: |h, l| format!("H:{h}  L:{l}"),
    sky: |k| match k {
        Sky::Clear => "Clear",
        Sky::MostlyClear => "Mostly Clear",
        Sky::PartlyCloudy => "Partly Cloudy",
        Sky::Overcast => "Cloudy",
        Sky::Fog => "Fog",
        Sky::Drizzle => "Drizzle",
        Sky::Rain => "Rain",
        Sky::FreezingRain => "Freezing Rain",
        Sky::Snow => "Snow",
        Sky::Showers => "Showers",
        Sky::SnowShowers => "Snow Showers",
        Sky::Thunder => "Thunderstorms",
    },
    now: "Now",
    hour: |h| match h % 24 {
        0 => "12AM".into(),
        12 => "12PM".into(),
        h if h < 12 => format!("{h}AM"),
        h => format!("{}PM", h - 12),
    },
    today: "Today",
    weekday_short: |d| ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d as usize % 7],

    claude_code: "Claude Code",
    claude_sessions: |n| if n == 1 { "1 session".into() } else { format!("{n} sessions") },
    claude_waiting: |n| format!("{n} waiting"),
    claude_working: |n| format!("{n} working"),
    claude_waiting_for_you: "waiting for you",
    claude_none: "No sessions running",
    claude_all_idle: "All quiet",
    claude_at_work: "Working",
    claude_new_reply: "New reply",
    ago: |s| match s {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    },
    source: |s| match s {
        Source::VsCode => "VS Code".into(),
        Source::Terminal => "Terminal".into(),
        Source::Desktop => "Claude Desktop".into(),
        Source::CodexApp => "Codex App".into(),
        Source::JetBrains => "JetBrains".into(),
        Source::Other(o) => o.clone(),
    },
    claude_replied: |folder| format!("Claude replied · {folder}"),

    codex: "Codex",
    codex_replied: |folder| format!("Codex replied · {folder}"),

    claude_usage: "Claude Usage",
    usage_session: "5-hour",
    usage_week: "Week",
    usage_week_of: |m| format!("Week · {m}"),
    usage_resets: |t| format!("resets {t}"),
    usage_renewed: "renewed",
    usage_waiting: "Reading usage…",
    usage_no_claude: "Claude Code not found",
    usage_signed_out: "Claude Code is signed out",
    usage_no_plan: "For Pro and Max plans",
    usage_failed: "Cannot read usage",
    usage_mark: "How much of the window has gone by",
    usage_span: |m| match m {
        1440 => "Day".into(),
        m if m % 1440 == 0 => format!("{} days", m / 1440),
        m if m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{m} min"),
    },

    codex_usage: "Codex Usage",
    usage_no_codex: "Codex not found",
    usage_codex_signed_out: "Codex is signed out",
    usage_codex_no_plan: "For ChatGPT plans",

    llm_serving: "LLM Serving",
    llm_none: "No LLM server answering",
    llm_hint: "Set llm_ports in the settings",
    llm_ttft: "First token",
    llm_cache: "Cache hits",
    llm_kv: |p| format!("KV cache {p}"),
    llm_context: |n| format!("Context {n}"),
    llm_minutes: |n| format!("Last {n} min"),
    llm_total: "Total",

    media_not_chosen: "No pictures or videos chosen",
    media_choose_hint: "Right-click in Edit Layout",
    media_loading: "Loading…",
    media_not_found: "The folder or file is gone",
    media_nothing: "No pictures or videos here",
    media_unsupported: "macOS cannot play these videos",
    media_unsupported_hint: "MP4 and MOV play",
    media_unreadable: "Cannot read these files",

    claude_tokens: "Claude Tokens",
    codex_tokens: "Codex Tokens",
    tokens_today: "Today",
    tokens_week: "7 days",
    tokens_month: "30 days",
    tokens_input: "Input",
    tokens_output: "Output",
    tokens_cache_write: "Cache write",
    tokens_cache_read: "Cache read",
    tokens_at_api: |c| format!("{c} at API prices"),
    tokens_api: "at API prices",
    tokens_counting: "Counting…",
    token_count: |n| short_count(n, &[(1.0, ""), (1e3, "K"), (1e6, "M"), (1e9, "B")]),
    weekday_letter: |d| ["S", "M", "T", "W", "T", "F", "S"][d as usize % 7],

    calibration_up: "↑ Top",
    calibration_hint: "Each edge should show 3 lines: red, yellow, green",

    panel_line: |s| format!("Panel: {s}"),
    panel_connected: "connected",
    panel_serial: |s| format!("S/N {s}"),
    panel_searching: "not found, check the USB cable",
    machines_connecting: "Machines: connecting…",
    machines_online: |on, all| match (on, all) {
        (_, 0) => "Machines: none listed (showing this Mac only)".to_string(),
        (0, _) => "Machines: none reachable (showing this Mac only)".to_string(),
        _ => format!("Machines: {on}/{all} online"),
    },
    settings: "Settings…",
    quit: "Quit FleetStrip",

    field: |s| format!("{s}:"),
    settings_general: "General",
    settings_panel: "Panel",
    settings_desktops: "Desktops",
    settings_notifications: "Notifications",
    show_calibration: "Show Calibration Picture (15 s)",
    orientation: "Orientation",
    horizontal: "Horizontal",
    vertical: "Vertical",
    rotate: "Rotate picture 180°",
    brightness_title: "Brightness",
    floating_window: "Floating Window",
    window_show: "Show",
    window_off: "Off",
    window_strip: "Strip (Same as Panel)",
    window_square: "Square (This Mac Only)",
    window_opacity: "Opacity",
    window_resize_tip: |sizes| format!("Drag or click to resize: {}", percents(sizes)),
    appearance: "Appearance",
    language: "Language",
    font_chinese_title: "Font for Chinese",
    font_latin_title: "Font for letters & digits",
    font_other: "Other…",
    font_message: "A font's family name as Font Book shows it, such as Songti SC or Avenir Next.",
    font_not_found: |f| format!("No font called “{f}” is installed. Write the family name as Font Book shows it, such as Songti SC."),
    match_system: "Match System",
    temperature_unit: "Temperature Unit",
    temperature_unit_name: |u| match u {
        TemperatureUnit::Auto => "Match System",
        TemperatureUnit::Celsius => "Celsius (°C)",
        TemperatureUnit::Fahrenheit => "Fahrenheit (°F)",
    },
    light: "Light",
    dark: "Dark",
    edit_settings: "Edit Settings File…",
    edit_settings_note: "The machines and a few more settings are listed in this file. Changes apply a few seconds after saving.",
    start_at_login: "Start at login",

    edit_layout: "Edit Layout…",
    done_editing: "Done Editing",
    edit_hint: "Drag to move · drag the corner dot to resize · click × to remove",
    add_widget: "Add Widgets",
    gallery_hint: "Drag a widget onto the desktop, or click it to add it where there is room",
    gallery_no_room: "No room for it: choose a smaller size, or remove a widget first",
    widget_name: |k| match k {
        Kind::Clock => "Clock",
        Kind::AnalogClock => "Analog Clock",
        Kind::WorldClock => "World Clock",
        Kind::Cpu => "CPU",
        Kind::Gpu => "GPU",
        Kind::Memory => "Memory",
        Kind::Sensors => "Temperature & Power",
        Kind::Network => "Network",
        Kind::Disk => "Disk",
        Kind::ThisMac => "This Mac",
        Kind::Fleet => "Fleet Summary",
        Kind::Machine => "Machine",
        Kind::Machines => "Other Machines",
        Kind::Llm => "LLM Serving",
        Kind::Weather => "Weather",
        Kind::Sun => "Sunrise & Sunset",
        Kind::AirQuality => "Air Quality",
        Kind::Stocks => "Stocks",
        Kind::Claude => "Claude Code",
        Kind::ClaudeUsage => "Claude Usage",
        Kind::ClaudeTokens => "Claude Tokens",
        Kind::Codex => "Codex",
        Kind::CodexUsage => "Codex Usage",
        Kind::CodexTokens => "Codex Tokens",
        Kind::Countdown => "Countdown",
        Kind::Calendar => "Calendar",
        Kind::Lunar => "Chinese Calendar",
        Kind::Sky => "Night Sky",
        Kind::Media => "Pictures & Videos",
    },
    widgets_this_mac: "This Mac",
    widgets_fleet: "Fleet",
    widgets_more: "More",
    size: "Size",
    remove: "Remove",
    show_machine: "Machine",
    set_city: "City…",
    set_symbols: "Symbols…",
    media_choose: "Choose Pictures or Videos…",
    media_choose_message: "Choose a folder of pictures and videos, which take turns, or one file.",
    media_choose_button: "Choose",
    media_each: "Each Picture For",
    media_seconds: |s| match s {
        s if s % 60 == 0 => plural((s / 60) as u64, "minute", "minutes"),
        s => plural(s as u64, "second", "seconds"),
    },
    media_fit: "Fit",
    media_fit_name: |f| match f {
        Fit::Fill => "Fill, Cropped",
        Fit::Whole => "Whole, Uncropped",
        Fit::Stretch => "Stretch to Fill",
        Fit::Blur => "Whole, on a Blur",
    },
    media_shuffle: "Shuffle",
    media_speed: "Playback Speed",
    media_speed_name: |s| if s == Speed::NORMAL { format!("{s} (Normal)") } else { s.to_string() },
    editing_board: "Picture",
    board_name: |b| match b {
        Board::Strip => "Panel Lying (1920 × 400)",
        Board::Standing => "Panel Standing (400 × 1920)",
        Board::Square => "Square Window (400 × 400)",
    },
    reset_layout: "Reset Layout",
    reset_to: |p| match p {
        Some(Preset::Fleet) => "To the Fleet's Default",
        Some(Preset::Alone) => "To This Mac's Default",
        None => "Empty",
    },
    city_title: "City for the Weather",
    city_message: "A city's name, or its latitude and longitude such as 41.88, -87.63. Leave empty for the city of this Mac's time zone.",
    city_for: |name| format!("City for {name}"),
    clock_city_title: "City for the Clock",
    clock_city_message: "A city's name, or a time zone such as Asia/Tokyo. Leave empty for this Mac's time.",
    set_cities: "Cities…",
    cities_title: "Cities for the World Clock",
    cities_message: "Cities or time zones, separated by commas, for example: Chicago, Beijing, London, Asia/Tokyo. Up to four are shown.",
    set_countdown_title: "Name…",
    countdown_title_title: "Name of the Countdown",
    countdown_title_message: "Shown above the days. Leave empty for New Year, or Countdown for another date.",
    set_countdown_date: "Date…",
    countdown_date_title: "Date to Count Down To",
    countdown_date_message: "A date such as 2027-02-06; a month and day such as 12-25, a festival or solar term such as Spring Festival or Winter Solstice, or a lunar date such as lunar 8-15, to count down to every year. Leave empty for New Year's Day.",
    symbols_title: "Stock Symbols",
    symbols_message: "Symbols as Yahoo Finance writes them, separated by commas, for example: AAPL, NVDA, ^GSPC, 600519.SS, 0700.HK, BTC-USD",
    ok: "OK",
    cancel: "Cancel",

    desktop: "Desktop",
    previous_desktop: "Previous Desktop",
    next_desktop: "Next Desktop",
    desktop_falling_back: |n| format!("Showing “{n}”: no machine answers"),
    new_desktop: "New Desktop…",
    rotation: "Take turns",
    rotation_every: |m| if m == 0 { "Off".into() } else { format!("Every {m} Minutes") },
    takes_turns: "Takes turns",
    desktops_note: "Checked desktops take turns. Click a name to change it; the arrows move a desktop, the bin deletes it. FleetStrip's own two cannot be renamed or deleted.",
    move_up: "Move Up",
    move_down: "Move Down",
    builtin_desktop: "FleetStrip's own desktop: it can be moved, not renamed or deleted",
    duplicate_desktop: "Duplicate Desktop",
    rename_desktop: "Rename Desktop…",
    delete_desktop: "Delete Desktop…",
    move_desktop_left: "Move Left",
    move_desktop_right: "Move Right",
    desktop_fallback: "When No Machine Answers, Show",
    desktop_fallback_none: "This Desktop",
    desktop_name_title: "Desktop Name",
    new_desktop_message: "A name for the new desktop. It starts empty: right-click a free cell to add widgets.",
    rename_desktop_message: "A new name for this desktop.",
    delete_desktop_title: |n| format!("Delete “{n}”?"),
    delete_desktop_message: "Its layouts are deleted with it.",
    delete: "Delete",
    desktop_numbered: |n| format!("Desktop {n}"),
    desktop_copy: |n| format!("{n} Copy"),
    desktop_empty: "No widgets here yet: choose Edit Layout… in the menu to add some",

    claude_notify: "Notify when Claude replies",
    claude_sound: "Play a sound when Claude replies",
    codex_notify: "Notify when Codex replies",
    codex_sound: "Play a sound when Codex replies",

    err_busy: "in use by another app (quit other panel software first)",
    err_no_endpoints: "unsupported USB interface",
    err_bad_reply: "unexpected reply",
    err_no_reply: "no reply",
    err_too_large: "picture too large",
    err_usb: |e| format!("USB error: {e}"),

    settings_header: "\
# FleetStrip settings. Changes apply a few seconds after saving.
#
# language    auto (match the system), en, zh-Hans, zh-Hant
# appearance  auto (match the system), light, dark
# current_desktop  the desktop shown, by name: chosen in the menu, or by swiping on the floating window
#
# [rotation]  desktops taking turns on show, those whose rotate is not false
# minutes   how long each shows before the next: 5, 10 or 20; 0 (the default) for never.
#           A desktop chosen that does not take turns stays on.
#
# [[machines]]  the other machines, read over SSH; one table per machine.
# ssh        where to connect, as ssh takes it: a Host from ~/.ssh/config or user@host
#            (key login, no password prompt)
# name       name on the strip (default: the host name)
# os         linux (default) or windows
# head       true for the head node of a cluster
# llm_ports  ports of LLM servers on that machine, for example [8000]
# via        the name of another machine here to read this one through, such as a cluster's head
#            node (Linux); ssh is then written as that machine reaches this one
#
# [display]
# orientation    horizontal (default), or vertical for a panel standing on its end
# rotate_180     true for a panel mounted upside down
# output_height  height of the picture sent to the panel: 400 for the 11.3\" panel (400 to 480)
# brightness     the panel's brightness in percent, 10 to 100 (the picture is darkened)
# smooth_video   true (default): moving pictures at 20 frames a second, colour at half resolution;
#                false: 10 a second, colour always sharp
#
# [window]  a small window on this Mac's own screen, above other windows
# show      off, strip (the panel's picture) or square (a square picture)
# last      what it showed before it was turned off, for the menu to turn it on again
# size      75, 50 or 25 (percent of 1920 x 400 or 400 x 400 points)
# edit_size 100, 75 or 50: the same while a layout is edited (by default 75, or 100 for the square)
# opacity   100 (the default), 75 or 50 percent: less, and what is under the window shows through
# position  where it was left: [x, y] in points from the top left of the main screen
#
# [font]    the fonts every widget writes in, by their family names as Font Book shows them;
#           one not installed falls back to the default, and what neither has comes from the system's own fonts
# latin     for letters and digits: SF Pro Rounded (the default), New York, Avenir Next, SF Mono ...
# zh-Hans   for Simplified Chinese: Yuanti SC (the default), PingFang SC, Songti SC, Kaiti SC ...
#           (earlier versions wrote it chinese)
#
# [weather]
# unit      auto (as in the system's Language & Region settings), celsius or fahrenheit
#
# [stocks]
# rising    the colour of a price that went up: auto (red in Chinese, green otherwise), green or red
#
# [claude]  when a Claude Code session on this Mac replies (the Claude Code widget lights up either way)
# notify    true for a macOS notification
# sound     true for a sound
#
# [[desktops]]  one table per desktop, in their order; written by the menu's Edit Layout….
#               Left out: FleetStrip's own two, Fleet and Local.
# name      its name
# fallback  the desktop shown instead while no machine answers; left out, none
# preset    the built-in layouts of its pictures not changed: fleet or alone; left out, empty
# rotate    false to sit out when desktops take turns; left out, it takes its turn
#
# [[desktops.strip]]  one table per widget of a picture of the desktop above.
#   Pictures: strip (the panel lying, 20 x 4 cells), standing (on its end, 4 x 20),
#   square (the square window, 4 x 4). Delete a picture's tables to get its preset's layout back.
# widget    clock, analog-clock, world-clock, cpu, gpu, memory, sensors, network, disk, this-mac,
#           fleet, machine, machines, llm, weather, sun, air-quality, stocks, countdown, calendar,
#           lunar, sky, claude, claude-usage, claude-tokens, codex, codex-usage, codex-tokens or media
# at        its top-left cell, [column, row] from [0, 0]
# size      [columns, rows]
# name      machine: the name of the machine to show
# city      weather, sun, air-quality, sky: a city, or \"latitude, longitude\"; left out, the city of this Mac's time zone
#           analog-clock: a city, or a time zone such as \"Asia/Tokyo\"; left out, this Mac's time
# cities    world-clock: cities or time zones, up to four, \"\" for this Mac's
# title     countdown: its name; left out, New Year, or Countdown for another date
# date      countdown: \"2027-02-06\"; for every year \"12-25\", a festival or solar term such as
#           \"Spring Festival\" or \"冬至\", or \"lunar 8-15\"; left out, New Year's Day
# unit      weather: celsius or fahrenheit; left out, as [weather] unit says
# symbols   stocks: as Yahoo Finance writes them, for example [\"AAPL\", \"^GSPC\", \"600519.SS\"]
# path      media: a folder of pictures and videos, which take turns, or one file
# seconds   media: how long each picture shows, 10 if left out; a video plays to its end
# fit       media: \"fill\" (or left out) to fill the card, cropped; \"whole\" to show each whole;
#           \"stretch\" to stretch it to the card; \"blur\" whole, on a blurred copy filling the card
# shuffle   media: true for a random order, false (or left out) for the order of the names
# speed     media: how fast videos play, from 0.25 to 2; 1 if left out

",
};

pub static ZH_HANS: Strings = Strings {
    cpu: "CPU",
    gpu: "GPU",
    memory: "内存",
    vram: "显存",
    load: |v| format!("负载 {v:.2}"),
    last_two_minutes: "近 2 分钟",
    cores: |n| format!("{n} 核"),
    core_kind: |k| match k {
        CoreKind::Super => ("超级核", "超级"),
        CoreKind::Performance => ("性能核", "性能"),
        CoreKind::Efficiency => ("能效核", "能效"),
        CoreKind::All => ("核心", "核心"),
    },
    gpu_memory_in_use: "占用内存",
    total_memory: |gb| format!("共 {gb} GB"),
    mem_app: "应用",
    mem_wired: "联动",
    mem_compressed: "已压缩",
    swap: "交换区",
    pressure_high: "压力偏高",
    pressure_critical: "内存紧张",
    memory_pressure_high: "内存压力偏高",
    memory_pressure_critical: "内存紧张",
    temperature: "温度",
    power: "功耗",
    fan: "风扇",
    rpm: "转",
    download: "下载",
    upload: "上传",
    disk: "磁盘",
    disk_free: |gb| format!("剩余 {gb} GB"),
    disk_read: "读",
    disk_write: "写",
    date: |t| format!("{}月{}日", t.month, t.day),
    weekday: |t| WEEKDAYS_ZH[t.weekday as usize % 7],
    date_and_weekday: |t| format!("{}月{}日  {}", t.month, t.day, WEEKDAYS_ZH[t.weekday as usize % 7]),
    full_date: |y, m, d, w| format!("{y}年{m}月{d}日 周{}", &WEEKDAYS_ZH[w as usize % 7][6..]),
    here: "本地",
    local_time: "本地时间",
    time_difference: |days, minutes| {
        let day = match days {
            d if d < 0 => "昨天",
            0 => "今天",
            _ => "明天",
        };
        if minutes == 0 { format!("{day} 时间相同") } else { format!("{day} {}", hours_ahead(minutes, " 小时")) }
    },
    hours_difference: |minutes| if minutes == 0 { "时间相同".into() } else { hours_ahead(minutes, " 小时") },
    zone_looking: "正在查找…",
    zone_failed: |c| format!("无法查找“{c}”"),
    countdown: "倒计时",
    new_year: |y| format!("{y} 新年"),
    happy_new_year: "新年快乐",
    countdown_today: "就是今天",
    days_unit: |_| "天",
    days_ago_unit: |_| "天前",
    year_gone: |y, p| format!("{y} 年已过去 {p:.0}%"),
    bad_date: |d| format!("无法识别日期“{d}”"),
    lunar_date: |d| format!("{}{}", (ZH_HANS.lunar_month)(d), (ZH_HANS.lunar_day)(d.day)),
    lunar_month: |d| {
        const MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
        format!("{}{}月", if d.leap { "闰" } else { "" }, MONTHS[(d.month as usize + 11) % 12])
    },
    lunar_day: |n| {
        const DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
        match n {
            10 => "初十".to_string(),
            20 => "二十".to_string(),
            30 => "三十".to_string(),
            n => format!("{}{}", ["初", "十", "廿"][(n / 10) as usize % 3], DIGITS[(n % 10) as usize]),
        }
    },
    lunar_year: |y| {
        let (stem, branch) = crate::lunar::stem_and_branch(y);
        let stems = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
        let branches = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
        let animals = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];
        format!("{}{}{}年", stems[stem], branches[branch], animals[branch])
    },
    solar_term: |k| {
        [
            "小寒", "大寒", "立春", "雨水", "惊蛰", "春分", "清明", "谷雨", "立夏", "小满", "芒种", "夏至", "小暑", "大暑", "立秋", "处暑",
            "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
        ][k % 24]
    },
    festival: |f| match f {
        Festival::NewYearsEve => "除夕",
        Festival::SpringFestival => "春节",
        Festival::Lantern => "元宵",
        Festival::Qingming => "清明",
        Festival::DragonBoat => "端午",
        Festival::Qixi => "七夕",
        Festival::MidAutumn => "中秋",
        Festival::DoubleNinth => "重阳",
        Festival::Laba => "腊八",
    },
    days_away: |n| match n {
        0 => "今天".into(),
        1 => "明天".into(),
        2 => "后天".into(),
        n => format!("{n} 天后"),
    },
    lunar_beyond: "超出农历表的范围",
    month_year: |y, m| format!("{y} 年 {m} 月"),
    month_name: |m| format!("{m} 月"),
    calendar_lunar: true,
    holiday: |m, d| match (m, d) {
        (1, 1) => Some("元旦"),
        (2, 14) => Some("情人节"),
        (3, 8) => Some("妇女节"),
        (5, 1) => Some("劳动节"),
        (6, 1) => Some("儿童节"),
        (9, 10) => Some("教师节"),
        (10, 1) => Some("国庆节"),
        (12, 25) => Some("圣诞节"),
        _ => None,
    },
    named: |_, zh| zh,
    planet: |p| match p {
        Planet::Mercury => "水星",
        Planet::Venus => "金星",
        Planet::Mars => "火星",
        Planet::Jupiter => "木星",
        Planet::Saturn => "土星",
    },
    moon_phase: |p| match p {
        Phase::New => "新月",
        Phase::WaxingCrescent => "蛾眉月",
        Phase::FirstQuarter => "上弦月",
        Phase::WaxingGibbous => "盈凸月",
        Phase::Full => "满月",
        Phase::WaningGibbous => "亏凸月",
        Phase::LastQuarter => "下弦月",
        Phase::WaningCrescent => "残月",
    },
    compass: ["北", "东北", "东", "东南", "南", "西南", "西", "西北"],
    moon_lit: |p| format!("照亮 {p:.0}%"),
    full_moon: "满月",
    new_moon: "新月",
    dark_at: |t| format!("{t} 天全黑"),
    dark_until: |t| format!("全黑到 {t}"),
    never_dark: "今夜天不会全黑",
    never_light: "今天天不会亮",
    no_planets: "没有行星在地平线上",
    finding_place: "正在查找地点…",
    place_unavailable: "暂时找不到这个地点",
    set_sky_city: "请为星空设置城市",
    uptime: |s| match split(s) {
        (0, 0, m) => format!("已运行 {m} 分钟"),
        (0, h, m) => format!("已运行 {h} 小时 {m} 分"),
        (d, h, _) => format!("已运行 {d} 天 {h} 小时"),
    },

    online: |on, all| format!("{on}/{all} 在线"),
    total_power: "整机总功耗",
    system_power: "整机功耗",
    gpu_power: "GPU 功耗",
    prefill: "读入",
    decode: "生成",
    idle: "空闲",
    requests: |running, waiting| {
        if waiting > 0 { format!("{running} 个请求 · {waiting} 排队") } else { format!("{running} 个请求") }
    },
    local_model: "本地模型",
    more_models: |first, n| format!("{first} 等 {n} 个模型"),
    head_node: "主节点",
    critical: "▲ 严重",
    warning: "▲ 注意",
    offline: "离线",
    network: "网络",
    gpu_average: "GPU 平均",
    memory_average: "内存平均",
    no_machines: "没有机器",
    no_other_machines: "没有其他机器",
    machine: "机器",
    choose_machine: "右键选择一台机器",
    not_found: "未找到",

    weather: "天气",
    weather_loading: "正在获取天气…",
    weather_unavailable: "暂时无法获取天气",
    sunrise: "日出",
    sunset: "日落",
    daylight: "白天",
    duration: |s| {
        let m = (s + 30) / 60;
        if m >= 60 { format!("{} 小时 {} 分", m / 60, m % 60) } else { format!("{m} 分钟") }
    },
    in_duration: |s| {
        let m = (s + 59) / 60;
        if m >= 60 { format!("还有 {} 小时 {} 分", m / 60, m % 60) } else { format!("还有 {m} 分钟") }
    },
    daylight_change: |s| {
        let (n, longer) = (s.unsigned_abs(), s > 0);
        let amount = if n >= 60 { format!("{} 分 {} 秒", n / 60, n % 60) } else { format!("{n} 秒") };
        match (n, longer) {
            (0, _) => "明天白天和今天一样长".into(),
            (_, true) => format!("明天白天长 {amount}"),
            (_, false) => format!("明天白天短 {amount}"),
        }
    },
    polar_night: "极夜",
    midnight_sun: "极昼",
    air_loading: "正在获取空气质量…",
    air_unavailable: "暂时无法获取空气质量",
    aqi_level: |n| ["优", "良", "轻度污染", "中度污染", "重度污染", "严重污染"][n.min(5)],
    aqi_past: "过去 24 小时",
    aqi_next: "未来 24 小时",
    city_not_found: |c| if c.is_empty() { "请设置天气的城市".into() } else { format!("找不到“{c}”") },
    high_low: |h, l| format!("最高{h} 最低{l}"),
    sky: |k| match k {
        Sky::Clear => "晴",
        Sky::MostlyClear => "大部晴朗",
        Sky::PartlyCloudy => "局部多云",
        Sky::Overcast => "阴",
        Sky::Fog => "雾",
        Sky::Drizzle => "毛毛雨",
        Sky::Rain => "雨",
        Sky::FreezingRain => "冻雨",
        Sky::Snow => "雪",
        Sky::Showers => "阵雨",
        Sky::SnowShowers => "阵雪",
        Sky::Thunder => "雷雨",
    },
    now: "现在",
    hour: |h| format!("{}时", h % 24),
    today: "今天",
    weekday_short: |d| ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][d as usize % 7],

    claude_code: "Claude Code",
    claude_sessions: |n| format!("共 {n} 个会话"),
    claude_waiting: |n| format!("{n} 个等你"),
    claude_working: |n| format!("{n} 个工作中"),
    claude_waiting_for_you: "等你回复",
    claude_none: "没有运行中的会话",
    claude_all_idle: "都空闲着",
    claude_at_work: "工作中",
    claude_new_reply: "新回复",
    ago: |s| match s {
        s if s < 60 => "刚刚".into(),
        s if s < 3600 => format!("{} 分钟前", s / 60),
        s if s < 86_400 => format!("{} 小时前", s / 3600),
        s => format!("{} 天前", s / 86_400),
    },
    source: |s| match s {
        Source::VsCode => "VS Code".into(),
        Source::Terminal => "终端".into(),
        Source::Desktop => "Claude 桌面版".into(),
        Source::CodexApp => "Codex 桌面版".into(),
        Source::JetBrains => "JetBrains".into(),
        Source::Other(o) => o.clone(),
    },
    claude_replied: |folder| format!("Claude 回复了 · {folder}"),

    codex: "Codex",
    codex_replied: |folder| format!("Codex 回复了 · {folder}"),

    claude_usage: "Claude 用量",
    usage_session: "5 小时",
    usage_week: "本周",
    usage_week_of: |m| format!("本周 · {m}"),
    usage_resets: |t| format!("{t} 重置"),
    usage_renewed: "已重置",
    usage_waiting: "正在读取用量…",
    usage_no_claude: "找不到 Claude Code",
    usage_signed_out: "Claude Code 未登录",
    usage_no_plan: "仅限 Pro 和 Max 套餐",
    usage_failed: "读不到用量",
    usage_mark: "这个时段已过去多少",
    usage_span: |m| match m {
        m if m % 1440 == 0 => format!("{} 天", m / 1440),
        m if m % 60 == 0 => format!("{} 小时", m / 60),
        m => format!("{m} 分钟"),
    },

    codex_usage: "Codex 用量",
    usage_no_codex: "找不到 Codex",
    usage_codex_signed_out: "Codex 未登录",
    usage_codex_no_plan: "仅限 ChatGPT 套餐",

    llm_serving: "LLM 推理",
    llm_none: "没有 LLM 服务在响应",
    llm_hint: "在设置里给机器填上 llm_ports",
    llm_ttft: "首字延迟",
    llm_cache: "缓存命中",
    llm_kv: |p| format!("KV 缓存 {p}"),
    llm_context: |n| format!("上下文 {n}"),
    llm_minutes: |n| format!("近 {n} 分钟"),
    llm_total: "累计",

    media_not_chosen: "还没有选图片或视频",
    media_choose_hint: "编辑布局时右键选择",
    media_loading: "正在载入…",
    media_not_found: "找不到所选的文件夹或文件",
    media_nothing: "这里没有图片或视频",
    media_unsupported: "macOS 播放不了这些视频",
    media_unsupported_hint: "MP4 和 MOV 可以播放",
    media_unreadable: "读不出这些文件",

    claude_tokens: "Claude Token",
    codex_tokens: "Codex Token",
    tokens_today: "今天",
    tokens_week: "近 7 天",
    tokens_month: "近 30 天",
    tokens_input: "输入",
    tokens_output: "输出",
    tokens_cache_write: "缓存写入",
    tokens_cache_read: "缓存读取",
    tokens_at_api: |c| format!("按 API 价 {c}"),
    tokens_api: "按 API 价",
    tokens_counting: "正在统计…",
    token_count: |n| short_count(n, &[(1.0, ""), (1e4, "万"), (1e8, "亿")]),
    weekday_letter: |d| ["日", "一", "二", "三", "四", "五", "六"][d as usize % 7],

    calibration_up: "↑ 上",
    calibration_hint: "四边应各看到 3 条线：红、黄、绿",

    panel_line: |s| format!("屏幕：{s}"),
    panel_connected: "已连接",
    panel_serial: |s| format!("序列号 {s}"),
    panel_searching: "未找到，请检查 USB 线",
    machines_connecting: "机器：正在连接…",
    machines_online: |on, all| match (on, all) {
        (_, 0) => "机器：未设置（全屏显示本机）".to_string(),
        (0, _) => "机器：都连不上（全屏显示本机）".to_string(),
        _ => format!("机器：{on}/{all} 台在线"),
    },
    settings: "设置…",
    quit: "退出 FleetStrip",

    field: |s| format!("{s}："),
    settings_general: "通用",
    settings_panel: "屏幕",
    settings_desktops: "桌面",
    settings_notifications: "通知",
    show_calibration: "显示校准画面（15 秒）",
    orientation: "屏幕方向",
    horizontal: "横向",
    vertical: "竖向",
    rotate: "画面旋转 180°",
    brightness_title: "屏幕亮度",
    floating_window: "悬浮窗",
    window_show: "显示",
    window_off: "关闭",
    window_strip: "横条（同 USB 屏幕）",
    window_square: "方块（仅本机）",
    window_opacity: "不透明度",
    window_resize_tip: |sizes| format!("拖动或点按调整大小：{}", percents(sizes)),
    appearance: "外观",
    language: "语言",
    font_chinese_title: "中文字体",
    font_latin_title: "字母和数字的字体",
    font_other: "其他…",
    font_message: "字体册里显示的字体名称（字体族），例如 Songti SC、Avenir Next。",
    font_not_found: |f| format!("没有安装名为“{f}”的字体。请填字体册里显示的字体名称，例如 Songti SC。"),
    match_system: "跟随系统",
    temperature_unit: "温度单位",
    temperature_unit_name: |u| match u {
        TemperatureUnit::Auto => "跟随系统",
        TemperatureUnit::Celsius => "摄氏度（°C）",
        TemperatureUnit::Fahrenheit => "华氏度（°F）",
    },
    light: "浅色",
    dark: "深色",
    edit_settings: "编辑设置文件…",
    edit_settings_note: "机器列表和另外几项设置写在这个文件里，保存后几秒内生效。",
    start_at_login: "登录时自动启动",

    edit_layout: "编辑布局…",
    done_editing: "完成编辑",
    edit_hint: "拖动可移动 · 拖右下角圆点可调大小 · 点 × 可移除",
    add_widget: "添加小组件",
    gallery_hint: "把小组件拖到桌面上；或者点一下，自动放到空位",
    gallery_no_room: "放不下了：换个小一点的尺寸，或者先移除一个小组件",
    widget_name: |k| match k {
        Kind::Clock => "时钟",
        Kind::AnalogClock => "圆盘时钟",
        Kind::WorldClock => "世界时钟",
        Kind::Cpu => "CPU",
        Kind::Gpu => "GPU",
        Kind::Memory => "内存",
        Kind::Sensors => "温度与功耗",
        Kind::Network => "网络",
        Kind::Disk => "磁盘",
        Kind::ThisMac => "本机概要",
        Kind::Fleet => "机群概况",
        Kind::Machine => "单台机器",
        Kind::Machines => "其余机器",
        Kind::Llm => "LLM 推理",
        Kind::Weather => "天气",
        Kind::Sun => "日出日落",
        Kind::AirQuality => "空气质量",
        Kind::Stocks => "股票",
        Kind::Claude => "Claude Code",
        Kind::ClaudeUsage => "Claude 用量",
        Kind::ClaudeTokens => "Claude Token 数",
        Kind::Codex => "Codex",
        Kind::CodexUsage => "Codex 用量",
        Kind::CodexTokens => "Codex Token 数",
        Kind::Countdown => "倒计时",
        Kind::Calendar => "日历",
        Kind::Lunar => "农历",
        Kind::Sky => "星空",
        Kind::Media => "图片和视频",
    },
    widgets_this_mac: "本机",
    widgets_fleet: "机群",
    widgets_more: "更多",
    size: "尺寸",
    remove: "移除",
    show_machine: "显示哪台机器",
    set_city: "城市…",
    set_symbols: "股票代码…",
    media_choose: "选择图片或视频…",
    media_choose_message: "选择一个放图片和视频的文件夹（轮流显示），或者一个文件。",
    media_choose_button: "选择",
    media_each: "每张图片显示",
    media_seconds: |s| if s % 60 == 0 { format!("{} 分钟", s / 60) } else { format!("{s} 秒") },
    media_fit: "填充方式",
    media_fit_name: |f| match f {
        Fit::Fill => "铺满，裁切边缘",
        Fit::Whole => "完整显示，不裁切",
        Fit::Stretch => "拉伸铺满",
        Fit::Blur => "完整显示，模糊背景",
    },
    media_shuffle: "随机顺序",
    media_speed: "播放速度",
    media_speed_name: |s| if s == Speed::NORMAL { format!("{s}（正常）") } else { s.to_string() },
    editing_board: "编辑的画面",
    board_name: |b| match b {
        Board::Strip => "横向屏幕（1920 × 400）",
        Board::Standing => "竖向屏幕（400 × 1920）",
        Board::Square => "方块悬浮窗（400 × 400）",
    },
    reset_layout: "恢复布局",
    reset_to: |p| match p {
        Some(Preset::Fleet) => "机群的默认布局",
        Some(Preset::Alone) => "本机的默认布局",
        None => "清空",
    },
    city_title: "天气的城市",
    city_message: "城市名，或经纬度，例如 31.23, 121.47。留空则用本机时区所在的城市。",
    city_for: |name| format!("{name}的城市"),
    clock_city_title: "时钟的城市",
    clock_city_message: "城市名，或时区名，例如 Asia/Tokyo。留空则显示本机时间。",
    set_cities: "城市…",
    cities_title: "世界时钟的城市",
    cities_message: "城市名或时区名，用逗号分隔，例如：芝加哥, 北京, London, Asia/Tokyo。最多显示四个。",
    set_countdown_title: "名称…",
    countdown_title_title: "倒计时的名称",
    countdown_title_message: "显示在天数上方。留空则为“新年”，其他日期为“倒计时”。",
    set_countdown_date: "日期…",
    countdown_date_title: "倒计时的日期",
    countdown_date_message: "例如 2027-02-06；写月和日（如 12-25）、节日或节气（如 春节、中秋、冬至）、农历日期（如 农历 8-15）则每年重复。留空则为新年（1 月 1 日）。",
    symbols_title: "股票代码",
    symbols_message: "按 Yahoo 财经的写法，用逗号分隔，例如：AAPL, NVDA, ^GSPC, 600519.SS, 0700.HK, BTC-USD",
    ok: "好",
    cancel: "取消",

    desktop: "桌面",
    previous_desktop: "上一个桌面",
    next_desktop: "下一个桌面",
    desktop_falling_back: |n| format!("暂时显示“{n}”：机器都连不上"),
    new_desktop: "新建桌面…",
    rotation: "自动轮换",
    rotation_every: |m| if m == 0 { "关闭".into() } else { format!("每 {m} 分钟") },
    takes_turns: "参与轮换",
    desktops_note: "勾选的桌面参与轮换。点名字可以改名，箭头调整顺序，垃圾桶删除；自带的两个桌面不能改名或删除。",
    move_up: "上移",
    move_down: "下移",
    builtin_desktop: "自带的桌面，可以调整顺序，但不能改名或删除",
    duplicate_desktop: "复制当前桌面",
    rename_desktop: "重命名桌面…",
    delete_desktop: "删除桌面…",
    move_desktop_left: "左移",
    move_desktop_right: "右移",
    desktop_fallback: "机器都连不上时显示",
    desktop_fallback_none: "不切换",
    desktop_name_title: "桌面名称",
    new_desktop_message: "给新桌面起个名字。新桌面是空的：在空格子上右键添加小组件。",
    rename_desktop_message: "给这个桌面起个新名字。",
    delete_desktop_title: |n| format!("删除“{n}”？"),
    delete_desktop_message: "它的布局会一起删除。",
    delete: "删除",
    desktop_numbered: |n| format!("桌面 {n}"),
    desktop_copy: |n| format!("{n} 副本"),
    desktop_empty: "这里还没有小组件：在菜单里选“编辑布局…”来添加",

    claude_notify: "回复时发送系统通知",
    claude_sound: "回复时播放提示音",
    codex_notify: "回复时发送系统通知",
    codex_sound: "回复时播放提示音",

    err_busy: "被其他程序占用（请先退出其他屏幕软件）",
    err_no_endpoints: "USB 接口不完整",
    err_bad_reply: "应答异常",
    err_no_reply: "没有应答",
    err_too_large: "画面太大",
    err_usb: |e| format!("USB 传输失败：{e}"),

    settings_header: "\
# FleetStrip 设置。保存后几秒内自动生效。
#
# language    auto（跟随系统）、en、zh-Hans、zh-Hant
# appearance  auto（跟随系统）、light、dark
# current_desktop  显示的桌面的名字：在菜单里选，或者在悬浮窗上滑动切换
#
# [rotation]  桌面自动轮换，轮到的是 rotate 不为 false 的桌面
# minutes   每个桌面显示几分钟再换下一个：5、10 或 20；0（默认）为不轮换。
#           选中一个不参与轮换的桌面时，就停在它上面
#
# [[machines]]  其他机器，通过 SSH 读取；每台机器写一段。
# ssh        连接目标，写法同 ssh 命令：~/.ssh/config 里的 Host，或 user@host
#            （用密钥登录，不会询问密码）
# name       屏幕上显示的名字（默认取主机名）
# os         linux（默认）或 windows
# head       集群的主节点设为 true
# llm_ports  这台机器上 LLM 服务的端口，例如 [8000]
# via        经由这里的哪台机器读取这台（填它的 name），比如集群的主节点（仅 Linux）；
#            这时 ssh 写那台机器连到这台的写法
#
# [display]
# orientation    horizontal（横向，默认），屏幕竖着放时设为 vertical（竖向）
# rotate_180     屏幕倒装时设为 true
# output_height  发给屏幕的画面高度，11.3 寸屏是 400（可选 400～480）
# brightness     屏幕亮度，百分比，10～100（调暗的是画面本身）
# smooth_video   true（默认）：画面动的时候每秒 20 帧，色彩降到一半分辨率；
#                false：每秒 10 帧，色彩始终清晰
#
# [window]  悬浮窗：显示在 Mac 自己的屏幕上，总在其他窗口之上
# show      off（关闭）、strip（横条，与 USB 屏幕相同）、square（方块）
# last      关闭前显示的是什么，在菜单里重新打开时恢复
# size      75、50 或 25（1920 x 400 或 400 x 400 点的百分比）
# edit_size 100、75 或 50：编辑布局时的大小（默认 75，方块默认 100）
# opacity   不透明度，100（默认）、75、50（百分比）；数字越小越透
# position  上次放的位置：[x, y]，从主屏幕左上角算起，单位为点
#
# [font]    所有小组件用的字体，写字体册里显示的字体名称（字体族）；没有安装的用默认字体，
#           两种字体都没有的字用系统自己的字体
# latin     字母和数字（包括俄文、希腊文）：SF Pro Rounded（默认）、New York、Avenir Next、SF Mono……
# zh-Hans   简体中文：Yuanti SC（圆体，默认）、PingFang SC（苹方）、Songti SC（宋体）、Kaiti SC（楷体）……
#           （旧版本写作 chinese）
#
# [weather]
# unit      auto（跟随系统的“语言与地区”）、celsius（摄氏）或 fahrenheit（华氏）
#
# [stocks]
# rising    上涨的颜色：auto（中文时红色，否则绿色）、green 或 red
#
# [claude]  本机的 Claude Code 会话回复时（Claude Code 小组件总会亮起）
# notify    设为 true 时发送系统通知
# sound     设为 true 时播放提示音
#
# [[desktops]]  每个桌面一段，按先后顺序；用菜单里的“编辑布局…”时自动写入。
#               不写则是 FleetStrip 自带的两个：机群和本机。
# name      桌面的名字
# fallback  机器都连不上时改显示的桌面；不写则不切换
# preset    没改过的画面用哪套自带布局：fleet（机群）或 alone（本机）；不写则是空的
# rotate    false 则不参与自动轮换；不写则参与
#
# [[desktops.strip]]  上面那个桌面的某个画面上的小组件，每个一段。
#   画面：strip（横放的屏幕，20 x 4 格）、standing（竖放，4 x 20）、square（方块悬浮窗，4 x 4）。
#   删掉某个画面的各段，即恢复成 preset 的布局。
# widget    clock、analog-clock、world-clock、cpu、gpu、memory、sensors、network、disk、this-mac、
#           fleet、machine、machines、llm、weather、sun、air-quality、stocks、countdown、calendar、
#           lunar、sky、claude、claude-usage、claude-tokens、codex、codex-usage、codex-tokens 或 media
# at        左上角所在的格子，[列, 行]，从 [0, 0] 算起
# size      [列数, 行数]
# name      machine：要显示的机器名
# city      weather、sun、air-quality、sky：城市，或\"纬度, 经度\"；不写则用本机时区所在的城市
#           analog-clock：城市，或时区名如 \"Asia/Tokyo\"；不写则显示本机时间
# cities    world-clock：城市或时区名，最多四个，\"\" 为本机
# title     countdown：名称；不写则为“新年”，其他日期为“倒计时”
# date      countdown：\"2027-02-06\"；每年重复的写 \"12-25\"、节日或节气如 \"春节\"、\"冬至\"，或 \"农历 8-15\"；
#           不写则为新年（1 月 1 日）
# unit      weather：celsius（摄氏）或 fahrenheit（华氏）；不写则按 [weather] unit
# symbols   stocks：按 Yahoo 财经的写法，例如 [\"AAPL\", \"^GSPC\", \"600519.SS\"]
# path      media：放图片和视频的文件夹（轮流显示），或者一个文件
# seconds   media：每张图片显示几秒，不写则为 10；视频播完为止
# fit       media：\"fill\"（或不写）为铺满卡片、裁切边缘；\"whole\" 为完整显示；
#           \"stretch\" 为拉伸铺满；\"blur\" 为完整显示，模糊的画面铺满背景
# shuffle   media：true 为随机顺序，false（或不写）为按文件名顺序
# speed     media：视频播放速度，0.25 到 2；不写则为 1

",
};

pub static ZH_HANT: Strings = Strings {
    cpu: "CPU",
    gpu: "GPU",
    memory: "記憶體",
    vram: "顯示記憶體",
    load: |v| format!("負載 {v:.2}"),
    last_two_minutes: "近 2 分鐘",
    cores: |n| format!("{n} 核"),
    core_kind: |k| match k {
        CoreKind::Super => ("超級核", "超級"),
        CoreKind::Performance => ("效能核", "效能"),
        CoreKind::Efficiency => ("節能核", "節能"),
        CoreKind::All => ("核心", "核心"),
    },
    gpu_memory_in_use: "佔用記憶體",
    total_memory: |gb| format!("共 {gb} GB"),
    mem_app: "App",
    mem_wired: "系統核心",
    mem_compressed: "已壓縮",
    swap: "交換檔",
    pressure_high: "壓力偏高",
    pressure_critical: "記憶體緊張",
    memory_pressure_high: "記憶體壓力偏高",
    memory_pressure_critical: "記憶體緊張",
    temperature: "溫度",
    power: "功耗",
    fan: "風扇",
    rpm: "轉",
    download: "下載",
    upload: "上傳",
    disk: "磁碟",
    disk_free: |gb| format!("剩餘 {gb} GB"),
    disk_read: "讀",
    disk_write: "寫",
    date: |t| format!("{}月{}日", t.month, t.day),
    weekday: |t| WEEKDAYS_ZH[t.weekday as usize % 7],
    date_and_weekday: |t| format!("{}月{}日  {}", t.month, t.day, WEEKDAYS_ZH[t.weekday as usize % 7]),
    full_date: |y, m, d, w| format!("{y}年{m}月{d}日 週{}", &WEEKDAYS_ZH[w as usize % 7][6..]),
    here: "本地",
    local_time: "本地時間",
    time_difference: |days, minutes| {
        let day = match days {
            d if d < 0 => "昨天",
            0 => "今天",
            _ => "明天",
        };
        if minutes == 0 { format!("{day} 時間相同") } else { format!("{day} {}", hours_ahead(minutes, " 小時")) }
    },
    hours_difference: |minutes| if minutes == 0 { "時間相同".into() } else { hours_ahead(minutes, " 小時") },
    zone_looking: "正在查詢…",
    zone_failed: |c| format!("無法查詢「{c}」"),
    countdown: "倒數計時",
    new_year: |y| format!("{y} 新年"),
    happy_new_year: "新年快樂",
    countdown_today: "就是今天",
    days_unit: |_| "天",
    days_ago_unit: |_| "天前",
    year_gone: |y, p| format!("{y} 年已過去 {p:.0}%"),
    bad_date: |d| format!("無法辨識日期「{d}」"),
    lunar_date: |d| format!("{}{}", (ZH_HANT.lunar_month)(d), (ZH_HANT.lunar_day)(d.day)),
    lunar_month: |d| {
        const MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "臘"];
        format!("{}{}月", if d.leap { "閏" } else { "" }, MONTHS[(d.month as usize + 11) % 12])
    },
    lunar_day: |n| {
        const DIGITS: [&str; 10] = ["", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
        match n {
            10 => "初十".to_string(),
            20 => "二十".to_string(),
            30 => "三十".to_string(),
            n => format!("{}{}", ["初", "十", "廿"][(n / 10) as usize % 3], DIGITS[(n % 10) as usize]),
        }
    },
    lunar_year: |y| {
        let (stem, branch) = crate::lunar::stem_and_branch(y);
        let stems = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
        let branches = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
        let animals = ["鼠", "牛", "虎", "兔", "龍", "蛇", "馬", "羊", "猴", "雞", "狗", "豬"];
        format!("{}{}{}年", stems[stem], branches[branch], animals[branch])
    },
    solar_term: |k| {
        [
            "小寒", "大寒", "立春", "雨水", "驚蟄", "春分", "清明", "穀雨", "立夏", "小滿", "芒種", "夏至", "小暑", "大暑", "立秋", "處暑",
            "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
        ][k % 24]
    },
    festival: |f| match f {
        Festival::NewYearsEve => "除夕",
        Festival::SpringFestival => "春節",
        Festival::Lantern => "元宵",
        Festival::Qingming => "清明",
        Festival::DragonBoat => "端午",
        Festival::Qixi => "七夕",
        Festival::MidAutumn => "中秋",
        Festival::DoubleNinth => "重陽",
        Festival::Laba => "臘八",
    },
    days_away: |n| match n {
        0 => "今天".into(),
        1 => "明天".into(),
        2 => "後天".into(),
        n => format!("{n} 天後"),
    },
    lunar_beyond: "超出農曆表的範圍",
    month_year: |y, m| format!("{y} 年 {m} 月"),
    month_name: |m| format!("{m} 月"),
    calendar_lunar: true,
    holiday: |m, d| match (m, d) {
        (1, 1) => Some("元旦"),
        (2, 14) => Some("情人節"),
        (3, 8) => Some("婦女節"),
        (5, 1) => Some("勞動節"),
        (12, 25) => Some("聖誕節"),
        _ => None,
    },
    named: |_, zh| traditional(zh),
    planet: |p| match p {
        Planet::Mercury => "水星",
        Planet::Venus => "金星",
        Planet::Mars => "火星",
        Planet::Jupiter => "木星",
        Planet::Saturn => "土星",
    },
    moon_phase: |p| match p {
        Phase::New => "新月",
        Phase::WaxingCrescent => "蛾眉月",
        Phase::FirstQuarter => "上弦月",
        Phase::WaxingGibbous => "盈凸月",
        Phase::Full => "滿月",
        Phase::WaningGibbous => "虧凸月",
        Phase::LastQuarter => "下弦月",
        Phase::WaningCrescent => "殘月",
    },
    compass: ["北", "東北", "東", "東南", "南", "西南", "西", "西北"],
    moon_lit: |p| format!("照亮 {p:.0}%"),
    full_moon: "滿月",
    new_moon: "新月",
    dark_at: |t| format!("{t} 天全黑"),
    dark_until: |t| format!("全黑到 {t}"),
    never_dark: "今夜天不會全黑",
    never_light: "今天天不會亮",
    no_planets: "沒有行星在地平線上",
    finding_place: "正在查詢地點…",
    place_unavailable: "暫時找不到這個地點",
    set_sky_city: "請為星空設定城市",
    uptime: |s| match split(s) {
        (0, 0, m) => format!("已執行 {m} 分鐘"),
        (0, h, m) => format!("已執行 {h} 小時 {m} 分"),
        (d, h, _) => format!("已執行 {d} 天 {h} 小時"),
    },

    online: |on, all| format!("{on}/{all} 線上"),
    total_power: "整機總功耗",
    system_power: "整機功耗",
    gpu_power: "GPU 功耗",
    prefill: "讀入",
    decode: "生成",
    idle: "閒置",
    requests: |running, waiting| {
        if waiting > 0 { format!("{running} 個請求 · {waiting} 排隊") } else { format!("{running} 個請求") }
    },
    local_model: "本機模型",
    more_models: |first, n| format!("{first} 等 {n} 個模型"),
    head_node: "主節點",
    critical: "▲ 嚴重",
    warning: "▲ 注意",
    offline: "離線",
    network: "網路",
    gpu_average: "GPU 平均",
    memory_average: "記憶體平均",
    no_machines: "沒有機器",
    no_other_machines: "沒有其他機器",
    machine: "機器",
    choose_machine: "按右鍵選擇一台機器",
    not_found: "找不到",

    weather: "天氣",
    weather_loading: "正在取得天氣…",
    weather_unavailable: "暫時無法取得天氣",
    sunrise: "日出",
    sunset: "日落",
    daylight: "白天",
    duration: |s| {
        let m = (s + 30) / 60;
        if m >= 60 { format!("{} 小時 {} 分", m / 60, m % 60) } else { format!("{m} 分鐘") }
    },
    in_duration: |s| {
        let m = (s + 59) / 60;
        if m >= 60 { format!("還有 {} 小時 {} 分", m / 60, m % 60) } else { format!("還有 {m} 分鐘") }
    },
    daylight_change: |s| {
        let (n, longer) = (s.unsigned_abs(), s > 0);
        let amount = if n >= 60 { format!("{} 分 {} 秒", n / 60, n % 60) } else { format!("{n} 秒") };
        match (n, longer) {
            (0, _) => "明天白天和今天一樣長".into(),
            (_, true) => format!("明天白天長 {amount}"),
            (_, false) => format!("明天白天短 {amount}"),
        }
    },
    polar_night: "極夜",
    midnight_sun: "極晝",
    air_loading: "正在取得空氣品質…",
    air_unavailable: "暫時無法取得空氣品質",
    aqi_level: |n| ["優", "良", "輕度汙染", "中度汙染", "重度汙染", "嚴重汙染"][n.min(5)],
    aqi_past: "過去 24 小時",
    aqi_next: "未來 24 小時",
    city_not_found: |c| if c.is_empty() { "請設定天氣的城市".into() } else { format!("找不到「{c}」") },
    high_low: |h, l| format!("最高{h} 最低{l}"),
    sky: |k| match k {
        Sky::Clear => "晴",
        Sky::MostlyClear => "大部晴朗",
        Sky::PartlyCloudy => "局部多雲",
        Sky::Overcast => "陰",
        Sky::Fog => "霧",
        Sky::Drizzle => "毛毛雨",
        Sky::Rain => "雨",
        Sky::FreezingRain => "凍雨",
        Sky::Snow => "雪",
        Sky::Showers => "陣雨",
        Sky::SnowShowers => "陣雪",
        Sky::Thunder => "雷雨",
    },
    now: "現在",
    hour: |h| format!("{}時", h % 24),
    today: "今天",
    weekday_short: |d| ["週日", "週一", "週二", "週三", "週四", "週五", "週六"][d as usize % 7],

    claude_code: "Claude Code",
    claude_sessions: |n| format!("共 {n} 個對話"),
    claude_waiting: |n| format!("{n} 個等你"),
    claude_working: |n| format!("{n} 個工作中"),
    claude_waiting_for_you: "等你回覆",
    claude_none: "沒有執行中的對話",
    claude_all_idle: "都閒置著",
    claude_at_work: "工作中",
    claude_new_reply: "新回覆",
    ago: |s| match s {
        s if s < 60 => "剛剛".into(),
        s if s < 3600 => format!("{} 分鐘前", s / 60),
        s if s < 86_400 => format!("{} 小時前", s / 3600),
        s => format!("{} 天前", s / 86_400),
    },
    source: |s| match s {
        Source::VsCode => "VS Code".into(),
        Source::Terminal => "終端機".into(),
        Source::Desktop => "Claude 桌面版".into(),
        Source::CodexApp => "Codex 桌面版".into(),
        Source::JetBrains => "JetBrains".into(),
        Source::Other(o) => o.clone(),
    },
    claude_replied: |folder| format!("Claude 回覆了 · {folder}"),

    codex: "Codex",
    codex_replied: |folder| format!("Codex 回覆了 · {folder}"),

    claude_usage: "Claude 用量",
    usage_session: "5 小時",
    usage_week: "本週",
    usage_week_of: |m| format!("本週 · {m}"),
    usage_resets: |t| format!("{t} 重置"),
    usage_renewed: "已重置",
    usage_waiting: "正在讀取用量…",
    usage_no_claude: "找不到 Claude Code",
    usage_signed_out: "Claude Code 未登入",
    usage_no_plan: "僅限 Pro 和 Max 方案",
    usage_failed: "讀不到用量",
    usage_mark: "這個時段已過去多少",
    usage_span: |m| match m {
        m if m % 1440 == 0 => format!("{} 天", m / 1440),
        m if m % 60 == 0 => format!("{} 小時", m / 60),
        m => format!("{m} 分鐘"),
    },

    codex_usage: "Codex 用量",
    usage_no_codex: "找不到 Codex",
    usage_codex_signed_out: "Codex 未登入",
    usage_codex_no_plan: "僅限 ChatGPT 方案",

    llm_serving: "LLM 推理",
    llm_none: "沒有 LLM 服務在回應",
    llm_hint: "在設定裡給機器填上 llm_ports",
    llm_ttft: "首字延遲",
    llm_cache: "快取命中",
    llm_kv: |p| format!("KV 快取 {p}"),
    llm_context: |n| format!("上下文 {n}"),
    llm_minutes: |n| format!("近 {n} 分鐘"),
    llm_total: "累計",

    media_not_chosen: "還沒有選圖片或影片",
    media_choose_hint: "編輯佈局時按右鍵選擇",
    media_loading: "正在載入…",
    media_not_found: "找不到所選的資料夾或檔案",
    media_nothing: "這裡沒有圖片或影片",
    media_unsupported: "macOS 播放不了這些影片",
    media_unsupported_hint: "MP4 和 MOV 可以播放",
    media_unreadable: "讀不出這些檔案",

    claude_tokens: "Claude Token",
    codex_tokens: "Codex Token",
    tokens_today: "今天",
    tokens_week: "近 7 天",
    tokens_month: "近 30 天",
    tokens_input: "輸入",
    tokens_output: "輸出",
    tokens_cache_write: "快取寫入",
    tokens_cache_read: "快取讀取",
    tokens_at_api: |c| format!("按 API 價 {c}"),
    tokens_api: "按 API 價",
    tokens_counting: "正在統計…",
    token_count: |n| short_count(n, &[(1.0, ""), (1e4, "萬"), (1e8, "億")]),
    weekday_letter: |d| ["日", "一", "二", "三", "四", "五", "六"][d as usize % 7],

    calibration_up: "↑ 上",
    calibration_hint: "四邊應各看到 3 條線：紅、黃、綠",

    panel_line: |s| format!("螢幕：{s}"),
    panel_connected: "已連線",
    panel_serial: |s| format!("序號 {s}"),
    panel_searching: "找不到，請檢查 USB 線",
    machines_connecting: "機器：正在連線…",
    machines_online: |on, all| match (on, all) {
        (_, 0) => "機器：未設定（全螢幕顯示本機）".to_string(),
        (0, _) => "機器：都連不上（全螢幕顯示本機）".to_string(),
        _ => format!("機器：{on}/{all} 台線上"),
    },
    settings: "設定…",
    quit: "結束 FleetStrip",

    field: |s| format!("{s}："),
    settings_general: "一般",
    settings_panel: "螢幕",
    settings_desktops: "桌面",
    settings_notifications: "通知",
    show_calibration: "顯示校正畫面（15 秒）",
    orientation: "螢幕方向",
    horizontal: "橫向",
    vertical: "直向",
    rotate: "畫面旋轉 180°",
    brightness_title: "螢幕亮度",
    floating_window: "浮動視窗",
    window_show: "顯示",
    window_off: "關閉",
    window_strip: "橫條（同 USB 螢幕）",
    window_square: "方塊（僅本機）",
    window_opacity: "不透明度",
    window_resize_tip: |sizes| format!("拖移或按一下以調整大小：{}", percents(sizes)),
    appearance: "外觀",
    language: "語言",
    font_chinese_title: "中文字型",
    font_latin_title: "字母和數字的字型",
    font_other: "其他…",
    font_message: "字體簿裡顯示的字型名稱（字體系列），例如 Songti TC、Avenir Next。",
    font_not_found: |f| format!("沒有安裝名為「{f}」的字型。請填字體簿裡顯示的字型名稱，例如 Songti TC。"),
    match_system: "跟隨系統",
    temperature_unit: "溫度單位",
    temperature_unit_name: |u| match u {
        TemperatureUnit::Auto => "跟隨系統",
        TemperatureUnit::Celsius => "攝氏（°C）",
        TemperatureUnit::Fahrenheit => "華氏（°F）",
    },
    light: "淺色",
    dark: "深色",
    edit_settings: "編輯設定檔…",
    edit_settings_note: "機器列表和另外幾項設定寫在這個檔案裡，儲存後幾秒內生效。",
    start_at_login: "登入時自動啟動",

    edit_layout: "編輯佈局…",
    done_editing: "完成編輯",
    edit_hint: "拖移可移動 · 拖移右下角圓點可調整大小 · 按 × 可移除",
    add_widget: "新增小工具",
    gallery_hint: "把小工具拖到桌面上；或按一下，自動放到空位",
    gallery_no_room: "放不下了：換小一點的尺寸，或先移除一個小工具",
    widget_name: |k| match k {
        Kind::Clock => "時鐘",
        Kind::AnalogClock => "圓盤時鐘",
        Kind::WorldClock => "世界時鐘",
        Kind::Cpu => "CPU",
        Kind::Gpu => "GPU",
        Kind::Memory => "記憶體",
        Kind::Sensors => "溫度與功耗",
        Kind::Network => "網路",
        Kind::Disk => "磁碟",
        Kind::ThisMac => "本機概要",
        Kind::Fleet => "機群概況",
        Kind::Machine => "單台機器",
        Kind::Machines => "其餘機器",
        Kind::Llm => "LLM 推理",
        Kind::Weather => "天氣",
        Kind::Sun => "日出日落",
        Kind::AirQuality => "空氣品質",
        Kind::Stocks => "股票",
        Kind::Claude => "Claude Code",
        Kind::ClaudeUsage => "Claude 用量",
        Kind::ClaudeTokens => "Claude Token 數",
        Kind::Codex => "Codex",
        Kind::CodexUsage => "Codex 用量",
        Kind::CodexTokens => "Codex Token 數",
        Kind::Countdown => "倒數計時",
        Kind::Calendar => "日曆",
        Kind::Lunar => "農曆",
        Kind::Sky => "星空",
        Kind::Media => "圖片和影片",
    },
    widgets_this_mac: "本機",
    widgets_fleet: "機群",
    widgets_more: "更多",
    size: "尺寸",
    remove: "移除",
    show_machine: "顯示哪台機器",
    set_city: "城市…",
    set_symbols: "股票代號…",
    media_choose: "選擇圖片或影片…",
    media_choose_message: "選擇一個放圖片和影片的資料夾（輪流顯示），或者一個檔案。",
    media_choose_button: "選擇",
    media_each: "每張圖片顯示",
    media_seconds: |s| if s % 60 == 0 { format!("{} 分鐘", s / 60) } else { format!("{s} 秒") },
    media_fit: "填滿方式",
    media_fit_name: |f| match f {
        Fit::Fill => "鋪滿，裁切邊緣",
        Fit::Whole => "完整顯示，不裁切",
        Fit::Stretch => "拉伸鋪滿",
        Fit::Blur => "完整顯示，模糊背景",
    },
    media_shuffle: "隨機順序",
    media_speed: "播放速度",
    media_speed_name: |s| if s == Speed::NORMAL { format!("{s}（正常）") } else { s.to_string() },
    editing_board: "編輯的畫面",
    board_name: |b| match b {
        Board::Strip => "橫向螢幕（1920 × 400）",
        Board::Standing => "直向螢幕（400 × 1920）",
        Board::Square => "方塊浮動視窗（400 × 400）",
    },
    reset_layout: "還原佈局",
    reset_to: |p| match p {
        Some(Preset::Fleet) => "機群的預設佈局",
        Some(Preset::Alone) => "本機的預設佈局",
        None => "清空",
    },
    city_title: "天氣的城市",
    city_message: "城市名，或經緯度，例如 25.03, 121.56。留空則用本機時區所在的城市。",
    city_for: |name| format!("{name}的城市"),
    clock_city_title: "時鐘的城市",
    clock_city_message: "城市名，或時區名，例如 Asia/Tokyo。留空則顯示本機時間。",
    set_cities: "城市…",
    cities_title: "世界時鐘的城市",
    cities_message: "城市名或時區名，用逗號分隔，例如：芝加哥, 台北, London, Asia/Tokyo。最多顯示四個。",
    set_countdown_title: "名稱…",
    countdown_title_title: "倒數計時的名稱",
    countdown_title_message: "顯示在天數上方。留空則為「新年」，其他日期為「倒數計時」。",
    set_countdown_date: "日期…",
    countdown_date_title: "倒數計時的日期",
    countdown_date_message: "例如 2027-02-06；寫月和日（如 12-25）、節日或節氣（如 春節、中秋、冬至）、農曆日期（如 農曆 8-15）則每年重複。留空則為新年（1 月 1 日）。",
    symbols_title: "股票代號",
    symbols_message: "按 Yahoo 財經的寫法，用逗號分隔，例如：AAPL, NVDA, ^GSPC, 2330.TW, 0700.HK, BTC-USD",
    ok: "好",
    cancel: "取消",

    desktop: "桌面",
    previous_desktop: "上一個桌面",
    next_desktop: "下一個桌面",
    desktop_falling_back: |n| format!("暫時顯示「{n}」：機器都連不上"),
    new_desktop: "新增桌面…",
    rotation: "自動輪換",
    rotation_every: |m| if m == 0 { "關閉".into() } else { format!("每 {m} 分鐘") },
    takes_turns: "參與輪換",
    desktops_note: "勾選的桌面參與輪換。點名字可以改名，箭頭調整順序，垃圾桶刪除；內建的兩個桌面不能改名或刪除。",
    move_up: "上移",
    move_down: "下移",
    builtin_desktop: "內建的桌面，可以調整順序，但不能改名或刪除",
    duplicate_desktop: "複製目前的桌面",
    rename_desktop: "重新命名桌面…",
    delete_desktop: "刪除桌面…",
    move_desktop_left: "左移",
    move_desktop_right: "右移",
    desktop_fallback: "機器都連不上時顯示",
    desktop_fallback_none: "不切換",
    desktop_name_title: "桌面名稱",
    new_desktop_message: "給新桌面取個名字。新桌面是空的：在空格子上按右鍵新增小工具。",
    rename_desktop_message: "給這個桌面取個新名字。",
    delete_desktop_title: |n| format!("刪除「{n}」？"),
    delete_desktop_message: "它的佈局會一起刪除。",
    delete: "刪除",
    desktop_numbered: |n| format!("桌面 {n}"),
    desktop_copy: |n| format!("{n} 拷貝"),
    desktop_empty: "這裡還沒有小工具：在選單裡選「編輯佈局…」來新增",

    claude_notify: "回覆時傳送系統通知",
    claude_sound: "回覆時播放提示音",
    codex_notify: "回覆時傳送系統通知",
    codex_sound: "回覆時播放提示音",

    err_busy: "被其他程式佔用（請先結束其他螢幕軟體）",
    err_no_endpoints: "USB 介面不完整",
    err_bad_reply: "回應異常",
    err_no_reply: "沒有回應",
    err_too_large: "畫面太大",
    err_usb: |e| format!("USB 傳輸失敗：{e}"),

    settings_header: "\
# FleetStrip 設定。儲存後幾秒內自動生效。
#
# language    auto（跟隨系統）、en、zh-Hans、zh-Hant
# appearance  auto（跟隨系統）、light、dark
# current_desktop  顯示的桌面的名字：在選單裡選，或者在浮動視窗上滑動切換
#
# [rotation]  桌面自動輪換，輪到的是 rotate 不為 false 的桌面
# minutes   每個桌面顯示幾分鐘再換下一個：5、10 或 20；0（預設）為不輪換。
#           選中一個不參與輪換的桌面時，就停在它上面
#
# [[machines]]  其他機器，透過 SSH 讀取；每台機器寫一段。
# ssh        連線目標，寫法同 ssh 命令：~/.ssh/config 裡的 Host，或 user@host
#            （用金鑰登入，不會詢問密碼）
# name       螢幕上顯示的名字（預設取主機名稱）
# os         linux（預設）或 windows
# head       叢集的主節點設為 true
# llm_ports  這台機器上 LLM 服務的埠，例如 [8000]
# via        經由這裡的哪台機器讀取這台（填它的 name），比如叢集的主節點（僅 Linux）；
#            這時 ssh 寫那台機器連到這台的寫法
#
# [display]
# orientation    horizontal（橫向，預設），螢幕直著放時設為 vertical（直向）
# rotate_180     螢幕倒裝時設為 true
# output_height  發給螢幕的畫面高度，11.3 吋螢幕是 400（可選 400～480）
# brightness     螢幕亮度，百分比，10～100（調暗的是畫面本身）
# smooth_video   true（預設）：畫面動的時候每秒 20 幀，色彩降到一半解析度；
#                false：每秒 10 幀，色彩始終清晰
#
# [window]  浮動視窗：顯示在 Mac 自己的螢幕上，總在其他視窗之上
# show      off（關閉）、strip（橫條，與 USB 螢幕相同）、square（方塊）
# last      關閉前顯示的是什麼，在選單裡重新開啟時還原
# size      75、50 或 25（1920 x 400 或 400 x 400 點的百分比）
# edit_size 100、75 或 50：編輯佈局時的大小（預設 75，方塊預設 100）
# opacity   不透明度，100（預設）、75、50（百分比）；數字越小越透
# position  上次放的位置：[x, y]，從主螢幕左上角算起，單位為點
#
# [font]    所有小工具用的字型，寫字體簿裡顯示的字型名稱（字體系列）；沒有安裝的用預設字型，
#           兩種字型都沒有的字用系統自己的字型
# latin     字母和數字（包括俄文、希臘文）：SF Pro Rounded（預設）、New York、Avenir Next、SF Mono……
# zh-Hans   簡體中文：Yuanti SC（圓體，預設）、PingFang SC（蘋方）、Songti SC（宋體）、Kaiti SC（楷體）……
#           （舊版本寫作 chinese）
#
# [weather]
# unit      auto（跟隨系統的「語言與地區」）、celsius（攝氏）或 fahrenheit（華氏）
#
# [stocks]
# rising    上漲的顏色：auto（中文時紅色，否則綠色）、green 或 red
#
# [claude]  本機的 Claude Code 對話回覆時（Claude Code 小工具總會亮起）
# notify    設為 true 時傳送系統通知
# sound     設為 true 時播放提示音
#
# [[desktops]]  每個桌面一段，按先後順序；用選單裡的「編輯佈局…」時自動寫入。
#               不寫則是 FleetStrip 內建的兩個：機群和本機。
# name      桌面的名字
# fallback  機器都連不上時改顯示的桌面；不寫則不切換
# preset    沒改過的畫面用哪套內建佈局：fleet（機群）或 alone（本機）；不寫則是空的
# rotate    false 則不參與自動輪換；不寫則參與
#
# [[desktops.strip]]  上面那個桌面的某個畫面上的小工具，每個一段。
#   畫面：strip（橫放的螢幕，20 x 4 格）、standing（直放，4 x 20）、square（方塊浮動視窗，4 x 4）。
#   刪掉某個畫面的各段，即還原成 preset 的佈局。
# widget    clock、analog-clock、world-clock、cpu、gpu、memory、sensors、network、disk、this-mac、
#           fleet、machine、machines、llm、weather、sun、air-quality、stocks、countdown、calendar、
#           lunar、sky、claude、claude-usage、claude-tokens、codex、codex-usage、codex-tokens 或 media
# at        左上角所在的格子，[列, 行]，從 [0, 0] 算起
# size      [列數, 行數]
# name      machine：要顯示的機器名
# city      weather、sun、air-quality、sky：城市，或\"緯度, 經度\"；不寫則用本機時區所在的城市
#           analog-clock：城市，或時區名如 \"Asia/Tokyo\"；不寫則顯示本機時間
# cities    world-clock：城市或時區名，最多四個，\"\" 為本機
# title     countdown：名稱；不寫則為「新年」，其他日期為「倒數計時」
# date      countdown：\"2027-02-06\"；每年重複的寫 \"12-25\"、節日或節氣如 \"春節\"、\"冬至\"，或 \"農曆 8-15\"；
#           不寫則為新年（1 月 1 日）
# unit      weather：celsius（攝氏）或 fahrenheit（華氏）；不寫則按 [weather] unit
# symbols   stocks：按 Yahoo 財經的寫法，例如 [\"AAPL\", \"^GSPC\", \"2330.TW\"]
# path      media：放圖片和影片的資料夾（輪流顯示），或者一個檔案
# seconds   media：每張圖片顯示幾秒，不寫則為 10；影片播完為止
# fit       media：\"fill\"（或不寫）為鋪滿卡片、裁切邊緣；\"whole\" 為完整顯示；
#           \"stretch\" 為拉伸鋪滿；\"blur\" 為完整顯示，模糊的畫面鋪滿背景
# shuffle   media：true 為隨機順序，false（或不寫）為按檔名順序
# speed     media：影片播放速度，0.25 到 2；不寫則為 1

",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_pick_the_first_supported_language() {
        assert_eq!(Lang::from_preferences(&["fr-FR", "zh-Hans-CN", "en"]), Lang::ZhHans);
        assert_eq!(Lang::from_preferences(&["en-US", "zh-Hans"]), Lang::En);
        assert_eq!(Lang::from_preferences(&["zh_CN.UTF-8"]), Lang::ZhHans);
        assert_eq!(Lang::from_preferences(&["ja", "zh-Hant-TW"]), Lang::ZhHant);
        for tag in ["zh-TW", "zh-HK", "zh-Hant-CN", "zh_TW.UTF-8", "yue-Hant-HK"] {
            assert_eq!(Lang::from_tag(tag), Some(Lang::ZhHant), "{tag}");
        }
        for tag in ["zh", "zh-CN", "zh-Hans-HK", "zh-SG"] {
            assert_eq!(Lang::from_tag(tag), Some(Lang::ZhHans), "{tag}");
        }
        assert_eq!(Lang::from_tag("ja-JP"), None);
    }

    #[test]
    fn traditional_chinese_reads_as_in_taiwan() {
        let t = LocalTime { unix: 0, year: 2026, month: 12, day: 17, hour: 9, minute: 5, second: 0, weekday: 4, offset: 0 };
        assert_eq!((ZH_HANT.full_date)(2027, 1, 1, 5), "2027年1月1日 週五");
        assert_eq!((ZH_HANT.weekday)(&t), "星期四");
        assert_eq!((ZH_HANT.uptime)(3_600.0 * 5.0 + 120.0), "已執行 5 小時 2 分");
        assert_eq!((ZH_HANT.time_difference)(0, 0), "今天 時間相同");
        let date = |month, leap, day| crate::lunar::LunarDate { year: 2026, month, leap, day };
        assert_eq!((ZH_HANT.lunar_date)(&date(2, true, 21)), "閏二月廿一");
        assert_eq!((ZH_HANT.lunar_date)(&date(12, false, 30)), "臘月三十");
        assert_eq!((ZH_HANT.lunar_year)(2021), "辛丑牛年");
        assert_eq!((ZH_HANT.token_count)(1_517_513), ("152".into(), "萬"));
        assert_eq!((ZH_HANT.more_models)("Qwen", 3), "Qwen 等 3 個模型");
        assert_eq!((ZH_HANT.days_away)(5), "5 天後");
        assert_eq!((ZH_HANT.zone_failed)("火星"), "無法查詢「火星」");
        assert_eq!((ZH_HANT.holiday)(10, 1), None);
        assert_eq!(Lang::ZhHant.native_name(), "繁體中文");
        // Not a character of the table only Simplified Chinese writes so.
        #[cfg(target_os = "macos")]
        {
            let source = include_str!("i18n.rs");
            let start = source.find("pub static ZH_HANT").unwrap();
            let table = &source[start..start + source[start..].find("\n};\n").unwrap()];
            // The system's tables write 丑, the earthly branch, as 醜, ugly.
            let alike = |a: char, b: char| a == b || (a, b) == ('丑', '醜');
            for line in table.lines() {
                let converted = crate::platform::chinese_as(line, true).unwrap();
                assert!(line.chars().count() == converted.chars().count() && line.chars().zip(converted.chars()).all(|(a, b)| alike(a, b)), "{line}\n{converted}");
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn every_name_traditional_chinese_writes_otherwise_is_listed() {
        assert!(TRADITIONAL_NAMES.windows(2).all(|w| w[0].0 < w[1].0), "sorted");
        let cities = crate::zones::CITIES.iter().map(|c| c.1);
        let stars = crate::sky::NAMED.iter().map(|n| n.2).chain(crate::sky::CONSTELLATIONS.iter().map(|c| c.1));
        let fonts = crate::settings_window::CHINESE_FONTS.iter().map(|f| f.1);
        for name in cities.chain(stars).chain(fonts) {
            let listed = TRADITIONAL_NAMES.binary_search_by_key(&name, |&(s, _)| s).is_ok();
            assert!(listed || crate::platform::chinese_as(name, true).as_deref() == Some(name), "{name}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn names_in_tables_are_written_in_traditional_characters() {
        assert_eq!((ZH_HANT.named)("Vega", "织女星"), "織女星");
        assert_eq!((ZH_HANT.named)("Tokyo", "东京"), "東京");
        assert_eq!((ZH_HANT.named)("Paris", "巴黎"), "巴黎");
        assert_eq!((ZH_HANT.named)("Cassiopeia", "仙后座"), "仙后座");
        assert_eq!((ZH_HANT.named)("Coma Berenices", "后发座"), "后髮座");
        assert_eq!((ZH_HANS.named)("Tokyo", "东京"), "东京");
        assert_eq!((EN.named)("Tokyo", "东京"), "Tokyo");
    }

    #[test]
    fn token_counts_read_short() {
        let en = |n| (EN.token_count)(n);
        let zh = |n| (ZH_HANS.token_count)(n);
        assert_eq!(en(999), ("999".into(), ""));
        assert_eq!(en(1_520), ("1.52".into(), "K"));
        assert_eq!(en(999_960), ("1.00".into(), "M"));
        assert_eq!(en(299_859_673), ("300".into(), "M"));
        assert_eq!(en(1_234_000_000), ("1.23".into(), "B"));
        assert_eq!(zh(9_999), ("9999".into(), ""));
        assert_eq!(zh(1_517_513), ("152".into(), "万"));
        assert_eq!(zh(15_200_000), ("1520".into(), "万"));
        assert_eq!(zh(299_859_673), ("3.00".into(), "亿"));
    }

    #[test]
    fn the_resize_tip_lists_the_sizes() {
        assert_eq!((EN.window_resize_tip)(&[75, 50, 25]), "Drag or click to resize: 75% · 50% · 25%");
        assert_eq!((ZH_HANS.window_resize_tip)(&[75, 50, 25]), "拖动或点按调整大小：75% · 50% · 25%");
    }

    #[test]
    fn uptime_reads_naturally() {
        assert_eq!((EN.uptime)(59.0), "Up 0 min");
        assert_eq!((EN.uptime)(3_600.0 + 120.0), "Up 1 hour, 2 min");
        assert_eq!((EN.uptime)(86_400.0 + 3_600.0 * 3.0), "Up 1 day, 3 hours");
        assert_eq!((ZH_HANS.uptime)(3_600.0 * 5.0 + 120.0), "已运行 5 小时 2 分");
        assert_eq!((ZH_HANS.uptime)(86_400.0 * 2.0 + 3_600.0 * 3.0), "已运行 2 天 3 小时");
    }

    #[test]
    fn dates() {
        let t = LocalTime { unix: 0, year: 2026, month: 12, day: 17, hour: 9, minute: 5, second: 0, weekday: 4, offset: 0 };
        assert_eq!((EN.date_and_weekday)(&t), "Thursday, Dec 17");
        assert_eq!((ZH_HANS.date)(&t), "12月17日");
        assert_eq!((EN.full_date)(2027, 1, 1, 5), "Fri, Jan 1, 2027");
        assert_eq!((ZH_HANS.full_date)(2027, 1, 1, 5), "2027年1月1日 周五");
        assert_eq!((EN.time_difference)(1, 15 * 60), "Tomorrow, +15h");
        assert_eq!((EN.time_difference)(0, -330), "Today, −5:30");
        assert_eq!((ZH_HANS.time_difference)(-1, -60), "昨天 −1 小时");
        assert_eq!((ZH_HANS.time_difference)(0, 0), "今天 时间相同");
        assert_eq!((EN.hours_difference)(345), "+5:45");
        let date = |month, leap, day| crate::lunar::LunarDate { year: 2026, month, leap, day };
        assert_eq!((ZH_HANS.lunar_date)(&date(11, false, 12)), "冬月十二");
        assert_eq!((ZH_HANS.lunar_date)(&date(1, false, 1)), "正月初一");
        assert_eq!((ZH_HANS.lunar_date)(&date(2, true, 21)), "闰二月廿一");
        assert_eq!((ZH_HANS.lunar_date)(&date(12, false, 30)), "腊月三十");
        assert_eq!((EN.lunar_date)(&date(2, true, 21)), "Leap 2nd Month, Day 21");
        assert_eq!((ZH_HANS.lunar_year)(2026), "丙午马年");
        assert_eq!((EN.lunar_year)(2027), "Year of the Goat");
        assert_eq!((ZH_HANS.weekday)(&t), "星期四");
        assert_eq!(t.clock(), "09:05");
    }

    #[test]
    fn counts() {
        assert_eq!((EN.requests)(1, 0), "1 request");
        assert_eq!((EN.requests)(3, 2), "3 requests · 2 queued");
        assert_eq!((EN.more_models)("Qwen", 3), "Qwen + 2 more");
        assert_eq!((ZH_HANS.more_models)("Qwen", 3), "Qwen 等 3 个模型");
    }
}
