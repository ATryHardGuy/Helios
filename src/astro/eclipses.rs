use chrono::{DateTime, Duration as ChronoDuration, Timelike, Utc};
use glam::DVec3;

use crate::astro::kepler::{BodyId, BodyState, compute_solar_system};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EclipseKind {
    None,
    SolarPartialOrAnnular,
    SolarTotal,
    LunarPenumbralOrPartial,
    LunarTotal,
}

#[derive(Debug, Clone, Copy)]
pub struct EclipseStatus {
    pub kind: EclipseKind,
    /// Angular separation in degrees between the shadow axis and target center.
    pub angular_separation_deg: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct UpcomingEclipse {
    pub time_utc: DateTime<Utc>,
    pub kind: EclipseKind,
    pub angular_separation_deg: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct LocalSolarInfo {
    pub elevation_deg: f64,
    pub phase_label: &'static str,
}

fn find_body<'a>(bodies: &'a [BodyState], id: BodyId) -> Option<&'a BodyState> {
    bodies.iter().find(|b| b.id == id)
}

/// Evaluates whether Moon or Earth is currently in alignment for a solar or lunar eclipse
/// using true AU positions and radii.
pub fn evaluate_earth_moon_eclipse(bodies: &[BodyState]) -> EclipseStatus {
    let (Some(sun), Some(earth), Some(moon)) = (
        find_body(bodies, BodyId::Sun),
        find_body(bodies, BodyId::Earth),
        find_body(bodies, BodyId::Moon),
    ) else {
        return EclipseStatus {
            kind: EclipseKind::None,
            angular_separation_deg: 180.0,
        };
    };

    let sun_to_earth = earth.scene_pos_au - sun.scene_pos_au;
    let sun_to_moon = moon.scene_pos_au - sun.scene_pos_au;
    let dist_se = sun_to_earth.length().max(1e-9);
    let dist_sm = sun_to_moon.length();

    if dist_sm < dist_se && dist_sm > 1e-9 {
        let dir_se = sun_to_earth / dist_se;
        let cos_ang = (sun_to_moon.dot(dir_se) / dist_sm).clamp(-1.0, 1.0);
        let sep_deg = cos_ang.acos().to_degrees();

        let moon_ang_radius_deg = (moon.true_radius_au / dist_sm).asin().to_degrees();
        let sun_ang_radius_deg = (sun.true_radius_au / dist_sm).asin().to_degrees();

        if sep_deg <= (moon_ang_radius_deg + sun_ang_radius_deg) * 1.15 {
            let kind = if sep_deg <= (moon_ang_radius_deg - sun_ang_radius_deg).abs() {
                EclipseKind::SolarTotal
            } else {
                EclipseKind::SolarPartialOrAnnular
            };
            return EclipseStatus {
                kind,
                angular_separation_deg: sep_deg,
            };
        }
    }

    let sun_to_moon_vec = moon.scene_pos_au - sun.scene_pos_au;
    let dist_sm_full = sun_to_moon_vec.length().max(1e-9);
    let dir_sm = sun_to_moon_vec / dist_sm_full;
    let earth_to_moon = moon.scene_pos_au - earth.scene_pos_au;
    let dist_em = earth_to_moon.length();

    if dist_sm_full > dist_se && dist_em > 1e-9 {
        let proj = (earth.scene_pos_au - sun.scene_pos_au).dot(dir_sm);
        if proj < dist_sm_full {
            let perp = (earth.scene_pos_au - sun.scene_pos_au) - dir_sm * proj;
            let sep_deg = (perp.length() / dist_sm_full).atan().to_degrees();
            let earth_ang_radius_deg = (earth.true_radius_au / dist_em).atan().to_degrees();
            let moon_ang_radius_deg = (moon.true_radius_au / dist_em).asin().to_degrees();

            if sep_deg <= earth_ang_radius_deg + moon_ang_radius_deg * 1.5 {
                let kind = if sep_deg <= (earth_ang_radius_deg - moon_ang_radius_deg).max(0.0) {
                    EclipseKind::LunarTotal
                } else {
                    EclipseKind::LunarPenumbralOrPartial
                };
                return EclipseStatus {
                    kind,
                    angular_separation_deg: sep_deg,
                };
            }
        }
    }

    let d1 = (earth.scene_pos_au - sun.scene_pos_au).normalize_or_zero();
    let d2 = (moon.scene_pos_au - sun.scene_pos_au).normalize_or_zero();
    let sep_deg = d1.dot(d2).clamp(-1.0, 1.0).acos().to_degrees();

    EclipseStatus {
        kind: EclipseKind::None,
        angular_separation_deg: sep_deg,
    }
}

