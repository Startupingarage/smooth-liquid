// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Read-only Steam library and update status. Never traverse the game trees.
use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{Duration, Instant, SystemTime};
use steamlocate::{Library, SteamDir};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    pub library: char,
    pub target: char,
    pub free: u64,
    pub total: u64,
}

impl Storage {
    pub fn redirected(&self) -> bool {
        self.library != self.target
    }
    pub fn low(&self) -> bool {
        self.total > 0 && self.free < self.total / 10
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub libraries: usize,
    pub apps: usize,
    pub storage: Option<Storage>,
    pub update: Option<(String, Stage)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Download,
    Prepare,
    Verify,
    Install,
}

fn drive(p: &Path) -> Option<char> {
    let Some(Component::Prefix(prefix)) = p.components().next() else { return None };
    match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some((letter as char).to_ascii_uppercase()),
        _ => None,
    }
}

fn storage(root: &Path, fixed: &[char]) -> Option<Storage> {
    let library = drive(root)?;
    let dir = root.join("steamapps").join("downloading");
    let physical = match dir.canonicalize() {
        Ok(p) => p,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && dir.symlink_metadata().is_err() => dir.parent()?.canonicalize().ok()?,
        _ => return None,
    };
    let target = drive(&physical)?;
    if !fixed.contains(&target) {
        return None;
    }
    let (mut free, mut total) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(physical.as_os_str()), Some(&mut free), Some(&mut total), None).ok()? };
    Some(Storage { library, target, free, total })
}

// Read backwards so stopped/finished jobs supersede earlier activity. Ignore
// unrelated messages; Steam may update multiple applications in the same log.
fn stage(text: &str) -> Option<(u32, Stage)> {
    let mut seen = HashSet::new();
    for line in text.lines().rev() {
        let Some((_, entry)) = line.split_once("] AppID ") else { continue };
        let Some((id, msg)) = entry.split_once(' ') else { continue };
        let Ok(id) = id.parse::<u32>() else { continue };
        if msg.starts_with("update canceled") || msg.starts_with("scheduler finished") || msg.starts_with("finished update") {
            seen.insert(id);
            continue;
        }
        let Some(flags) = msg.strip_prefix("App update changed : ") else { continue };
        if !seen.insert(id) || !flags.contains("Running Update") || flags.contains("Stopping") || flags.contains("Paused") {
            continue;
        }
        let status = if flags.contains("Downloading") {
            Stage::Download
        } else if flags.contains("Verifying") || flags.contains("Validating") {
            Stage::Verify
        } else if flags.contains("Committing") {
            Stage::Install
        } else {
            Stage::Prepare
        };
        return Some((id, status));
    }
    None
}

// Do not attribute a running install to a different Steam library if its
// manifest has not been created yet. While idle, prefer redirected staging.
fn select_space<'a>(id: Option<u32>, libraries: impl Iterator<Item = (&'a [u32], Option<&'a Storage>)>) -> Option<Storage> {
    if let Some(id) = id {
        let mut owners = libraries.filter(|(ids, _)| ids.contains(&id));
        let (_, space) = owners.next()?;
        if owners.next().is_some() {
            return None;
        }
        return space.cloned();
    }
    libraries.filter_map(|(_, data)| data).min_by_key(|s| (!s.redirected(), s.free)).cloned()
}

#[derive(Default)]
pub struct Client {
    root: PathBuf,
    libraries: Vec<Library>,
    catalog_at: Option<Instant>,
    log_stamp: Option<(SystemTime, u64)>,
    active: Option<(u32, String, Stage)>,
    available: Vec<Option<Storage>>,
    apps: usize,
}

