use chrono::{DateTime, Duration as ChronoDuration, Utc};

use crate::astro::kepler::BodyId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    EarthLocal,
    SolarOrrery,
    Cinema,
}

impl ViewMode {
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::EarthLocal => "Local",
            Self::SolarOrrery => "Orrery",
            Self::Cinema => "Cinema",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Earth,
    Body(BodyId),
}

impl FocusTarget {
    pub const ALL: [Self; 11] = [
        Self::Earth,
        Self::Body(BodyId::Sun),
        Self::Body(BodyId::Mercury),
        Self::Body(BodyId::Venus),
        Self::Body(BodyId::Earth),
        Self::Body(BodyId::Moon),
        Self::Body(BodyId::Mars),
        Self::Body(BodyId::Jupiter),
        Self::Body(BodyId::Saturn),
        Self::Body(BodyId::Uranus),
        Self::Body(BodyId::Neptune),
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Earth => "Earth",
            Self::Body(BodyId::Sun) => "Sun",
            Self::Body(BodyId::Mercury) => "Mercury",
            Self::Body(BodyId::Venus) => "Venus",
            Self::Body(BodyId::Earth) => "Earth (Orbital)",
            Self::Body(BodyId::Moon) => "Moon",
            Self::Body(BodyId::Mars) => "Mars",
            Self::Body(BodyId::Jupiter) => "Jupiter",
            Self::Body(BodyId::Saturn) => "Saturn",
            Self::Body(BodyId::Uranus) => "Uranus",
            Self::Body(BodyId::Neptune) => "Neptune",
        }
    }
}

pub struct TimeScrubber {
    pub sim_time_utc: DateTime<Utc>,
    pub paused: bool,
    /// Simulation seconds per real wall-clock second (`1.0` = real-time, `3600.0` = 1 hr/s, etc.).
    pub rate_sec_per_sec: f64,
}

impl Default for TimeScrubber {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeScrubber {
    pub fn new() -> Self {
        Self {
            sim_time_utc: Utc::now(),
            paused: false,
            rate_sec_per_sec: 1.0,
        }
    }

    pub const fn effective_rate(&self) -> f64 {
        if self.paused {
            0.0
        } else {
            self.rate_sec_per_sec
        }
    }

    pub fn advance(&mut self, real_dt_sec: f64) {
        if self.paused || self.rate_sec_per_sec == 0.0 {
            return;
        }
        let delta_sim_sec = real_dt_sec.clamp(0.0, 0.25) * self.rate_sec_per_sec;
        let nanos = (delta_sim_sec * 1_000_000_000.0).round() as i64;
        self.sim_time_utc += ChronoDuration::nanoseconds(nanos);
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.rate_sec_per_sec = rate;
        self.paused = false;
    }

    pub fn cycle_rate(&mut self, direction: f64) {
        const RATES: [f64; 6] = [-86_400.0, 1.0, 60.0, 3_600.0, 86_400.0, 604_800.0];
        let mut idx = RATES
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                ((*a - self.rate_sec_per_sec).abs())
                    .partial_cmp(&((*b - self.rate_sec_per_sec).abs()))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(1);
        if direction >= 0.0 {
            idx = (idx + 1) % RATES.len();
        } else {
            idx = (idx + RATES.len() - 1) % RATES.len();
        }
        self.set_rate(RATES[idx]);
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    pub fn jump_to(&mut self, dt_utc: DateTime<Utc>) {
        self.sim_time_utc = dt_utc;
    }

    pub fn step_seconds(&mut self, delta_sec: i64) {
        self.sim_time_utc += ChronoDuration::seconds(delta_sec);
    }

    pub fn jump_to_now(&mut self) {
        self.sim_time_utc = Utc::now();
        self.rate_sec_per_sec = 1.0;
        self.paused = false;
    }

    pub fn set_offset_days_from_now(&mut self, offset_days: f64) {
        let secs = (offset_days * 86_400.0).round() as i64;
        self.sim_time_utc = Utc::now() + ChronoDuration::seconds(secs);
    }
}

pub struct AppState {
    pub view_mode: ViewMode,
    pub previous_mode: ViewMode,
    pub focus: FocusTarget,
    pub show_orrery_labels: bool,
    pub use_fahrenheit: bool,
    pub use_mph: bool,
    pub scrubber: TimeScrubber,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        Self {
            view_mode: ViewMode::EarthLocal,
            previous_mode: ViewMode::EarthLocal,
            focus: FocusTarget::Earth,
            show_orrery_labels: true,
            use_fahrenheit: false,
            use_mph: false,
            scrubber: TimeScrubber::new(),
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        if self.view_mode != ViewMode::Cinema {
            self.previous_mode = self.view_mode;
        }
        self.view_mode = mode;
    }

    pub fn toggle_cinema(&mut self) {
        if self.view_mode == ViewMode::Cinema {
            self.view_mode = self.previous_mode;
        } else {
            self.previous_mode = self.view_mode;
            self.view_mode = ViewMode::Cinema;
        }
    }

    pub fn toggle_orrery_labels(&mut self) {
        self.show_orrery_labels = !self.show_orrery_labels;
    }

    pub fn toggle_temp_unit(&mut self) {
        self.use_fahrenheit = !self.use_fahrenheit;
    }

    pub fn toggle_wind_unit(&mut self) {
        self.use_mph = !self.use_mph;
    }
}