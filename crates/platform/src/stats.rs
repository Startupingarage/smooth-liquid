// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Processor, memory, disks, network traffic. Read only while something shows them.
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Disk {
    pub letter: char,
    pub label: String,
    pub free: u64,
    pub total: u64,
    /// How much of the time the drive it is on was at work, 0–1.
    pub busy: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Stats {
    /// 0–1.
    pub cpu: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<Disk>,
    /// Bytes per second.
    pub down: f64,
    pub up: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub exe: String,
    pub cpu: f32,
    pub memory: u64,
}

/// One accessible process instance. Creation time disambiguates reused PIDs.
#[derive(Clone, Debug)]
pub struct Instance {
    pub pid: u32,
    pub created: u64,
    pub process: Process,
    pub measured: bool,
}
impl Instance {
    pub fn identity(&self) -> (u32, u64) {
        (self.pid, self.created)
    }
}
#[derive(Default)]
pub struct Sampler {
    cpu: (u64, u64),
    net: Option<(u64, u64, Instant)>,
    /// Idle time and clock of each drive, by its number.
    drives: std::collections::HashMap<u32, (i64, i64)>,
    per_process: std::collections::HashMap<(u32, u64), u64>,
    process_total: u64,
    last_list: Option<Instant>,
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
/// Recheck the process instance before acting on a changing overview.
pub fn same_process(pid: u32, created: u64) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let (mut birth, mut exit, mut kernel, mut user) = Default::default();
        let same = GetProcessTimes(p, &mut birth, &mut exit, &mut kernel, &mut user).is_ok() && ft(birth) == created && ft(exit) == 0;
        let _ = CloseHandle(p);
        same
    }
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    // Kernel time includes idle time.
    (ft(i), ft(k) + ft(u))
}

impl Sampler {
    pub fn sample(&mut self) -> Stats {
        // Never compare an old popup's process times with a fresh CPU interval.
        if self.process_total != self.cpu.1 {
            self.process_total = 0;
            self.per_process.clear();
        }
        let (idle, total) = cpu_times();
        let (di, dt) = (idle.saturating_sub(self.cpu.0), total.saturating_sub(self.cpu.1));
        let first = self.cpu.1 == 0;
        self.cpu = (idle, total);
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe {
            let _ = GlobalMemoryStatusEx(&mut m);
        }
        let (rx, tx) = traffic();
        let now = Instant::now();
        let (mut down, mut up) = (0.0, 0.0);
        if let Some((r0, t0, at)) = self.net {
            let s = (now - at).as_secs_f64().max(0.001);
            (down, up) = (rx.saturating_sub(r0) as f64 / s, tx.saturating_sub(t0) as f64 / s);
        }
        self.net = Some((rx, tx, now));
        let mut disks = disks();
        self.activity(&mut disks);
        Stats { cpu: if first || dt == 0 { 0.0 } else { (1.0 - di as f32 / dt as f32).clamp(0.0, 1.0) }, mem_used: m.ullTotalPhys - m.ullAvailPhys, mem_total: m.ullTotalPhys, disks, down, up }
    }

    /// Partitions of one drive share its activity, as in Task Manager.
    fn activity(&mut self, disks: &mut [Disk]) {
        let mut seen = std::collections::HashMap::new();
        for d in disks {
            let Some(n) = drive(d.letter) else { continue };
            let Some(now) = seen.get(&n).copied().or_else(|| drive_times(n)) else { continue };
            seen.insert(n, now);
            d.busy = self.drives.get(&n).map_or(0.0, |was| busy(*was, now));
        }
        self.drives = seen;
    }

    /// The hungriest programs, processes of one program added together.
    pub fn top(&mut self, n: usize, by_memory: bool) -> Vec<Process> {
        let processes = self.instances(by_memory);
        Self::group(&processes, n, by_memory)
    }
    /// Collected on demand only. The widgets and the process page use the
    /// same snapshot when open at the same time.
    pub fn instances(&mut self, by_memory: bool) -> Vec<Instance> {
        let mut out = vec![];
        let mut seen = std::collections::HashMap::new();
        // sample() and this list share the exact same system clock.
        let total = self.cpu.1;
        let dt = total.saturating_sub(self.process_total).max(1);
        let stale = self.last_list.replace(Instant::now()).is_none_or(|t| t.elapsed().as_secs() > 5);
        let baseline = stale || self.process_total == 0 || total <= self.process_total;
        unsafe {
            let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(s, &mut e).is_ok();
            while more {
                let pid = e.th32ProcessID;
                if let Some(p) = (pid > 4).then(|| OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()).flatten() {
                    let memory = if by_memory { resident(p) } else { 0 };
                    let (mut a, mut b, mut k, mut u) = Default::default();
                    let timed = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u).is_ok();
                    let (mut buf, mut len) = ([0u16; 1024], 1024u32);
                    let exe = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).map(|_| String::from_utf16_lossy(&buf[..len as usize])).unwrap_or_default();
                    let _ = CloseHandle(p);
                    let used = ft(k) + ft(u);
                    let key = (pid, ft(a));
                    let prev = self.per_process.get(&key).filter(|old| !baseline && timed && used >= **old);
                    let cpu = prev.map_or(0.0, |old| ((used - *old) as f32 / dt as f32).min(1.0));
                    if timed {
                        seen.insert(key, used);
                    }
                    if !exe.is_empty() {
                        out.push(Instance { pid, created: key.1, measured: prev.is_some(), process: Process { exe, cpu, memory } });
                    }
                }
                more = Process32NextW(s, &mut e).is_ok();
            }
            let _ = CloseHandle(s);
        }
        self.per_process = seen;
        self.process_total = total;
        out
    }
    pub fn group(list: &[Instance], n: usize, by_memory: bool) -> Vec<Process> {
        if !by_memory && !list.iter().any(|entry| entry.measured) {
            return vec![];
        }
        let mut out: Vec<Process> = vec![];
        let mut indices = std::collections::HashMap::<&str, usize>::new();
        for entry in list {
            let item = &entry.process;
            if let Some(&i) = indices.get(item.exe.as_str()) {
                out[i].cpu += item.cpu;
                out[i].memory += item.memory;
            } else {
                indices.insert(&item.exe, out.len());
                out.push(item.clone());
            }
        }
        if by_memory {
            out.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            out.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
        }
        out.truncate(n);
        out
    }
}

