use crate::conditions;
use crate::wallpaper::ComApartmentGuard;
use ocasum_core::config::{Config, ScheduleMode, ThemeMode};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Devices::Sensors::LightSensor;
use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

const GEO_REFRESH_INTERVAL_SECS: u64 = 1800;

static CACHED_GEO_COORDS: Mutex<Option<(f64, f64)>> = Mutex::new(None);
static LAST_GEO_FETCH_EPOCH: AtomicU64 = AtomicU64::new(0);
static GEO_FETCH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct ComMtaGuard {
    should_uninit: bool,
}

impl ComMtaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

pub fn refresh_geolocation_if_needed(cfg: &Config) {
    if !cfg.schedule_enabled || cfg.schedule_mode != ScheduleMode::LocationService {
        return;
    }
    let now = conditions::now_unix_secs();
    let last = LAST_GEO_FETCH_EPOCH.load(Ordering::Relaxed);
    if last > 0 && now.saturating_sub(last) < GEO_REFRESH_INTERVAL_SECS {
        return;
    }
    if GEO_FETCH_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    thread::spawn(move || {
        struct FlightGuard;
        impl Drop for FlightGuard {
            fn drop(&mut self) {
                GEO_FETCH_IN_FLIGHT.store(false, Ordering::SeqCst);
            }
        }
        let _flight = FlightGuard;
        let _com = ComMtaGuard::enter();
        let fetched = (|| -> Option<(f64, f64)> {
            let access = Geolocator::RequestAccessAsync().ok()?.join().ok()?;
            if access != GeolocationAccessStatus::Allowed {
                tracing::info!("geolocation permission denied; using fallback coordinates");
                return None;
            }
            let geolocator = Geolocator::new().ok()?;
            let max_age = windows::Foundation::TimeSpan {
                duration: 10 * 60 * 10_000_000,
            };
            let timeout = windows::Foundation::TimeSpan {
                duration: 15 * 10_000_000,
            };
            let pos = geolocator
                .GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout)
                .ok()?
                .join()
                .ok()?;
            let coord = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
            Some((coord.Latitude, coord.Longitude))
        })();
        LAST_GEO_FETCH_EPOCH.store(conditions::now_unix_secs(), Ordering::Relaxed);
        if let Some((lat, lon)) = fetched {
            let mut guard = match CACHED_GEO_COORDS.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            *guard = Some((lat, lon));
            tracing::info!(lat, lon, "geolocation updated");
        }
    });
}

pub fn cached_geo_coords() -> Option<(f64, f64)> {
    let guard = match CACHED_GEO_COORDS.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    *guard
}

pub fn has_ambient_light_sensor() -> bool {
    let _com = ComApartmentGuard::enter();
    LightSensor::GetDefault().is_ok()
}

pub fn read_als_lux() -> Option<f32> {
    #[cfg(feature = "dev-control")]
    if let Some(lux) = conditions::simulated_als_lux() {
        return Some(lux);
    }
    let _com = ComApartmentGuard::enter();
    let sensor = LightSensor::GetDefault().ok()?;
    let reading = sensor.GetCurrentReading().ok()?;
    reading.IlluminanceInLux().ok()
}

pub fn read_als_mode(cfg: &Config) -> Option<ThemeMode> {
    let lux = read_als_lux()?;
    if lux < cfg.als_lux_threshold as f32 {
        Some(ThemeMode::Dark)
    } else {
        Some(ThemeMode::Light)
    }
}
