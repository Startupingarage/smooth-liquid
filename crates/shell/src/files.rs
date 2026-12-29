// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! File panel. No indexer: a request owns a short-lived worker and, when needed,
//! one low-priority child. Closing the panel invalidates outstanding replies.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::{Field, What};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_platform::scan::run;
use smooth_platform::util;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
#[cfg(test)]
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};
use windows::Win32::UI::Shell::*;

mod rustyfiles;
use crate::diagnostics::{self, Event as Log};

const MAX_ROWS: usize = 96;
type Outcome<T> = Result<T, &'static str>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Downloads,
    Desktop,
    Documents,
    Drives,
    Folder(PathBuf),
}

impl Place {
    pub(crate) fn path(&self) -> Outcome<PathBuf> {
        let id = match self {
            Self::Folder(path) => return Ok(path.clone()),
            Self::Drives => return Ok(PathBuf::new()),
            Self::Downloads => &FOLDERID_Downloads,
            Self::Desktop => &FOLDERID_Desktop,
            Self::Documents => &FOLDERID_Documents,
        };
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.ok().map(util::take).filter(|s| !s.is_empty()).map(PathBuf::from).ok_or("Cannot read this folder")
    }

    pub fn title(&self) -> String {
        match self {
            Self::Downloads => tr("Downloads").into(),
            Self::Desktop => tr("Desktop").into(),
            Self::Documents => tr("Documents").into(),
            Self::Drives => tr("Drives").into(),
            Self::Folder(p) => p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned(),
        }
    }
}

#[derive(Clone)]
pub enum Action {
    Launch,
    Downloads,
    Visit(Place),
    History(bool),
    Inspect(PathBuf),
    Up,
    Refresh,
    Usage,
    Window,
    Select(PathBuf),
}

pub struct Row {
    pub path: PathBuf,
    pub directory: bool,
    pub bytes: Option<u64>,
}

#[derive(Default)]
pub struct Listing {
    pub rows: Vec<Row>,
    pub total: Option<u64>,
    pub limited: bool,
}

#[derive(Default)]
pub struct Drawer {
    pub place: Place,
    pub path: PathBuf,
    pub listing: Listing,
    pub selected: Option<PathBuf>,
    back: Vec<Place>,
    forward: Vec<Place>,
    pub usage: bool,
    pub busy: bool,
    pub error: Option<&'static str>,
    pub serial: u64,
    cancel: Option<Arc<AtomicBool>>,
}

pub struct Reply {
    serial: u64,
    path: PathBuf,
    result: Outcome<Listing>,
}

impl Drawer {
    fn visit(&mut self, place: Place) {
        if self.place != place {
            if self.back.len() == 32 {
                self.back.remove(0);
            }
            self.back.push(std::mem::replace(&mut self.place, place));
            self.forward.clear();
        }
    }

    fn history(&mut self, forward: bool) -> bool {
        let (src, dst) = if forward { (&mut self.forward, &mut self.back) } else { (&mut self.back, &mut self.forward) };
        let Some(next) = src.pop() else { return false };
        dst.push(std::mem::replace(&mut self.place, next));
        true
    }

    pub fn can_go(&self, forward: bool) -> bool {
        if forward {
            !self.forward.is_empty()
        } else {
            !self.back.is_empty()
        }
    }

    fn invalidate(&mut self) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Relaxed);
        }
        self.serial = self.serial.wrapping_add(1);
        self.error = None;
        self.selected = None;
        self.listing = Listing::default();
    }
    fn accept(&mut self, reply: Reply) -> bool {
        if reply.serial != self.serial || !self.busy {
            return false;
        }
        self.busy = false;
        self.cancel = None;
        self.path = reply.path;
        match reply.result {
            Ok(listing) => self.listing = listing,
            Err(error) => self.error = Some(error),
        }
        true
    }
}

impl Drop for Drawer {
    fn drop(&mut self) {
        self.invalidate();
    }
}

