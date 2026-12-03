use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use chrono::{DateTime, Timelike, Utc};
use glam::{DVec3, Vec3};
use serde::Deserialize;
use tokio::runtime::Runtime;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{WindowAttributes, WindowId};

mod app;
mod astro;
mod camera;
mod render;
mod services;

use app::persistence::SavedPrefs;
use app::quality_scaler::{QualityPreset, QualityScaler};
use app::state::{AppState, FocusTarget, ViewMode};
use astro::eclipses::{
    EclipseKind, EclipseStatus, UpcomingEclipse, evaluate_earth_moon_eclipse, find_next_eclipse,
    local_solar_elevation_and_phase, orrery_scene_position,
};
use astro::kepler::{BodyId, BodyState, compute_solar_system};
use camera::orbit::OrbitCamera;
use render::hud::{BodyLabel, BodyTelemetry, HudOverlay, NearestPinInfo};
use render::renderer::{BodyGpu, MAX_BODIES, RenderContext, SceneUniforms};
use services::open_meteo::OpenMeteoClient;
use services::traits::{
    CityRecord, GeoLocation, GeoProvider, WeatherProvider, WeatherSnapshot, bundled_cities,
    nearest_city,
};

const ORRERY_AU_SCALE: f64 = 6.4;
const DEFAULT_LAT_DEG: f64 = 34.6834;
const DEFAULT_LON_DEG: f64 = -82.8374;

#[derive(Deserialize)]
struct GeocodingApiResponse {
    results: Option<Vec<GeocodingApiResult>>,
}

#[derive(Deserialize)]
struct GeocodingApiResult {
    name: String,
    country: Option<String>,
    latitude: f64,
    longitude: f64,
    timezone: Option<String>,
    population: Option<u64>,
}

enum AsyncMsg {
    Location(GeoLocation),
    Weather(WeatherSnapshot),
    CitySearch {
        query: String,
        matches: Vec<CityRecord>,
    },
}

struct App {
    render_ctx: Option<RenderContext>,
    camera: OrbitCamera,
    quality: QualityScaler,
    state: AppState,
    hud: HudOverlay,
    bundled: Vec<CityRecord>,
    remote_cities: Vec<CityRecord>,
    searching_cities: bool,
    nearest_pin: Option<NearestPinInfo>,
    location: Option<GeoLocation>,
    weather: Option<WeatherSnapshot>,
    client: Arc<OpenMeteoClient>,
    http_client: reqwest::Client,
    rt: Runtime,
    async_rx: Receiver<AsyncMsg>,
    async_tx: std::sync::mpsc::Sender<AsyncMsg>,
    orrery_blend: f32,
    start_time: Instant,
    last_frame: Instant,
    dragging: bool,
    drag_moved: bool,
    last_cursor_pos: Option<(f64, f64)>,
    cached_sim_time: Option<DateTime<Utc>>,
    cached_bodies: Option<Vec<BodyState>>,
    cached_eclipse: Option<EclipseStatus>,
    cached_next_eclipse_anchor: Option<DateTime<Utc>>,
    cached_next_eclipse: Option<UpcomingEclipse>,
}

impl App {
    fn new() -> Self {
        let now = Instant::now();
        let rt = Runtime::new().expect("tokio runtime");
        let client = Arc::new(OpenMeteoClient::new());
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(6))
            .build()
            .expect("reqwest client");
        let (async_tx, async_rx) = channel();

        let prefs = SavedPrefs::load();
        let mut state = AppState::new();
        state.use_fahrenheit = prefs.use_fahrenheit;
        state.use_mph = prefs.use_mph;
        state.show_orrery_labels = prefs.show_orrery_labels;

        let mut hud = HudOverlay::new();
        hud.favorites = prefs.favorites;
        hud.selected_city = prefs.selected_city;
        hud.custom_coords = prefs.custom_coords;
        hud.scrub_days_slider = 0.0;

        let initial_override = hud
            .selected_city
            .as_ref()
            .map(|c| (c.lat_deg, c.lon_deg))
            .or(hud.custom_coords);

        let app = Self {
            render_ctx: None,
            camera: OrbitCamera::new(),
            quality: QualityScaler::new(QualityPreset::Auto),
            state,
            hud,
            bundled: bundled_cities(),
            remote_cities: Vec::new(),
            searching_cities: false,
            nearest_pin: None,
            location: None,
            weather: None,
            client,
            http_client,
            rt,
            async_rx,
            async_tx,
            orrery_blend: 0.0,
            start_time: now,
            last_frame: now,
            dragging: false,
            drag_moved: false,
            last_cursor_pos: None,
            cached_sim_time: None,
            cached_bodies: None,
            cached_eclipse: None,
            cached_next_eclipse_anchor: None,
            cached_next_eclipse: None,
        };

        if let Some((lat_deg, lon_deg)) = initial_override {
            let mut app = app;
            app.camera.set_desired_pose(
                Vec3::ZERO,
                -(lon_deg.to_radians() as f32),
                (lat_deg.to_radians() as f32).clamp(-1.35, 1.35),
                app.camera.desired_distance.clamp(1.6, 12.0),
            );
            app.trigger_geo_and_weather(Some((lat_deg, lon_deg)));
            return app;
        }

