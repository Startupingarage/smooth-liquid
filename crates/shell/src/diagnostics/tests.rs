// Smooth Liquid. Added by Startupingarage on 2026-12-29.
use super::*;
use smooth_core::date::DAY;
use std::fs;
use std::sync::atomic::AtomicUsize;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Temp {
        static N: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("liquid-log-{}-{}-{}", std::process::id(), util::now(), N.fetch_add(1, Relaxed)));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }
    fn rf(&self) -> PathBuf {
        let path = self.0.join("modules/rustyfiles/profile");
        fs::create_dir_all(&path).unwrap();
        path
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        // Only this test's newly created, unique directory.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn unpack(bytes: &[u8]) -> String {
    let n = bytes.len();
    let word = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert_eq!(&bytes[n - 22..n - 18], b"PK\x05\x06");
    assert_eq!(&bytes[n - 14..n - 10], &[1, 0, 1, 0]);
    let central = word(n - 6);
    assert_eq!(&bytes[central..central + 4], b"PK\x01\x02");
    assert_eq!(central + word(n - 10), n - 22);
    assert_eq!(&bytes[4..30], &bytes[central + 6..central + 32]);
    assert_eq!(&bytes[30..45], b"diagnostics.txt");
    assert_eq!(&bytes[central + 46..n - 22], b"diagnostics.txt");
    assert_eq!(word(18), central - 45);
    let unzipped = miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes[45..central], word(22)).unwrap();
    assert_eq!(word(22), unzipped.len());
    assert_eq!(word(14), crc32(&unzipped) as usize);
    String::from_utf8(unzipped).unwrap()
}

#[test]
fn empty_and_standard_zip_are_portable() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    let root = Temp::new();
    let now = util::now();
    let name = report::filename(Period::Week, now);
    assert!(name.ends_with("-7d.zip") && !name.contains(':'));
    let zip = root.0.join(name);
    let size = report::save(&root.0, &zip, Period::Week, true).unwrap();
    let bytes = fs::read(&zip).unwrap();
    assert_eq!(size, bytes.len() as u64);
    assert!(unpack(&bytes).contains("Rows 0 "));
    assert_eq!(report::save(&root.0, &zip, Period::All, false).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&zip).unwrap(), bytes);
    assert!(report::save(&root.0, &root.0.join("sample.txt"), Period::Week, true).is_err());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
}

#[test]
fn ring_wraps_in_one_mib_and_appends_after_restart() {
    let root = Temp::new();
    assert_eq!(journal::LIMIT, 1 << 20);
    let entries = (1..=journal::CAPACITY + 77).map(|t| Entry::new(t as i64, Event::Resume, 0)).collect::<Vec<_>>();
    {
        let mut file = Journal::open(&root.0).unwrap();
        file.append(&entries[..1]).unwrap();
        let size = || fs::metadata(root.0.join("diagnostics-v1.bin")).unwrap().len();
        assert_eq!(size(), 32);
        for chunk in entries[1..].chunks(127) {
            file.append(chunk).unwrap();
        }
        assert_eq!(size(), 1 << 20);
        assert!(Journal::open(&root.0).is_err());
    }
    let mut again = Journal::open(&root.0).unwrap();
    again.append(&[Entry::new(100_000, Event::Exit, 0)]).unwrap();
    let snapshot = journal::read(&root.0).unwrap();
    assert!(snapshot.wrapped);
    assert_eq!(snapshot.damaged, 0);
    assert_eq!(snapshot.rows.len(), journal::CAPACITY);
    assert_eq!(snapshot.rows[0].at, 79);
    assert_eq!(snapshot.rows.last().unwrap().at, 100_000);
}

