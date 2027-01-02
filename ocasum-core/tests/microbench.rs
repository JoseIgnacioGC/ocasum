use ocasum_core::config::{
    Config, CustomScript, DaemonStatus, DisplayStep, HotkeyBinding, ThemeMode,
    default_display_steps, kelvin_to_preview_rgb, resolve_display_target, resolve_hdr_targets,
};
use std::hint::black_box;
use std::mem::{align_of, size_of};
use std::time::Instant;

#[test]
#[ignore]
fn run_microbench() {
    let mut cfg = Config::default();
    cfg.switch_display = true;
    cfg.display_advanced_enabled = true;
    cfg.display_smooth_transition = true;
    cfg.display_steps = default_display_steps();

    println!("SIZE Config={} align={}", size_of::<Config>(), align_of::<Config>());
    println!("SIZE DaemonStatus={} align={}", size_of::<DaemonStatus>(), align_of::<DaemonStatus>());
    println!("SIZE DisplayStep={} align={}", size_of::<DisplayStep>(), align_of::<DisplayStep>());
    println!("SIZE CustomScript={} align={}", size_of::<CustomScript>(), align_of::<CustomScript>());
    println!("SIZE HotkeyBinding={} align={}", size_of::<HotkeyBinding>(), align_of::<HotkeyBinding>());
    println!("SIZE StdMutexU64={}", size_of::<std::sync::Mutex<u64>>());
    println!("SIZE ParkingLotMutexU64={}", size_of::<parking_lot::Mutex<u64>>());

    let t0 = Instant::now();
    let mut acc = 0u64;
    for i in 0..100_000u32 {
        let (on, k, _, b, _) = resolve_display_target(black_box(&cfg), ThemeMode::Dark, black_box((i * 17) % 86_400));
        let hdr = resolve_hdr_targets(black_box(&cfg), ThemeMode::Dark, black_box((i * 17) % 86_400));
        acc = acc.wrapping_add(u64::from(on) + u64::from(k) + u64::from(b) + hdr.len() as u64);
    }
    let dt_resolve = t0.elapsed();
    println!("BENCH resolve_display_100k_us={} acc={acc}", dt_resolve.as_micros());

    let t1 = Instant::now();
    let mut rgb_acc = 0u64;
    for i in 0..1_000_000u32 {
        let k = 1200 + ((i * 53) % 5301) as u16;
        rgb_acc = rgb_acc.wrapping_add(u64::from(kelvin_to_preview_rgb(black_box(k))));
    }
    let dt_kelvin = t1.elapsed();
    println!("BENCH kelvin_rgb_1m_us={} acc={rgb_acc}", dt_kelvin.as_micros());

    let t2 = Instant::now();
    let mut map: std::collections::HashMap<String, u32> = std::collections::HashMap::with_capacity(64);
    for r in 0..1_000u32 {
        map.clear();
        for i in 0..100u32 {
            map.insert(format!("key_{i}"), i + r);
        }
        for i in 0..100u32 {
            acc = acc.wrapping_add(u64::from(*map.get(&format!("key_{i}")).unwrap_or(&0)));
        }
    }
    let dt_map_std = t2.elapsed();
    println!("BENCH std_hashmap_100k_us={} acc={acc}", dt_map_std.as_micros());

    use foldhash::HashMapExt as _;
    let t2b = Instant::now();
    let mut fmap: foldhash::HashMap<String, u32> = foldhash::HashMap::with_capacity(64);
    for r in 0..1_000u32 {
        fmap.clear();
        for i in 0..100u32 {
            fmap.insert(format!("key_{i}"), i + r);
        }
        for i in 0..100u32 {
            acc = acc.wrapping_add(u64::from(*fmap.get(&format!("key_{i}")).unwrap_or(&0)));
        }
    }
    let dt_map_fold = t2b.elapsed();
    println!("BENCH foldhash_map_100k_us={} acc={acc}", dt_map_fold.as_micros());

    let st = DaemonStatus::default();
    let t3 = Instant::now();
    let mut ser_bytes = 0usize;
    for _ in 0..10_000 {
        let s = toml::to_string(black_box(&st)).unwrap_or_default();
        ser_bytes = s.len();
        let back: DaemonStatus = toml::from_str(&s).unwrap_or_default();
        acc = acc.wrapping_add(back.last_switch_epoch);
    }
    let dt_ser_toml = t3.elapsed();
    println!("BENCH status_toml_10k_us={} payload_bytes={ser_bytes} acc={acc}", dt_ser_toml.as_micros());

    let t3b = Instant::now();
    let mut pc_bytes = 0usize;
    let mut pc_buf = [0u8; 4032];
    for _ in 0..10_000 {
        let enc = postcard::to_slice(black_box(&st), &mut pc_buf).unwrap_or(&mut []);
        pc_bytes = enc.len();
        let back: DaemonStatus = postcard::from_bytes(enc).unwrap_or_default();
        acc = acc.wrapping_add(back.last_switch_epoch);
    }
    let dt_ser_pc = t3b.elapsed();
    println!("BENCH status_postcard_10k_us={} payload_bytes={pc_bytes} acc={acc}", dt_ser_pc.as_micros());

    let mut st2 = DaemonStatus::default();
    st2.current_brightness = Some(72);
    st2.current_night_light_on = Some(true);
    st2.current_night_light_kelvin = Some(3400);
    assert!(ocasum_core::shm_status::publish_status_shm(&st2));
    let t4 = Instant::now();
    for _ in 0..10_000 {
        if let Some((seq, back)) = ocasum_core::shm_status::read_status_shm() {
            acc = acc.wrapping_add(seq + u64::from(back.current_brightness.unwrap_or(0)));
        }
    }
    let dt_shm = t4.elapsed();
    println!("BENCH status_shm_10k_us={} acc={acc}", dt_shm.as_micros());
}
