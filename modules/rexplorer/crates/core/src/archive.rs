// Smooth Liquid edition. Modified by Startupingarage on 2026-12-27. See ORIGIN.md.
//! Liquid delegates RAR files to their Windows association. The MIT
//! directory and ZIP handling stay intact. No UnRAR library is linked.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{E_FAIL, ERROR_INVALID_PASSWORD, ERROR_NOT_AUTHENTICATED};
use windows::core::{Error, HRESULT, Result};

/// The archive needs a password and none is known for it.
pub const E_PASSWORD_MISSING: HRESULT = ERROR_NOT_AUTHENTICATED.to_hresult();
/// The password known for the archive is not its password.
pub const E_PASSWORD_WRONG: HRESULT = ERROR_INVALID_PASSWORD.to_hresult();

/// A password typed for an archive. It lives only in memory and is overwritten with zeros when dropped.
pub struct Password(Vec<u16>);

impl Password {
    /// Takes the UTF-16 text (no terminator) as it is, without a copy.
    pub fn from_wide(text: Vec<u16>) -> Password {
        Password(text)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text as UTF-8 in a buffer sized once, so growing it leaves no copy behind; the caller zeroes it.
    pub fn utf8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.0.len() * 3);
        for c in char::decode_utf16(self.0.iter().copied()) {
            out.extend_from_slice(c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut [0; 4]).as_bytes());
        }
        out
    }
}

fn wipe<T: Default>(v: &mut [T]) {
    for x in v.iter_mut() {
        // Volatile, so the compiler cannot drop the writes to memory about to be freed.
        unsafe { std::ptr::write_volatile(x, T::default()) };
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// Passwords typed for archives in this session, by archive path. Never written anywhere.
static PASSWORDS: Mutex<Vec<(PathBuf, Password)>> = Mutex::new(Vec::new());

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// Remembers `password` for `archive` until `forget_password` (or the end of the process).
pub fn set_password(archive: &Path, password: Password) {
    let mut all = PASSWORDS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(a, _)| !same(a, archive));
    all.push((archive.to_path_buf(), password));
}

/// Drops (and zeroes) the password known for `archive`.
pub fn forget_password(archive: &Path) {
    PASSWORDS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(a, _)| !same(a, archive));
}

/// Drops every password; on exit.
pub fn forget_passwords() {
    PASSWORDS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// Some(wrong) when `e` means `archive` needs a password: none was known, or (`wrong`) the known one was refused.
pub fn password_needed(e: &Error) -> Option<bool> {
    match e.code() {
        c if c == E_PASSWORD_MISSING => Some(false),
        c if c == E_PASSWORD_WRONG => Some(true),
        _ => None,
    }
}

pub fn is_solid(_: &Path) -> bool { false }

/// One archive member. `path` uses backslashes, without leading or trailing separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub name: String,
    /// Directory part of `path`; "" at the root.
    pub parent: String,
    pub is_dir: bool,
    pub size: u64,
    /// unrar's FileHeader does not expose the packed size, so this is always 0.
    pub packed: u64,
    pub dos_time: u32,
}
pub(crate) fn escapes(path: &str) -> bool {
    path.contains(':')
        // A line break in a folder name would add lines to the files that list places (recent.txt).
        || path.chars().any(char::is_control)
        || path.split('\\').any(|c| c.trim_end_matches(['.', ' ']).is_empty() || c.ends_with(['.', ' ']) || is_device_name(c))
}
/// A DOS device name, with or without an extension (CON, com1.jpg, CONIN$): Windows opens the device, not a file.
pub(crate) fn is_device_name(c: &str) -> bool {
    const DEVICES: [&str; 8] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$", "KEYBD$"];
    let base = c.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    let numbered = (base.starts_with("COM") || base.starts_with("LPT"))
        && base[3..].chars().count() == 1
        && base[3..].chars().all(|d| d.is_ascii_digit() || matches!(d, '¹' | '²' | '³'));
    DEVICES.contains(&base.as_str()) || numbered
}

pub fn is_rar(_: &Path) -> bool { false }
fn external() -> Error { Error::new(E_FAIL, "Open RAR files in the associated Windows application") }
pub fn list(_: &Path) -> Result<Vec<Entry>> { Err(external()) }
pub fn extract(_: &Path, _: &str, _: &Path) -> Result<PathBuf> { Err(external()) }
pub fn extract_all(_: &Path, _: &Path) -> Result<()> { Err(external()) }
pub fn children<'a>(entries: &'a [Entry], parent: &str) -> Vec<&'a Entry> {
    entries.iter().filter(|e| e.parent.eq_ignore_ascii_case(parent)).collect()
}
pub fn dos_time_to_systemtime(dos: u32) -> Option<SystemTime> {
    let (date, time) = (dos >> 16, dos & 0xFFFF);
    let (y, m, d) = (1980 + (date >> 9) as i64, ((date >> 5) & 15) as i64, (date & 31) as i64);
    let (h, mi, s) = ((time >> 11) as u64, ((time >> 5) & 63) as u64, ((time & 31) * 2) as u64);
    if !(1..=12).contains(&m) || d == 0 || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let secs = u64::try_from(days).ok()? * 86400 + h * 3600 + mi * 60 + s;
    Some(UNIX_EPOCH + Duration::from_secs(secs))
}