#[test]
fn incomplete_tail_and_corrupt_frames_never_expose_raw_data() {
    use std::io::Write;
    let root = Temp::new();
    let file = root.0.join("diagnostics-v1.bin");
    Journal::open(&root.0).unwrap().append(&[Entry::new(1, Event::Started, 0); 3]).unwrap();
    let mut data = fs::read(&file).unwrap();
    data[48..56].copy_from_slice(b"INJECTED");
    fs::write(&file, data).unwrap();
    fs::OpenOptions::new().append(true).open(&file).unwrap().write_all(b"stray").unwrap();
    assert_eq!(journal::read(&root.0).unwrap().damaged, 2);
    Journal::open(&root.0).unwrap().append(&[Entry::new(2, Event::Exit, 0)]).unwrap();
    let report = report::report(&root.0, Period::All, true, 10).unwrap();
    assert!(!report.contains("INJECTED"));
    assert!(report.contains("Rows 3 ") && report.contains("Invalid slots skipped 1"));
    assert_eq!(fs::metadata(file).unwrap().len(), 128);
}

#[test]
fn unrelated_or_linked_files_are_not_overwritten() {
    let root = Temp::new();
    let f = root.0.join("diagnostics-v1.bin");
    let other = root.0.join("user-data");
    fs::write(&other, b"other").unwrap();
    if fs::hard_link(&other, &f).is_ok() {
        assert!(Journal::open(&root.0).is_err());
        assert_eq!(fs::read(&other).unwrap(), b"other");
        fs::remove_file(&f).unwrap();
    }
    fs::write(&f, b"do not replace").unwrap();
    assert!(Journal::open(&root.0).is_err());
    assert_eq!(fs::read(&f).unwrap(), b"do not replace");
}

#[test]
fn one_burst_keeps_counts_and_peak_but_separates_exit_codes() {
    let root = Temp::new();
    let mut batch = Batch::default();
    for i in 0..100_000 {
        batch.push(Event::RfStart, i, 42);
    }
    for code in [1, 2, 1] {
        batch.push(Event::RfFault, code, 42);
    }
    assert_eq!(batch.rows.len(), 3);
    batch.flush(&root.0, &mut None).unwrap();
    let text = report::report(&root.0, Period::All, false, 45).unwrap();
    assert!(text.contains("peak_ms=99999 count=100000"));
    assert!(text.contains("code=0x00000001 count=2"));
    assert!(text.contains("code=0x00000002"));
    assert_eq!(fs::metadata(root.0.join("diagnostics-v1.bin")).unwrap().len(), 96);
}

#[test]
fn explicit_export_barrier_and_idle_worker() {
    let root = Temp::new();
    let (tx, rx) = mpsc::sync_channel(QUEUE_SIZE);
    let dir = root.0.clone();
    let t = std::thread::spawn(move || worker(rx, &dir, Duration::from_secs(60), &AtomicU32::new(0), &AtomicBool::new(false)));
    assert!(barrier(&tx, Duration::from_secs(2)));
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    tx.send(Packet::Row(Event::Ready, 49, 20)).unwrap();
    assert!(barrier(&tx, Duration::from_secs(2)));
    let file = root.0.join("diagnostics-v1.bin");
    let stamp = fs::metadata(&file).unwrap().modified().unwrap();
    assert_eq!(journal::read(&root.0).unwrap().rows[0].value, 49);
    for _ in 0..10 {
        assert!(barrier(&tx, Duration::from_secs(2)));
    }
    assert_eq!(fs::metadata(file).unwrap().modified().unwrap(), stamp);
    tx.send(Packet::Row(Event::Exit, 0, 21)).unwrap();
    drop(tx);
    t.join().unwrap();
    assert_eq!(journal::read(&root.0).unwrap().rows.len(), 2);
}

#[test]
fn overload_is_bounded_and_accounted_for() {
    let root = Temp::new();
    let mut batch = Batch::default();
    for i in 0..(QUEUE_SIZE as u32 + 9000) {
        batch.push(Event::RfFault, i, 1);
    }
    assert_eq!(batch.rows.len(), QUEUE_SIZE);
    assert_eq!(batch.lost, 9000);
    batch.flush(&root.0, &mut None).unwrap();
    let rows = journal::read(&root.0).unwrap().rows;
    assert_eq!(rows.len(), QUEUE_SIZE + 1);
    let last = *rows.last().unwrap();
    assert_eq!(last.event, Event::Lost);
    assert_eq!(last.value, 9000);
}