impl App {
    pub fn leave_files(&mut self) {
        self.cancel(Tick::Browse);
        let d = &mut self.st.files;
        d.invalidate();
        d.busy = false;
        d.usage = false;
        d.back.clear();
        d.forward.clear();
        self.st.drafts.remove(&Field::Filename);
    }

    pub fn queue_files(&mut self, delay: u64) {
        let d = &mut self.st.files;
        d.invalidate();
        d.busy = true;
        self.focus = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Browse, delay);
    }

    pub fn browse(&mut self) {
        if self.panel() != Some(&What::Files) {
            return;
        }
        let query = self.st.draft(Field::Filename).trim().to_owned();
        let d = &mut self.st.files;
        let tools = self.st.cfg.modules.clone();
        let (serial, place, usage) = (d.serial, d.place.clone(), d.usage && tools.dust);
        let flag = Arc::new(AtomicBool::new(false));
        d.cancel = Some(flag.clone());
        let link = self.link.clone();
        util::thread("liquid-files", move || {
            let mut path = PathBuf::new();
            let result = place.path().and_then(|resolved| {
                path = resolved;
                if place == Place::Drives {
                    Ok(drives())
                } else if usage {
                    analyze(&path, &flag)
                } else if tools.fd && !query.is_empty() {
                    search(&path, &query, tools.show_hidden, &flag)
                } else {
                    list(&path, tools.newest || place == Place::Downloads, tools.show_hidden, &query, &flag)
                }
            });
            if !flag.load(Relaxed) {
                if result.is_err() {
                    let event = if usage { Log::UsageError } else if tools.fd && !query.is_empty() { Log::SearchError } else { Log::ListError };
                    event.record();
                }
                link.send(Msg::FilePanel(Reply { serial, path, result }));
            }
        });
    }

    pub fn file_reply(&mut self, reply: Reply) {
        if self.panel() == Some(&What::Files) && self.st.files.accept(reply) {
            self.dirty |= topic::VIEW;
        }
    }

    pub fn file_action(&mut self, action: Action) {
        if matches!(action, Action::Downloads) {
            return self.launch_window(Manager::Folder(Place::Downloads), true);
        }
        if matches!(action, Action::Launch) {
            return self.open_files(None);
        }
        if self.panel() != Some(&What::Files) {
            return;
        }
        let d = &mut self.st.files;
        let switching_usage = matches!(action, Action::Usage);
        match action {
            Action::Launch | Action::Downloads => return,
            Action::Window | Action::Select(_) => {
                let cmd = match &action {
                    Action::Select(p) => Manager::Select(p.clone()),
                    _ if d.place == Place::Drives => Manager::Computer,
                    _ => Manager::Folder(d.place.clone()),
                };
                self.launch_window(cmd, self.st.cfg.modules.preview_in_rustyfiles);
                return;
            }
            Action::Inspect(p) => {
                if !d.listing.rows.iter().any(|r| r.path == p && !r.directory) {
                    return;
                }
                d.selected = (d.selected.as_ref() != Some(&p)).then_some(p);
                self.dirty |= topic::VIEW;
                return;
            }
            Action::Refresh => return self.queue_files(0),
            Action::Visit(place) => d.visit(place),
            Action::History(forward) => {
                if !d.history(forward) {
                    return;
                }
            }
            Action::Up => {
                let parent = d.path.parent().map_or(Place::Drives, |p| Place::Folder(p.into()));
                d.visit(parent);
            }
            Action::Usage => {
                if !self.st.cfg.modules.dust || d.path.parent().is_none() {
                    return;
                }
                d.usage = !d.usage;
            }
        }
        if !switching_usage {
            d.path.clear();
            d.usage = false;
        }
        self.st.drafts.insert(Field::Filename, TextBox::default());
        let edit = d.place != Place::Drives && !d.usage;
        self.set_field(edit.then_some(Field::Filename));
        self.queue_files(0);
    }
}

