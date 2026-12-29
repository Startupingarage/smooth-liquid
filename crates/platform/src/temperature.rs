// Smooth Liquid. Added by Startupingarage on 2026-12-29. See CHANGES.md.
//! Read an existing hardware monitor through its local WMI provider. No
//! driver installation, remote queries or guessing from ACPI thermal zones.
use windows::core::*;
use windows::Win32::System::{Com::*, Variant::*, Wmi::*};

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub source: &'static str,
    pub name: String,
    pub celsius: f32,
}

fn rank(id: &str, name: &str, value: f64) -> Option<u8> {
    let id = id.to_ascii_lowercase();
    let mut parts = id.trim_start_matches('/').split('/');
    if !matches!(parts.next(), Some("intelcpu" | "amdcpu" | "cpu"))
        || parts.next()?.parse::<u16>().is_err()
        || parts.next() != Some("temperature")
        || parts.next()?.parse::<u16>().is_err()
        || parts.next().is_some()
        || !(1.0..=135.).contains(&value)
    {
        return None;
    }
    match name.trim().to_ascii_lowercase().as_str() {
        "cpu package" | "cpu package #1" | "core (tctl/tdie)" | "cpu (tctl/tdie)" => Some(0),
        "core (tdie)" | "cpu die (average)" | "core average" | "cpu cores" => Some(1),
        "core max" | "cpu core max" | "cpu core #1" | "core #1" => Some(2),
        _ => None,
    }
}
fn property<T>(o: &IWbemClassObject, key: PCWSTR, get: impl FnOnce(&VARIANT) -> Result<T>) -> Result<T> {
    unsafe {
        let mut v = VARIANT::default();
        o.Get(key, 0, &mut v, None, None)?;
        let result = get(&v);
        let _ = VariantClear(&mut v);
        result
    }
}
fn text(o: &IWbemClassObject, key: PCWSTR) -> Result<String> {
    property(o, key, |v| {
        let mut buf = [0u16; 160];
        unsafe {
            VariantToString(v, &mut buf)?;
        }
        Ok(String::from_utf16_lossy(&buf[..buf.iter().position(|&x| x == 0).unwrap_or(buf.len())]))
    })
}
fn read(source: &'static str, namespace: &str) -> Result<Option<Reading>> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let empty = BSTR::new();
        let server = locator.ConnectServer(&BSTR::from(namespace), &empty, &empty, &empty, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &empty, None)?;
        let objects = server.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT Identifier, Name, Value FROM Sensor WHERE SensorType = 'Temperature'"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?;
        let mut best = None;
        let mut order = u8::MAX;
        let started = std::time::Instant::now();
        for _ in 0..96 {
            let mut rows = [None];
            let mut n = 0;
            objects.Next(180, &mut rows, &mut n).ok()?;
            let Some(o) = rows[0].take() else { break };
            if n == 0 || started.elapsed().as_millis() > 650 {
                break;
            }
            let Ok(id) = text(&o, w!("Identifier")) else { continue };
            let Ok(name) = text(&o, w!("Name")) else { continue };
            let Ok(value) = property(&o, w!("Value"), |v| VariantToDouble(v)) else { continue };
            let Some(score) = rank(&id, &name, value) else { continue };
            if score < order {
                order = score;
                best = Some(Reading { source, name, celsius: value as f32 });
                if score == 0 {
                    break;
                }
            }
        }
        Ok(best)
    }
}
/// Call from a COM worker only. A missing provider means no value to display.
pub fn current() -> Option<Reading> {
    [("LibreHardwareMonitor", r"ROOT\LibreHardwareMonitor"), ("OpenHardwareMonitor", r"ROOT\OpenHardwareMonitor")].into_iter().find_map(|(name, path)| read(name, path).ok().flatten())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_trusted_cpu_sensor_types_and_real_values() {
        assert_eq!(rank("/intelcpu/0/temperature/0", "CPU Package", 62.), Some(0));
        assert_eq!(rank("/amdcpu/0/temperature/1", "Core (Tctl/Tdie)", 43.25), Some(0));
        for (id, name) in [("/gpu/0/temperature/1", "CPU Package"), ("/cpu/0/temperature/0", "Motherboard"), ("/intelcpu/0/load/0", "Core Max"), ("", "CPU Package")] {
            assert_eq!(rank(id, name, 52.), None);
        }
        for v in [0., -50., f64::NAN, f64::INFINITY, 200.] {
            assert_eq!(rank("/intelcpu/0/temperature/1", "CPU Package", v), None);
        }
    }
    #[test]
    fn absent_provider_is_allowed() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Some(r) = current() {
            assert!(r.celsius > 0.);
            println!("sensor available via {}", r.source);
        } else {
            println!("no supported CPU sensor exposed");
        }
    }
}