#[test]
fn seven_rolling_days_and_all_history_use_same_utc_filter_for_both_sources() {
    use smooth_core::date::Date;
    let root = Temp::new();
    let rf = root.rf();
    let now = Date::new(2026, 1, 5).at(12 * 60);
    let from = now - 7 * DAY;
    let rows = [Entry::new(from - 1, Event::Lost, 3), Entry::new(from, Event::Enabled, 0), Entry::new(now, Event::Protected, 0), Entry::new(now + 1, Event::SaveError, 0)];
    Journal::open(&root.0).unwrap().append(&rows).unwrap();
    fs::write(rf.join("rustyfiles.log.old"), "[2025-12-29T11:59:59.999Z WARN  rf_app] old\n[2025-12-29T12:00:00.000Z ERROR gpui::window] in range\r\n").unwrap();
    fs::write(rf.join("rustyfiles.log"), "[2026-01-05T12:00:00.000Z INFO  rustyfiles::start] Liquid appearance applied\n[2026-01-05T12:00:01.000Z ERROR test] future\n").unwrap();
    let week = report::report(&root.0, Period::Week, true, now).unwrap();
    let all = report::report(&root.0, Period::All, true, now).unwrap();
    for data in [&week, &all] {
        assert!(data.contains("rustyfiles.appearance_applied"));
        assert!(data.contains("rustyfiles.window_error"));
        assert!(data.contains("diagnostics.enabled") && data.contains("panel.watchdog_connected"));
        assert!(!data.contains("profile.save_failed") && !data.contains("rustyfiles.error"));
    }
    assert!(!week.contains("rustyfiles.warning") && !week.contains("diagnostics.skipped"));
    assert!(all.contains("rustyfiles.warning") && all.contains("diagnostics.skipped"));
    let no_rf = report::report(&root.0, Period::All, false, now).unwrap();
    assert!(!no_rf.contains("rustyfiles.") && no_rf.contains("Rows 3 "));
}

#[test]
fn raw_text_private_files_and_malformed_records_are_never_passed_through() {
    let root = Temp::new();
    let rf = root.rf();
    let sentinel = r"PERSONAL_SENTINEL C:\Users\Someone\Finance.msg example@example.invalid https://example.invalid/path?secret=VALUE";
    for path in ["config.toml", "screen.json", "stash.json", "crash.txt", "todos.json", "update.json"] {
        fs::write(root.0.join(path), sentinel).unwrap();
    }
    fs::write(rf.join("crash.log"), sentinel).unwrap();
    fs::write(root.0.join("panel-health.txt"), "13 1.0.0 ui-timeout").unwrap();
    fs::write(
        rf.join("rustyfiles.log"),
        format!(
            "[2024-02-29T21:16:01.999Z ERROR {sentinel}] text\n\
        [2024-03-01T22:43:32.123Z ERROR untrusted_category] {sentinel}\n\
        [2024-02-29T21:16:01.999Z WARN  gpui_renderer_d3d11] {sentinel}\n\
        [2024-02-29T21:16:01.999Z INFO  rustyfiles::start] {sentinel}\n\
        [2025-02-29T23:59:59.000Z ERROR gpui::window] bad date\n\
        [2024-03-01T24:00:00.000Z ERROR gpui::window] bad time\n\
        [2024-03-01T24:00:00.00čZ ERROR gpui::window] invalid chars\n\
        [2024-03-01T12:00:00.000Z ERROR gpui::asset_cache] {sentinel}\n\
        [2024-03-01T12:00:00.000Z INFO  gpui_renderer_d3d11::hybrid] renderer mode set to Gpu\n\
        {sentinel}\n"
        ),
    )
    .unwrap();
    let path = root.0.join("check.zip");
    report::save(&root.0, &path, Period::All, true).unwrap();
    let text = unpack(&fs::read(path).unwrap());
    for label in ["rustyfiles.error", "rustyfiles.renderer_warning", "rustyfiles.asset_error", "rustyfiles.renderer_gpu", "panel.watchdog_timeout"] {
        assert!(text.contains(label), "{label}");
    }
    for banned in ["rustyfiles.window_error", "PERSONAL", "Finance", "Users", "Someone", "untrusted_category", "secret", "mailto", "https", "example.invalid"] {
        assert!(!text.contains(banned), "{banned}");
    }
    fs::write(rf.join("rustyfiles.log.old"), vec![b'a'; (1 << 20) + 5000]).unwrap();
    assert!(report::report(&root.0, Period::All, true, util::now()).unwrap().contains("Unavailable 1"));
}