pub(crate) fn drives() -> Listing {
    let mask = unsafe { GetLogicalDrives() };
    let mut listing = Listing::default();
    for letter in b'A'..=b'Z' {
        if mask & (1 << (letter - b'A')) == 0 {
            continue;
        }
        let root = [letter as u16, 58, 92, 0];
        // Do not probe a network share or wake a CD drive.
        if matches!(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }, 2 | 3 | 6) {
            listing.rows.push(Row { path: format!("{}:\\", letter as char).into(), directory: true, bytes: None });
        }
    }
    listing
}

fn shown(attrs: u32, hidden: bool) -> bool {
    attrs & FILE_ATTRIBUTE_SYSTEM.0 == 0 && (hidden || attrs & FILE_ATTRIBUTE_HIDDEN.0 == 0)
}

// Enumerate direct children on the worker. Keep the native filename for
// opening, use a lossy copy only for case-insensitive filtering and sorting.
fn list(path: &Path, recent: bool, hidden: bool, query: &str, cancel: &AtomicBool) -> Outcome<Listing> {
    list_filtered(path,recent,hidden,query,cancel,|_|true,MAX_ROWS)
}

pub(crate) fn list_filtered(path: &Path, recent: bool, hidden: bool, query: &str, cancel: &AtomicBool, include: fn(&Path)->bool, max:usize) -> Outcome<Listing> {
    if cancel.load(Relaxed) {
        return Err("Cancelled");
    }
    let err = "Cannot read this folder";
    let entries = fs::read_dir(path).map_err(|_| err)?;
    let filter = query.to_lowercase();
    let mut rows = Vec::new();
    let mut limited = false;
    for (i, entry) in entries.enumerate() {
        if cancel.load(Relaxed) {
            return Err("Cancelled");
        }
        if i >= 4096 {
            limited = true;
            break;
        }
        let Ok(entry) = entry else {
            limited = true;
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !name.contains(&filter) {
            continue;
        }
        let item = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if !shown(meta.file_attributes(), hidden) {
            continue;
        }
        let directory = meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        if !directory && !include(&item) { continue; }
        rows.push((meta.last_write_time(), name, Row { path: item, directory, bytes: (!directory).then_some(meta.len()) }));
    }
    rows.sort_unstable_by(|a, b| {
        let first = if recent { b.0.cmp(&a.0) } else { b.2.directory.cmp(&a.2.directory) };
        first.then_with(|| a.1.cmp(&b.1))
    });
    limited |= rows.len() > max;
    Ok(Listing { rows: rows.into_iter().take(max).map(|(_, _, e)| e).collect(), limited, total: None })
}

// The single Liquid release carries all tools. Extract just the requested
// program, on its worker, never during login or while opening Settings.
#[derive(Clone, Copy)]
enum Tool {
    Fd,
    Dust,
}

struct ToolImage {
    name: &'static str,
    sha: &'static str,
    data: &'static [u8],
    unpacked_len: usize,
    license: &'static str,
}

impl ToolImage {
    fn bytes(&self) -> Outcome<Vec<u8>> {
        let len = self.unpacked_len;
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(self.data, len).map_err(|_| "File module missing or changed")?;
        if raw.len() != len {
            return Err("File module missing or changed");
        }
        Ok(raw)
    }
}

impl Tool {
    fn image(self) -> ToolImage {
        match self {
            Self::Fd => ToolImage {
                name: "fd",
                sha: "2fe8ed92c57e0d1b3a84b66cf69ec8fac15330d0012147a64b4be521bbddfa83",
                data: include_bytes!("../../../bundled/fd/fd.deflate"),
                unpacked_len: 4_163_584,
                license: concat!(include_str!("../../../bundled/fd/LICENSE-MIT"), "\n", include_str!("../../../bundled/fd/LICENSE-APACHE")),
            },
            Self::Dust => ToolImage {
                name: "dust",
                sha: "e2e5f2be765d11245e0422a9ff9b6d7c7fb0ddf16ad28426142f1ac3f054e923",
                data: include_bytes!("../../../bundled/dust/dust.deflate"),
                unpacked_len: 2_610_176,
                license: include_str!("../../../bundled/dust/LICENSE"),
            },
        }
    }
}

fn program_in(tool: Tool, root: &Path) -> Outcome<Command> {
    use smooth_core::store::write_atomic;
    static EXTRACT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _locked = EXTRACT.lock().unwrap_or_else(|e| e.into_inner());
    let image = tool.image();
    let ToolImage { name, sha, license, .. } = image;
    let err = "File module missing or changed";
    if !root.is_absolute() {
        return Err(err);
    }
    let dir = root.join(name).join(&sha[..16]);
    let path = dir.join(format!("{name}.exe"));
    if !path.try_exists().map_err(|_| err)? {
        let data = image.bytes()?;
        if util::sha256(&data) != sha {
            return Err(err);
        }
        write_atomic(&dir.join("LICENSE.txt"), license.as_bytes()).map_err(|_| err)?;
        write_atomic(&path, &data).map_err(|_| err)?;
    }
    let meta = fs::symlink_metadata(&path).map_err(|_| err)?;
    if !meta.is_file() || meta.len() != image.unpacked_len as u64 || util::sha256(&fs::read(&path).map_err(|_| err)?) != sha {
        return Err(err);
    }
    let mut cmd = Command::new(path);
    cmd.current_dir(dir);
    Ok(cmd)
}

// Exercise the installed PE in an empty, isolated per-user profile. No
// shell replacement, access to the live desktop or online dependency.
pub fn verify_modules() -> Outcome<()> {
    let err = "Invalid install fixture";
    let root = PathBuf::from(std::env::var_os("SMOOTH_TEST_HIVE").ok_or(err)?);
    if !root.is_absolute() || !root.file_name().is_some_and(|s| s.to_string_lossy().starts_with("smooth-liquid-")) || !util::data_dir().starts_with(&root) {
        return Err(err);
    }
    let dir = root.join("Files & [1]");
    let nested = dir.join("Папка 1");
    fs::create_dir(&dir).map_err(|_| err)?;
    fs::create_dir(&nested).map_err(|_| err)?;
    fs::write(nested.join("-отчет [01].txt"), [5u8; 65536]).map_err(|_| err)?;
    fs::write(dir.join("notes.txt"), [7u8; 8192]).map_err(|_| err)?;
    let cancel = AtomicBool::new(false);
    if list(&dir, false, false, "", &cancel)?.rows.len() != 2 || search(&dir, "-ОТЧЕТ [01]", false, &cancel)?.rows.len() != 1 || analyze(&dir, &cancel)?.total.unwrap_or_default() < 8192 {
        return Err(err);
    }
    rustyfiles::install(&util::data_dir().join("modules/rustyfiles"))?;
    Ok(())
}

fn program(tool: Tool) -> Outcome<Command> {
    program_in(tool, &util::data_dir().join("modules"))
}

impl App {
    pub fn prime_file_glass(&self) {
        use smooth_core::config::{FileGlass, Glass};
        let cfg = &self.st.cfg;
        if util::win11()
            && cfg.modules.file_glass == FileGlass::Auto
            && self.st.look.transparency
            && cfg.look.glass == Glass::Widgets
            && cfg.look.request_borderless
            && std::env::var_os("SMOOTH_NO_GPU").is_none()
            && rustyfiles::has_headroom(self.gfx.dedicated_video_memory())
        {
            rustyfiles::Options::prime();
        }
    }
    fn manager_profile(&self) -> rustyfiles::Options {
        use smooth_core::config::Glass;
        let look = &self.st.cfg.look;
        let mica = self.st.look.transparency && look.glass != Glass::Solid;
        let live = util::win11() && mica && look.glass == Glass::Widgets && look.request_borderless;
        rustyfiles::Options::from_app(self, mica, live)
    }

    pub fn sync_file_theme(&self) {
        if !self.run.hands_off {
            let profile = self.manager_profile();
            util::thread("liquid-file-theme", move || {
                if profile.sync().is_err() {
                    Log::RfTheme.record();
                }
            });
        }
    }

    pub fn select_file(&mut self, path: PathBuf) {
        self.launch_window(Manager::Select(path), true);
    }

    pub fn open_files(&mut self, folder: Option<PathBuf>) {
        self.launch_window(folder.map_or(Manager::Home, |p| Manager::Folder(Place::Folder(p))), true);
    }

    fn launch_window(&mut self, target: Manager, liquid: bool) {
        let mut profile = liquid.then(|| self.manager_profile());
        let link = self.link.clone();
        self.close(false);
        self.expect();
        util::thread("liquid-window", move || {
            if let Some(Ok(child)) = profile.as_mut().map(|p| p.open(&target)) {
                if let Some(mut child) = child.filter(|_| diagnostics::enabled()) {
                    // Reuse the launch worker. Windows wakes it at process exit;
                    // a handoff to an existing instance has no persistent waiter.
                    drop((profile, target, link));
                    if let Ok(status) = child.wait() {
                        if status.success() {
                            Log::RfExit.record();
                        } else {
                            Log::RfFault.with(status.code().unwrap_or_default() as u32);
                        }
                    }
                }
                return;
            }
            match system_window(&target) {
                Ok(()) if liquid => {
                    Log::Fallback.record();
                    link.send(Msg::FileWindowFallback);
                }
                Ok(()) => {}
                Err(_) => {
                    Log::NoManager.record();
                    link.send(Msg::FileWindowFailed);
                }
            }
        });
    }
}

fn system_window(target: &Manager) -> Outcome<()> {
    let ok = match target {
        Manager::Home => util::open("shell:MyComputerFolder"),
        Manager::Computer => util::open("shell:MyComputerFolder"),
        Manager::Folder(place) => {
            let p = place.path()?;
            crate::folder_default::explorer(&p)
        }
        Manager::Select(path) => {
            util::reveal(&path.to_string_lossy());
            true
        }
    };
    ok.then_some(()).ok_or("Cannot open the file manager")
}

enum Manager {
    Home,
    Computer,
    Folder(Place),
    Select(PathBuf),
}

fn search(path: &Path, query: &str, hidden: bool, cancel: &AtomicBool) -> Outcome<Listing> {
    if cancel.load(Relaxed) {
        return Err("Cancelled");
    }
    let mut cmd = program(Tool::Fd)?;
    if hidden {
        cmd.arg("--hidden");
    }
    cmd.args(["--threads", "2", "--max-results", &(MAX_ROWS + 1).to_string(), "--color", "never", "--print0", "--absolute-path", "--no-ignore", "--ignore-case", "--fixed-strings", "--", query])
        .arg(path);
    let out = run(cmd, cancel)?;
    let mut listing = Listing::default();
    for entry in out.split(|b| *b == 0).filter(|b| !b.is_empty()) {
        if cancel.load(Relaxed) {
            return Err("Cancelled");
        }
        let Ok(text) = std::str::from_utf8(entry) else { continue };
        let p = PathBuf::from(text);
        if !inside(path, &p) {
            continue;
        }
        if listing.rows.len() == MAX_ROWS {
            listing.limited = true;
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if !shown(meta.file_attributes(), hidden) {
            continue;
        }
        let directory = meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        listing.rows.push(Row { path: p, directory, bytes: (!directory).then_some(meta.len()) });
    }
    listing.rows.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(listing)
}

fn inside(root: &Path, path: &Path) -> bool {
    path.strip_prefix(root).is_ok_and(|rel| rel.components().next().is_some() && rel.components().all(|c| matches!(c, std::path::Component::Normal(_))))
}

fn analyze(path: &Path, cancel: &AtomicBool) -> Outcome<Listing> {
    if path.parent().is_none() {
        return Err("Choose a folder first");
    }
    if cancel.load(Relaxed) {
        return Err("Cancelled");
    }
    let mut cmd = program(Tool::Dust)?;
    cmd.args(["--threads", "2", "-j", "-P", "-p", "-x", "-d", "1", "-n", &(MAX_ROWS + 1).to_string(), "-o", "b", "--"]).arg(path);
    parse_sizes(path, &run(cmd, cancel)?)
}

fn parse_sizes(root: &Path, data: &[u8]) -> Outcome<Listing> {
    let err = "Could not read the scan results";
    let tree: serde_json::Value = serde_json::from_slice(data).map_err(|_| err)?;
    let bytes = |v: &serde_json::Value| v["size"].as_str().and_then(|s| s.strip_suffix('B')).and_then(|s| s.parse::<u64>().ok()).ok_or(err);
    let children = tree["children"].as_array().ok_or(err)?;
    let mut listing = Listing { total: Some(bytes(&tree)?), limited: children.len() > MAX_ROWS, rows: vec![] };
    for child in children {
        let p = PathBuf::from(child["name"].as_str().ok_or(err)?);
        if p.parent() != Some(root) || !inside(root, &p) {
            return Err(err);
        }
        listing.rows.push(Row { directory: p.is_dir(), path: p, bytes: Some(bytes(child)?) });
    }
    listing.rows.sort_by_key(|r| std::cmp::Reverse(r.bytes));
    listing.rows.truncate(MAX_ROWS);
    Ok(listing)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_handles_branches_and_drops_stale_selection() {
        let mut d = Drawer::default();
        assert!(!d.history(false));
        d.visit(Place::Desktop);
        d.visit(Place::Desktop);
        d.visit(Place::Documents);
        assert!(d.history(false));
        assert_eq!(d.place, Place::Desktop);
        assert!(d.history(true));
        assert_eq!(d.place, Place::Documents);
        assert!(d.history(false));
        d.visit(Place::Drives);
        assert!(!d.can_go(true));
        assert!(d.history(false) && d.history(false));
        assert_eq!(d.place, Place::Downloads);
        assert!(!d.history(false));
        for n in 0..50 {
            d.visit(Place::Folder(n.to_string().into()));
        }
        assert_eq!(d.back.len(), 32);
        d.selected = Some("old.txt".into());
        d.invalidate();
        assert!(d.selected.is_none());
    }

    #[test]
    fn quick_panel_lists_and_filters_direct_children() {
        let exe = std::env::current_exe().unwrap();
        let dir = exe.parent().unwrap();
        let query = exe.file_name().unwrap().to_string_lossy().to_uppercase();
        let cancel = AtomicBool::new(false);
        let rows = list(dir, false, false, &query, &cancel).unwrap();
        let file = rows.rows.iter().find(|r| r.path == exe).unwrap();
        assert!(!file.directory && file.bytes.unwrap() > 0);
        cancel.store(true, Relaxed);
        assert!(list(dir, false, false, "", &cancel).is_err());
    }

    #[test]
    fn discarded_scan_cannot_replace_the_new_folder() {
        let mut d = Drawer::default();
        d.busy = true;
        let old = Arc::new(AtomicBool::new(false));
        d.cancel = Some(old.clone());
        d.invalidate();
        assert!(old.load(Relaxed));
        let reply = |serial| Reply { serial, path: "C:\\New".into(), result: Ok(Listing::default()) };
        assert!(!d.accept(reply(0)));
        assert!(d.busy && d.path.as_os_str().is_empty());
        assert!(d.accept(reply(d.serial)));
        assert!(!d.busy);
        assert!(!d.accept(reply(d.serial)));
    }

    #[test]
    fn invalid_results_and_paths_are_rejected() {
        let folder = Path::new(r"E:\Test files");
        assert!(!inside(folder, Path::new(r"E:\Test files\..\Other")));
        assert!(!inside(folder, Path::new(r"E:\Test files 2\Other")));
        assert!(!inside(folder, folder));
        assert!(inside(folder, Path::new(r"E:\Test files\first\file.txt")));
        for bad in [br#"{"size":"5KB","children":[]}"#.as_slice(), br#"{"size":"42B","children":[{"name":"C:\\bad","size":"42B"}]}"#, b""] {
            assert!(parse_sizes(folder, bad).is_err());
        }
    }

    #[test]
    fn folders_and_sizes_are_bounded() {
        let root = Path::new(r"C:\Documents");
        let children: Vec<_> = (0..110).map(|i| serde_json::json!({"size":format!("{}B",i),"name":root.join(format!("item {i}"))})).collect();
        let data = serde_json::json!({"size":"5995B","children":children});
        let l = parse_sizes(root, data.to_string().as_bytes()).unwrap();
        assert!(l.limited);
        assert_eq!(l.rows.len(), MAX_ROWS);
        assert_eq!(l.total, Some(5995));
        assert_eq!(l.rows[0].bytes, Some(109));
        assert!(l.rows.windows(2).all(|p| p[0].bytes >= p[1].bytes));
        assert!(analyze(Path::new("C:\\"), &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn embedded_tools_match_pinned_releases() {
        for t in [Tool::Fd, Tool::Dust] {
            let image = t.image();
            let data = image.bytes().unwrap();
            assert!(data.starts_with(b"MZ"));
            assert!(image.license.len() >= 1000);
            assert_eq!(util::sha256(&data), image.sha);
        }
        assert!(program_in(Tool::Fd, Path::new("unknown")).is_err());
    }

    #[test]
    fn hidden_does_not_expose_protected_files() {
        assert!(shown(0, false));
        assert!(!shown(FILE_ATTRIBUTE_HIDDEN.0, false));
        assert!(shown(FILE_ATTRIBUTE_HIDDEN.0, true));
        assert!(!shown(FILE_ATTRIBUTE_SYSTEM.0, true));
    }

    #[test]
    #[ignore = "requires an isolated fixture"]
    fn portable_modules() {
        let dir = PathBuf::from(std::env::var_os("SMOOTH_FILES_FIXTURE").expect("test directory"));
        let flag = AtomicBool::new(false);
        let rows = list(&dir, false, false, "", &flag).unwrap();
        assert!(rows.rows[0].directory);
        assert!(rows.rows.iter().all(|e| e.path.parent() == Some(&dir)));
        println!("Quick panel listed {} local entries", rows.rows.len());
        assert_eq!(list(&dir, false, false, "NOTES", &flag).unwrap().rows.len(), 1);
        assert!(list(&dir, false, false, "отчет", &flag).unwrap().rows.is_empty());
        let started = Instant::now();
        let hits = search(&dir, "-ОТЧЕТ [01]", false, &flag).unwrap();
        assert_eq!(hits.rows.len(), 1);
        assert!(hits.rows[0].path.ends_with("-отчет [01].txt"));
        println!("fd including validation {:?}", started.elapsed());
        let started = Instant::now();
        let sizes = analyze(&dir, &flag).unwrap();
        println!("dust including validation {:?}", started.elapsed());
        assert!(sizes.total.unwrap() >= 8192);
        assert!(sizes.rows.iter().any(|e| e.directory && e.path.ends_with("Папка 1")));
        assert!(sizes.rows.iter().any(|e| !e.directory && e.path.ends_with("notes.txt")));
        flag.store(true, Relaxed);
        assert!(search(&dir, "test", false, &flag).is_err());
        assert!(!util::data_dir().join("modules/rexplorer").exists());
    }
}
