// Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
//! Keep the desktop independent of short-lived launchers and restore the
//! Windows taskbar when the UI exits or stops responding.
use smooth_platform::{taskbar, util};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;

/// What a program that has panicked ends with.
pub const PANIC: u32 = 101;

// A console process group does not isolate a taskbar from a launcher's
// kill-on-close job. Query at startup, never in the heartbeat.
fn job_limits() -> JOB_OBJECT_LIMIT {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    unsafe {
        let ptr = std::ptr::addr_of_mut!(info).cast();
        if QueryInformationJobObject(None, JobObjectExtendedLimitInformation, ptr, size_of_val(&info) as u32, None).is_err() {
            return JOB_OBJECT_LIMIT(0);
        }
    }
    info.BasicLimitInformation.LimitFlags
}

const DETACHED: u32 = DETACHED_PROCESS.0 | CREATE_NEW_PROCESS_GROUP.0;

fn independent_flags(limits: JOB_OBJECT_LIMIT) -> Option<u32> {
    if !limits.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) {
        return None;
    }
    if limits.contains(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK) {
        Some(DETACHED)
    } else if limits.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK) {
        Some(DETACHED | CREATE_BREAKAWAY_FROM_JOB.0)
    } else {
        None
    }
}

/// Only for interactive starts of the installed executable. The existing
/// --portable entry runs the UI directly, so nested jobs cannot cause a loop.
pub fn launch_independent(exe: &std::path::Path) -> bool {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return false;
    }
    let Some(flags) = independent_flags(job_limits()) else { return false };
    let Some(home) = exe.parent() else { return false };
    Command::new(exe).arg("--portable").current_dir(home).creation_flags(flags).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

fn spawn(how: &str, pid: u32, flags: u32) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe).args([how, &pid.to_string()]).creation_flags(flags).spawn();
    }
}
pub fn start() {
    // Login and portable starts keep their original PID. Protect their watcher
    // too. If Windows forbids separation, no heartbeat means no takeover.
    let limits = job_limits();
    if limits.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE) && std::env::var_os("SMOOTH_TEST").is_none() {
        let Some(flags) = independent_flags(limits) else { return record("shared-launcher-job") };
        spawn("--guard", std::process::id(), flags);
    } else {
        spawn("--guard", std::process::id(), DETACHED);
    }
}
/// The intermediate process isolates the watcher from ordinary tree shutdown.
pub fn detach(pid: u32) {
    spawn("--watch", pid, DETACHED);
}

// Only the watcher keeps this event open. If it never starts or dies, the UI
// cannot accidentally claim Explorer's taskbar without a working safety net.
fn event_name(pid: u32) -> HSTRING {
    HSTRING::from(format!("Local\\SmoothLiquidPublic-UI-{pid}"))
}

pub fn pulse() -> bool {
    signal(std::process::id())
}

fn signal(pid: u32) -> bool {
    unsafe {
        let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name(pid)) else { return false };
        let ok = SetEvent(event).is_ok();
        let _ = CloseHandle(event);
        ok
    }
}

// One small record about the last fault. No titles, paths or per-frame logging.
pub fn record(reason: &str) {
    let _ = std::fs::write(util::data_dir().join("panel-health.txt"), format!("{} {} {}\n", util::now(), env!("CARGO_PKG_VERSION"), reason));
}

fn monitor(process: HANDLE, event: HANDLE, timeout_ms: u32, mut rescue: impl FnMut()) {
    let mut silent = false;
    loop {
        let result = unsafe { WaitForMultipleObjects(&[process, event], false, timeout_ms) };
        if result == WAIT_OBJECT_0 {
            return;
        } else if result.0 == WAIT_OBJECT_0.0 + 1 {
            silent = false;
        } else if result == WAIT_TIMEOUT {
            if !silent {
                rescue();
                silent = true;
            }
        } else {
            // Drop the event before falling back to an exit-only wait.
            rescue();
            return;
        }
    }
}

