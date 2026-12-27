// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! A bounded, cancellable scan child for both native and quick file views.
use std::io::Read;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

const MAX_OUTPUT: u64 = 2 * 1024 * 1024;
type Outcome<T> = Result<T, &'static str>;

// The job handle belongs to the scan worker only. Closing it also stops a scan
// if Liquid goes away unexpectedly. The interactive file manager is independent.
fn scan_job() -> Outcome<OwnedHandle> {
    let err = "Cannot start the file module";
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).map_err(|_| err)?;
        let handle = OwnedHandle::from_raw_handle(job.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        limits.ProcessMemoryLimit = 160 * 1024 * 1024;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(), size_of_val(&limits) as u32).map_err(|_| err)?;
        Ok(handle)
    }
}

pub fn run(mut cmd: Command, cancel: &AtomicBool) -> Outcome<Vec<u8>> {
    let err = "Scan stopped or limit reached";
    if cancel.load(Relaxed) {
        return Err("Cancelled");
    }
    let job = scan_job()?;
    let mut child =
        cmd.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().map_err(|_| "Cannot start the file module")?;
    if unsafe { AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle())) }.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Cannot start the file module");
    }
    let start = Instant::now();
    let stdout = child.stdout.take().ok_or(err)?;
    std::thread::scope(|s| {
        let reader = s.spawn(move || {
            let mut out = Vec::new();
            stdout.take(MAX_OUTPUT + 1).read_to_end(&mut out).map(|_| out)
        });
        let result = loop {
            if cancel.load(Relaxed) || start.elapsed() >= Duration::from_secs(20) {
                let _ = child.kill();
                let _ = child.wait();
                break Err(err);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status.success().then_some(()).ok_or(err),
                Ok(None) => std::thread::sleep(Duration::from_millis(40)),
                Err(_) => break Err(err),
            }
        };
        drop(job);
        result?;
        reader.join().map_err(|_| err)?.map_err(|_| err).and_then(|b| if b.len() as u64 > MAX_OUTPUT { Err(err) } else { Ok(b) })
    })
}
