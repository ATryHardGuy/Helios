use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;

use crate::services::cache::DiskCache;
use crate::services::traits::{
    BoxFuture, GeoLocation, GeoProvider, ServiceError, WeatherProvider, WeatherSnapshot,
    nearest_city,
};

const GEO_CACHE_KEY: &str = "geo_ip_v1";
const GEO_TTL_SEC: i64 = 6 * 3600; // 6 hours
const WEATHER_TTL_SEC: i64 = 15 * 60; // 15 minutes

pub struct OpenMeteoClient {
    http: Client,
    cache: Option<DiskCache>,
}

impl OpenMeteoClient {
    pub fn new() -> Self {
        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(6))
            .build()
            .unwrap_or_else(|_| Client::new());
        let cache = DiskCache::new().ok();
        Self { http, cache }
    }

    fn weather_cache_key(lat_deg: f64, lon_deg: f64) -> String {
        format!("weather_{:.2}_{:.2}", lat_deg, lon_deg)
    }
}

impl Default for OpenMeteoClient {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Deserialize)]
struct IpApiResponse {
    city: Option<String>,
    country_name: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    timezone: Option<String>,
}

#[derive(Deserialize)]
struct OpenMeteoForecastResponse {
    current: Option<OpenMeteoCurrent>,
}

#[derive(Deserialize)]
struct OpenMeteoCurrent {
    temperature_2m: Option<f64>,
    wind_speed_10m: Option<f64>,
    weather_code: Option<u16>,
    is_day: Option<u8>,
}

impl GeoProvider for OpenMeteoClient {
    fn detect_location(&self) -> BoxFuture<'_, GeoLocation> {
        Box::pin(async move {
            let now = Utc::now().timestamp();

            if let Some(cache) = &self.cache
                && let Some(mut cached) = cache.get_fresh::<GeoLocation>(GEO_CACHE_KEY, now)
            {
                cached.from_cache = true;
                return Ok(cached);
            }

            let net_result: Result<GeoLocation, ServiceError> = async {
                let resp = self
                    .http
                    .get("https://ipapi.co/json/")
                    .send()
                    .await
                    .map_err(|e| ServiceError::Network(e.to_string()))?;

                let parsed: IpApiResponse = resp
                    .json()
                    .await
                    .map_err(|e| ServiceError::Parse(e.to_string()))?;

                let lat = parsed
                    .latitude
                    .ok_or_else(|| ServiceError::Parse("missing latitude".into()))?;
                let lon = parsed
                    .longitude
                    .ok_or_else(|| ServiceError::Parse("missing longitude".into()))?;

                let city_name = parsed.city.unwrap_or_else(|| nearest_city(lat, lon).name);
                let country = parsed
                    .country_name
                    .unwrap_or_else(|| nearest_city(lat, lon).country);
                let tz_name = parsed
                    .timezone
                    .unwrap_or_else(|| nearest_city(lat, lon).tz_name);

                Ok(GeoLocation {
                    city_name,
                    country,
                    lat_deg: lat,
                    lon_deg: lon,
                    tz_name,
                    from_cache: false,
                })
            }
            .await;

            match net_result {
                Ok(loc) => {
                    if let Some(cache) = &self.cache {
                        let _ = cache.put(GEO_CACHE_KEY, &loc, now, GEO_TTL_SEC);
                    }
                    Ok(loc)
                }
                Err(_) => {
                    if let Some(cache) = &self.cache
                        && let Some(mut stale) = cache.get_stale::<GeoLocation>(GEO_CACHE_KEY)
                    {
                        stale.from_cache = true;
                        return Ok(stale);
                    }
                    let fallback = nearest_city(34.6834, -82.8374);
                    Ok(GeoLocation {
                        city_name: fallback.name,
                        country: fallback.country,
                        lat_deg: fallback.lat_deg,
                        lon_deg: fallback.lon_deg,
                        tz_name: fallback.tz_name,
                        from_cache: true,
                    })
                }
            }
        })
    }
}

impl WeatherProvider for OpenMeteoClient {
    fn fetch_current_weather(&self, lat_deg: f64, lon_deg: f64) -> BoxFuture<'_, WeatherSnapshot> {
        Box::pin(async move {
            let now = Utc::now().timestamp();
            let key = Self::weather_cache_key(lat_deg, lon_deg);

            if let Some(cache) = &self.cache
                && let Some(mut cached) = cache.get_fresh::<WeatherSnapshot>(&key, now)
            {
                cached.from_cache = true;
                return Ok(cached);
            }

            let url = format!(
                "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,wind_speed_10m,weather_code,is_day",
                lat_deg, lon_deg
            );

            let net_result: Result<WeatherSnapshot, ServiceError> = async {
                let resp = self
                    .http
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| ServiceError::Network(e.to_string()))?;

                let parsed: OpenMeteoForecastResponse = resp
                    .json()
                    .await
                    .map_err(|e| ServiceError::Parse(e.to_string()))?;

                let current = parsed
                    .current
                    .ok_or_else(|| ServiceError::Parse("missing current weather block".into()))?;

                Ok(WeatherSnapshot {
                    lat_deg,
                    lon_deg,
                    temperature_c: current.temperature_2m.unwrap_or(15.0),
                    wind_speed_kmh: current.wind_speed_10m.unwrap_or(0.0),
                    weather_code: current.weather_code.unwrap_or(0),
                    is_day: current.is_day.unwrap_or(1) != 0,
                    fetched_unix_sec: now,
                    from_cache: false,
                })
            }
            .await;

            match net_result {
                Ok(snap) => {
                    if let Some(cache) = &self.cache {
                        let _ = cache.put(&key, &snap, now, WEATHER_TTL_SEC);
                    }
                    Ok(snap)
                }
                Err(err) => {
                    if let Some(cache) = &self.cache
                        && let Some(mut stale) = cache.get_stale::<WeatherSnapshot>(&key)
                    {
                        stale.from_cache = true;
                        return Ok(stale);
                    }
                    Err(err)
                }
            }
        })
    }
}