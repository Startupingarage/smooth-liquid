// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Build a shareable timeline on demand. No raw lines, paths, command lines,
//! file names, clipboard data, config, dumps or environment are serialized.
use super::{journal, zip, Entry, Event, Period};
use smooth_core::date::{Date, DAY};
use smooth_platform::util;
use std::fmt::Write as _;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

const RF_LIMIT: u64 = (1 << 20) + 4096;
const RF_DIR: &str = "modules/rustyfiles/profile";

#[derive(Clone, Copy)]
enum Source {
    Liquid(Entry),
    Native(&'static str),
}

fn clock(t: i64) -> String {
    format!("{} {:02}:{:02}:{:02}", Date::of(t).key(), t / 3600 % 24, t / 60 % 60, t % 60)
}

fn utc(prefix: &str) -> Option<i64> {
    // The RustyFiles env_logger uses RFC 3339, milliseconds, UTC. Reject
    // malformed dates and continuation lines instead of inventing a time.
    let bytes = prefix.as_bytes();
    if bytes.len() != 24
        || !bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            10 => *b == b'T',
            13 | 16 => *b == b':',
            19 => *b == b'.',
            23 => *b == b'Z',
            _ => b.is_ascii_digit(),
        })
    {
        return None;
    }
    let date = Date::parse(&prefix[..10])?;
    let hour: i64 = prefix[11..13].parse().ok()?;
    let min: i64 = prefix[14..16].parse().ok()?;
    let sec: i64 = prefix[17..19].parse().ok()?;
    if hour >= 24 || min >= 60 || sec >= 60 || date.y < 1970 {
        return None;
    }
    Some(date.at(hour * 60 + min) + sec)
}

fn native(line: &str) -> Option<(i64, &'static str)> {
    let (meta, message) = line.strip_prefix('[')?.split_once("] ")?;
    let mut parts = meta.split_ascii_whitespace();
    let at = utc(parts.next()?)?;
    let level = parts.next()?;
    let target = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let label = match (level, target) {
        ("INFO", "rustyfiles::start") if message == "Liquid appearance applied" => "rustyfiles.appearance_applied",
        ("INFO", "gpui_renderer_d3d11::hybrid") if message.starts_with("renderer mode set to Gpu") => "rustyfiles.renderer_gpu",
        ("INFO", "gpui_renderer_d3d11::hybrid") if message.starts_with("renderer mode set to Cpu") => "rustyfiles.renderer_cpu",
        ("ERROR", "gpui::asset_cache") => "rustyfiles.asset_error",
        ("ERROR", "gpui::window") => "rustyfiles.window_error",
        ("ERROR", name) if name.starts_with("gpui_renderer") => "rustyfiles.renderer_error",
        ("WARN", name) if name.starts_with("gpui_renderer") => "rustyfiles.renderer_warning",
        ("ERROR", _) => "rustyfiles.error",
        ("WARN", _) => "rustyfiles.warning",
        _ => return None,
    };
    Some((at, label))
}

/// Read only small, known regular files. Failed or unsupported sources
/// are explicitly marked in the archive instead of failing the whole export.
fn read_small(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let f = File::options().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path)?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buf = Vec::with_capacity(meta.len() as usize + 1);
    f.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(buf)
}

fn last_fault(dir: &Path) -> Option<(i64, &'static str)> {
    let buf = read_small(&dir.join("panel-health.txt"), 256).ok()?;
    let mut parts = std::str::from_utf8(&buf).ok()?.split_ascii_whitespace();
    let at = parts.next()?.parse().ok()?;
    parts.next()?;
    (parts.next()? == "ui-timeout").then_some((at, "panel.watchdog_timeout"))
}