#[test]
fn default_is_local_and_user_opt_out_survives_reload() {
    use smooth_core::config::Config;
    let root = Temp::new();
    let path = root.0.join("config.toml");
    assert!(Config::load(&path).general.diagnostics);
    fs::write(&path, "[general]\nupdates = false\n").unwrap();
    let mut cfg = Config::load(&path);
    assert!(cfg.general.diagnostics);
    cfg.general.diagnostics = false;
    cfg.save(&path).unwrap();
    let reloaded = Config::load(&path);
    assert!(!reloaded.general.diagnostics);
    assert!(!reloaded.general.updates);
}

#[test]
fn failed_write_stays_bounded_and_can_retry_on_the_next_event() {
    let root = Temp::new();
    let dir = root.0.join("not-created");
    let mut batch = Batch::default();
    let mut file = None;
    batch.push(Event::GuardLost, 0, 110);
    assert!(batch.flush(&dir, &mut file).is_err());
    assert_eq!(batch.rows.len(), 1);
    fs::create_dir(&dir).unwrap();
    batch.push(Event::GuardLost, 0, 111);
    batch.flush(&dir, &mut file).unwrap();
    assert_eq!(journal::read(&dir).unwrap().rows[0].count, 2);
}

#[test]
fn unavailable_directory_does_not_accumulate_duplicate_loss_markers() {
    let dir = Temp::new();
    let mut batch = Batch::default();
    batch.push(Event::Ready, 64, 42);
    let mut file = None;
    for _ in 0..500 {
        batch.lost += 1;
        assert!(batch.flush(&dir.0.join("absent"), &mut file).is_err());
        assert_eq!(batch.rows.len(), 1);
    }
    batch.flush(&dir.0, &mut file).unwrap();
    let rows = journal::read(&dir.0).unwrap().rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].event, Event::Lost);
    assert_eq!(rows[1].value, 500);
}

/// Standalone, because process-wide I/O counters include other running tests.
#[test]
#[ignore = "65 s standalone idle I/O measurement"]
fn measure_idle_io_and_export() {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};
    fn counters() -> IO_COUNTERS {
        let mut io = IO_COUNTERS::default();
        unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) }.unwrap();
        io
    }
    let root = Temp::new();
    let (tx, rx) = mpsc::sync_channel(QUEUE_SIZE);
    let dir = root.0.clone();
    let t = std::thread::spawn(move || worker(rx, &dir, DELAY, &AtomicU32::new(0), &AtomicBool::new(false)));
    tx.send(Packet::Row(Event::Ready, 42, util::now())).unwrap();
    assert!(barrier(&tx, Duration::from_secs(3)));
    let before = counters();
    std::thread::sleep(DELAY + Duration::from_secs(5));
    let after = counters();
    drop(tx);
    t.join().unwrap();
    let ops = after.WriteOperationCount - before.WriteOperationCount;
    let bytes = after.WriteTransferCount - before.WriteTransferCount;
    println!("PERF idle over 65 s writes={ops} bytes={bytes}");
    assert_eq!((ops, bytes), (0, 0));
    let now = util::now();
    let entries = (1..=3000).map(|t| Entry::new(now - t * DAY / 100, Event::RfStart, (t % 919) as u32)).collect::<Vec<_>>();
    Journal::open(&root.0).unwrap().append(&entries).unwrap();
    for period in [Period::Week, Period::All] {
        let dest = root.0.join(format!("{period:?}.zip"));
        let start = Instant::now();
        let size = report::save(&root.0, &dest, period, false).unwrap();
        println!("PERF 30 days x 100 events {period:?} zip={size} bytes elapsed={:?}", start.elapsed());
        assert!(unpack(&fs::read(dest).unwrap()).contains("peak_ms="));
    }
}
