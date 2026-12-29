use crate::config::{Config, ScheduleMode, ThemeMode};
use crate::win32::query_reg_binary;
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const NIGHT_LIGHT_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const TIME_ZONE_ID_STANDARD: u32 = 1;
const TIME_ZONE_ID_DAYLIGHT: u32 = 2;

#[repr(C)]
struct TimeZoneInformation {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: SYSTEMTIME,
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: SYSTEMTIME,
    daylight_bias: i32,
}

unsafe extern "system" {
    fn GetTimeZoneInformation(lp_time_zone_information: *mut TimeZoneInformation) -> u32;
}

pub fn read_night_light_mode() -> Option<ThemeMode> {
    let data = query_reg_binary(NIGHT_LIGHT_KEY, "Data")?;
    if data.len() > 18 {
        match data[18] {
            0x15 => Some(ThemeMode::Dark),
            0x13 => Some(ThemeMode::Light),
            _ => None,
        }
    } else {
        None
    }
}

fn local_time_struct() -> SYSTEMTIME {
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe {
        GetLocalTime(&mut st);
    }
    st
}

fn is_leap_year(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn day_of_year(year: u16, month: u16, day: u16) -> u16 {
    let days_before_month: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let idx = month.saturating_sub(1).min(11) as usize;
    let leap_extra = if month > 2 && is_leap_year(year) { 1 } else { 0 };
    days_before_month[idx] + day.max(1) + leap_extra
}

fn system_utc_offset_hours(lon: f64) -> f64 {
    let mut tzi: TimeZoneInformation = unsafe { std::mem::zeroed() };
    let mode = unsafe { GetTimeZoneInformation(&mut tzi) };
    if mode == u32::MAX {
        return (lon / 15.0).round();
    }
    let extra = match mode {
        TIME_ZONE_ID_DAYLIGHT => tzi.daylight_bias,
        TIME_ZONE_ID_STANDARD => tzi.standard_bias,
        _ => 0,
    };
    let effective_bias_min = tzi.bias.saturating_add(extra);
    -(effective_bias_min as f64) / 60.0
}

pub fn solar_times_seconds(lat: f64, lon: f64) -> (u32, u32) {
    let st = local_time_struct();
    let doy = day_of_year(st.wYear, st.wMonth, st.wDay) as f64;
    let decl = (-23.44_f64).to_radians()
        * ((2.0 * std::f64::consts::PI / 365.0) * (doy + 10.0)).cos();
    let lat_r = lat.clamp(-89.9, 89.9).to_radians();
    let cos_ha = ((-0.833_f64).to_radians().sin() - lat_r.sin() * decl.sin())
        / (lat_r.cos() * decl.cos());
    let ha_hours = cos_ha.clamp(-1.0, 1.0).acos().to_degrees() / 15.0;

    let tz_offset_hours = system_utc_offset_hours(lon);
    let solar_noon = 12.0 + (tz_offset_hours * 15.0 - lon) / 15.0;
    let rise_h = (solar_noon - ha_hours).clamp(0.0, 23.98);
    let set_h = (solar_noon + ha_hours).clamp(0.0, 23.98);
    ((rise_h * 3600.0) as u32, (set_h * 3600.0) as u32)
}

pub fn active_schedule_seconds(cfg: &Config, cached_coords: Option<(f64, f64)>) -> (u32, u32) {
    match cfg.schedule_mode {
        ScheduleMode::Coordinates | ScheduleMode::LocationService => {
            let (lat, lon) = if cfg.schedule_mode == ScheduleMode::LocationService {
                cached_coords.unwrap_or((cfg.latitude, cfg.longitude))
            } else {
                (cfg.latitude, cfg.longitude)
            };
            let (rise, set) = solar_times_seconds(lat, lon);
            let light_s =
                (rise as i64 + cfg.sunrise_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            let dark_s =
                (set as i64 + cfg.sunset_offset_min as i64 * 60).rem_euclid(86_400) as u32;
            (light_s, dark_s)
        }
        _ => (
            (cfg.light_hour as u32) * 3600 + (cfg.light_minute as u32) * 60,
            (cfg.dark_hour as u32) * 3600 + (cfg.dark_minute as u32) * 60,
        ),
    }
}

pub fn now_seconds_of_day() -> u32 {
    let st = local_time_struct();
    (st.wHour as u32) * 3600 + (st.wMinute as u32) * 60 + (st.wSecond as u32)
}

pub fn scheduled_mode_fallback(
    cfg: &Config,
    cached_coords: Option<(f64, f64)>,
    als_mode: Option<ThemeMode>,
) -> ThemeMode {
    if cfg.schedule_mode == ScheduleMode::NightLight
        && let Some(m) = read_night_light_mode() {
            return m;
        }
    if cfg.schedule_mode == ScheduleMode::AmbientSensor
        && let Some(m) = als_mode {
            return m;
        }
    let now = now_seconds_of_day();
    let (light_s, dark_s) = active_schedule_seconds(cfg, cached_coords);
    if light_s <= dark_s {
        if now >= light_s && now < dark_s {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    } else if now >= dark_s && now < light_s {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

pub fn ms_until_next_transition(
    cfg: &Config,
    cached_coords: Option<(f64, f64)>,
    now_unix_secs: u64,
) -> u32 {
    let now = now_seconds_of_day();
    let (light_s, dark_s) = active_schedule_seconds(cfg, cached_coords);
    let day = 86_400u32;
    let d_light = if light_s > now {
        light_s - now
    } else {
        day - now + light_s
    };
    let d_dark = if dark_s > now {
        dark_s - now
    } else {
        day - now + dark_s
    };
    let mut secs = d_light.min(d_dark).max(1) as u64;
    if cfg.postponed_until_epoch > now_unix_secs {
        let postpone_rem = cfg.postponed_until_epoch.saturating_sub(now_unix_secs).max(1);
        secs = secs.min(postpone_rem);
    }
    (secs.min(86_400) as u32)
        .saturating_mul(1000)
        .saturating_add(500)
}