pub(super) fn report(dir: &Path, period: Period, include_rf: bool, now: i64) -> io::Result<String> {
    let from = match period {
        Period::Week => now.saturating_sub(7 * DAY).max(0),
        Period::All => 0,
    };
    let inside = |at: i64| (from..=now).contains(&at);
    let history = journal::read(dir)?;
    let mut rows: Vec<_> = history.rows.into_iter().filter(|r| inside(r.at)).map(|r| (r.at, Source::Liquid(r))).collect();
    let mut out = String::new();
    let interval = match period {
        Period::Week => "last 7 days (168 hours)",
        Period::All => "all retained history",
    };
    let _ = writeln!(out, "{} {} | Local diagnostics v1\r\nExported {} UTC | {interval}\r", smooth_core::APP, env!("CARGO_PKG_VERSION"), clock(now));
    let _ = writeln!(out, "Journal limit {} bytes | Wrapped {} | Invalid slots skipped {}\r", journal::LIMIT, history.wrapped, history.damaged);
    if let Some((at, label)) = last_fault(dir).filter(|(at, _)| inside(*at)) {
        rows.push((at, Source::Native(label)));
    }
    if include_rf {
        let rf = dir.join(RF_DIR);
        let mut sources = 0;
        let mut unreadable = 0;
        for name in ["rustyfiles.log.old", "rustyfiles.log"] {
            match read_small(&rf.join(name), RF_LIMIT) {
                Ok(data) => {
                    sources += 1;
                    for line in data.split(|b| *b == b'\n') {
                        let Some((at, kind)) = std::str::from_utf8(line).ok().and_then(|l| native(l.trim_end_matches('\r'))) else { continue };
                        if inside(at) {
                            rows.push((at, Source::Native(kind)));
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => unreadable += 1,
            }
        }
        // A crash dump may contain private information. Never open it.
        if let Some(at) = modified(&rf.join("crash.log")).filter(|t| inside(*t)) {
            rows.push((at, Source::Native("rustyfiles.last_crash_log_change")));
        }
        let _ = writeln!(out, "RustyFiles native logs read {sources} | Unavailable {unreadable} | Only known event categories included\r");
    } else {
        out.push_str("RustyFiles native logs excluded\r\n");
    }
    rows.sort_by_key(|r| r.0);
    let _ = writeln!(out, "Rows {} | UTC | version or source | event | optional error code, peak time or occurrence count\r", rows.len());
    out.push_str("Repeated Liquid events are grouped for up to 60 s and dated by the last occurrence.\r\n\r\n");
    for (at, item) in rows {
        let _ = write!(out, "{}Z  ", clock(at));
        match item {
            Source::Native(kind) => {
                let _ = write!(out, "native   {kind}");
            }
            Source::Liquid(row) => {
                let _ = write!(out, "{:<8} {}", row.version.to_string(), row.event.label());
                if row.event.timed() {
                    let _ = write!(out, " peak_ms={}", row.value);
                } else if row.event == Event::Lost {
                    let _ = write!(out, " dropped={}", row.value);
                } else if matches!(row.event, Event::Error | Event::RfFault | Event::RfSpawn) && row.value != 0 {
                    let _ = write!(out, " code=0x{:08X}", row.value);
                }
                if row.count > 1 {
                    let _ = write!(out, " count={}", row.count);
                }
            }
        }
        out.push_str("\r\n");
    }
    Ok(out)
}

fn modified(path: &Path) -> Option<i64> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Some(meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}

pub(super) fn filename(period: Period, now: i64) -> String {
    let when = clock(now).replace(' ', "_").replace(':', "");
    let range = match period {
        Period::Week => "7d",
        Period::All => "all",
    };
    format!("Smooth-Liquid-{when}-{range}.zip")
}

pub(super) fn save(dir: &Path, target: &Path, period: Period, include_rf: bool) -> io::Result<u64> {
    if !target.is_absolute() || !target.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("zip")) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let now = util::now();
    let text = report(dir, period, include_rf, now)?;
    let bytes = zip::archive(&text, util::to_local(now));
    // Never truncate an existing path, even if it appeared after the dialog.
    let mut f = OpenOptions::new().create_new(true).write(true).share_mode(0).open(target)?;
    f.write_all(&bytes)?;
    f.flush()?;
    Ok(bytes.len() as u64)
}
