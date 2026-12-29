// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Fixed-size circular journal, owned exclusively by the background writer.
//! No names, arbitrary strings, frame samples, or per-operation file activity.
use super::{crc32, Event};
use smooth_core::release::Version;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

const NAME: &str = "diagnostics-v1.bin";
const WIDTH: usize = 32;
pub(super) const CAPACITY: usize = 32_768;
pub(super) const LIMIT: usize = WIDTH * CAPACITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub at: i64,
    pub version: Version,
    pub event: Event,
    pub value: u32,
    pub count: u32,
}

impl Entry {
    pub fn new(at: i64, event: Event, value: u32) -> Self {
        Self { at, version: Version::own(), event, value, count: 1 }
    }
    fn encode(self, sequence: u32) -> [u8; WIDTH] {
        let mut bytes = [0; WIDTH];
        bytes[..4].copy_from_slice(b"SLD1");
        bytes[4..8].copy_from_slice(&sequence.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.at.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.value.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.count.to_le_bytes());
        let Version(a, b, c) = self.version;
        bytes[24..28].copy_from_slice(&[a as u8, b as u8, c as u8, self.event as u8]);
        let crc = crc32(&bytes[..28]);
        bytes[28..].copy_from_slice(&crc.to_le_bytes());
        bytes
    }
    fn decode(bytes: &[u8]) -> Option<(u32, Self)> {
        if bytes.len() != WIDTH || &bytes[..4] != b"SLD1" || crc32(&bytes[..28]).to_le_bytes() != bytes[28..] {
            return None;
        }
        let seq = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
        let at = i64::from_le_bytes(bytes[8..16].try_into().ok()?);
        let value = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
        let count = u32::from_le_bytes(bytes[20..24].try_into().ok()?);
        let version = Version(bytes[24].into(), bytes[25].into(), bytes[26].into());
        let event = Event::decode(bytes[27])?;
        (count != 0 && (0..=253402300799).contains(&at)).then_some((seq, Self { at, version, event, value, count }))
    }
}

/// Do not follow a link to another file or reuse someone else's storage.
fn checked_file(dir: &Path, write: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    if write {
        options.write(true).create(true).truncate(false).share_mode(FILE_SHARE_READ.0);
    }
    let file = options.open(dir.join(NAME))?;
    let meta = file.metadata()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.map_err(io::Error::other)?;
    if !meta.is_file() || meta.len() > LIMIT as u64 || info.nNumberOfLinks != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

#[derive(Default)]
pub(super) struct History {
    pub rows: Vec<Entry>,
    pub damaged: usize,
    pub wrapped: bool,
}

fn scan(file: &mut File, mut visit: impl FnMut(Entry)) -> io::Result<(u32, usize)> {
    let mut data = Vec::with_capacity(file.metadata()?.len().min(LIMIT as u64) as usize + 1);
    file.take((LIMIT + 1) as u64).read_to_end(&mut data)?;
    if data.len() > LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut next = 0;
    let mut damaged = 0;
    for (slot, frame) in data.chunks(WIDTH).enumerate() {
        let Some((seq, row)) = Entry::decode(frame).filter(|(seq, _)| *seq as usize % CAPACITY == slot) else {
            damaged += 1;
            continue;
        };
        next = next.max(seq.saturating_add(1));
        visit(row);
    }
    if next == 0 && !data.is_empty() && !data.starts_with(b"SLD1") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((next, damaged))
}

pub(super) fn read(dir: &Path) -> io::Result<History> {
    let mut file = match checked_file(dir, false) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(History::default()),
        Err(e) => return Err(e),
    };
    let mut rows = Vec::new();
    let (next, damaged) = scan(&mut file, |r| rows.push(r))?;
    // Preserve insertion order for same-second events split by a wrap.
    if next as usize > CAPACITY && rows.len() == CAPACITY {
        rows.rotate_left(next as usize % CAPACITY);
    }
    Ok(History { rows, damaged, wrapped: next as usize > CAPACITY })
}

pub(super) struct Journal {
    file: File,
    next: u32,
}

impl Journal {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let mut file = checked_file(dir, true)?;
        let (next, _) = scan(&mut file, |_| {})?;
        Ok(Self { file, next })
    }

    /// One contiguous write per batch unless it crosses the end of the ring.
    pub fn append(&mut self, mut rows: &[Entry]) -> io::Result<()> {
        while !rows.is_empty() {
            let at = self.next as usize % CAPACITY;
            let n = rows.len().min(CAPACITY - at);
            let end = self.next.checked_add(n as u32).ok_or(io::ErrorKind::InvalidData)?;
            let mut buf = Vec::with_capacity(n * WIDTH);
            for (entry, seq) in rows[..n].iter().zip(self.next..end) {
                buf.extend_from_slice(&entry.encode(seq));
            }
            self.file.seek(SeekFrom::Start((at * WIDTH) as u64))?;
            self.file.write_all(&buf)?;
            self.next = end;
            rows = &rows[n..];
        }
        Ok(())
    }
}
