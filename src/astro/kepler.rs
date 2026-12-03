use std::f64::consts::{PI, TAU};

use chrono::{DateTime, Utc};
use glam::DVec3;

use crate::astro::time::{centuries_since_j2000, julian_date};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyId {
    Sun,
    Mercury,
    Venus,
    Earth,
    Moon,
    Mars,
    Jupiter,
    Saturn,
    Uranus,
    Neptune,
}

#[derive(Debug, Clone)]
pub struct BodyState {
    pub id: BodyId,
    pub name: &'static str,
    /// Heliocentric ecliptic position in Astronomical Units (AU), with +Y mapped to ecliptic north
    /// for 3D scene coordinates (`x_scene = x_ecl`, `y_scene = z_ecl`, `z_scene = -y_ecl`).
    pub scene_pos_au: DVec3,
    /// True equatorial radius in AU (for astronomical math) and compressed orrery radius in scene units.
    pub true_radius_au: f64,
    pub orrery_radius: f32,
    pub axial_tilt_rad: f32,
    pub rotation_rad: f32,
    pub has_atmosphere: bool,
    pub has_rings: bool,
    pub semi_major_axis_au: Option<f64>,
    pub inclination_deg: Option<f64>,
    pub orbital_period_days: Option<f64>,
    pub orbital_speed_km_s: Option<f64>,
}

struct OrbitalElements {
    a_au: f64,
    a_rate: f64,
    e: f64,
    e_rate: f64,
    i_deg: f64,
    i_rate: f64,
    l_deg: f64,
    l_rate_deg_per_cy: f64,
    lp_deg: f64,
    lp_rate_deg_per_cy: f64,
    omega_deg: f64,
    omega_rate_deg_per_cy: f64,
    true_radius_au: f64,
    orrery_radius: f32,
    axial_tilt_deg: f32,
    rotation_period_hours: f64,
    has_atmosphere: bool,
    has_rings: bool,
}

