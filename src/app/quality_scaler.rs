use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityPreset {
    Eco,
    Low,
    Medium,
    High,
    Auto,
}

#[derive(Debug, Clone, Copy)]
pub struct QualitySettings {
    pub preset: QualityPreset,
    pub render_scale: f32,
    pub atmosphere_steps: u32,
}

impl Default for QualitySettings {
    fn default() -> Self {
        Self::from_preset(QualityPreset::Auto)
    }
}

impl QualitySettings {
    pub fn from_preset(preset: QualityPreset) -> Self {
        match preset {
            QualityPreset::Eco => Self {
                preset,
                render_scale: 0.50,
                atmosphere_steps: 4,
            },
            QualityPreset::Low => Self {
                preset,
                render_scale: 0.67,
                atmosphere_steps: 8,
            },
            QualityPreset::Medium => Self {
                preset,
                render_scale: 0.85,
                atmosphere_steps: 12,
            },
            QualityPreset::High | QualityPreset::Auto => Self {
                preset,
                render_scale: 1.00,
                atmosphere_steps: 20,
            },
        }
    }

    fn from_tier(preset: QualityPreset, tier: u8) -> Self {
        let base = match tier {
            0 => Self::from_preset(QualityPreset::Eco),
            1 => Self::from_preset(QualityPreset::Low),
            2 => Self::from_preset(QualityPreset::Medium),
            _ => Self::from_preset(QualityPreset::High),
        };
        Self { preset, ..base }
    }
}

pub struct QualityScaler {
    pub settings: QualitySettings,
    ema_frame_ms: f32,
    auto_tier: u8, // 0 = Eco, 1 = Low, 2 = Medium, 3 = High
    cooldown_frames: u32,
}

impl QualityScaler {
    pub fn new(initial_preset: QualityPreset) -> Self {
        let initial_tier = match initial_preset {
            QualityPreset::Eco => 0,
            QualityPreset::Low => 1,
            QualityPreset::Medium => 2,
            QualityPreset::High | QualityPreset::Auto => 3,
        };
        Self {
            settings: QualitySettings::from_preset(initial_preset),
            ema_frame_ms: 16.6,
            auto_tier: initial_tier,
            cooldown_frames: 0,
        }
    }

    pub fn set_preset(&mut self, preset: QualityPreset) {
        self.cooldown_frames = 60;
        match preset {
            QualityPreset::Auto => {
                self.settings = QualitySettings::from_tier(QualityPreset::Auto, self.auto_tier);
            }
            other => {
                self.settings = QualitySettings::from_preset(other);
            }
        }
    }

    pub fn update(&mut self, frame_time: Duration) {
        let dt_ms = (frame_time.as_secs_f32() * 1000.0).clamp(1.0, 250.0);
        // Exponential moving average to smooth out single-frame spikes
        let alpha = 0.08;
        self.ema_frame_ms = alpha * dt_ms + (1.0 - alpha) * self.ema_frame_ms;

        if self.settings.preset != QualityPreset::Auto {
            return;
        }

        if self.cooldown_frames > 0 {
            self.cooldown_frames -= 1;
            return;
        }

        // Target ~60 FPS (16.67 ms budget) with wider hysteresis to avoid frequent texture reallocations
        if self.ema_frame_ms > 23.0 && self.auto_tier > 0 {
            self.auto_tier -= 1;
            self.settings = QualitySettings::from_tier(QualityPreset::Auto, self.auto_tier);
            self.cooldown_frames = 120;
        } else if self.ema_frame_ms < 11.5 && self.auto_tier < 3 {
            self.auto_tier += 1;
            self.settings = QualitySettings::from_tier(QualityPreset::Auto, self.auto_tier);
            self.cooldown_frames = 180;
        }
    }

    pub fn ema_frame_ms(&self) -> f32 {
        self.ema_frame_ms
    }
}