/// Scans forward in time from `start_utc` to find the next solar or lunar eclipse alignment.
pub fn find_next_eclipse(
    start_utc: DateTime<Utc>,
    max_days: i64,
    step_minutes: i64,
) -> Option<UpcomingEclipse> {
    let step = step_minutes.max(5);
    let total_steps = ((max_days.max(1) * 24 * 60) / step).max(1);
    let mut best: Option<UpcomingEclipse> = None;

    for i in 1..=total_steps {
        let candidate_t = start_utc + ChronoDuration::minutes(i * step);
        let bodies = compute_solar_system(candidate_t);
        let status = evaluate_earth_moon_eclipse(&bodies);
        if status.kind != EclipseKind::None {
            let entry = UpcomingEclipse {
                time_utc: candidate_t,
                kind: status.kind,
                angular_separation_deg: status.angular_separation_deg,
            };
            match &mut best {
                None => best = Some(entry),
                Some(prev) => {
                    let same_window = (candidate_t - prev.time_utc).num_hours().abs() <= 12
                        && prev.kind == entry.kind;
                    if same_window {
                        if entry.angular_separation_deg < prev.angular_separation_deg {
                            *prev = entry;
                        }
                    } else {
                        return Some(*prev);
                    }
                }
            }
        }
    }
    best
}

/// Approximates local solar elevation angle and twilight/daylight phase for `(lat_deg, lon_deg)`.
pub fn local_solar_elevation_and_phase(
    sim_time_utc: DateTime<Utc>,
    lat_deg: f64,
    lon_deg: f64,
    sun_pos_au: DVec3,
    earth_pos_au: DVec3,
) -> LocalSolarInfo {
    let to_sun_dir = (sun_pos_au - earth_pos_au).normalize_or_zero();
    let sec_of_day = (sim_time_utc.num_seconds_from_midnight() as f64)
        + (sim_time_utc.nanosecond() as f64) * 1e-9;
    let earth_rot = (sec_of_day / 86_400.0) * std::f64::consts::TAU;

    let lat = lat_deg.to_radians();
    let lon = lon_deg.to_radians();
    let local_n = DVec3::new(
        lat.cos() * lon.cos(),
        lat.sin(),
        lat.cos() * lon.sin(),
    )
    .normalize_or_zero();

    let cos_r = earth_rot.cos();
    let sin_r = earth_rot.sin();
    let world_up = DVec3::new(
        cos_r * local_n.x + sin_r * local_n.z,
        local_n.y,
        -sin_r * local_n.x + cos_r * local_n.z,
    )
    .normalize_or_zero();

    let elev_deg = world_up.dot(to_sun_dir).clamp(-1.0, 1.0).asin().to_degrees();
    let phase_label = if elev_deg > 6.0 {
        "Daylight"
    } else if elev_deg > 0.0 {
        "Golden / Low Sun"
    } else if elev_deg > -6.0 {
        "Civil Twilight"
    } else if elev_deg > -12.0 {
        "Nautical Twilight"
    } else if elev_deg > -18.0 {
        "Astronomical Twilight"
    } else {
        "Night"
    };

    LocalSolarInfo {
        elevation_deg: elev_deg,
        phase_label,
    }
}

pub fn orrery_scene_position(body: &BodyState, orbit_compression: f64) -> DVec3 {
    if body.id == BodyId::Sun {
        return DVec3::ZERO;
    }
    if body.id == BodyId::Moon {
        return body.scene_pos_au * orbit_compression;
    }
    let r_au = body.scene_pos_au.length();
    if r_au < 1e-9 {
        return DVec3::ZERO;
    }
    let dir = body.scene_pos_au / r_au;
    let compressed_r = r_au.powf(0.68) * orbit_compression;
    dir * compressed_r
}