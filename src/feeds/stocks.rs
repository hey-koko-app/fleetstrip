//! Quotes from Yahoo Finance's chart service, which needs no key. Symbols are
//! written as Yahoo writes them: AAPL, ^GSPC (S&P 500), 600519.SS (Shanghai),
//! 0700.HK, BTC-USD. Read every minute while a market is open, every ten
//! minutes otherwise.

use super::{Bell, encode, get};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OPEN: Duration = Duration::from_secs(60);
const CLOSED: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);

/// One symbol's price today.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub symbol: String,
    /// Its short name, such as "Apple Inc." or "S&P 500".
    pub name: String,
    pub price: f64,
    /// The last close before this session, which the change is measured from.
    pub previous: f64,
    /// The session's prices: (how far through the session, 0 to 1; price).
    pub points: Vec<(f32, f64)>,
    /// Trading now.
    pub open: bool,
}

impl Quote {
    pub fn change(&self) -> f64 {
        self.price - self.previous
    }

    pub fn change_percent(&self) -> f64 {
        if self.previous > 0.0 { 100.0 * self.change() / self.previous } else { 0.0 }
    }
}

/// What a stocks widget shows for a symbol: None while it is not known (yet).
pub type Book = HashMap<String, Option<Quote>>;

/// A symbol as Yahoo takes it, or None for something that cannot be one.
pub fn clean(symbol: &str) -> Option<String> {
    let s = symbol.trim().to_ascii_uppercase();
    let ok = !s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_alphanumeric() || "^.=-_".contains(c));
    ok.then_some(s)
}

struct Entry {
    quote: Option<Quote>,
    fetched: Instant,
}

#[derive(Default)]
struct Shared {
    wanted: Vec<String>,
    entries: HashMap<String, Entry>,
}

/// Keeps the quotes the layouts ask for, on its own thread.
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

    /// The symbols to keep.
    pub fn set(&mut self, symbols: impl IntoIterator<Item = String>) {
        let mut wanted: Vec<String> = symbols.into_iter().filter_map(|s| clean(&s)).collect();
        wanted.sort();
        wanted.dedup();
        {
            let Ok(mut s) = self.shared.lock() else { return };
            if s.wanted == wanted {
                return;
            }
            s.wanted = wanted;
            if s.wanted.is_empty() {
                s.entries.clear();
                return;
            }
        }
        if !self.started {
            self.started = true;
            let (shared, bell) = (self.shared.clone(), self.bell.clone());
            let _ = std::thread::Builder::new().name("stocks".into()).spawn(move || run(shared, bell));
        }
        self.bell.ring();
    }

    pub fn book(&self) -> Book {
        let Ok(s) = self.shared.lock() else { return Book::new() };
        s.wanted.iter().map(|w| (w.clone(), s.entries.get(w).and_then(|e| e.quote.clone()))).collect()
    }
}

fn run(shared: Arc<Mutex<Shared>>, bell: Bell) {
    loop {
        let Ok(wanted) = shared.lock().map(|s| s.wanted.clone()) else { return };
        for symbol in &wanted {
            let due = shared.lock().map_or(false, |s| match s.entries.get(symbol) {
                None => true,
                Some(e) => {
                    let every = match &e.quote {
                        Some(q) if !q.open => CLOSED,
                        _ => OPEN,
                    };
                    e.fetched.elapsed() >= every
                }
            });
            if !due {
                continue;
            }
            let quote = match fetch(symbol) {
                Ok(q) => Some(q),
                Err(e) => {
                    eprintln!("FleetStrip: stocks: {symbol}: {e}");
                    None
                }
            };
            if let Ok(mut s) = shared.lock() {
                // A quote that failed to refresh keeps showing the last one.
                let last = s.entries.remove(symbol).and_then(|e| e.quote);
                s.entries.insert(symbol.clone(), Entry { quote: quote.or(last), fetched: Instant::now() });
            }
        }
        if let Ok(mut s) = shared.lock() {
            let wanted = s.wanted.clone();
            s.entries.retain(|k, _| wanted.contains(k));
        }
        bell.wait(Duration::from_secs(15));
    }
}

