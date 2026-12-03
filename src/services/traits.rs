use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ServiceError {
    #[error("network request failed: {0}")]
    Network(String),
    #[error("serialization or parse error: {0}")]
    Parse(String),
    #[error("cache error: {0}")]
    Cache(String),
    #[allow(dead_code)]
    #[error("service unavailable offline: {0}")]
    Offline(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CityRecord {
    pub name: String,
    pub country: String,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub tz_name: String,
    pub population: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeoLocation {
    pub city_name: String,
    pub country: String,
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub tz_name: String,
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeatherSnapshot {
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub temperature_c: f64,
    pub wind_speed_kmh: f64,
    pub weather_code: u16,
    pub is_day: bool,
    pub fetched_unix_sec: i64,
    pub from_cache: bool,
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ServiceError>> + Send + 'a>>;

/// Abstracted geolocation interface so direct IP lookups can be swapped for a backend proxy.
pub trait GeoProvider: Send + Sync {
    fn detect_location(&self) -> BoxFuture<'_, GeoLocation>;
}

/// Abstracted weather interface so Open-Meteo can be swapped for a cached backend proxy.
pub trait WeatherProvider: Send + Sync {
    fn fetch_current_weather(&self, lat_deg: f64, lon_deg: f64) -> BoxFuture<'_, WeatherSnapshot>;
}

/// Bundled offline cities dataset for instant search, click-to-select on Earth, and offline fallback.
pub fn bundled_cities() -> Vec<CityRecord> {
    vec![
        CityRecord {
            name: "Clemson".into(),
            country: "United States".into(),
            lat_deg: 34.6834,
            lon_deg: -82.8374,
            tz_name: "America/New_York".into(),
            population: 18_000,
        },
        CityRecord {
            name: "Anderson".into(),
            country: "United States".into(),
            lat_deg: 34.5034,
            lon_deg: -82.6501,
            tz_name: "America/New_York".into(),
            population: 28_500,
        },
        CityRecord {
            name: "New York".into(),
            country: "United States".into(),
            lat_deg: 40.7128,
            lon_deg: -74.0060,
            tz_name: "America/New_York".into(),
            population: 8_336_817,
        },
        CityRecord {
            name: "Los Angeles".into(),
            country: "United States".into(),
            lat_deg: 34.0522,
            lon_deg: -118.2437,
            tz_name: "America/Los_Angeles".into(),
            population: 3_820_911,
        },
        CityRecord {
            name: "London".into(),
            country: "United Kingdom".into(),
            lat_deg: 51.5072,
            lon_deg: -0.1276,
            tz_name: "Europe/London".into(),
            population: 8_982_000,
        },
        CityRecord {
            name: "Tokyo".into(),
            country: "Japan".into(),
            lat_deg: 35.6762,
            lon_deg: 139.6503,
            tz_name: "Asia/Tokyo".into(),
            population: 13_960_000,
        },
        CityRecord {
            name: "Sydney".into(),
            country: "Australia".into(),
            lat_deg: -33.8688,
            lon_deg: 151.2093,
            tz_name: "Australia/Sydney".into(),
            population: 5_312_163,
        },
        CityRecord {
            name: "São Paulo".into(),
            country: "Brazil".into(),
            lat_deg: -23.5505,
            lon_deg: -46.6333,
            tz_name: "America/Sao_Paulo".into(),
            population: 12_325_232,
        },
        CityRecord {
            name: "Cairo".into(),
            country: "Egypt".into(),
            lat_deg: 30.0444,
            lon_deg: 31.2357,
            tz_name: "Africa/Cairo".into(),
            population: 10_230_000,
        },
    ]
}

/// Finds the closest city from `bundled_cities()` using spherical haversine angular distance.
pub fn nearest_city(lat_deg: f64, lon_deg: f64) -> CityRecord {
    let cities = bundled_cities();
    let lat1 = lat_deg.to_radians();
    let lon1 = lon_deg.to_radians();

    cities
        .into_iter()
        .min_by(|a, b| {
            let d_a = haversine_km(lat1, lon1, a.lat_deg.to_radians(), a.lon_deg.to_radians());
            let d_b = haversine_km(lat1, lon1, b.lat_deg.to_radians(), b.lon_deg.to_radians());
            d_a.total_cmp(&d_b)
        })
        .unwrap_or_else(|| CityRecord {
            name: "UTC Prime".into(),
            country: "Earth".into(),
            lat_deg: 0.0,
            lon_deg: 0.0,
            tz_name: "UTC".into(),
            population: 0,
        })
}

fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let d_lat = lat2 - lat1;
    let d_lon = lon2 - lon1;
    let a = (d_lat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon * 0.5).sin().powi(2);
    2.0 * 6371.0 * a.sqrt().clamp(0.0, 1.0).asin()
}