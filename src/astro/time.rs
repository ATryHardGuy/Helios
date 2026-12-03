use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;

/// Converts a UTC timestamp to Julian Date (JD).
pub fn julian_date(dt: DateTime<Utc>) -> f64 {
    let mut year = dt.year() as i64;
    let mut month = dt.month() as i64;

    let day_fraction = (dt.hour() as f64) / 24.0
        + (dt.minute() as f64) / 1440.0
        + (dt.second() as f64) / 86_400.0
        + (dt.nanosecond() as f64) / 86_400_000_000_000.0;

    let day = dt.day() as f64 + day_fraction;

    if month <= 2 {
        year -= 1;
        month += 12;
    }

    let a = year / 100;
    let b = 2 - a + (a / 4);

    let jd_int = ((365.25 * (year + 4716) as f64).floor() as i64)
        + ((30.6001 * (month + 1) as f64).floor() as i64)
        + b
        - 1524;

    (jd_int as f64) + day - 0.5
}

/// Julian centuries elapsed since J2000.0 (2000-01-01 12:00:00 TT/UTC).
pub fn centuries_since_j2000(jd: f64) -> f64 {
    (jd - 2_451_545.0) / 36_525.0
}

/// Converts a Julian Date back to a `DateTime<Utc>`.
#[allow(dead_code)]
pub fn datetime_from_julian_date(jd: f64) -> DateTime<Utc> {
    let jd_shifted = jd + 0.5;
    let z = jd_shifted.floor() as i64;
    let f = jd_shifted - (z as f64);

    let alpha = if z < 2_299_161 {
        z
    } else {
        let aa = (((z as f64) - 186_7216.25) / 36_524.25).floor() as i64;
        z + 1 + aa - (aa / 4)
    };

    let b = alpha + 1524;
    let c = (((b as f64) - 122.1) / 365.25).floor() as i64;
    let d = ((365.25 * (c as f64)).floor()) as i64;
    let e = ((((b - d) as f64) / 30.6001).floor()) as i64;

    let day_float = ((b - d) as f64) - ((30.6001 * (e as f64)).floor()) + f;
    let day = day_float.floor().clamp(1.0, 31.0) as u32;
    let rem_days = (day_float - (day as f64)).max(0.0);

    let month = if e < 14 { e - 1 } else { e - 13 }.clamp(1, 12) as u32;
    let year = if month > 2 { c - 4716 } else { c - 4715 } as i32;

    let total_sec = (rem_days * 86_400.0).floor() as u32;
    let hour = (total_sec / 3600).min(23);
    let minute = ((total_sec % 3600) / 60).min(59);
    let second = (total_sec % 60).min(59);
    let rem_sec = rem_days * 86_400.0 - (total_sec as f64);
    let nanosecond = (rem_sec.clamp(0.0, 0.999_999_999) * 1_000_000_000.0) as u32;

    let date = NaiveDate::from_ymd_opt(year, month, day).unwrap_or(NaiveDate::MIN);
    let time = NaiveTime::from_hms_nano_opt(hour, minute, second, nanosecond)
        .unwrap_or(NaiveTime::MIN);
    let ndt = NaiveDateTime::new(date, time);
    DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc)
}

/// Formats a UTC timestamp in an IANA timezone using `chrono-tz`.
pub fn format_local_time(dt_utc: DateTime<Utc>, tz_name: &str) -> String {
    match tz_name.parse::<Tz>() {
        Ok(tz) => {
            let local = dt_utc.with_timezone(&tz);
            local.format("%Y-%m-%d %H:%M:%S %Z").to_string()
        }
        Err(_) => format!("{} UTC", dt_utc.format("%Y-%m-%d %H:%M:%S")),
    }
}