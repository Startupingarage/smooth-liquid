// Smooth Liquid. Adapted by Startupingarage on 2026-12-29 from the rtop
// logical disk collector by Freddie Haddad (GPL-2.0-or-later). See THIRD-PARTY-NOTICES.txt.
//! On-demand disk counters. The sampler and its PDH handles stay on one worker.
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Threading::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volume {
    pub letter: char,
    pub read: u64,
    pub write: u64,
    pub latency_us: Option<u64>,
    pub queue_hundredths: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    pub volumes: Vec<Volume>,
    /// Windows process I/O includes pipes and other non-disk I/O.
    pub top_io: Option<(String, u64)>,
}

impl Sample {
    pub fn busiest(&self) -> Option<&Volume> {
        self.volumes.iter().max_by_key(|v| (v.read.saturating_add(v.write), v.queue_hundredths, std::cmp::Reverse(v.letter)))
    }
}

struct Counters {
    letter: char,
    read: PDH_HCOUNTER,
    write: PDH_HCOUNTER,
    latency: PDH_HCOUNTER,
    queue: PDH_HCOUNTER,
}

struct Query(PDH_HQUERY);
impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}

pub struct Collector {
    query: Query,
    drives: Vec<Counters>,
    previous: Option<ProcessSnapshot>,
}

impl Collector {
    pub fn open(detail: bool) -> Option<Self> {
        let mut h = PDH_HQUERY::default();
        if unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut h) } != 0 {
            return None;
        }
        let query = Query(h);
        let mut drives = Vec::new();
        for letter in crate::stats::fixed() {
            let add = |name: &str| {
                let mut counter = PDH_HCOUNTER::default();
                let path = HSTRING::from(format!(r"\LogicalDisk({letter}:)\{name}"));
                // English counter names work on localized Windows.
                if unsafe { PdhAddEnglishCounterW(h, &path, 0, &mut counter) } != 0 {
                    return PDH_HCOUNTER::default();
                }
                counter
            };
            let (read, write) = (add("Disk Read Bytes/sec"), add("Disk Write Bytes/sec"));
            if !read.is_invalid() && !write.is_invalid() {
                drives.push(Counters { letter, read, write, latency: add("Avg. Disk sec/Transfer"), queue: add("Avg. Disk Queue Length") });
            }
        }
        // Rates and average latency need two readings. Do not present the first as zero.
        if drives.is_empty() || unsafe { PdhCollectQueryData(h) } != 0 {
            return None;
        }
        Some(Self { query, drives, previous: detail.then(ProcessSnapshot::take) })
    }

    pub fn sample(&mut self, detail: bool) -> Option<Sample> {
        if unsafe { PdhCollectQueryData(self.query.0) } != 0 {
            return None;
        }
        let volumes: Vec<_> = self
            .drives
            .iter()
            .filter_map(|d| Some(Volume { letter: d.letter, read: value(d.read, 1.)?, write: value(d.write, 1.)?, latency_us: value(d.latency, 1_000_000.), queue_hundredths: value(d.queue, 100.) }))
            .collect();
        let now = detail.then(ProcessSnapshot::take);
        let top_io = now.as_ref().zip(self.previous.as_ref()).and_then(|(a, b)| a.top_since(b));
        self.previous = now;
        (!volumes.is_empty()).then_some(Sample { volumes, top_io })
    }
}

fn value(counter: PDH_HCOUNTER, scale: f64) -> Option<u64> {
    let mut v = PDH_FMT_COUNTERVALUE::default();
    if counter.is_invalid() || unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut v) } != 0 || !matches!(v.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) {
        return None;
    }
    let n = unsafe { v.Anonymous.doubleValue };
    (n.is_finite() && n >= 0.).then(|| (n * scale).round() as u64)
}

struct ProcessSnapshot {
    at: Instant,
    // Creation time disambiguates a reused PID.
    entries: HashMap<(u32, u64), (String, u64)>,
}
impl ProcessSnapshot {
    fn take() -> Self {
        let mut out = Self { at: Instant::now(), entries: HashMap::new() };
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut item = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snapshot, &mut item).is_ok();
            while more {
                let pid = item.th32ProcessID;
                if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut io = IO_COUNTERS::default();
                    let (mut created, mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    let ok = GetProcessIoCounters(p, &mut io).is_ok() && GetProcessTimes(p, &mut created, &mut exit, &mut kernel, &mut user).is_ok();
                    let _ = CloseHandle(p);
                    if ok {
                        let stamp = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
                        let name = crate::util::text(&item.szExeFile);
                        out.entries.insert((pid, stamp), (name, io.ReadTransferCount.saturating_add(io.WriteTransferCount)));
                    }
                }
                more = Process32NextW(snapshot, &mut item).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        out
    }

    fn top_since(&self, before: &Self) -> Option<(String, u64)> {
        let dt = self.at.checked_duration_since(before.at)?.as_secs_f64();
        if dt <= 0. {
            return None;
        }
        let mut totals: HashMap<&str, u64> = HashMap::new();
        for (key, (name, n)) in &self.entries {
            if let Some((_, old)) = before.entries.get(key) {
                let total = totals.entry(name).or_default();
                *total = total.saturating_add(n.saturating_sub(*old));
            }
        }
        totals.into_iter().filter(|(_, n)| *n > 0).max_by_key(|(_, n)| *n).map(|(name, n)| (name.to_owned(), (n as f64 / dt) as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates_ignore_reused_pids_and_resets() {
        let a = ProcessSnapshot { at: Instant::now(), entries: HashMap::from([((3, 1), ("same".into(), 9)), ((1, 1), ("old".into(), 5)), ((2, 1), ("same".into(), 7))]) };
        let b = ProcessSnapshot { at: a.at + std::time::Duration::from_secs(2), entries: HashMap::from([((3, 1), ("same".into(), 7)), ((1, 2), ("new".into(), 5000)), ((2, 1), ("same".into(), 27))]) };
        assert_eq!(b.top_since(&a), Some(("same".into(), 10)));
        assert_eq!(a.top_since(&a), None);
    }
    #[test]
    #[ignore = "requires Windows disk performance counters"]
    fn native_disk_sample() {
        let mut collector = Collector::open(true).expect("PDH");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let sample = collector.sample(true).expect("disk rates");
        assert!(sample.volumes.iter().any(|d| d.queue_hundredths.is_some()));
        assert!(sample.busiest().is_some());
        eprintln!("disk counters ready for {} volumes, process I/O present: {}", sample.volumes.len(), sample.top_io.is_some());
    }
}
