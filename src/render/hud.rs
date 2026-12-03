use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use egui::{Align2, Color32, CornerRadius, FontId, Frame, Margin, Panel, RichText, Stroke, Ui};

use crate::app::quality_scaler::{QualityPreset, QualitySettings};
use crate::app::state::{AppState, FocusTarget, ViewMode};
use crate::astro::eclipses::{EclipseKind, EclipseStatus, LocalSolarInfo, UpcomingEclipse};
use crate::astro::kepler::BodyId;
use crate::astro::time::format_local_time;
use crate::services::traits::{CityRecord, GeoLocation, WeatherSnapshot};

#[derive(Debug, Clone)]
pub struct BodyLabel {
    pub body_id: BodyId,
    pub name: &'static str,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub screen_r: f32,
    pub is_focused: bool,
}

#[derive(Debug, Clone)]
pub struct NearestPinInfo {
    pub city_name: String,
    pub country: String,
    pub distance_km: f64,
}

#[derive(Debug, Clone)]
pub struct BodyTelemetry {
    pub name: &'static str,
    pub dist_sun_au: f64,
    pub dist_earth_au: f64,
    pub orbital_period_days: Option<f64>,
    pub orbital_speed_km_s: Option<f64>,
    pub inclination_deg: Option<f64>,
}

pub struct HudActions {
    pub select_city: Option<CityRecord>,
    pub toggle_favorite_city: Option<CityRecord>,
    pub select_custom_coords: Option<(f64, f64)>,
    pub use_current_ip_location: bool,
    pub city_query_changed: Option<String>,
    pub refresh_geo_weather: bool,
    pub set_view_mode: Option<ViewMode>,
    pub set_quality: Option<QualityPreset>,
    pub toggle_pause: bool,
    pub set_rate: Option<f64>,
    pub jump_to_now: bool,
    pub scrub_offset_days: Option<f64>,
    pub step_sim_seconds: Option<i64>,
    pub jump_to_datetime_utc: Option<DateTime<Utc>>,
    pub select_focus: Option<FocusTarget>,
    pub reset_camera: bool,
    pub toggle_orrery_labels: bool,
    pub toggle_temp_unit: bool,
    pub toggle_wind_unit: bool,
}

pub struct HudOverlay {
    pub city_query: String,
    pub selected_city: Option<CityRecord>,
    pub favorites: Vec<CityRecord>,
    pub custom_coords: Option<(f64, f64)>,
    pub lat_input: String,
    pub lon_input: String,
    pub date_input: String,
    pub time_input: String,
    pub scrub_days_slider: f64,
    pub show_location_card: bool,
    pub chronometer_expanded: bool,
    pub cities_expanded: bool,
    initialized_local_inputs: bool,
    coord_error: Option<&'static str>,
    datetime_error: Option<&'static str>,
}

impl Default for HudOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl HudOverlay {
    const ACCENT: Color32 = Color32::from_rgb(104, 214, 255);
    const ACCENT_SOFT: Color32 = Color32::from_rgb(168, 224, 252);
    const MUTED: Color32 = Color32::from_rgb(150, 169, 194);
    const BRIGHT: Color32 = Color32::from_rgb(240, 246, 254);
    const WARN: Color32 = Color32::from_rgb(255, 196, 88);
    const ERR: Color32 = Color32::from_rgb(255, 118, 118);

    pub fn new() -> Self {
        let now = Utc::now();
        Self {
            city_query: String::new(),
            selected_city: None,
            favorites: Vec::new(),
            custom_coords: None,
            lat_input: String::new(),
            lon_input: String::new(),
            date_input: now.format("%Y-%m-%d").to_string(),
            time_input: now.format("%H:%M").to_string(),
            scrub_days_slider: 0.0,
            show_location_card: true,
            chronometer_expanded: true,
            cities_expanded: true,
            initialized_local_inputs: false,
            coord_error: None,
            datetime_error: None,
        }
    }

    pub fn sync_inputs_to_sim_time(&mut self, dt_utc: DateTime<Utc>, tz_name: &str) {
        if let Ok(tz) = tz_name.parse::<Tz>() {
            let local = dt_utc.with_timezone(&tz);
            self.date_input = local.format("%Y-%m-%d").to_string();
            self.time_input = local.format("%H:%M").to_string();
        } else {
            self.date_input = dt_utc.format("%Y-%m-%d").to_string();
            self.time_input = dt_utc.format("%H:%M").to_string();
        }
        self.datetime_error = None;
    }

    pub fn is_favorite(&self, city: &CityRecord) -> bool {
        self.favorites.iter().any(|f| {
            f.name.eq_ignore_ascii_case(&city.name)
                && (f.lat_deg - city.lat_deg).abs() < 0.02
                && (f.lon_deg - city.lon_deg).abs() < 0.02
        })
    }

    pub fn toggle_favorite(&mut self, city: CityRecord) {
        if let Some(pos) = self.favorites.iter().position(|f| {
            f.name.eq_ignore_ascii_case(&city.name)
                && (f.lat_deg - city.lat_deg).abs() < 0.02
                && (f.lon_deg - city.lon_deg).abs() < 0.02
        }) {
            self.favorites.remove(pos);
        } else {
            self.favorites.push(city);
        }
    }