/// The guard itself.
pub fn watch(pid: u32) {
    let code = unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return taskbar::restore();
        };
        // Holds almost nothing in memory while it waits.
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        let started = util::now();
        if let Ok(event) = CreateEventW(None, false, false, &event_name(pid)) {
            monitor(p, event, 15_000, || {
                if taskbar::hidden() {
                    record("ui-timeout");
                    taskbar::give_back(Duration::ZERO);
                }
            });
            let _ = CloseHandle(event);
        }
        let _ = WaitForSingleObject(p, INFINITE);
        let mut code = 0;
        let _ = GetExitCodeProcess(p, &mut code);
        let _ = CloseHandle(p);
        (code, util::now() - started)
    };
    // The next copy may be there already. It looks after the taskbar itself.
    if !running() {
        taskbar::restore();
        if std::env::var_os("SMOOTH_TEST").is_none() {
            if let Ok(exe) = std::env::current_exe() {
                crate::folder_default::disable(&exe);
            }
        }
    }
    let second = Duration::from_secs(1);
    std::thread::sleep(second * 2);
    taskbar::settle();
    // Come back after a crash, but not in circles, and not when somebody ended it on purpose.
    let (code, lived) = code;
    if (code == PANIC || code >= 0xC000_0000) && lived > 60 {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).arg("--portable").spawn();
        }
        return;
    }
    // Explorer itself may be down, or just starting. Wait until there is a taskbar to give back,
    // unless another copy has taken over.
    for _ in 0..600 {
        if !taskbar::hidden() || running() {
            break;
        }
        std::thread::sleep(second);
        taskbar::restore();
        if !taskbar::hidden() {
            std::thread::sleep(second * 2);
            taskbar::settle();
        }
    }
}

/// Each data folder has its own instance.
fn name() -> HSTRING {
    let id = util::data_dir().to_string_lossy().to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    HSTRING::from(format!("Local\\SmoothLiquidShell-{id:016x}"))
}
fn running() -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name()).map(|m| CloseHandle(m)).is_ok() }
}
/// `true` when this is the only instance using this data folder.
pub fn alone() -> bool {
    unsafe {
        let Ok(m) = CreateMutexW(None, false, &name()) else { return false };
        // Kept open until the process ends, but not if it belongs to somebody else: it would outlive them.
        let ours = GetLastError() != ERROR_ALREADY_EXISTS;
        if !ours {
            let _ = CloseHandle(m);
        }
        ours
    }
}
/// Wait for a process to end, but not for longer than that.
pub fn ended(pid: u32, time: Duration) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let gone = WaitForSingleObject(p, time.as_millis() as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(p);
        gone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn only_short_lived_jobs_with_explicit_permission_relaunch() {
        let kill = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        assert_eq!(independent_flags(JOB_OBJECT_LIMIT(0)), None);
        assert_eq!(independent_flags(JOB_OBJECT_LIMIT_BREAKAWAY_OK), None);
        assert_eq!(independent_flags(kill), None);
        let detached = CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0;
        assert_eq!(independent_flags(kill | JOB_OBJECT_LIMIT_BREAKAWAY_OK), Some(detached | CREATE_BREAKAWAY_FROM_JOB.0));
        assert_eq!(independent_flags(kill | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK), Some(detached));
    }

    #[test]
    fn stalled_ui_rescues_once_then_rearms_and_exits() {
        // Use our own events, never the interactive taskbar.
        let pid = std::process::id();
        let (ready, wait) = channel();
        let (rescue, seen) = channel();
        let exit = unsafe { CreateEventW(None, true, false, None).unwrap() };
        let raw = exit.0 as usize;
        let worker = std::thread::spawn(move || unsafe {
            let beat = CreateEventW(None, false, false, &event_name(pid)).unwrap();
            ready.send(()).unwrap();
            monitor(HANDLE(raw as _), beat, 120, || rescue.send(()).unwrap());
            CloseHandle(beat).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(signal(pid));
        seen.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(seen.recv_timeout(Duration::from_millis(260)).is_err());
        assert!(signal(pid));
        seen.recv_timeout(Duration::from_secs(3)).unwrap();
        unsafe { SetEvent(exit).unwrap() };
        worker.join().unwrap();
        unsafe { CloseHandle(exit).unwrap() };
        assert!(!signal(pid));
    }
}
