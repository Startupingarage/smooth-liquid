// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Local diagnostics. Producers can only submit a predefined event and a number.
//! A bounded queue isolates the panel from the filesystem. No idle wakeups.
mod export;
pub use export::Action;
mod journal;
mod report;
#[cfg(test)]
mod tests;
mod zip;

use journal::{Entry, Journal};
use smooth_platform::util;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use zip::crc32;

// The numeric ids are part of the on-disk format. Never recycle them.
macro_rules! events {
    ($($id:literal => $name:ident = $text:literal),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u8)]
        pub enum Event { $($name=$id,)+ }
        impl Event {
            fn decode(id: u8) -> Option<Self> {
                match id { $($id=>Some(Self::$name),)+ _=>None }
            }
            fn label(self) -> &'static str {
                match self { $(Self::$name => $text,)+ }
            }
        }
    };
}

events! {
    1 => Started = "liquid.start",
    2 => Ready = "liquid.initialized",
    3 => Exit = "liquid.exit",
    4 => Error = "liquid.error",
    5 => Panic = "liquid.panic",
    6 => Restored = "windows.explorer_restarted",
    7 => Resume = "windows.resume",
    8 => SaveError = "profile.save_failed",
    9 => Enabled = "diagnostics.enabled",
    10 => Lost = "diagnostics.skipped",
    11 => SessionEnd = "windows.session_ending",
    12 => Trial = "liquid.trial",
    13 => DisplayBuild = "panel.display_build_failed",
    14 => DisplayLost = "panel.display_unavailable",
    15 => GuardLost = "panel.watchdog_unavailable",
    16 => Protected = "panel.watchdog_connected",
    17 => FolderError = "folders.registration_failed",
    18 => NotesDenied = "notifications.access_denied",
    19 => NotesAllowed = "notifications.access_restored",
    20 => RfStart = "rustyfiles.process_started",
    21 => RfForward = "rustyfiles.handoff_ok",
    22 => RfInstall = "rustyfiles.payload_error",
    23 => RfPrepare = "rustyfiles.profile_error",
    24 => RfSpawn = "rustyfiles.spawn_failed",
    25 => RfExit = "rustyfiles.normal_exit",
    26 => RfFault = "rustyfiles.abnormal_exit",
    27 => RfTheme = "rustyfiles.theme_sync_failed",
    28 => Fallback = "rustyfiles.explorer_fallback",
    29 => NoManager = "files.open_failed",
    30 => SearchError = "files.fd_failed",
    31 => UsageError = "files.dust_failed",
    32 => ListError = "files.list_failed",
    33 => DiskError = "activity.disk_counters_unavailable",
    34 => SteamMissing = "activity.steam_unavailable",
    35 => DownloadsError = "activity.watcher_unavailable",
    36 => BackgroundError = "activity.background_mode_failed",
    40 => UpdateOk = "update.checked",
    41 => UpdateMissing = "update.no_verified_release",
    42 => UpdateOffline = "update.network_error",
    43 => UpdateFetched = "update.verified",
    44 => Updated = "update.installed",
    45 => UpdateFailed = "update.failed",
}

static ON: AtomicBool = AtomicBool::new(false);
static MISSED: AtomicU32 = AtomicU32::new(0);
static ERROR: AtomicBool = AtomicBool::new(false);
static QUEUE: OnceLock<Option<SyncSender<Packet>>> = OnceLock::new();
const DELAY: Duration = Duration::from_secs(60);
const QUEUE_SIZE: usize = 128;

enum Packet {
    Row(Event, u32, i64),
    Flush(Option<mpsc::Sender<bool>>),
}

fn sender() -> Option<&'static SyncSender<Packet>> {
    QUEUE.get().and_then(Option::as_ref)
}

pub fn configure(enabled: bool) {
    if enabled {
        QUEUE.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(QUEUE_SIZE);
            std::thread::Builder::new().name("liquid-journal".into()).stack_size(256 * 1024).spawn(move || worker(rx, &util::data_dir(), DELAY, &MISSED, &ERROR)).ok().map(|_| tx)
        });
        if sender().is_none() {
            ERROR.store(true, Relaxed);
        }
    }
    ON.store(enabled, Relaxed);
    if !enabled {
        request_flush();
    }
}

pub fn enabled() -> bool {
    ON.load(Relaxed)
}
pub fn unavailable() -> bool {
    ERROR.load(Relaxed)
}