    #[inline]
    fn glass_card_fill() -> Color32 {
        Color32::from_rgba_unmultiplied(10, 15, 25, 212)
    }

    #[inline]
    fn glass_bar_fill() -> Color32 {
        Color32::from_rgba_unmultiplied(10, 15, 25, 202)
    }

    #[inline]
    fn glass_inset_fill() -> Color32 {
        Color32::from_rgba_unmultiplied(18, 26, 40, 165)
    }

    #[inline]
    fn glass_border() -> Color32 {
        Color32::from_rgba_unmultiplied(124, 184, 242, 68)
    }

    #[inline]
    fn bar_border() -> Color32 {
        Color32::from_rgba_unmultiplied(124, 184, 242, 56)
    }

    fn card_frame(pad_x: i8, pad_y: i8) -> Frame {
        Frame::new()
            .fill(Self::glass_card_fill())
            .stroke(Stroke::new(1.0, Self::glass_border()))
            .corner_radius(CornerRadius::same(13))
            .inner_margin(Margin::symmetric(pad_x, pad_y))
    }

    fn bar_frame() -> Frame {
        Frame::new()
            .fill(Self::glass_bar_fill())
            .stroke(Stroke::new(1.0, Self::bar_border()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 4))
    }

    fn inset_frame(pad_x: i8, pad_y: i8) -> Frame {
        Frame::new()
            .fill(Self::glass_inset_fill())
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(120, 165, 215, 38),
            ))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(pad_x, pad_y))
    }

    fn section_header(ui: &mut Ui, title: &str, color: Color32) {
        ui.label(
            RichText::new(title.to_uppercase())
                .monospace()
                .strong()
                .color(color)
                .size(9.5),
        );
    }

    fn hairline(ui: &mut Ui, space: f32) {
        ui.add_space(space);
        ui.separator();
        ui.add_space(space);
    }

    fn pill_button(ui: &mut Ui, label: &str, active: bool) -> bool {
        let fill = if active {
            Color32::from_rgba_unmultiplied(38, 144, 228, 218)
        } else {
            Color32::from_rgba_unmultiplied(22, 31, 46, 182)
        };
        let stroke = if active {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(136, 222, 255, 240))
        } else {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(118, 152, 196, 54))
        };
        let text_color = if active {
            Color32::WHITE
        } else {
            Color32::from_rgba_unmultiplied(210, 224, 242, 238)
        };

        let btn = egui::Button::new(
            RichText::new(label)
                .color(text_color)
                .size(10.0)
                .monospace(),
        )
        .wrap_mode(egui::TextWrapMode::Extend)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(99))
        .min_size(egui::vec2(0.0, 18.0));
        ui.add(btn).clicked()
    }

    fn mono(text: String, color: Color32, size: f32) -> RichText {
        RichText::new(text).monospace().color(color).size(size)
    }

    fn format_rate_badge(rate: f64) -> String {
        let abs = rate.abs();
        let sign = if rate < 0.0 { "-" } else { "" };
        if (abs - 1.0).abs() < 0.01 {
            format!("{sign}1x")
        } else if (abs - 3600.0).abs() < 1.0 {
            format!("{sign}1h/s")
        } else if (abs - 86_400.0).abs() < 10.0 {
            format!("{sign}1d/s")
        } else if (abs - 604_800.0).abs() < 50.0 {
            format!("{sign}1w/s")
        } else if abs >= 86_400.0 {
            format!("{sign}{:.1}d/s", abs / 86_400.0)
        } else if abs >= 3600.0 {
            format!("{sign}{:.1}h/s", abs / 3600.0)
        } else if abs >= 60.0 {
            format!("{sign}{:.0}m/s", abs / 60.0)
        } else {
            format!("{sign}{abs:.1}s/s")
        }
    }

    fn format_temperature(temp_c: f64, use_fahrenheit: bool) -> String {
        if use_fahrenheit {
            format!("{:.1}°F", temp_c * 9.0 / 5.0 + 32.0)
        } else {
            format!("{temp_c:.1}°C")
        }
    }

    fn format_wind_speed(wind_kmh: f64, use_mph: bool) -> String {
        if use_mph {
            format!("{:.1} mph", wind_kmh * 0.621_371)
        } else {
            format!("{wind_kmh:.1} km/h")
        }
    }

    fn format_clock_and_date(dt_utc: DateTime<Utc>, tz_name: &str) -> (String, String, String) {
        if let Ok(tz) = tz_name.parse::<Tz>() {
            let local = dt_utc.with_timezone(&tz);
            (
                local.format("%H:%M:%S").to_string(),
                local.format("%Y-%m-%d · %A").to_string(),
                format!("{} · UTC {}", local.format("%Z"), dt_utc.format("%H:%M:%S")),
            )
        } else {
            (
                dt_utc.format("%H:%M:%S").to_string(),
                dt_utc.format("%Y-%m-%d · %A").to_string(),
                "UTC".to_string(),
            )
        }
    }

    fn parse_custom_datetime_utc(&self, tz_name: &str) -> Option<DateTime<Utc>> {
        let date = NaiveDate::parse_from_str(self.date_input.trim(), "%Y-%m-%d").ok()?;
        let time = NaiveTime::parse_from_str(self.time_input.trim(), "%H:%M")
            .or_else(|_| NaiveTime::parse_from_str(self.time_input.trim(), "%H:%M:%S"))
            .ok()?;
        let naive = date.and_time(time);
        if let Ok(tz) = tz_name.parse::<Tz>() {
            tz.from_local_datetime(&naive)
                .single()
                .map(|dt| dt.with_timezone(&Utc))
        } else {
            Some(DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
        }
    }

    fn parse_custom_coords(&self) -> Result<(f64, f64), &'static str> {
        let lat = self
            .lat_input
            .trim()
            .parse::<f64>()
            .map_err(|_| "Invalid lat/lon")?;
        let lon = self
            .lon_input
            .trim()
            .parse::<f64>()
            .map_err(|_| "Invalid lat/lon")?;
        if !(-90.0..=90.0).contains(&lat) {
            return Err("Lat must be -90..90");
        }
        if !(-180.0..=180.0).contains(&lon) {
            return Err("Lon must be -180..180");
        }
        Ok((lat, lon))
    }

    fn wmo_summary(code: u16) -> (&'static str, &'static str) {
        match code {
            0 => ("☀", "Clear"),
            1 => ("🌤", "Mainly Clear"),
            2 => ("⛅", "Partly Cloudy"),
            3 => ("☁", "Overcast"),
            45 | 48 => ("🌫", "Fog"),
            51 | 53 | 55 => ("🌦", "Drizzle"),
            56 | 57 => ("🌧", "Freezing Drizzle"),
            61 | 63 | 65 => ("🌧", "Rain"),
            66 | 67 => ("🌧", "Freezing Rain"),
            71 | 73 | 75 => ("❄", "Snow"),
            77 => ("❄", "Snow Grains"),
            80 | 81 | 82 => ("🌦", "Showers"),
            85 | 86 => ("❄", "Snow Showers"),
            95 => ("⛈", "Thunderstorm"),
            96 | 99 => ("⛈", "Hail Storm"),
            _ => ("•", "Conditions"),
        }
    }

    fn eclipse_short_label(kind: EclipseKind) -> &'static str {
        match kind {
            EclipseKind::None => "None",
            EclipseKind::SolarTotal => "Total Solar",
            EclipseKind::SolarPartialOrAnnular => "Partial/Annular Solar",
            EclipseKind::LunarTotal => "Total Lunar",
            EclipseKind::LunarPenumbralOrPartial => "Partial/Pen Lunar",
        }
    }

    fn layout_labels_with_leader(
        labels: &[BodyLabel],
        safe_rect: egui::Rect,
    ) -> Vec<(BodyLabel, f32, f32, f32, f32)> {
        let center = safe_rect.center();
        let mut placed: Vec<(BodyLabel, f32, f32, f32, f32)> = Vec::with_capacity(labels.len());

        for lbl in labels {
            let radial = egui::vec2(lbl.anchor_x - center.x, lbl.anchor_y - center.y);
            let dir = if radial.length_sq() > 1.0 {
                radial.normalized()
            } else {
                egui::vec2(0.0, -1.0)
            };

            let push_dist = (lbl.screen_r + 14.0).clamp(16.0, 44.0);
            let mut lx = lbl.anchor_x + dir.x * push_dist;
            let mut ly = lbl.anchor_y + dir.y * push_dist - 4.0;

            for _ in 0..8 {
                let mut collided = false;
                for (_, px, py, _, _) in &placed {
                    let dx = lx - *px;
                    let dy = ly - *py;
                    if dx.abs() < 64.0 && dy.abs() < 16.0 {
                        collided = true;
                        let away = egui::vec2(lx - center.x, ly - center.y);
                        let push_dir = if away.length_sq() > 1.0 {
                            away.normalized()
                        } else {
                            egui::vec2(0.0, -1.0)
                        };
                        lx += push_dir.x * 18.0;
                        ly += push_dir.y * 16.0;
                    }
                }
                if !collided {
                    break;
                }
            }

            lx = lx.clamp(safe_rect.left() + 34.0, safe_rect.right() - 34.0);
            ly = ly.clamp(safe_rect.top() + 14.0, safe_rect.bottom() - 8.0);

            let to_label = egui::vec2(lx - lbl.anchor_x, ly - 5.0 - lbl.anchor_y);
            let edge_offset = if to_label.length_sq() > 0.01 {
                to_label.normalized() * lbl.screen_r.min(18.0)
            } else {
                egui::vec2(0.0, 0.0)
            };
            let ax = lbl.anchor_x + edge_offset.x;
            let ay = lbl.anchor_y + edge_offset.y;

            placed.push((lbl.clone(), lx, ly, ax, ay));
        }
        placed
    }

    fn filtered_cities<'a>(&self, cities: &'a [CityRecord]) -> Vec<&'a CityRecord> {
        let q_lower = self.city_query.trim().to_lowercase();
        if q_lower.is_empty() {
            return cities.iter().collect();
        }

        let mut matches: Vec<(u8, &CityRecord)> = cities
            .iter()
            .filter_map(|city| {
                let n = city.name.to_lowercase();
                let c = city.country.to_lowercase();
                if n.starts_with(&q_lower) {
                    Some((0, city))
                } else if n.contains(&q_lower) {
                    Some((1, city))
                } else if c.starts_with(&q_lower) || c.contains(&q_lower) {
                    Some((2, city))
                } else {
                    None
                }
            })
            .collect();
        matches.sort_by(|(ra, a), (rb, b)| {
            ra.cmp(rb).then_with(|| b.population.cmp(&a.population))
        });

        let result: Vec<&CityRecord> = matches.into_iter().map(|(_, city)| city).collect();
        if result.is_empty() {
            cities.iter().take(6).collect()
        } else {
            result
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        app_state: &AppState,
        quality: QualitySettings,
        ema_frame_ms: f32,
        camera_distance: f32,
        eclipse: EclipseStatus,
        upcoming_eclipse: Option<UpcomingEclipse>,
        local_solar: Option<LocalSolarInfo>,
        body_telemetry: Option<&BodyTelemetry>,
        location: Option<&GeoLocation>,
        weather: Option<&WeatherSnapshot>,
        nearest_pin: Option<&NearestPinInfo>,
        cities: &[CityRecord],
        searching_cities: bool,
        body_labels: &[BodyLabel],
    ) -> HudActions {
        let mut actions = HudActions {
            select_city: None,
            toggle_favorite_city: None,
            select_custom_coords: None,
            use_current_ip_location: false,
            city_query_changed: None,
            refresh_geo_weather: false,
            set_view_mode: None,
            set_quality: None,
            toggle_pause: false,
            set_rate: None,
            jump_to_now: false,
            scrub_offset_days: None,
            step_sim_seconds: None,
            jump_to_datetime_utc: None,
            select_focus: None,
            reset_camera: false,
            toggle_orrery_labels: false,
            toggle_temp_unit: false,
            toggle_wind_unit: false,
        };

        let sim_utc: DateTime<Utc> = app_state.scrubber.sim_time_utc;
        let active_tz: String = self
            .selected_city
            .as_ref()
            .map(|c| c.tz_name.clone())
            .or_else(|| location.map(|l| l.tz_name.clone()))
            .unwrap_or_else(|| "UTC".to_string());

        if !self.initialized_local_inputs
            && (self.selected_city.is_some() || location.is_some())
        {
            self.sync_inputs_to_sim_time(sim_utc, &active_tz);
            self.initialized_local_inputs = true;
        }

        if app_state.view_mode == ViewMode::Cinema {
            egui::Area::new(egui::Id::new("helios_cinema_badge"))
                .fixed_pos(egui::pos2(14.0, 14.0))
                .show(ui.ctx(), |ui| {
                    Self::card_frame(11, 6).show(ui, |ui| {
                        if ui
                            .button(
                                RichText::new("CINEMA MODE  ·  Press [C] to exit")
                                    .monospace()
                                    .size(10.5)
                                    .color(Self::ACCENT_SOFT),
                            )
                            .clicked()
                        {
                            actions.set_view_mode = Some(app_state.previous_mode);
                        }
                    });
                });
            return actions;
        }

        if app_state.view_mode == ViewMode::SolarOrrery && app_state.show_orrery_labels {
            let painter = ui.painter();
            let full = ui.clip_rect();
            let left_margin = if self.show_location_card || self.chronometer_expanded {
                248.0
            } else {
                24.0
            };
            let right_margin = if self.cities_expanded { 264.0 } else { 24.0 };
            let safe_rect = egui::Rect::from_min_max(
                egui::pos2(full.left() + left_margin, full.top() + 34.0),
                egui::pos2(full.right() - right_margin, full.bottom() - 32.0),
            );
            let placed = Self::layout_labels_with_leader(body_labels, safe_rect);
            for (lbl, lx, ly, ax, ay) in placed {
                let pos = egui::pos2(lx, ly);
                let col = if lbl.is_focused {
                    Color32::from_rgb(120, 230, 255)
                } else {
                    Color32::from_rgba_unmultiplied(222, 234, 250, 235)
                };
                let line_col = if lbl.is_focused {
                    Color32::from_rgba_unmultiplied(120, 230, 255, 145)
                } else {
                    Color32::from_rgba_unmultiplied(165, 195, 230, 85)
                };
                painter.line_segment(
                    [egui::pos2(ax, ay), egui::pos2(lx, ly - 3.0)],
                    Stroke::new(1.0, line_col),
                );
                painter.text(pos, Align2::CENTER_BOTTOM, lbl.name, FontId::monospace(10.5), col);

                let hit_rect = egui::Rect::from_center_size(
                    egui::pos2(lx, ly - 6.0),
                    egui::vec2(56.0, 16.0),
                );
                let resp = ui.interact(
                    hit_rect,
                    egui::Id::new(("orrery_label_hit", lbl.name)),
                    egui::Sense::click(),
                );
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    actions.select_focus = Some(FocusTarget::Body(lbl.body_id));
                }
            }
        }

        let (clock_str, date_str, tz_sub) = Self::format_clock_and_date(sim_utc, &active_tz);
        let _local_stamp = format_local_time(sim_utc, &active_tz);

        let (place_label, coords_label, lat_val, lon_val) = if let Some(city) = &self.selected_city {
            (
                format!("{}, {}", city.name, city.country),
                format!("{:.2}°, {:.2}°", city.lat_deg, city.lon_deg),
                Some(city.lat_deg),
                Some(city.lon_deg),
            )
        } else if let Some((lat, lon)) = self.custom_coords {
            (
                "Pinned Surface Point".to_string(),
                format!("{:.2}°, {:.2}°", lat, lon),
                Some(lat),
                Some(lon),
            )
        } else if let Some(loc) = location {
            let tag = if loc.from_cache { " (cached)" } else { "" };
            (
                format!("{}, {}{tag}", loc.city_name, loc.country),
                format!("{:.2}°, {:.2}°", loc.lat_deg, loc.lon_deg),
                Some(loc.lat_deg),
                Some(loc.lon_deg),
            )
        } else {
            (
                "Detecting location...".to_string(),
                "--.--°, --.--°".to_string(),
                None,
                None,
            )
        };

        let rate = app_state.scrubber.rate_sec_per_sec;
        let rate_label = if app_state.scrubber.paused {
            "PAUSED".to_string()
        } else {
            Self::format_rate_badge(rate)
        };

        Panel::top("helios_top_bar")
            .frame(Self::bar_frame())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("HELIOS")
                            .monospace()
                            .strong()
                            .color(Self::ACCENT)
                            .size(11.0),
                    );
                    ui.separator();
                    ui.label(
                        RichText::new(&place_label)
                            .strong()
                            .color(Self::BRIGHT)
                            .size(10.5),
                    );
                    ui.label(Self::mono(coords_label, Self::MUTED, 9.5));

                    if let Some(w) = weather {
                        ui.separator();
                        let temp_str =
                            Self::format_temperature(w.temperature_c, app_state.use_fahrenheit);
                        let wind_str = Self::format_wind_speed(w.wind_speed_kmh, app_state.use_mph);
                        let (icon, cond) = Self::wmo_summary(w.weather_code);
                        let cached_tag = if w.from_cache { " · cache" } else { "" };

                        ui.label(Self::mono(
                            format!("{temp_str} · {wind_str} · {icon} {cond}{cached_tag}"),
                            Self::BRIGHT,
                            9.5,
                        ));
                        if Self::pill_button(
                            ui,
                            if app_state.use_fahrenheit { "°F" } else { "°C" },
                            app_state.use_fahrenheit,
                        ) {
                            actions.toggle_temp_unit = true;
                        }
                        if Self::pill_button(
                            ui,
                            if app_state.use_mph { "mph" } else { "km/h" },
                            app_state.use_mph,
                        ) {
                            actions.toggle_wind_unit = true;
                        }
                    }

                    if Self::pill_button(ui, "Weather", self.show_location_card) {
                        self.show_location_card = !self.show_location_card;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if Self::pill_button(ui, "Refresh", false) {
                            actions.refresh_geo_weather = true;
                        }
                        ui.label(Self::mono(
                            format!(
                                "{:.0} fps · {:.0}%",
                                1000.0 / ema_frame_ms.max(0.1),
                                quality.render_scale * 100.0
                            ),
                            Self::MUTED,
                            9.5,
                        ))
                        .on_hover_text(format!("EMA frame time: {:.1} ms", ema_frame_ms));
                    });
                });
            });

        egui::Area::new(egui::Id::new("helios_left_cards"))
            .fixed_pos(egui::pos2(12.0, 42.0))
            .show(ui.ctx(), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 7.0;
                    ui.spacing_mut().button_padding = egui::vec2(6.0, 2.0);

                    Self::card_frame(12, 9).show(ui, |ui| {
                        ui.set_min_width(228.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                Self::section_header(ui, "Chronometer", Self::ACCENT);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let chev = if self.chronometer_expanded {
                                            "−"
                                        } else {
                                            "+"
                                        };
                                        if Self::pill_button(ui, chev, false) {
                                            self.chronometer_expanded = !self.chronometer_expanded;
                                        }
                                    },
                                );
                            });
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                ui.label(
                                    RichText::new(&clock_str)
                                        .monospace()
                                        .strong()
                                        .color(Self::BRIGHT)
                                        .size(22.0),
                                );
                                let badge_color = if app_state.scrubber.paused {
                                    Self::WARN
                                } else {
                                    Self::ACCENT
                                };
                                ui.label(Self::mono(rate_label, badge_color, 10.0));
                                if self.scrub_days_slider.abs() > 0.05 {
                                    ui.label(Self::mono(
                                        format!("{:+.1}d", self.scrub_days_slider),
                                        Self::ACCENT_SOFT,
                                        9.5,
                                    ));
                                }
                            });

                            if self.chronometer_expanded {
                                ui.add_space(2.0);
                                ui.label(Self::mono(date_str, Self::ACCENT_SOFT, 10.0));
                                ui.label(Self::mono(tz_sub, Self::MUTED, 9.0));

                                if let Some(solar) = local_solar {
                                    ui.add_space(2.0);
                                    ui.label(Self::mono(
                                        format!(
                                            "Sun {:.1}° · {}",
                                            solar.elevation_deg, solar.phase_label
                                        ),
                                        Self::MUTED,
                                        9.0,
                                    ));
                                }

                                if let Some(next_ec) = upcoming_eclipse {
                                    ui.add_space(4.0);
                                    Self::inset_frame(7, 4).show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(Self::mono(
                                                format!(
                                                    "{} · {}",
                                                    Self::eclipse_short_label(next_ec.kind),
                                                    next_ec.time_utc.format("%Y-%m-%d")
                                                ),
                                                Self::ACCENT,
                                                9.0,
                                            ));
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if Self::pill_button(ui, "Jump", false) {
                                                        actions.jump_to_datetime_utc =
                                                            Some(next_ec.time_utc);
                                                    }
                                                },
                                            );
                                        });
                                    });
                                }

                                Self::hairline(ui, 4.0);

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                                    if Self::pill_button(ui, "-1d", false) {
                                        actions.step_sim_seconds = Some(-86_400);
                                    }
                                    if Self::pill_button(ui, "-1h", false) {
                                        actions.step_sim_seconds = Some(-3_600);
                                    }
                                    if Self::pill_button(ui, "+1h", false) {
                                        actions.step_sim_seconds = Some(3_600);
                                    }
                                    if Self::pill_button(ui, "+1d", false) {
                                        actions.step_sim_seconds = Some(86_400);
                                    }
                                });
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.date_input)
                                                .hint_text("YYYY-MM-DD")
                                                .desired_width(86.0),
                                        )
                                        .changed()
                                    {
                                        self.datetime_error = None;
                                    }
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.time_input)
                                                .hint_text("HH:MM")
                                                .desired_width(54.0),
                                        )
                                        .changed()
                                    {
                                        self.datetime_error = None;
                                    }
                                    if Self::pill_button(ui, "Go", false) {
                                        if let Some(target_utc) =
                                            self.parse_custom_datetime_utc(&active_tz)
                                        {
                                            self.datetime_error = None;
                                            actions.jump_to_datetime_utc = Some(target_utc);
                                        } else {
                                            self.datetime_error = Some("Use YYYY-MM-DD & HH:MM");
                                        }
                                    }
                                });
                                if let Some(err) = self.datetime_error {
                                    ui.add_space(2.0);
                                    ui.label(Self::mono(err.to_string(), Self::ERR, 9.0));
                                }
                            }
                        });
                    });

                    if self.show_location_card {
                        Self::card_frame(12, 9).show(ui, |ui| {
                            ui.set_min_width(228.0);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    Self::section_header(ui, "Surface & Weather", Self::ACCENT);
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let is_curr = self.selected_city.is_none()
                                                && self.custom_coords.is_none();
                                            if Self::pill_button(ui, "Current [G]", is_curr) {
                                                self.selected_city = None;
                                                self.custom_coords = None;
                                                self.coord_error = None;
                                                actions.use_current_ip_location = true;
                                            }
                                        },
                                    );
                                });
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(&place_label)
                                        .strong()
                                        .color(Self::BRIGHT)
                                        .size(10.5),
                                );
                                ui.label(Self::mono(active_tz, Self::MUTED, 9.0));
                                if let (Some(lat), Some(lon)) = (lat_val, lon_val) {
                                    let hemi_ns = if lat >= 0.0 { "N" } else { "S" };
                                    let hemi_ew = if lon >= 0.0 { "E" } else { "W" };
                                    ui.label(Self::mono(
                                        format!(
                                            "{:.2}° {hemi_ns}, {:.2}° {hemi_ew}",
                                            lat.abs(),
                                            lon.abs()
                                        ),
                                        Self::ACCENT_SOFT,
                                        9.0,
                                    ));
                                }
                                if let Some(pin) = nearest_pin {
                                    ui.label(Self::mono(
                                        format!(
                                            "~{:.0} km · {}, {}",
                                            pin.distance_km, pin.city_name, pin.country
                                        ),
                                        Self::MUTED,
                                        9.0,
                                    ));
                                }
                                if let Some(w) = weather {
                                    let temp_str = Self::format_temperature(
                                        w.temperature_c,
                                        app_state.use_fahrenheit,
                                    );
                                    let wind_str =
                                        Self::format_wind_speed(w.wind_speed_kmh, app_state.use_mph);
                                    let (_, cond) = Self::wmo_summary(w.weather_code);
                                    let day_night = if let Some(solar) = local_solar {
                                        if solar.elevation_deg > 0.0 {
                                            "Day"
                                        } else {
                                            "Night"
                                        }
                                    } else if w.is_day {
                                        "Day"
                                    } else {
                                        "Night"
                                    };

                                    Self::hairline(ui, 3.0);
                                    ui.label(Self::mono(
                                        format!("{cond} ({day_night}) · WMO {}", w.weather_code),
                                        Self::BRIGHT,
                                        9.0,
                                    ));
                                    ui.label(Self::mono(
                                        format!("{temp_str} · Wind {wind_str}"),
                                        Self::MUTED,
                                        9.0,
                                    ));
                                }

                                Self::hairline(ui, 4.0);

                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.lat_input)
                                                .hint_text("Lat")
                                                .desired_width(66.0),
                                        )
                                        .changed()
                                    {
                                        self.coord_error = None;
                                    }
                                    if ui
                                        .add(
                                            egui::TextEdit::singleline(&mut self.lon_input)
                                                .hint_text("Lon")
                                                .desired_width(66.0),
                                        )
                                        .changed()
                                    {
                                        self.coord_error = None;
                                    }
                                    if Self::pill_button(ui, "Pin", false) {
                                        match self.parse_custom_coords() {
                                            Ok((lat, lon)) => {
                                                self.coord_error = None;
                                                self.selected_city = None;
                                                self.custom_coords = Some((lat, lon));
                                                actions.select_custom_coords = Some((lat, lon));
                                            }
                                            Err(msg) => {
                                                self.coord_error = Some(msg);
                                            }
                                        }
                                    }
                                });
                                if let Some(err) = self.coord_error {
                                    ui.add_space(2.0);
                                    ui.label(Self::mono(err.to_string(), Self::ERR, 9.0));
                                }
                            });
                        });
                    }
                });
            });

        Panel::bottom("helios_bottom_bar")
            .frame(Self::bar_frame())
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
                ui.horizontal(|ui| {
                    let play_txt = if app_state.scrubber.paused {
                        "▶"
                    } else {
                        "❚❚"
                    };
                    if Self::pill_button(ui, play_txt, !app_state.scrubber.paused) {
                        actions.toggle_pause = true;
                    }

                    let is_1x = (rate - 1.0).abs() < 0.01;
                    let is_1h = (rate - 3600.0).abs() < 1.0;
                    let is_1d = (rate - 86_400.0).abs() < 10.0;
                    let is_1w = (rate - 604_800.0).abs() < 50.0;
                    let is_custom_rate = !is_1x && !is_1h && !is_1d && !is_1w;

                    if Self::pill_button(ui, "1x", is_1x) {
                        actions.set_rate = Some(1.0);
                    }
                    if Self::pill_button(ui, "1h/s", is_1h) {
                        actions.set_rate = Some(3600.0);
                    }
                    if Self::pill_button(ui, "1d/s", is_1d) {
                        actions.set_rate = Some(86_400.0);
                    }
                    if Self::pill_button(ui, "1w/s", is_1w) {
                        actions.set_rate = Some(604_800.0);
                    }
                    if is_custom_rate {
                        ui.label(Self::mono(
                            Self::format_rate_badge(rate),
                            Self::WARN,
                            9.5,
                        ));
                    }
                    if Self::pill_button(ui, "Now", false) {
                        self.scrub_days_slider = 0.0;
                        actions.jump_to_now = true;
                    }

                    let slider = egui::Slider::new(&mut self.scrub_days_slider, -30.0..=30.0)
                        .suffix("d")
                        .clamping(egui::SliderClamping::Always)
                        .max_decimals(0);
                    if ui.add_sized([52.0, 15.0], slider).changed() {
                        actions.scrub_offset_days = Some(self.scrub_days_slider);
                    }

                    ui.separator();

                    let is_earth = app_state.view_mode == ViewMode::EarthLocal;
                    let is_orrery = app_state.view_mode == ViewMode::SolarOrrery;
                    if Self::pill_button(ui, "Earth", is_earth) {
                        actions.set_view_mode = Some(ViewMode::EarthLocal);
                    }
                    if Self::pill_button(ui, "Orrery", is_orrery) {
                        actions.set_view_mode = Some(ViewMode::SolarOrrery);
                    }
                    if Self::pill_button(ui, "Cinema", false) {
                        actions.set_view_mode = Some(ViewMode::Cinema);
                    }
                    if Self::pill_button(ui, "Reset", false) {
                        actions.reset_camera = true;
                    }
                    if is_orrery
                        && Self::pill_button(ui, "Labels", app_state.show_orrery_labels)
                    {
                        actions.toggle_orrery_labels = true;
                    }

                    ui.separator();

                    let eclipse_text = match eclipse.kind {
                        EclipseKind::None => format!("Clear {:.1}°", eclipse.angular_separation_deg),
                        EclipseKind::SolarTotal => {
                            format!("Solar Tot {:.2}°", eclipse.angular_separation_deg)
                        }
                        EclipseKind::SolarPartialOrAnnular => {
                            format!("Solar Par {:.2}°", eclipse.angular_separation_deg)
                        }
                        EclipseKind::LunarTotal => {
                            format!("Lunar Tot {:.2}°", eclipse.angular_separation_deg)
                        }
                        EclipseKind::LunarPenumbralOrPartial => {
                            format!("Lunar Par {:.2}°", eclipse.angular_separation_deg)
                        }
                    };
                    ui.label(Self::mono(eclipse_text, Self::MUTED, 9.5));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(2.0);
                        egui::ComboBox::from_id_salt("helios_quality_combo")
                            .selected_text(
                                RichText::new(format!("Q: {:?}", quality.preset))
                                    .monospace()
                                    .size(9.5),
                            )
                            .show_ui(ui, |ui| {
                                for preset in [
                                    QualityPreset::Auto,
                                    QualityPreset::High,
                                    QualityPreset::Medium,
                                    QualityPreset::Low,
                                    QualityPreset::Eco,
                                ] {
                                    if ui
                                        .selectable_label(
                                            quality.preset == preset,
                                            format!("{preset:?}"),
                                        )
                                        .clicked()
                                    {
                                        actions.set_quality = Some(preset);
                                    }
                                }
                            });
                    });
                });
            });

        Panel::right("helios_right_cards")
            .resizable(false)
            .default_size(if self.cities_expanded { 248.0 } else { 220.0 })
            .frame(Frame::NONE.inner_margin(Margin {
                left: 0,
                right: 10,
                top: 8,
                bottom: 8,
            }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;

                Self::card_frame(12, 9).show(ui, |ui| {
                    let focus_label = app_state.focus.label();
                    let mode_tag = app_state.view_mode.short_label();

                    ui.horizontal(|ui| {
                        Self::section_header(ui, "Focus & Telemetry", Self::ACCENT);
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                egui::ComboBox::from_id_salt("helios_focus_combo")
                                    .selected_text(
                                        RichText::new(focus_label).monospace().size(10.0),
                                    )
                                    .show_ui(ui, |ui| {
                                        for target in FocusTarget::ALL {
                                            if ui
                                                .selectable_label(
                                                    app_state.focus == target,
                                                    target.label(),
                                                )
                                                .clicked()
                                            {
                                                actions.select_focus = Some(target);
                                            }
                                        }
                                    });
                            },
                        );
                    });
                    ui.add_space(3.0);
                    ui.label(Self::mono(
                        format!("{mode_tag} · Dist {camera_distance:.2}"),
                        Self::MUTED,
                        9.0,
                    ));

                    if let Some(tel) = body_telemetry {
                        let light_sec = tel.dist_earth_au * 499.00478;
                        Self::hairline(ui, 4.0);
                        ui.label(Self::mono(
                            format!(
                                "{}: Sun {:.3} AU · Earth {:.3} AU",
                                tel.name, tel.dist_sun_au, tel.dist_earth_au
                            ),
                            Self::ACCENT_SOFT,
                            9.0,
                        ));
                        ui.label(Self::mono(
                            format!("Light travel {:.1}s", light_sec),
                            Self::MUTED,
                            9.0,
                        ));
                        if let Some(period_d) = tel.orbital_period_days {
                            ui.label(Self::mono(
                                format!(
                                    "Period {:.1}d ({:.2} yr)",
                                    period_d,
                                    period_d / 365.25
                                ),
                                Self::MUTED,
                                9.0,
                            ));
                        }
                        if let Some(speed_km_s) = tel.orbital_speed_km_s {
                            let inc_str = tel
                                .inclination_deg
                                .map(|i| format!(" · Inc {i:.2}°"))
                                .unwrap_or_default();
                            ui.label(Self::mono(
                                format!("Vel {speed_km_s:.1} km/s{inc_str}"),
                                Self::MUTED,
                                9.0,
                            ));
                        }
                    }
                });

                Self::card_frame(12, 9).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        Self::section_header(ui, "World Cities", Self::BRIGHT);
                        if searching_cities {
                            ui.spinner();
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let chev = if self.cities_expanded { "−" } else { "+" };
                                if Self::pill_button(ui, chev, false) {
                                    self.cities_expanded = !self.cities_expanded;
                                }
                                if self.cities_expanded
                                    && !self.city_query.is_empty()
                                    && ui.small_button("Clear").clicked()
                                {
                                    self.city_query.clear();
                                    actions.city_query_changed = Some(String::new());
                                }
                            },
                        );
                    });

                    if !self.cities_expanded {
                        return;
                    }

                    if !self.favorites.is_empty() {
                        ui.add_space(4.0);
                        Self::section_header(ui, "Bookmarks", Self::ACCENT);
                        ui.add_space(3.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                            for fav in self.favorites.clone() {
                                if Self::pill_button(ui, &format!("★ {}", fav.name), false) {
                                    self.selected_city = Some(fav.clone());
                                    self.custom_coords = None;
                                    self.coord_error = None;
                                    actions.select_city = Some(fav);
                                }
                            }
                        });
                        Self::hairline(ui, 4.0);
                    }

                    ui.add_space(5.0);
                    let search = egui::TextEdit::singleline(&mut self.city_query)
                        .hint_text("Search any city worldwide...");
                    if ui.add(search).changed() {
                        actions.city_query_changed = Some(self.city_query.clone());
                    }
                    ui.add_space(5.0);

                    let list_h = ui.available_height().max(90.0);
                    let filtered = self.filtered_cities(cities);

                    egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                        for city in filtered {
                            let is_sel = self
                                .selected_city
                                .as_ref()
                                .is_some_and(|s| s.name == city.name && s.country == city.country);
                            let is_fav = self.is_favorite(city);

                            let row_bg = if is_sel {
                                Color32::from_rgba_unmultiplied(44, 146, 228, 92)
                            } else {
                                Color32::TRANSPARENT
                            };

                            Frame::new()
                                .fill(row_bg)
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(7, 4))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let title = format!("{}, {}", city.name, city.country);
                                        let coords = format!(
                                            "{:.2}°, {:.2}°",
                                            city.lat_deg, city.lon_deg
                                        );
                                        let resp = ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(title)
                                                    .color(if is_sel {
                                                        Self::ACCENT
                                                    } else {
                                                        Self::BRIGHT
                                                    })
                                                    .strong()
                                                    .size(10.5),
                                            );
                                            ui.label(Self::mono(coords, Self::MUTED, 9.0));
                                        });
                                        if resp.response.interact(egui::Sense::click()).clicked() {
                                            self.selected_city = Some(city.clone());
                                            self.custom_coords = None;
                                            self.coord_error = None;
                                            actions.select_city = Some(city.clone());
                                        }

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let star = if is_fav { "★" } else { "☆" };
                                                if ui
                                                    .small_button(RichText::new(star).color(
                                                        if is_fav {
                                                            Self::WARN
                                                        } else {
                                                            Self::MUTED
                                                        },
                                                    ))
                                                    .clicked()
                                                {
                                                    actions.toggle_favorite_city = Some(city.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    });
                });
            });

        actions
    }
}