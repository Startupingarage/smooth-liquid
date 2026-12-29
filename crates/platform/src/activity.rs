// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! Optional local modules. No service, process-wide priority or event history.
use notify::{
    event::{ModifyKind, RenameMode},
    Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::path::Path;
use std::sync::{Arc, Mutex};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END};

// The end marker must run on the very same thread, including during unwinding.
pub struct Background(std::marker::PhantomData<std::rc::Rc<()>>);
impl Background {
    pub fn enter(enabled: bool) -> Option<Self> {
        (enabled && unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) }.is_ok()).then(|| Self(std::marker::PhantomData))
    }
}
impl Drop for Background {
    fn drop(&mut self) {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Download {
    #[default]
    Waiting,
    Changed(String),
    Removed,
    Unavailable,
}

fn change(e: Event) -> Option<Download> {
    let removed = match e.kind {
        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Both)) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) => false,
        EventKind::Remove(_) => true,
        _ => return None,
    };
    let name = e.paths.last()?.file_name()?.to_string_lossy();
    let lower = name.to_ascii_lowercase();
    if name.starts_with('.')
        || name.starts_with("~$")
        || lower == "desktop.ini"
        || lower == "thumbs.db"
        || [".part", ".tmp", ".crdownload", ".download", ".partial"].iter().any(|suffix| lower.ends_with(suffix))
    {
        return None;
    }
    Some(if removed { Download::Removed } else { Download::Changed(name.into_owned()) })
}

/// Only the newest basename is retained. The callback never wakes the UI;
/// the open Home panel reads this single slot at most once per refresh.
pub struct Downloads {
    _watch: RecommendedWatcher,
    last: Arc<Mutex<Download>>,
}
impl Downloads {
    pub fn start(path: &Path) -> Option<Self> {
        let last = Arc::new(Mutex::new(Download::Waiting));
        let output = last.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            if let Some(item) = event.map_or(Some(Download::Unavailable), change) {
                if let Ok(mut slot) = output.lock() {
                    *slot = item;
                }
            }
        })
        .ok()?;
        watcher.watch(path, RecursiveMode::NonRecursive).ok()?;
        Some(Self { _watch: watcher, last })
    }

    pub fn latest(&self) -> Download {
        self.last.lock().map(|s| s.clone()).unwrap_or(Download::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn download_filters_temporary_files_and_keeps_only_final_name() {
        let e = Event::new(EventKind::Create(notify::event::CreateKind::File)).add_path(r"C:\demo\file.iso.crdownload".into());
        assert_eq!(change(e), None);
        let e = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both))).add_path(r"C:\demo\file.tmp".into()).add_path(r"C:\demo\готово.iso".into());
        assert_eq!(change(e), Some(Download::Changed("готово.iso".into())));
    }
    #[test]
    fn background_is_reversible_and_never_touches_ui() {
        std::thread::spawn(|| {
            assert!(Background::enter(false).is_none());
            let first = Background::enter(true).expect("enter");
            assert!(Background::enter(true).is_none());
            // Failed or disabled nested entries must not end the outer scope.
            assert!(Background::enter(false).is_none());
            assert!(Background::enter(true).is_none());
            drop(first);
            assert!(Background::enter(true).is_some());
        })
        .join()
        .unwrap();
    }
    #[test]
    #[ignore = "requires a dedicated scratch directory"]
    fn native_downloads_event() {
        let dir = std::env::var_os("SMOOTH_MODULE_TEST_DIR").map(std::path::PathBuf::from).unwrap();
        let downloads = Downloads::start(&dir).expect("folder watcher");
        let name = format!("sample-{}.txt", std::process::id());
        std::fs::File::create_new(dir.join(&name)).unwrap();
        for _ in 0..50 {
            if downloads.latest() == Download::Changed(name.clone()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        panic!("no event");
    }
}