fn fetch(symbol: &str) -> Result<Quote, String> {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=5m", encode(symbol));
    parse(&get(&url, TIMEOUT)?, unix_now())
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn parse(body: &[u8], now: i64) -> Result<Quote, String> {
    #[derive(Deserialize)]
    struct Reply {
        chart: Chart,
    }
    #[derive(Deserialize)]
    struct Chart {
        result: Option<Vec<Result1>>,
        error: Option<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Result1 {
        meta: Meta,
        #[serde(default)]
        timestamp: Vec<i64>,
        indicators: Indicators,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Meta {
        symbol: String,
        short_name: Option<String>,
        long_name: Option<String>,
        regular_market_price: Option<f64>,
        chart_previous_close: Option<f64>,
        previous_close: Option<f64>,
        current_trading_period: Option<Periods>,
    }
    #[derive(Deserialize)]
    struct Periods {
        regular: Period,
    }
    #[derive(Deserialize)]
    struct Period {
        start: i64,
        end: i64,
    }
    #[derive(Deserialize)]
    struct Indicators {
        quote: Vec<Series>,
    }
    #[derive(Deserialize)]
    struct Series {
        #[serde(default)]
        close: Vec<Option<f64>>,
    }
    let reply: Reply = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let r = match (reply.chart.result.and_then(|r| r.into_iter().next()), reply.chart.error) {
        (Some(r), _) => r,
        (None, Some(e)) => return Err(e.get("description").and_then(|d| d.as_str()).unwrap_or("no such symbol").to_string()),
        (None, None) => return Err("no data".into()),
    };
    let m = r.meta;
    let closes = r.indicators.quote.into_iter().next().map(|s| s.close).unwrap_or_default();
    let (start, end) = match &m.current_trading_period {
        Some(p) if p.regular.end > p.regular.start => (p.regular.start, p.regular.end),
        _ => (r.timestamp.first().copied().unwrap_or(now), r.timestamp.last().copied().unwrap_or(now) + 1),
    };
    let span = (end - start) as f32;
    let points: Vec<(f32, f64)> = r
        .timestamp
        .iter()
        .zip(closes)
        .filter_map(|(&t, c)| Some((((t - start) as f32 / span).clamp(0.0, 1.0), c?)))
        .collect();
    let price = m.regular_market_price.or(points.last().map(|p| p.1)).ok_or("no price")?;
    let previous = m.chart_previous_close.or(m.previous_close).unwrap_or(price);
    Ok(Quote {
        name: m.short_name.or(m.long_name).unwrap_or_else(|| m.symbol.clone()),
        symbol: m.symbol,
        price,
        previous,
        points,
        open: (start..end).contains(&now),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &str = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"^GSPC","shortName":"S&P 500",
        "regularMarketPrice":7301.33,"chartPreviousClose":7196.6,"previousClose":7196.6,
        "currentTradingPeriod":{"regular":{"start":1000,"end":2000}}},
        "timestamp":[1000,1300,1500],"indicators":{"quote":[{"close":[7191.29,null,7301.33]}]}}],"error":null}}"#;

    #[test]
    fn quotes_are_read() {
        let q = parse(REPLY.as_bytes(), 1600).unwrap();
        assert_eq!((q.symbol.as_str(), q.name.as_str()), ("^GSPC", "S&P 500"));
        assert_eq!(q.points, vec![(0.0, 7191.29), (0.5, 7301.33)]);
        assert!((q.change_percent() - 1.4553).abs() < 0.001);
        assert!(q.open);
        assert!(!parse(REPLY.as_bytes(), 2500).unwrap().open);
    }

    #[test]
    fn unknown_symbols_say_so() {
        let body = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#;
        assert_eq!(parse(body.as_bytes(), 0).unwrap_err(), "No data found, symbol may be delisted");
    }

    #[test]
    fn symbols_are_cleaned() {
        assert_eq!(clean(" aapl ").as_deref(), Some("AAPL"));
        assert_eq!(clean("^gspc").as_deref(), Some("^GSPC"));
        assert_eq!(clean("BTC-USD").as_deref(), Some("BTC-USD"));
        assert_eq!(clean("a b"), None);
        assert_eq!(clean(""), None);
    }
}