/// Private commit includes paged-out data. Rank RAM by the resident private
/// working set. Older builds without EX2 can only report the whole working set.
fn resident(process: windows::Win32::Foundation::HANDLE) -> u64 {
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        if GetProcessMemoryInfo(process, &mut c as *mut _ as _, size).is_ok() && c.cb == size {
            return c.PrivateWorkingSetSize as u64;
        }
        let mut basic = PROCESS_MEMORY_COUNTERS::default();
        let _ = GetProcessMemoryInfo(process, &mut basic, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        basic.WorkingSetSize as u64
    }
}

#[cfg(test)]
#[test]
fn single_snapshot_feeds_both_views() {
    let each = |pid, name: &str, cpu, memory| Instance { pid, created: 1, measured: true, process: Process { exe: name.into(), cpu, memory } };
    let mut list = vec![each(12, "one", 0.125, 120), each(14, "other", 0.175, 300), each(17, "one", 0.125, 100)];
    let top = Sampler::group(&list, 1, false);
    assert_eq!(top[0], Process { exe: "one".into(), cpu: 0.25, memory: 220 });
    assert_eq!(Sampler::group(&list, 2, true)[0].exe, "other");
    assert_eq!(list.len(), 3);
    for p in &mut list {
        p.measured = false;
    }
    assert!(Sampler::group(&list, 1, false).is_empty());
}
#[cfg(test)]
#[test]
fn memory_counter_reads_physical_pages() {
    use windows::Win32::System::Threading::GetCurrentProcess;
    let value = resident(unsafe { GetCurrentProcess() });
    assert!(value > 0);
}

fn traffic() -> (u64, u64) {
    unsafe {
        // Only the interface that leads to the internet; virtual ones would count twice.
        let mut i = 0u32;
        if GetBestInterface(u32::from_le_bytes([1, 1, 1, 1]), &mut i) != 0 {
            return (0, 0);
        }
        let mut row = MIB_IF_ROW2 { InterfaceIndex: i, ..Default::default() };
        if GetIfEntry2(&mut row).is_err() {
            return (0, 0);
        }
        (row.InOctets, row.OutOctets)
    }
}

/// The part of the time between two readings of (idle time, clock) that was not idle.
fn busy(was: (i64, i64), now: (i64, i64)) -> f32 {
    let (idle, time) = (now.0 - was.0, now.1 - was.1);
    if time <= 0 {
        return 0.0;
    }
    (1.0 - idle as f64 / time as f64).clamp(0.0, 1.0) as f32
}
/// Ask a drive something that needs no rights and does not wake it up.
fn ask<T: Default>(path: &str, code: u32) -> Option<T> {
    unsafe {
        let h = CreateFileW(&HSTRING::from(path), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
        let (mut out, mut n) = (T::default(), 0u32);
        let done = DeviceIoControl(h, code, None, 0, Some(&mut out as *mut T as _), size_of::<T>() as u32, Some(&mut n), None);
        let _ = CloseHandle(h);
        done.ok().map(|_| out)
    }
}
/// The number of the drive a letter is on. A volume over several drives has none.
fn drive(letter: char) -> Option<u32> {
    ask::<STORAGE_DEVICE_NUMBER>(&format!(r"\\.\{letter}:"), IOCTL_STORAGE_GET_DEVICE_NUMBER).map(|d| d.DeviceNumber)
}
fn drive_times(n: u32) -> Option<(i64, i64)> {
    ask::<DISK_PERFORMANCE>(&format!(r"\\.\PhysicalDrive{n}"), IOCTL_DISK_PERFORMANCE).map(|p| (p.IdleTime, p.QueryTime))
}

/// The letters of the disks that are built in, or behave like it.
pub(crate) fn fixed() -> Vec<char> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let letters = (0..26u32).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i as u8) as char);
    letters.filter(|l| unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}:\\"))) == FIXED }).collect()
}
pub fn disks() -> Vec<Disk> {
    fixed()
        .into_iter()
        .filter_map(|letter| unsafe {
            let root = HSTRING::from(format!("{letter}:\\"));
            let (mut free, mut total) = (0u64, 0u64);
            GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None).ok()?;
            let mut b = [0u16; 64];
            let _ = GetVolumeInformationW(&root, Some(&mut b), None, None, None, None);
            (total > 0).then(|| Disk { letter, label: crate::util::text(&b), free, total, busy: 0.0 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activity_is_the_time_not_idle() {
        assert_eq!(busy((0, 0), (75, 100)), 0.25);
        assert_eq!(busy((50, 100), (50, 200)), 1.0);
        // The two clocks are not read at the very same moment.
        assert_eq!(busy((0, 0), (101, 100)), 0.0);
        assert_eq!(busy((10, 100), (10, 100)), 0.0);
        // After a drive was taken out and another has its number.
        assert_eq!(busy((500, 900), (1, 2)), 0.0);
    }
}
