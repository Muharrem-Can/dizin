//! Güç durumu (spec §13 kısıt kuralları): pilde AI aşamaları duraklar, çıkarma paralelliği düşer.
//! Ağır bağımlılık yok: macOS `pmset -g batt`, Linux `/sys/class/power_supply`, diğer platformlar "prizde" varsayılır.

use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Ac,
    Battery,
    Unknown,
}

fn probe() -> PowerSource {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("pmset").args(["-g", "batt"]).output() {
            let s = String::from_utf8_lossy(&out.stdout);
            if s.contains("'Battery Power'") {
                return PowerSource::Battery;
            }
            if s.contains("'AC Power'") {
                return PowerSource::Ac;
            }
        }
        return PowerSource::Unknown;
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
            for e in entries.flatten() {
                let p = e.path();
                let ty = std::fs::read_to_string(p.join("type")).unwrap_or_default();
                if ty.trim() == "Mains" {
                    let online = std::fs::read_to_string(p.join("online")).unwrap_or_default();
                    return if online.trim() == "1" { PowerSource::Ac } else { PowerSource::Battery };
                }
            }
        }
        return PowerSource::Unknown;
    }
    #[allow(unreachable_code)]
    PowerSource::Unknown
}

static CACHE: Mutex<Option<(Instant, PowerSource)>> = Mutex::new(None);

/// 30 sn önbellekli güç kaynağı sorgusu.
pub fn power_source() -> PowerSource {
    let mut c = CACHE.lock().unwrap();
    if let Some((t, v)) = *c
        && t.elapsed() < Duration::from_secs(30)
    {
        return v;
    }
    let v = probe();
    *c = Some((Instant::now(), v));
    v
}

/// Kullanıcının son girdisinden bu yana geçen süre (saniye). macOS: `ioreg` HIDIdleTime; diğer platformlarda `None`
/// (çağıran "boşta" varsayar). "Yalnızca boştayken" AI ayarı (spec §13) bununla karar verir.
pub fn user_idle_secs() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("ioreg").args(["-c", "IOHIDSystem", "-d", "4"]).output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout);
        let line = s.lines().find(|l| l.contains("HIDIdleTime"))?;
        let num: String = line.rsplit('=').next()?.chars().filter(|c| c.is_ascii_digit()).collect();
        return num.parse::<u64>().ok().map(|ns| ns / 1_000_000_000);
    }
    #[allow(unreachable_code)]
    None
}

/// `threshold_secs` boyunca girdi yoksa boşta. Ölçülemiyorsa boşta sayılır.
pub fn user_is_idle(threshold_secs: u64) -> bool {
    user_idle_secs().is_none_or(|s| s >= threshold_secs)
}

pub fn on_battery() -> bool {
    power_source() == PowerSource::Battery
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_does_not_panic_and_caches() {
        let a = power_source();
        let b = power_source();
        assert_eq!(a, b);
    }
}