impl Client {
    pub fn locate() -> Option<Self> {
        let home = crate::util::reg_text(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")
            .map(PathBuf::from)
            .filter(|p| drive(p).is_some() && p.is_dir())
            .or_else(|| SteamDir::locate().ok().map(|s| s.path().to_owned()))?;
        Some(Self { root: home, ..Default::default() })
    }

    fn catalog(&mut self) -> Option<()> {
        let dir = SteamDir::from_dir(&self.root).ok()?;
        let fixed = crate::stats::fixed();
        let mut paths = dir.library_paths().unwrap_or_default();
        paths.push(self.root.clone());
        let mut seen = HashSet::new();
        self.libraries = paths
            .into_iter()
            .filter(|p| p.is_absolute() && drive(p).is_some_and(|l| fixed.contains(&l)))
            .filter(|p| seen.insert(p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()))
            .filter_map(|p| Library::from_dir(&p).ok())
            .collect();
        if self.libraries.is_empty() {
            return None;
        }
        self.apps = self.libraries.iter().flat_map(|l| l.app_ids()).copied().filter(|&id| id != 228980).collect::<HashSet<_>>().len();
        self.available = self.libraries.iter().map(|l| storage(l.path(), &fixed)).collect();
        self.catalog_at = Some(Instant::now());
        self.log_stamp = None;
        Some(())
    }

    fn current(&mut self) -> Option<(u32, String, Stage)> {
        let log = self.root.join("logs/content_log.txt");
        let meta = log.metadata().ok()?;
        let now = meta.modified().ok()?;
        if now.elapsed().ok()? > Duration::from_secs(300) {
            return None;
        }
        let stamp = (now, meta.len());
        if self.log_stamp == Some(stamp) {
            return self.active.clone();
        }
        // Never load the whole log or retain its contents.
        const LIMIT: u64 = 64 * 1024;
        let mut f = std::fs::File::open(log).ok()?;
        f.seek(SeekFrom::Start(meta.len().saturating_sub(LIMIT))).ok()?;
        let mut tail = Vec::new();
        f.take(LIMIT).read_to_end(&mut tail).ok()?;
        self.log_stamp = Some(stamp);
        let (id, phase) = stage(&String::from_utf8_lossy(&tail))?;
        let name = self.libraries.iter().find_map(|l| l.app(id)?.ok()?.name).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("App {id}"));
        Some((id, name, phase))
    }

    pub fn read(&mut self) -> Option<Summary> {
        if self.catalog_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
            self.catalog()?;
        }
        self.active = self.current();
        let drives = self.libraries.iter().zip(&self.available).map(|(lib, space)| (lib.app_ids(), space.as_ref()));
        Some(Summary {
            libraries: self.libraries.len(),
            apps: self.apps,
            storage: select_space(self.active.as_ref().map(|a| a.0), drives),
            update: self.active.as_ref().map(|(_, name, phase)| (name.clone(), *phase)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_and_staging_do_not_survive_cancellation_or_commit() {
        let mut text = String::from("[t] AppID 30 App update changed : Running Update,Downloading,Staging,\n");
        assert_eq!(stage(&text), Some((30, Stage::Download)));
        text.push_str("[t] AppID 30 App update changed : Running Update,Staging,\n[t] AppID 12 scheduler finished\n");
        assert_eq!(stage(&text), Some((30, Stage::Prepare)));
        text.push_str("[t] AppID 30 App update changed : Running Update,Verifying Installed,\n");
        assert_eq!(stage(&text), Some((30, Stage::Verify)));
        text.push_str("[t] AppID 30 update canceled : Disk Full\n");
        assert_eq!(stage(&text), None);
        text.push_str("[t] AppID 12 App update changed : Running Update,Committing,\n");
        assert_eq!(stage(&text), Some((12, Stage::Install)));
        text.push_str("[t] AppID 12 App update changed : None\n");
        assert_eq!(stage(&text), None);
    }
    #[test]
    fn active_game_uses_its_own_staging_drive_or_none() {
        let a = Storage { library: 'C', target: 'C', free: 30, total: 100 };
        let b = Storage { library: 'D', target: 'E', free: 9, total: 100 };
        let libs = [(&[10, 12][..], Some(&a)), (&[11, 12][..], Some(&b)), (&[14][..], None)];
        assert_eq!(select_space(None, libs.into_iter()), Some(b.clone()));
        assert_eq!(select_space(Some(10), libs.into_iter()), Some(a.clone()));
        assert_eq!(select_space(Some(11), libs.into_iter()), Some(b.clone()));
        for id in [12, 13, 14] {
            assert!(select_space(Some(id), libs.into_iter()).is_none());
        }
    }
    #[test]
    fn canonical_letters_and_free_space_warning() {
        assert_eq!(drive(Path::new(r"\\?\e:\SteamLibrary")), Some('E'));
        assert_eq!(drive(Path::new(r"\\nas\Steam")), None);
        assert!(Storage { library: 'D', target: 'E', free: 41, total: 736 }.low());
        assert!(!Storage { library: 'D', target: 'E', free: 222, total: 465 }.low());
    }
    #[test]
    #[ignore = "read-only check against an installed Steam client"]
    fn native_steam_summary() {
        let mut client = Client::locate().unwrap();
        let state = client.read().unwrap();
        assert!(state.libraries > 0 && state.apps > 0);
        let d = state.storage.unwrap();
        eprintln!("Steam libraries={}, apps={}, staging {} -> {}, free {} GiB", state.libraries, state.apps, d.library, d.target, d.free >> 30);
        assert!(d.total > 0);
    }
}