impl Event {
    pub fn record(self) {
        self.with(0)
    }
    pub fn with(self, value: u32) {
        if enabled() {
            if let Some(tx) = sender() {
                if tx.try_send(Packet::Row(self, value, util::now())).is_err() {
                    MISSED.fetch_add(1, Relaxed);
                }
            }
        }
    }
    pub fn elapsed(self, since: Instant) {
        self.with(since.elapsed().as_millis().min(u32::MAX as u128) as u32)
    }
    fn timed(self) -> bool {
        matches!(self, Self::Ready | Self::RfStart | Self::RfForward)
    }
}

/// Persist the startup batch soon, without waiting for it on the panel thread.
pub fn request_flush() {
    if let Some(tx) = sender() {
        let _ = tx.try_send(Packet::Flush(None));
    }
}

// Bounded even on a full disk or if the worker has failed. Only used on
// shutdown, fatal errors, and the export thread, never while rendering.
fn barrier(tx: &SyncSender<Packet>, limit: Duration) -> bool {
    let (done, rx) = mpsc::channel();
    let end = Instant::now() + limit;
    let mut packet = Packet::Flush(Some(done));
    loop {
        match tx.try_send(packet) {
            Ok(()) => return rx.recv_timeout(end.saturating_duration_since(Instant::now())).unwrap_or(false),
            Err(mpsc::TrySendError::Full(p)) if Instant::now() < end => {
                packet = p;
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(_) => return false,
        }
    }
}

pub fn finish() {
    if let Some(tx) = sender() {
        let _ = barrier(tx, Duration::from_millis(250));
    }
}

#[derive(Default)]
struct Batch {
    rows: Vec<Entry>,
    lost: u32,
}

impl Batch {
    fn push(&mut self, event: Event, value: u32, at: i64) {
        // Keep only the peak duration and occurrence count for a short burst.
        // Never merge different error codes or different UTC days.
        if let Some(row) = self.rows.iter_mut().find(|r| r.event == event && (event.timed() || value == r.value) && at / 86400 == r.at / 86400) {
            row.count = row.count.saturating_add(1);
            row.at = at;
            row.value = row.value.max(value);
        } else if self.rows.len() < QUEUE_SIZE {
            self.rows.push(Entry::new(at, event, value));
        } else {
            self.lost = self.lost.saturating_add(1);
        }
    }

    fn flush(&mut self, dir: &Path, file: &mut Option<Journal>) -> io::Result<()> {
        if self.rows.is_empty() && self.lost == 0 {
            return Ok(());
        }
        let log = match file {
            Some(log) => log,
            None => file.insert(Journal::open(dir)?),
        };
        if self.lost > 0 {
            self.rows.push(Entry::new(util::now(), Event::Lost, self.lost));
            let result = log.append(&self.rows);
            self.rows.pop();
            result?;
            self.lost = 0;
        } else {
            log.append(&self.rows)?;
        }
        self.rows.clear();
        Ok(())
    }
}

fn worker(rx: Receiver<Packet>, dir: &Path, delay: Duration, missed: &AtomicU32, error: &AtomicBool) {
    let mut batch = Batch::default();
    let mut file = None;
    let mut deadline: Option<Instant> = None;
    loop {
        // A timeout only exists while there are pending changes. A stream of
        // new events cannot postpone it indefinitely.
        let packet = match deadline {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(end) if Instant::now() >= end => Err(RecvTimeoutError::Timeout),
            Some(end) => rx.recv_timeout(end.saturating_duration_since(Instant::now())),
        };
        let mut stop = false;
        let ack = match packet {
            Ok(Packet::Row(kind, value, at)) => {
                batch.push(kind, value, at);
                deadline.get_or_insert_with(|| Instant::now() + delay);
                continue;
            }
            Ok(Packet::Flush(ack)) => ack,
            Err(e) => {
                stop = e == RecvTimeoutError::Disconnected;
                None
            }
        };
        deadline = None;
        batch.lost = batch.lost.saturating_add(missed.swap(0, Relaxed));
        let ok = batch.flush(dir, &mut file).is_ok();
        if !ok {
            // Keep a bounded batch for the next event or export. No retry timer.
            file = None;
        }
        error.store(!ok, Relaxed);
        if let Some(ack) = ack {
            let _ = ack.send(ok);
        }
        if stop {
            break;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    Week,
    All,
}

#[derive(Debug, Default)]
pub enum Export {
    #[default]
    Idle,
    Busy,
    Saved(PathBuf, u64),
    Exists,
    Failed,
}

#[derive(Debug)]
pub struct Options {
    pub period: Period,
    pub rustyfiles: bool,
    pub export: Export,
}

impl Default for Options {
    fn default() -> Self {
        Self { period: Period::Week, rustyfiles: true, export: Export::Idle }
    }
}