fn elements_for(id: BodyId) -> Option<OrbitalElements> {
    match id {
        BodyId::Sun => None,
        BodyId::Mercury => Some(OrbitalElements {
            a_au: 0.38709927,
            a_rate: 0.00000037,
            e: 0.20563593,
            e_rate: 0.00001906,
            i_deg: 7.00497902,
            i_rate: -0.00594749,
            l_deg: 252.25032350,
            l_rate_deg_per_cy: 149_472.67411175,
            lp_deg: 77.45779628,
            lp_rate_deg_per_cy: 0.16047689,
            omega_deg: 48.33076593,
            omega_rate_deg_per_cy: -0.12534081,
            true_radius_au: 0.00001631,
            orrery_radius: 0.26,
            axial_tilt_deg: 0.03,
            rotation_period_hours: 1407.6,
            has_atmosphere: false,
            has_rings: false,
        }),
        BodyId::Venus => Some(OrbitalElements {
            a_au: 0.72333566,
            a_rate: 0.00000390,
            e: 0.00677672,
            e_rate: -0.00004107,
            i_deg: 3.39467605,
            i_rate: -0.00078890,
            l_deg: 181.97909950,
            l_rate_deg_per_cy: 58_517.81538729,
            lp_deg: 131.60246718,
            lp_rate_deg_per_cy: 0.00268329,
            omega_deg: 76.67984255,
            omega_rate_deg_per_cy: -0.27769418,
            true_radius_au: 0.00004045,
            orrery_radius: 0.46,
            axial_tilt_deg: 177.36,
            rotation_period_hours: -5832.5,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Earth => Some(OrbitalElements {
            a_au: 1.00000261,
            a_rate: 0.00000562,
            e: 0.01671123,
            e_rate: -0.00004392,
            i_deg: -0.00001531,
            i_rate: -0.01294668,
            l_deg: 100.46457166,
            l_rate_deg_per_cy: 35_999.37244981,
            lp_deg: 102.93768193,
            lp_rate_deg_per_cy: 0.32327364,
            omega_deg: 0.0,
            omega_rate_deg_per_cy: 0.0,
            true_radius_au: 0.00004263,
            orrery_radius: 0.50,
            axial_tilt_deg: 23.44,
            rotation_period_hours: 23.9345,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Mars => Some(OrbitalElements {
            a_au: 1.52371034,
            a_rate: 0.00001847,
            e: 0.09339410,
            e_rate: 0.00007882,
            i_deg: 1.84969142,
            i_rate: -0.00813131,
            l_deg: -4.55343205,
            l_rate_deg_per_cy: 19_140.30268499,
            lp_deg: -23.94362959,
            lp_rate_deg_per_cy: 0.44441088,
            omega_deg: 49.55953891,
            omega_rate_deg_per_cy: -0.29257343,
            true_radius_au: 0.00002266,
            orrery_radius: 0.34,
            axial_tilt_deg: 25.19,
            rotation_period_hours: 24.6229,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Jupiter => Some(OrbitalElements {
            a_au: 5.20288700,
            a_rate: -0.00011607,
            e: 0.04838624,
            e_rate: -0.00013253,
            i_deg: 1.30439695,
            i_rate: -0.00183714,
            l_deg: 34.39644051,
            l_rate_deg_per_cy: 3_034.74612775,
            lp_deg: 14.72847983,
            lp_rate_deg_per_cy: 0.21252668,
            omega_deg: 100.47390909,
            omega_rate_deg_per_cy: 0.20469106,
            true_radius_au: 0.00047789,
            orrery_radius: 1.35,
            axial_tilt_deg: 3.13,
            rotation_period_hours: 9.925,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Saturn => Some(OrbitalElements {
            a_au: 9.53667594,
            a_rate: -0.00125060,
            e: 0.05386179,
            e_rate: -0.00050991,
            i_deg: 2.48599187,
            i_rate: 0.00193609,
            l_deg: 49.95424423,
            l_rate_deg_per_cy: 1_222.49362201,
            lp_deg: 92.59887831,
            lp_rate_deg_per_cy: -0.41897216,
            omega_deg: 113.66242448,
            omega_rate_deg_per_cy: -0.28867794,
            true_radius_au: 0.00040208,
            orrery_radius: 1.15,
            axial_tilt_deg: 26.73,
            rotation_period_hours: 10.656,
            has_atmosphere: true,
            has_rings: true,
        }),
        BodyId::Uranus => Some(OrbitalElements {
            a_au: 19.18916464,
            a_rate: -0.00196176,
            e: 0.04725744,
            e_rate: -0.00004397,
            i_deg: 0.77263783,
            i_rate: -0.00242939,
            l_deg: 313.23810451,
            l_rate_deg_per_cy: 428.48202785,
            lp_deg: 170.95427630,
            lp_rate_deg_per_cy: 0.40805281,
            omega_deg: 74.01692503,
            omega_rate_deg_per_cy: 0.04240589,
            true_radius_au: 0.00017085,
            orrery_radius: 0.88,
            axial_tilt_deg: 97.77,
            rotation_period_hours: -17.24,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Neptune => Some(OrbitalElements {
            a_au: 30.06992276,
            a_rate: 0.00026291,
            e: 0.00859048,
            e_rate: 0.00005105,
            i_deg: 1.77005527,
            i_rate: 0.00035372,
            l_deg: -55.12002969,
            l_rate_deg_per_cy: 218.45945325,
            lp_deg: 44.96476227,
            lp_rate_deg_per_cy: -0.32241464,
            omega_deg: 131.78422574,
            omega_rate_deg_per_cy: -0.00508664,
            true_radius_au: 0.00016564,
            orrery_radius: 0.84,
            axial_tilt_deg: 28.32,
            rotation_period_hours: 16.11,
            has_atmosphere: true,
            has_rings: false,
        }),
        BodyId::Moon => None,
    }
}

/// Solves Kepler's equation `M = E - e * sin(E)` for eccentric anomaly `E` (radians).
pub fn solve_kepler_eccentric_anomaly(mean_anomaly_rad: f64, eccentricity: f64) -> f64 {
    let m = mean_anomaly_rad.rem_euclid(TAU);
    let mut e = if eccentricity > 0.8 { PI } else { m + eccentricity * m.sin() };
    for _ in 0..12 {
        let f = e - eccentricity * e.sin() - m;
        let f_prime = 1.0 - eccentricity * e.cos();
        let delta = f / f_prime.max(1e-9);
        e -= delta;
        if delta.abs() < 1e-12 {
            break;
        }
    }
    e
}

/// Maps heliocentric ecliptic coordinates `(x_ecl, y_ecl, z_ecl)` in AU into Y-up scene space.
pub fn ecliptic_to_scene(ecliptic_au: DVec3) -> DVec3 {
    DVec3::new(ecliptic_au.x, ecliptic_au.z, -ecliptic_au.y)
}

fn heliocentric_ecliptic_au(el: &OrbitalElements, t_cy: f64) -> DVec3 {
    let a = el.a_au + el.a_rate * t_cy;
    let e = (el.e + el.e_rate * t_cy).clamp(0.0, 0.99);
    let inc = (el.i_deg + el.i_rate * t_cy).to_radians();
    let l_mean = (el.l_deg + el.l_rate_deg_per_cy * t_cy).to_radians();
    let lp = (el.lp_deg + el.lp_rate_deg_per_cy * t_cy).to_radians();
    let omega = (el.omega_deg + el.omega_rate_deg_per_cy * t_cy).to_radians();
    let arg_peri = lp - omega;

    let m = (l_mean - lp).rem_euclid(TAU);
    let ecc_anom = solve_kepler_eccentric_anomaly(m, e);

    let cos_e = ecc_anom.cos();
    let sin_e = ecc_anom.sin();
    let sqrt_one_minus_e2 = (1.0 - e * e).sqrt();

    let x_orb = a * (cos_e - e);
    let y_orb = a * sqrt_one_minus_e2 * sin_e;

    let cos_w = arg_peri.cos();
    let sin_w = arg_peri.sin();
    let cos_o = omega.cos();
    let sin_o = omega.sin();
    let cos_i = inc.cos();
    let sin_i = inc.sin();

    let x_ecl = (cos_o * cos_w - sin_o * sin_w * cos_i) * x_orb
        + (-cos_o * sin_w - sin_o * cos_w * cos_i) * y_orb;
    let y_ecl = (sin_o * cos_w + cos_o * sin_w * cos_i) * x_orb
        + (-sin_o * sin_w + cos_o * cos_w * cos_i) * y_orb;
    let z_ecl = (sin_w * sin_i) * x_orb + (cos_w * sin_i) * y_orb;

    DVec3::new(x_ecl, y_ecl, z_ecl)
}

fn compute_moon_scene_au(earth_ecl_au: DVec3, jd: f64) -> DVec3 {
    let d = jd - 2_451_545.0;
    let l_prime = (218.316 + 13.176396 * d).to_radians().rem_euclid(TAU);
    let m_prime = (134.963 + 13.064993 * d).to_radians().rem_euclid(TAU);
    let f = (93.272 + 13.229350 * d).to_radians().rem_euclid(TAU);
    let inc = 5.145_f64.to_radians();

    let lon = l_prime + (6.289_f64.to_radians()) * m_prime.sin();
    let lat = inc * f.sin();
    let dist_au = 0.002569 * (1.0 - 0.0549 * m_prime.cos());

    let cos_lat = lat.cos();
    let moon_geo_ecl = DVec3::new(
        dist_au * cos_lat * lon.cos(),
        dist_au * cos_lat * lon.sin(),
        dist_au * lat.sin(),
    );

    ecliptic_to_scene(earth_ecl_au + moon_geo_ecl)
}

/// Computes states for Sun, 8 planets, and the Moon at `dt_utc`.
pub fn compute_solar_system(dt_utc: DateTime<Utc>) -> Vec<BodyState> {
    let jd = julian_date(dt_utc);
    let t_cy = centuries_since_j2000(jd);
    let hours_since_j2000 = (jd - 2_451_545.0) * 24.0;

    // Solar gravitational parameter GM_sun in AU^3 / day^2 (approx 0.000295912208)
    let mu_sun_au3_day2 = 0.0002959122082855911_f64;
    let au_km = 149_597_870.7_f64;
    let sec_per_day = 86_400.0_f64;

    let mut earth_ecl = DVec3::ZERO;
    let mut states = Vec::with_capacity(10);

    states.push(BodyState {
        id: BodyId::Sun,
        name: "Sun",
        scene_pos_au: DVec3::ZERO,
        true_radius_au: 0.00465047,
        orrery_radius: 1.55,
        axial_tilt_rad: 7.25_f32.to_radians(),
        rotation_rad: ((hours_since_j2000 / 609.12) * TAU) as f32,
        has_atmosphere: false,
        has_rings: false,
        semi_major_axis_au: None,
        inclination_deg: None,
        orbital_period_days: None,
        orbital_speed_km_s: None,
    });

    let planet_order = [
        BodyId::Mercury,
        BodyId::Venus,
        BodyId::Earth,
        BodyId::Mars,
        BodyId::Jupiter,
        BodyId::Saturn,
        BodyId::Uranus,
        BodyId::Neptune,
    ];

    for id in planet_order {
        if let Some(el) = elements_for(id) {
            let a = el.a_au + el.a_rate * t_cy;
            let inc = el.i_deg + el.i_rate * t_cy;
            let ecl = heliocentric_ecliptic_au(&el, t_cy);
            let r_au = ecl.length().max(1e-6);

            if id == BodyId::Earth {
                earth_ecl = ecl;
            }
            let rot_rad =
                ((hours_since_j2000 / el.rotation_period_hours) * TAU).rem_euclid(TAU) as f32;
            let name = match id {
                BodyId::Mercury => "Mercury",
                BodyId::Venus => "Venus",
                BodyId::Earth => "Earth",
                BodyId::Mars => "Mars",
                BodyId::Jupiter => "Jupiter",
                BodyId::Saturn => "Saturn",
                BodyId::Uranus => "Uranus",
                BodyId::Neptune => "Neptune",
                _ => "Body",
            };

            // Vis-viva speed v = sqrt(GM * (2/r - 1/a)) in AU/day -> km/s
            let v_au_day = (mu_sun_au3_day2 * (2.0 / r_au - 1.0 / a.max(1e-6))).max(0.0).sqrt();
            let v_km_s = v_au_day * au_km / sec_per_day;
            let period_days = TAU * (a.powi(3) / mu_sun_au3_day2).sqrt();

            states.push(BodyState {
                id,
                name,
                scene_pos_au: ecliptic_to_scene(ecl),
                true_radius_au: el.true_radius_au,
                orrery_radius: el.orrery_radius,
                axial_tilt_rad: el.axial_tilt_deg.to_radians(),
                rotation_rad: rot_rad,
                has_atmosphere: el.has_atmosphere,
                has_rings: el.has_rings,
                semi_major_axis_au: Some(a),
                inclination_deg: Some(inc),
                orbital_period_days: Some(period_days),
                orbital_speed_km_s: Some(v_km_s),
            });
        }
    }

    let moon_pos = compute_moon_scene_au(earth_ecl, jd);
    states.push(BodyState {
        id: BodyId::Moon,
        name: "Moon",
        scene_pos_au: moon_pos,
        true_radius_au: 0.00001162,
        orrery_radius: 0.16,
        axial_tilt_rad: 6.68_f32.to_radians(),
        rotation_rad: ((hours_since_j2000 / 655.728) * TAU) as f32,
        has_atmosphere: false,
        has_rings: false,
        semi_major_axis_au: Some(0.002569),
        inclination_deg: Some(5.145),
        orbital_period_days: Some(27.32166),
        orbital_speed_km_s: Some(1.022),
    });

    states
}