        app.trigger_geo_and_weather(None);
        app
    }

    fn active_tz_name(&self) -> String {
        self.hud
            .selected_city
            .as_ref()
            .map(|c| c.tz_name.clone())
            .or_else(|| self.location.as_ref().map(|l| l.tz_name.clone()))
            .unwrap_or_else(|| "UTC".to_string())
    }

    fn sync_scrub_slider_to_sim_time(&mut self) {
        let offset_days =
            (self.state.scrubber.sim_time_utc - Utc::now()).num_seconds() as f64 / 86_400.0;
        self.hud.scrub_days_slider = offset_days.clamp(-30.0, 30.0);
        let tz = self.active_tz_name();
        self.hud
            .sync_inputs_to_sim_time(self.state.scrubber.sim_time_utc, &tz);
    }

    fn persist_prefs(&self) {
        let prefs = SavedPrefs {
            favorites: self.hud.favorites.clone(),
            use_fahrenheit: self.state.use_fahrenheit,
            use_mph: self.state.use_mph,
            show_orrery_labels: self.state.show_orrery_labels,
            selected_city: self.hud.selected_city.clone(),
            custom_coords: self.hud.custom_coords,
        };
        prefs.save();
    }

    fn ensure_ephemeris(&mut self) {
        let sim_t = self.state.scrubber.sim_time_utc;
        if self.cached_sim_time != Some(sim_t)
            || self.cached_bodies.is_none()
            || self.cached_eclipse.is_none()
        {
            let bodies = compute_solar_system(sim_t);
            let eclipse = evaluate_earth_moon_eclipse(&bodies);
            self.cached_sim_time = Some(sim_t);
            self.cached_bodies = Some(bodies);
            self.cached_eclipse = Some(eclipse);
        }
    }

    fn current_ephemeris_ref(&mut self) -> (&[BodyState], EclipseStatus) {
        self.ensure_ephemeris();
        (
            self.cached_bodies.as_deref().unwrap_or(&[]),
            self.cached_eclipse.unwrap_or(EclipseStatus {
                kind: EclipseKind::None,
                angular_separation_deg: 180.0,
            }),
        )
    }

    fn next_eclipse_cached(&mut self) -> Option<UpcomingEclipse> {
        let sim_t = self.state.scrubber.sim_time_utc;
        let need_scan = match (self.cached_next_eclipse_anchor, self.cached_next_eclipse) {
            (Some(anchor), Some(ev)) => {
                sim_t >= ev.time_utc || (sim_t - anchor).num_hours().abs() > 24
            }
            _ => true,
        };
        if need_scan {
            self.cached_next_eclipse_anchor = Some(sim_t);
            self.cached_next_eclipse = find_next_eclipse(sim_t, 240, 30);
        }
        self.cached_next_eclipse
    }

    fn haversine_km(lat1_deg: f64, lon1_deg: f64, lat2_deg: f64, lon2_deg: f64) -> f64 {
        let lat1 = lat1_deg.to_radians();
        let lon1 = lon1_deg.to_radians();
        let lat2 = lat2_deg.to_radians();
        let lon2 = lon2_deg.to_radians();
        let d_lat = lat2 - lat1;
        let d_lon = lon2 - lon1;
        let a = (d_lat * 0.5).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon * 0.5).sin().powi(2);
        2.0 * 6371.0 * a.sqrt().clamp(0.0, 1.0).asin()
    }

    fn compute_body_telemetry(focus: FocusTarget, bodies: &[BodyState]) -> Option<BodyTelemetry> {
        let target_id = match focus {
            FocusTarget::Body(id) => id,
            FocusTarget::Earth => return None,
        };
        let sun = bodies.iter().find(|b| b.id == BodyId::Sun)?;
        let earth = bodies.iter().find(|b| b.id == BodyId::Earth)?;
        let body = bodies.iter().find(|b| b.id == target_id)?;

        Some(BodyTelemetry {
            name: body.name,
            dist_sun_au: (body.scene_pos_au - sun.scene_pos_au).length(),
            dist_earth_au: (body.scene_pos_au - earth.scene_pos_au).length(),
            orbital_period_days: body.orbital_period_days,
            orbital_speed_km_s: body.orbital_speed_km_s,
            inclination_deg: body.inclination_deg,
        })
    }

    fn aim_at_lat_lon(&mut self, lat_deg: f64, lon_deg: f64) {
        self.apply_view_mode(ViewMode::EarthLocal, None);
        self.state.focus = FocusTarget::Earth;
        let lat = lat_deg.to_radians() as f32;
        let lon = lon_deg.to_radians() as f32;
        self.camera.set_desired_pose(
            Vec3::ZERO,
            -lon,
            lat.clamp(-1.35, 1.35),
            self.camera.desired_distance.clamp(1.6, 12.0),
        );
        let closest = nearest_city(lat_deg, lon_deg);
        let dist_km = Self::haversine_km(lat_deg, lon_deg, closest.lat_deg, closest.lon_deg);
        self.nearest_pin = if dist_km <= 250.0 {
            None
        } else {
            Some(NearestPinInfo {
                city_name: closest.name,
                country: closest.country,
                distance_km: dist_km,
            })
        };
        self.persist_prefs();
        self.trigger_geo_and_weather(Some((lat_deg, lon_deg)));
        self.request_redraw_if_present();
    }

    fn visible_cities(&self) -> Vec<CityRecord> {
        let q = self.hud.city_query.trim().to_lowercase();
        let mut combined = Vec::with_capacity(self.remote_cities.len() + self.bundled.len());

        if !q.is_empty() {
            for b in &self.bundled {
                if b.name.to_lowercase().contains(&q) || b.country.to_lowercase().contains(&q) {
                    combined.push(b.clone());
                }
            }
        }

        for c in &self.remote_cities {
            let dup = combined.iter().any(|existing| {
                existing.name.eq_ignore_ascii_case(&c.name)
                    && (existing.lat_deg - c.lat_deg).abs() < 0.05
                    && (existing.lon_deg - c.lon_deg).abs() < 0.05
            });
            if !dup {
                combined.push(c.clone());
            }
        }

        for b in &self.bundled {
            let dup = combined.iter().any(|existing| {
                existing.name.eq_ignore_ascii_case(&b.name)
                    && (existing.lat_deg - b.lat_deg).abs() < 0.05
                    && (existing.lon_deg - b.lon_deg).abs() < 0.05
            });
            if !dup {
                combined.push(b.clone());
            }
        }
        combined
    }

    fn trigger_city_search(&mut self, query: String) {
        let trimmed = query.trim().to_string();
        if trimmed.len() < 2 {
            self.remote_cities.clear();
            self.searching_cities = false;
            return;
        }
        self.searching_cities = true;
        let http = self.http_client.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let mut results = Vec::new();
            let resp = http
                .get("https://geocoding-api.open-meteo.com/v1/search")
                .query(&[
                    ("name", trimmed.as_str()),
                    ("count", "15"),
                    ("language", "en"),
                    ("format", "json"),
                ])
                .send()
                .await;

            if let Ok(r) = resp
                && let Ok(parsed) = r.json::<GeocodingApiResponse>().await
                && let Some(mut items) = parsed.results
            {
                items.sort_by(|a, b| b.population.unwrap_or(0).cmp(&a.population.unwrap_or(0)));
                for item in items {
                    results.push(CityRecord {
                        name: item.name,
                        country: item.country.unwrap_or_else(|| "World".to_string()),
                        lat_deg: item.latitude,
                        lon_deg: item.longitude,
                        tz_name: item.timezone.unwrap_or_else(|| "UTC".to_string()),
                        population: item.population.unwrap_or(0),
                    });
                }
            }
            let _ = tx.send(AsyncMsg::CitySearch {
                query: trimmed,
                matches: results,
            });
        });
    }

    fn active_lat_lon_deg(&self) -> (f64, f64) {
        if let Some(city) = self.hud.selected_city.as_ref() {
            (city.lat_deg, city.lon_deg)
        } else if let Some((lat, lon)) = self.hud.custom_coords {
            (lat, lon)
        } else if let Some(loc) = self.location.as_ref() {
            (loc.lat_deg, loc.lon_deg)
        } else {
            (DEFAULT_LAT_DEG, DEFAULT_LON_DEG)
        }
    }

    fn show_current_earth_location(&mut self) {
        self.hud.selected_city = None;
        self.hud.custom_coords = None;
        self.nearest_pin = None;
        self.persist_prefs();
        if let Some(loc) = self.location.clone() {
            self.aim_at_lat_lon(loc.lat_deg, loc.lon_deg);
        } else {
            self.apply_view_mode(ViewMode::EarthLocal, None);
            self.state.focus = FocusTarget::Earth;
            let (lat_deg, lon_deg) = self.active_lat_lon_deg();
            self.camera.set_desired_pose(
                Vec3::ZERO,
                -(lon_deg.to_radians() as f32),
                (lat_deg.to_radians() as f32).clamp(-1.35, 1.35),
                self.camera.desired_distance.clamp(1.6, 12.0),
            );
            self.request_redraw_if_present();
        }
        self.trigger_geo_and_weather(None);
    }

    fn trigger_geo_and_weather(&self, override_coords: Option<(f64, f64)>) {
        let client = self.client.clone();
        let tx = self.async_tx.clone();
        self.rt.spawn(async move {
            let coords = if let Some((lat, lon)) = override_coords {
                Some((lat, lon))
            } else if let Ok(loc) = client.detect_location().await {
                let c = (loc.lat_deg, loc.lon_deg);
                let _ = tx.send(AsyncMsg::Location(loc));
                Some(c)
            } else {
                None
            };

            if let Some((lat, lon)) = coords
                && let Ok(snap) = client.fetch_current_weather(lat, lon).await
            {
                let _ = tx.send(AsyncMsg::Weather(snap));
            }
        });
    }

    fn poll_async(&mut self) -> bool {
        let mut received = false;
        loop {
            match self.async_rx.try_recv() {
                Ok(AsyncMsg::Location(loc)) => {
                    let was_empty = self.location.is_none();
                    self.location = Some(loc.clone());
                    if was_empty
                        && self.hud.selected_city.is_none()
                        && self.hud.custom_coords.is_none()
                        && self.state.view_mode == ViewMode::EarthLocal
                    {
                        self.camera.set_desired_pose(
                            Vec3::ZERO,
                            -(loc.lon_deg.to_radians() as f32),
                            (loc.lat_deg.to_radians() as f32).clamp(-1.35, 1.35),
                            self.camera.desired_distance.clamp(1.6, 12.0),
                        );
                    }
                    received = true;
                }
                Ok(AsyncMsg::Weather(snap)) => {
                    self.weather = Some(snap);
                    received = true;
                }
                Ok(AsyncMsg::CitySearch { query, matches }) => {
                    if self.hud.city_query.trim().eq_ignore_ascii_case(&query) {
                        self.remote_cities = matches;
                        self.searching_cities = false;
                    }
                    received = true;
                }
                Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
            }
        }
        received
    }

    fn reset_camera_view(&mut self, scene: Option<&SceneUniforms>) {
        self.state.focus = FocusTarget::Earth;
        self.apply_view_mode(ViewMode::EarthLocal, scene);
        self.camera.reset_default_pose();
        self.request_redraw_if_present();
    }

    fn apply_view_mode(&mut self, mode: ViewMode, scene: Option<&SceneUniforms>) {
        self.state.set_view_mode(mode);
        if mode == ViewMode::SolarOrrery {
            self.camera.max_distance = 120.0;
            let dist = if self.camera.desired_distance < 28.0 {
                38.0
            } else {
                self.camera.desired_distance
            };
            let target = scene
                .and_then(|s| self.focus_world_pos(s))
                .unwrap_or(Vec3::ZERO);
            self.camera
                .set_desired_pose(target, self.camera.desired_yaw, self.camera.desired_pitch, dist);
        } else if mode == ViewMode::EarthLocal {
            self.camera.max_distance = 14.0;
            let dist = if self.camera.desired_distance > 14.0 {
                3.4
            } else {
                self.camera.desired_distance.clamp(1.6, 12.0)
            };
            let target = match self.state.focus {
                FocusTarget::Earth => Vec3::ZERO,
                FocusTarget::Body(id) => scene
                    .and_then(|s| self.body_world_pos(s, id))
                    .unwrap_or(Vec3::ZERO),
            };
            self.camera
                .set_desired_pose(target, self.camera.desired_yaw, self.camera.desired_pitch, dist);
        }
        self.request_redraw_if_present();
    }

    fn body_world_pos(&self, scene: &SceneUniforms, target_id: BodyId) -> Option<Vec3> {
        let count = (scene.body_count as usize).min(MAX_BODIES);
        scene.bodies.iter().take(count).find_map(|b| {
            let code = b.params[2].round() as u32;
            if Self::body_id_from_code(code) == Some(target_id) {
                Some(Vec3::from_array([b.pos_radius[0], b.pos_radius[1], b.pos_radius[2]]))
            } else {
                None
            }
        })
    }

    fn focus_world_pos(&self, scene: &SceneUniforms) -> Option<Vec3> {
        match self.state.focus {
            FocusTarget::Earth => {
                if self.state.view_mode == ViewMode::SolarOrrery {
                    self.body_world_pos(scene, BodyId::Earth)
                } else {
                    Some(Vec3::ZERO)
                }
            }
            FocusTarget::Body(id) => self.body_world_pos(scene, id),
        }
    }

    fn apply_focus(&mut self, focus: FocusTarget, scene: &SceneUniforms) {
        self.state.focus = focus;
        match focus {
            FocusTarget::Earth => {
                let target = if self.state.view_mode == ViewMode::SolarOrrery {
                    self.body_world_pos(scene, BodyId::Earth).unwrap_or(Vec3::ZERO)
                } else {
                    Vec3::ZERO
                };
                self.camera.max_distance = if self.state.view_mode == ViewMode::SolarOrrery {
                    120.0
                } else {
                    14.0
                };
                let dist = if self.state.view_mode == ViewMode::SolarOrrery {
                    self.camera.desired_distance.clamp(6.0, 60.0)
                } else {
                    self.camera.desired_distance.clamp(1.6, 12.0)
                };
                self.camera.set_desired_pose(
                    target,
                    self.camera.desired_yaw,
                    self.camera.desired_pitch,
                    dist,
                );
            }
            FocusTarget::Body(target_id) => {
                let count = (scene.body_count as usize).min(MAX_BODIES);
                if let Some(b) = scene.bodies.iter().take(count).find(|b| {
                    let code = b.params[2].round() as u32;
                    Self::body_id_from_code(code) == Some(target_id)
                }) {
                    let pos = Vec3::from_array([b.pos_radius[0], b.pos_radius[1], b.pos_radius[2]]);
                    let r = b.pos_radius[3].max(0.2);
                    let dist = if self.state.view_mode == ViewMode::SolarOrrery {
                        self.camera.max_distance = 120.0;
                        (r * 7.5).clamp(2.5, 45.0)
                    } else {
                        self.camera.max_distance = 40.0;
                        (r * 3.6).clamp(1.5, 16.0)
                    };
                    self.camera.set_desired_pose(
                        pos,
                        self.camera.desired_yaw,
                        self.camera.desired_pitch,
                        dist,
                    );
                }
            }
        }
        self.request_redraw_if_present();
    }

    fn body_id_from_code(code: u32) -> Option<BodyId> {
        match code {
            0 => Some(BodyId::Sun),
            1 => Some(BodyId::Mercury),
            2 => Some(BodyId::Venus),
            3 => Some(BodyId::Earth),
            4 => Some(BodyId::Mars),
            5 => Some(BodyId::Jupiter),
            6 => Some(BodyId::Saturn),
            7 => Some(BodyId::Uranus),
            8 => Some(BodyId::Neptune),
            9 => Some(BodyId::Moon),
            _ => None,
        }
    }

    fn body_code_from_id(id: BodyId) -> u32 {
        match id {
            BodyId::Sun => 0,
            BodyId::Mercury => 1,
            BodyId::Venus => 2,
            BodyId::Earth => 3,
            BodyId::Mars => 4,
            BodyId::Jupiter => 5,
            BodyId::Saturn => 6,
            BodyId::Uranus => 7,
            BodyId::Neptune => 8,
            BodyId::Moon => 9,
        }
    }

    fn body_name_from_code(code: u32) -> &'static str {
        match code {
            0 => "Sun",
            1 => "Mercury",
            2 => "Venus",
            3 => "Earth",
            4 => "Mars",
            5 => "Jupiter",
            6 => "Saturn",
            7 => "Uranus",
            8 => "Neptune",
            9 => "Moon",
            _ => "Body",
        }
    }

    fn is_occluded_by_closer_body(
        ro: Vec3,
        target_pos: Vec3,
        target_radius: f32,
        scene: &SceneUniforms,
    ) -> bool {
        let to_target = target_pos - ro;
        let dist_to_target = to_target.length();
        if dist_to_target <= target_radius + 1e-3 {
            return false;
        }
        let rd = to_target / dist_to_target;
        let max_occluder_t = (dist_to_target - target_radius * 0.92).max(0.0);

        let count = (scene.body_count as usize).min(MAX_BODIES);
        for b in scene.bodies.iter().take(count) {
            let c = Vec3::from_array([b.pos_radius[0], b.pos_radius[1], b.pos_radius[2]]);
            let r = b.pos_radius[3].max(1e-4);
            if (c - target_pos).length_squared() < 1e-6 {
                continue;
            }
            let oc = ro - c;
            let b_coef = oc.dot(rd);
            let c_coef = oc.dot(oc) - r * r;
            let disc = b_coef * b_coef - c_coef;
            if disc >= 0.0 {
                let t_hit = -b_coef - disc.sqrt();
                if t_hit > 0.05 && t_hit < max_occluder_t {
                    return true;
                }
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn build_scene_uniforms(
        dt_utc: DateTime<Utc>,
        elapsed_sec: f32,
        orrery_blend: f32,
        atmosphere_steps: u32,
        lat_deg: f64,
        lon_deg: f64,
        focus: FocusTarget,
        bodies: &[BodyState],
    ) -> (SceneUniforms, Vec3, f32) {
        let seconds_since_midnight = (dt_utc.num_seconds_from_midnight() as f64)
            + (dt_utc.nanosecond() as f64) * 1e-9;
        let earth_rotation_rad =
            ((seconds_since_midnight / 86_400.0) * std::f64::consts::TAU) as f32;
        let cloud_rotation_rad = earth_rotation_rad + elapsed_sec * 0.015;

        let earth_state = bodies
            .iter()
            .find(|b| b.id == BodyId::Earth)
            .expect("Earth present");
        let moon_state = bodies
            .iter()
            .find(|b| b.id == BodyId::Moon)
            .expect("Moon present");

        let earth_orrery_pos = orrery_scene_position(earth_state, ORRERY_AU_SCALE);
        let rel_moon_dir = (moon_state.scene_pos_au - earth_state.scene_pos_au).normalize_or_zero();

        let mut gpu_bodies = [BodyGpu {
            pos_radius: [0.0; 4],
            params: [0.0; 4],
        }; MAX_BODIES];

        let mut sun_pos_out = Vec3::ZERO;
        let mut earth_radius_out = 1.0_f32;

        let count = bodies.len().min(MAX_BODIES);
        for (idx, body) in bodies.iter().take(count).enumerate() {
            let orrery_r = match body.id {
                BodyId::Sun => 1.55,
                BodyId::Saturn => body.orrery_radius.max(0.45),
                _ => body.orrery_radius.max(0.24),
            };

            let (pos_scene, radius_scene) = if orrery_blend < 0.01 {
                if body.id == BodyId::Earth {
                    (Vec3::ZERO, 1.0_f32)
                } else if body.id == BodyId::Moon {
                    (rel_moon_dir.as_vec3() * 2.35, 0.27_f32)
                } else if body.id == BodyId::Sun {
                    let sun_dir = (body.scene_pos_au - earth_state.scene_pos_au)
                        .normalize_or_zero()
                        .as_vec3();
                    (sun_dir * 45.0, 2.2_f32)
                } else {
                    let dir = (body.scene_pos_au - earth_state.scene_pos_au)
                        .normalize_or_zero()
                        .as_vec3();
                    (dir * 60.0, 0.25_f32)
                }
            } else {
                let base_pos: DVec3 = if body.id == BodyId::Moon {
                    earth_orrery_pos + rel_moon_dir * 1.35
                } else {
                    orrery_scene_position(body, ORRERY_AU_SCALE)
                };

                let local_pos = if body.id == BodyId::Earth {
                    Vec3::ZERO
                } else if body.id == BodyId::Moon {
                    rel_moon_dir.as_vec3() * 2.35
                } else if body.id == BodyId::Sun {
                    let sun_dir = (body.scene_pos_au - earth_state.scene_pos_au)
                        .normalize_or_zero()
                        .as_vec3();
                    sun_dir * 45.0
                } else {
                    let dir = (body.scene_pos_au - earth_state.scene_pos_au)
                        .normalize_or_zero()
                        .as_vec3();
                    dir * 60.0
                };

                let local_r = if body.id == BodyId::Earth {
                    1.0_f32
                } else if body.id == BodyId::Moon {
                    0.27_f32
                } else if body.id == BodyId::Sun {
                    2.2_f32
                } else {
                    0.25_f32
                };

                let blended_pos = local_pos.lerp(base_pos.as_vec3(), orrery_blend);
                let blended_r = local_r + (orrery_r - local_r) * orrery_blend;
                (blended_pos, blended_r)
            };

            let type_code = Self::body_code_from_id(body.id) as f32;
            let flags = (if body.has_atmosphere { 1.0 } else { 0.0 })
                + (if body.has_rings { 2.0 } else { 0.0 });

            if body.id == BodyId::Sun {
                sun_pos_out = pos_scene;
            }
            if body.id == BodyId::Earth {
                earth_radius_out = radius_scene;
            }

            gpu_bodies[idx] = BodyGpu {
                pos_radius: [pos_scene.x, pos_scene.y, pos_scene.z, radius_scene],
                params: [body.rotation_rad, body.axial_tilt_rad, type_code, flags],
            };
        }

        let focused_body_code = match focus {
            FocusTarget::Earth => 3.0,
            FocusTarget::Body(id) => Self::body_code_from_id(id) as f32,
        };

        let scene = SceneUniforms {
            bodies: gpu_bodies,
            sun_pos: sun_pos_out.to_array(),
            body_count: count as u32,
            earth_rotation_rad,
            cloud_rotation_rad,
            time_sec: elapsed_sec,
            atmosphere_steps,
            orrery_blend,
            marker_lat_rad: lat_deg.to_radians() as f32,
            marker_lon_rad: lon_deg.to_radians() as f32,
            focused_body_code,
        };

        let sun_dir = (sun_pos_out - Vec3::ZERO).normalize_or_zero();
        (scene, sun_dir, earth_radius_out)
    }

    fn handle_canvas_click(&mut self, cursor_px: (f64, f64), scene: &SceneUniforms) {
        let Some(ctx) = self.render_ctx.as_ref() else {
            return;
        };
        let size = ctx.window.inner_size();
        let w = size.width.max(1) as f32;
        let h = size.height.max(1) as f32;
        let aspect = w / h;

        let (ro, rd) = self.camera.ray_from_pixel(
            cursor_px.0 as f32,
            cursor_px.1 as f32,
            w,
            h,
            aspect,
        );

        let count = (scene.body_count as usize).min(MAX_BODIES);

        if self.state.view_mode == ViewMode::SolarOrrery {
            let mut best_t = f32::INFINITY;
            let mut hit_body: Option<BodyId> = None;
            for b in scene.bodies.iter().take(count) {
                let center = Vec3::from_array([b.pos_radius[0], b.pos_radius[1], b.pos_radius[2]]);
                let radius = b.pos_radius[3].max(1e-4);
                let oc = ro - center;
                let b_coef = oc.dot(rd);
                let c_coef = oc.dot(oc) - radius * radius;
                let disc = b_coef * b_coef - c_coef;
                if disc >= 0.0 {
                    let t = -b_coef - disc.sqrt();
                    if t > 0.0 && t < best_t {
                        best_t = t;
                        let code = b.params[2].round() as u32;
                        hit_body = Self::body_id_from_code(code);
                    }
                }
            }
            if let Some(id) = hit_body {
                self.apply_focus(FocusTarget::Body(id), scene);
            }
            return;
        }

        if self.state.view_mode != ViewMode::EarthLocal || self.state.focus != FocusTarget::Earth {
            return;
        }

        let Some(earth) = scene
            .bodies
            .iter()
            .take(count)
            .find(|b| b.params[2].round() as u32 == 3)
        else {
            return;
        };

        let center = Vec3::from_array([earth.pos_radius[0], earth.pos_radius[1], earth.pos_radius[2]]);
        let radius = earth.pos_radius[3].max(1e-4);

        let oc = ro - center;
        let b = oc.dot(rd);
        let c = oc.dot(oc) - radius * radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return;
        }
        let t = -b - disc.sqrt();
        if t <= 0.0 {
            return;
        }

        let hit_pos = ro + rd * t;
        let world_n = (hit_pos - center).normalize_or_zero();
        let rot = scene.earth_rotation_rad;
        let cos_r = rot.cos();
        let sin_r = rot.sin();
        let local_n = Vec3::new(
            cos_r * world_n.x - sin_r * world_n.z,
            world_n.y,
            sin_r * world_n.x + cos_r * world_n.z,
        )
        .normalize_or_zero();

        let lat_deg = local_n.y.clamp(-1.0, 1.0).asin().to_degrees() as f64;
        let lon_deg = local_n.z.atan2(local_n.x).to_degrees() as f64;

        let closest = nearest_city(lat_deg, lon_deg);
        let dist_km = Self::haversine_km(lat_deg, lon_deg, closest.lat_deg, closest.lon_deg);

        if dist_km <= 250.0 {
            self.hud.selected_city = Some(closest.clone());
            self.hud.custom_coords = None;
            self.nearest_pin = None;
            self.trigger_geo_and_weather(Some((closest.lat_deg, closest.lon_deg)));
        } else {
            self.hud.selected_city = None;
            self.hud.custom_coords = Some((lat_deg, lon_deg));
            self.nearest_pin = Some(NearestPinInfo {
                city_name: closest.name,
                country: closest.country,
                distance_km: dist_km,
            });
            self.trigger_geo_and_weather(Some((lat_deg, lon_deg)));
        }
        self.persist_prefs();
        self.request_redraw_if_present();
    }

    fn request_redraw_if_present(&self) {
        if let Some(ctx) = self.render_ctx.as_ref() {
            ctx.window.request_redraw();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.render_ctx.is_some() {
            return;
        }

        let attrs = WindowAttributes::default()
            .with_title("Helios — Planetary & Telemetry Simulator")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 800.0));

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("failed to create window: {e}");
                event_loop.exit();
                return;
            }
        };

        let aspect = {
            let size = window.inner_size();
            size.width as f32 / size.height.max(1) as f32
        };
        let sim_t_snap = self.state.scrubber.sim_time_utc;
        let elapsed_sec = self.start_time.elapsed().as_secs_f32();
        let blend_val = self.orrery_blend;
        let atm_steps = self.quality.settings.atmosphere_steps;
        let (lat_deg, lon_deg) = self.active_lat_lon_deg();
        let focus_snap = self.state.focus;

        self.ensure_ephemeris();
        let (scene_u, sun_dir, earth_r) = {
            let bodies = self.cached_bodies.as_deref().unwrap_or(&[]);
            Self::build_scene_uniforms(
                sim_t_snap,
                elapsed_sec,
                blend_val,
                atm_steps,
                lat_deg,
                lon_deg,
                focus_snap,
                bodies,
            )
        };
        let cam_u = self.camera.to_uniforms(aspect, sun_dir, earth_r);

        let ctx = match pollster::block_on(RenderContext::new(
            window.clone(),
            &cam_u,
            &scene_u,
            self.quality.settings,
        )) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("{e}");
                event_loop.exit();
                return;
            }
        };

        window.request_redraw();
        self.render_ctx = Some(ctx);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let mut consumed_by_egui = false;
        if let Some(ctx) = self.render_ctx.as_mut() {
            consumed_by_egui = ctx.handle_window_event(&event);
        }

        let (egui_wants_pointer, egui_wants_keyboard) = if let Some(ctx) = self.render_ctx.as_ref() {
            let ectx = ctx.egui_state.egui_ctx();
            (ectx.is_pointer_over_egui(), ectx.egui_wants_keyboard_input())
        } else {
            (false, false)
        };

        if consumed_by_egui {
            self.request_redraw_if_present();
            return;
        }

        match event {
            WindowEvent::CloseRequested => {
                self.persist_prefs();
                event_loop.exit();
            }

            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        physical_key: PhysicalKey::Code(code),
                        ..
                    },
                ..
            } => {
                if egui_wants_keyboard {
                    self.request_redraw_if_present();
                    return;
                }
                let mut prefs_dirty = false;
                match code {
                    KeyCode::Escape => {
                        self.persist_prefs();
                        event_loop.exit();
                    }
                    KeyCode::KeyO => {
                        let next = if self.state.view_mode == ViewMode::SolarOrrery {
                            ViewMode::EarthLocal
                        } else {
                            ViewMode::SolarOrrery
                        };
                        self.apply_view_mode(next, None);
                    }
                    KeyCode::KeyC => self.state.toggle_cinema(),
                    KeyCode::KeyR => self.reset_camera_view(None),
                    KeyCode::KeyG => self.show_current_earth_location(),
                    KeyCode::KeyL => {
                        self.state.toggle_orrery_labels();
                        prefs_dirty = true;
                    }
                    KeyCode::KeyT => {
                        self.state.toggle_temp_unit();
                        prefs_dirty = true;
                    }
                    KeyCode::Space => self.state.scrubber.toggle_pause(),
                    KeyCode::BracketRight => {
                        self.state.scrubber.cycle_rate(1.0);
                        self.sync_scrub_slider_to_sim_time();
                    }
                    KeyCode::BracketLeft => {
                        self.state.scrubber.cycle_rate(-1.0);
                        self.sync_scrub_slider_to_sim_time();
                    }
                    KeyCode::KeyN => {
                        self.state.scrubber.jump_to_now();
                        self.sync_scrub_slider_to_sim_time();
                    }
                    KeyCode::Digit1 => self.quality.set_preset(QualityPreset::Eco),
                    KeyCode::Digit2 => self.quality.set_preset(QualityPreset::Low),
                    KeyCode::Digit3 => self.quality.set_preset(QualityPreset::Medium),
                    KeyCode::Digit4 => self.quality.set_preset(QualityPreset::High),
                    KeyCode::Digit0 => self.quality.set_preset(QualityPreset::Auto),
                    _ => {}
                }
                if prefs_dirty {
                    self.persist_prefs();
                }
                self.request_redraw_if_present();
            }

            WindowEvent::Resized(new_size) => {
                let scale = self.quality.settings.render_scale;
                if let Some(ctx) = self.render_ctx.as_mut() {
                    ctx.resize(new_size.width, new_size.height, scale);
                    ctx.window.request_redraw();
                }
            }

            WindowEvent::ScaleFactorChanged { .. } => {
                self.request_redraw_if_present();
            }

            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    if !egui_wants_pointer {
                        self.dragging = true;
                        self.drag_moved = false;
                    }
                } else {
                    if self.dragging
                        && !self.drag_moved
                        && !egui_wants_pointer
                        && let Some(pos) = self.last_cursor_pos
                    {
                        let sim_t_snap = self.state.scrubber.sim_time_utc;
                        let elapsed_sec = self.start_time.elapsed().as_secs_f32();
                        let blend_val = self.orrery_blend;
                        let atm_steps = self.quality.settings.atmosphere_steps;
                        let (lat_deg, lon_deg) = self.active_lat_lon_deg();
                        let focus_snap = self.state.focus;

                        self.ensure_ephemeris();
                        let scene_opt = self.cached_bodies.as_deref().map(|bodies| {
                            Self::build_scene_uniforms(
                                sim_t_snap,
                                elapsed_sec,
                                blend_val,
                                atm_steps,
                                lat_deg,
                                lon_deg,
                                focus_snap,
                                bodies,
                            )
                            .0
                        });
                        if let Some(scene_u) = scene_opt {
                            self.handle_canvas_click(pos, &scene_u);
                        }
                    }
                    self.dragging = false;
                    self.drag_moved = false;
                }
                self.request_redraw_if_present();
            }

            WindowEvent::CursorMoved { position, .. } => {
                let curr = (position.x, position.y);
                if self.dragging
                    && let Some((prev_x, prev_y)) = self.last_cursor_pos
                {
                    let dx = (curr.0 - prev_x) as f32;
                    let dy = (curr.1 - prev_y) as f32;
                    if dx.abs() > 2.0 || dy.abs() > 2.0 {
                        self.drag_moved = true;
                    }
                    self.camera.orbit_by(dx, dy);
                    self.request_redraw_if_present();
                }
                self.last_cursor_pos = Some(curr);
            }

            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_wants_pointer {
                    let scroll_y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) * 0.02,
                    };
                    self.camera.zoom_by(scroll_y);
                    self.request_redraw_if_present();
                }
            }

            WindowEvent::PinchGesture { delta, .. } => {
                self.camera.zoom_by((delta as f32) * 8.0);
                self.request_redraw_if_present();
            }

            WindowEvent::RedrawRequested => {
                let got_async = self.poll_async();

                let now = Instant::now();
                let frame_delta: Duration = (now - self.last_frame).min(Duration::from_millis(250));
                self.last_frame = now;
                self.quality.update(frame_delta);

                let dt_sec = frame_delta.as_secs_f64();
                self.state.scrubber.advance(dt_sec);

                let target_blend = if self.state.view_mode == ViewMode::SolarOrrery {
                    1.0
                } else {
                    0.0
                };
                let blend_alpha = (dt_sec as f32 * 4.0).clamp(0.0, 1.0);
                self.orrery_blend += (target_blend - self.orrery_blend) * blend_alpha;
                if (target_blend - self.orrery_blend).abs() < 0.002 {
                    self.orrery_blend = target_blend;
                }

                let q = self.quality.settings;
                let ema_ms = self.quality.ema_frame_ms();
                let cam_dist = self.camera.distance;
                let elapsed_sec = self.start_time.elapsed().as_secs_f32();
                let blend_val = self.orrery_blend;

                let focus_snap = self.state.focus;
                let sim_t_snap = self.state.scrubber.sim_time_utc;
                let (lat_deg, lon_deg) = self.active_lat_lon_deg();

                let (ec, tel, solar_info, scene_u, sun_dir, earth_r) = {
                    let (bodies, ec) = self.current_ephemeris_ref();
                    let tel = Self::compute_body_telemetry(focus_snap, bodies);
                    let solar_info = bodies
                        .iter()
                        .find(|b| b.id == BodyId::Sun)
                        .zip(bodies.iter().find(|b| b.id == BodyId::Earth))
                        .map(|(s, e)| {
                            local_solar_elevation_and_phase(
                                sim_t_snap,
                                lat_deg,
                                lon_deg,
                                s.scene_pos_au,
                                e.scene_pos_au,
                            )
                        });
                    let (su, sd, er) = Self::build_scene_uniforms(
                        sim_t_snap,
                        elapsed_sec,
                        blend_val,
                        q.atmosphere_steps,
                        lat_deg,
                        lon_deg,
                        focus_snap,
                        bodies,
                    );
                    (ec, tel, solar_info, su, sd, er)
                };

                let upcoming_ec = self.next_eclipse_cached();

                if let Some(tracked_pos) = self.focus_world_pos(&scene_u) {
                    self.camera.track_desired_target(tracked_pos);
                }
                let cam_moving = self.camera.step_transition(dt_sec as f32);

                let cities_list = self.visible_cities();
                let searching = self.searching_cities;
                let pin_info = self.nearest_pin.clone();
                let eye_pos = self.camera.eye_position();

                let mut pending_city: Option<CityRecord> = None;
                let mut pending_fav_toggle: Option<CityRecord> = None;
                let mut pending_coords: Option<(f64, f64)> = None;
                let mut pending_use_ip = false;
                let mut pending_query: Option<String> = None;
                let mut pending_refresh = false;
                let mut pending_view: Option<ViewMode> = None;
                let mut pending_quality: Option<QualityPreset> = None;
                let mut pending_toggle_pause = false;
                let mut pending_set_rate: Option<f64> = None;
                let mut pending_jump_now = false;
                let mut pending_scrub_days: Option<f64> = None;
                let mut pending_step_sec: Option<i64> = None;
                let mut pending_jump_dt: Option<DateTime<Utc>> = None;
                let mut pending_focus: Option<FocusTarget> = None;
                let mut pending_reset_cam = false;
                let mut pending_toggle_labels = false;
                let mut pending_toggle_temp = false;
                let mut pending_toggle_wind = false;

                if let Some(ctx) = self.render_ctx.as_mut() {
                    let ppp = ctx.window.scale_factor().max(1.0) as f32;
                    let size = ctx.window.inner_size();
                    let w = (size.width.max(1) as f32) / ppp;
                    let h = (size.height.max(1) as f32) / ppp;
                    let aspect = ctx.aspect();
                    let cam_u = self.camera.to_uniforms(aspect, sun_dir, earth_r);

                    let mut labels = Vec::new();
                    if self.state.view_mode == ViewMode::SolarOrrery
                        && self.state.show_orrery_labels
                        && self.orrery_blend > 0.85
                    {
                        let count = (scene_u.body_count as usize).min(MAX_BODIES);
                        for b in scene_u.bodies.iter().take(count) {
                            let code = b.params[2].round() as u32;
                            let Some(body_id) = Self::body_id_from_code(code) else {
                                continue;
                            };
                            let pos = Vec3::from_array([
                                b.pos_radius[0],
                                b.pos_radius[1],
                                b.pos_radius[2],
                            ]);
                            let r_world = b.pos_radius[3].max(0.1);
                            if eye_pos.distance(pos) <= r_world * 0.5 {
                                continue;
                            }
                            if Self::is_occluded_by_closer_body(eye_pos, pos, r_world, &scene_u) {
                                continue;
                            }
                            if let Some((sx, sy, sr)) =
                                self.camera.project_sphere_to_screen(pos, r_world, w, h, aspect)
                                && sr >= 3.0
                                && sx >= 16.0
                                && sx <= (w - 16.0)
                                && sy >= 28.0
                                && sy <= (h - 28.0)
                            {
                                let is_focused = match self.state.focus {
                                    FocusTarget::Earth => code == 3,
                                    FocusTarget::Body(id) => id == body_id,
                                };
                                labels.push(BodyLabel {
                                    body_id,
                                    name: Self::body_name_from_code(code),
                                    anchor_x: sx,
                                    anchor_y: sy,
                                    screen_r: sr,
                                    is_focused,
                                });
                            }
                        }
                    }

                    let hud_ref = &mut self.hud;
                    let state_ref = &self.state;
                    let loc_ref = self.location.as_ref();
                    let weather_ref = self.weather.as_ref();
                    let pin_ref = pin_info.as_ref();
                    let tel_ref = tel.as_ref();

                    ctx.render(&cam_u, &scene_u, q, |ui| {
                        let actions = hud_ref.draw(
                            ui,
                            state_ref,
                            q,
                            ema_ms,
                            cam_dist,
                            ec,
                            upcoming_ec,
                            solar_info,
                            tel_ref,
                            loc_ref,
                            weather_ref,
                            pin_ref,
                            &cities_list,
                            searching,
                            &labels,
                        );
                        pending_city = actions.select_city;
                        pending_fav_toggle = actions.toggle_favorite_city;
                        pending_coords = actions.select_custom_coords;
                        pending_use_ip = actions.use_current_ip_location;
                        pending_query = actions.city_query_changed;
                        pending_refresh = actions.refresh_geo_weather;
                        pending_view = actions.set_view_mode;
                        pending_quality = actions.set_quality;
                        pending_toggle_pause = actions.toggle_pause;
                        pending_set_rate = actions.set_rate;
                        pending_jump_now = actions.jump_to_now;
                        pending_scrub_days = actions.scrub_offset_days;
                        pending_step_sec = actions.step_sim_seconds;
                        pending_jump_dt = actions.jump_to_datetime_utc;
                        pending_focus = actions.select_focus;
                        pending_reset_cam = actions.reset_camera;
                        pending_toggle_labels = actions.toggle_orrery_labels;
                        pending_toggle_temp = actions.toggle_temp_unit;
                        pending_toggle_wind = actions.toggle_wind_unit;
                    });

                    let is_animating = !self.state.scrubber.paused
                        || (self.orrery_blend - target_blend).abs() > 1e-4
                        || cam_moving
                        || self.dragging
                        || got_async;
                    if is_animating {
                        ctx.window.request_redraw();
                    }
                }

                let mut prefs_dirty = false;

                if let Some(fav_city) = pending_fav_toggle {
                    self.hud.toggle_favorite(fav_city);
                    prefs_dirty = true;
                    self.request_redraw_if_present();
                }
                if let Some(q_str) = pending_query {
                    self.trigger_city_search(q_str);
                    self.request_redraw_if_present();
                }
                if pending_reset_cam {
                    self.reset_camera_view(Some(&scene_u));
                }
                if pending_toggle_pause {
                    self.state.scrubber.toggle_pause();
                    self.request_redraw_if_present();
                }
                if let Some(rate) = pending_set_rate {
                    self.state.scrubber.set_rate(rate);
                    self.request_redraw_if_present();
                }
                if pending_jump_now {
                    self.state.scrubber.jump_to_now();
                    self.sync_scrub_slider_to_sim_time();
                    self.request_redraw_if_present();
                }
                if let Some(days) = pending_scrub_days {
                    self.state.scrubber.set_offset_days_from_now(days);
                    self.request_redraw_if_present();
                }
                if let Some(step_s) = pending_step_sec {
                    self.state.scrubber.step_seconds(step_s);
                    self.sync_scrub_slider_to_sim_time();
                    self.request_redraw_if_present();
                }
                if let Some(target_dt) = pending_jump_dt {
                    self.state.scrubber.jump_to(target_dt);
                    self.sync_scrub_slider_to_sim_time();
                    self.request_redraw_if_present();
                }
                if pending_toggle_labels {
                    self.state.toggle_orrery_labels();
                    prefs_dirty = true;
                    self.request_redraw_if_present();
                }
                if pending_toggle_temp {
                    self.state.toggle_temp_unit();
                    prefs_dirty = true;
                    self.request_redraw_if_present();
                }
                if pending_toggle_wind {
                    self.state.toggle_wind_unit();
                    prefs_dirty = true;
                    self.request_redraw_if_present();
                }
                if let Some(focus) = pending_focus {
                    self.apply_focus(focus, &scene_u);
                }
                if let Some(mode) = pending_view {
                    self.apply_view_mode(mode, Some(&scene_u));
                }
                if let Some(preset) = pending_quality {
                    self.quality.set_preset(preset);
                    self.request_redraw_if_present();
                }
                if pending_refresh {
                    let coords = self
                        .hud
                        .selected_city
                        .as_ref()
                        .map(|c| (c.lat_deg, c.lon_deg))
                        .or(self.hud.custom_coords);
                    self.trigger_geo_and_weather(coords);
                    self.request_redraw_if_present();
                }
                if pending_use_ip {
                    self.show_current_earth_location();
                }
                if let Some((lat, lon)) = pending_coords {
                    self.aim_at_lat_lon(lat, lon);
                }
                if let Some(city) = pending_city {
                    self.nearest_pin = None;
                    self.apply_view_mode(ViewMode::EarthLocal, Some(&scene_u));
                    self.state.focus = FocusTarget::Earth;
                    let lat = city.lat_deg.to_radians() as f32;
                    let lon = city.lon_deg.to_radians() as f32;
                    self.camera.set_desired_pose(
                        Vec3::ZERO,
                        -lon,
                        lat.clamp(-1.35, 1.35),
                        self.camera.desired_distance.clamp(1.6, 12.0),
                    );
                    self.persist_prefs();
                    self.trigger_geo_and_weather(Some((city.lat_deg, city.lon_deg)));
                    self.request_redraw_if_present();
                }

                if prefs_dirty {
                    self.persist_prefs();
                }
            }

            _ => {}
        }
    }
}

fn main() {
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("failed to create event loop: {e}");
            return;
        }
    };

    let mut app = App::new();
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("event loop exited with error: {e}");
    }
}