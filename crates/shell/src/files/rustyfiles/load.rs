// Smooth Liquid. Added by Startupingarage on 2026-12-28. See CHANGES.md.
//! One local GPU load sample at file window launch. No resident polling.
use std::collections::HashMap;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::System::Performance::*;

static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
const BUSY_PERCENT: f64 = 85.;

pub(super) fn begin() -> mpsc::Receiver<bool> {
    let (tx, rx) = mpsc::sync_channel(1);
    // Decompressing and verifying the manager usually covers the sampling
    // interval. Keep even a slow performance provider off the UI thread.
    let _ = std::thread::Builder::new().name("file-window-load".into()).spawn(move || {
        let Ok(mut cache) = LAST.try_lock() else { return };
        let busy = match *cache {
            Some((time, busy)) if time.elapsed() < Duration::from_secs(2) => busy,
            _ => {
                let Some(utilization) = load() else { return };
                let busy = utilization >= BUSY_PERCENT;
                *cache = Some((Instant::now(), busy));
                busy
            }
        };
        let _ = tx.send(busy);
    });
    rx
}

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

// Add per-process shares on the same physical engine only. A 3D engine
// and a copy engine can run concurrently, as can different adapters.
fn peak(samples: impl Iterator<Item = (String, f64)>) -> Option<f64> {
    let mut engines = HashMap::new();
    for (name, percent) in samples {
        if !percent.is_finite() || percent < 0. {
            continue;
        }
        let Some((_, id)) = name.split_once("_luid_") else { continue };
        let Some((engine, kind)) = id.split_once("_engtype_") else { continue };
        // A second 3D queue on recent adapters may be named Graphics_1.
        let kind = kind.split('_').next().unwrap_or_default();
        if kind.eq_ignore_ascii_case("3D") || kind.eq_ignore_ascii_case("Graphics") {
            *engines.entry(engine.to_owned()).or_insert(0.) += percent;
        }
    }
    engines.into_values().reduce(f64::max).map(|p| p.min(100.))
}

fn load() -> Option<f64> {
    // All buffers, handles and instance names stay in this call. The array
    // includes trailing UTF-16 strings and PDH reports its capacity in bytes.
    unsafe {
        let mut handle = PDH_HQUERY::default();
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut handle) != 0 {
            return None;
        }
        let q = Query(handle);
        let mut counter = PDH_HCOUNTER::default();
        if PdhAddEnglishCounterW(q.0, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut counter) != 0 || PdhCollectQueryData(q.0) != 0 {
            return None;
        }
        std::thread::sleep(Duration::from_millis(55));
        if PdhCollectQueryData(q.0) != 0 {
            return None;
        }
        let (mut bytes, mut n) = (0, 0);
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut n, None) != PDH_MORE_DATA || !(1..=4 * 1024 * 1024).contains(&bytes) {
            return None;
        }
        type Item = PDH_FMT_COUNTERVALUE_ITEM_W;
        let mut values = vec![Item::default(); (bytes as usize).div_ceil(std::mem::size_of::<Item>())];
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut n, Some(values.as_mut_ptr())) != 0 {
            return None;
        }
        peak(values.get(..n as usize)?.iter().filter_map(|v| {
            if v.szName.is_null() || !matches!(v.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
                return None;
            }
            Some((v.szName.to_string().ok()?, v.FmtValue.Anonymous.doubleValue))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sums_processes_without_combining_distinct_engines() {
        let a = "pid_1_luid_0x0_0xabc_phys_0_eng_0_engtype_3D";
        let b = "pid_2_luid_0x0_0xabc_phys_0_eng_0_engtype_3D";
        let c = "pid_2_luid_0x0_0xdef_phys_0_eng_0_engtype_3D";
        let d = "pid_3_luid_0x0_0xabc_phys_0_eng_1_engtype_VideoDecode";
        assert_eq!(peak([(a.into(), 56.), (b.into(), 33.), (c.into(), 14.), (d.into(), 95.)].into_iter()), Some(89.));
        let graphics = "pid_4_luid_0x0_0xabc_phys_0_eng_9_engtype_Graphics_1";
        assert_eq!(peak([(a.into(), 71.), (graphics.into(), 99.)].into_iter()), Some(99.));
        assert_eq!(peak([(a.into(), f64::NAN), (b.into(), -2.), (d.into(), 89.)].into_iter()), None);
    }

    #[test]
    #[ignore = "requires GPU engine counters on Windows"]
    fn measure_gpu_engines() {
        let now = Instant::now();
        let pct = load().expect("Windows GPU counters unavailable");
        println!("3D engine {pct:.1}%, elapsed {} ms", now.elapsed().as_millis());
        assert!((0.0..=100.0).contains(&pct));
    }
}
