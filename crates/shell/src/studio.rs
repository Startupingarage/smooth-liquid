// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! On-demand wallpaper browser. No directory watchers, thumbnail files or scans at login.
use crate::{
    app::App,
    files::{self, Place},
    jobs::Msg,
    state::{Field, Page, What},
    views::topic,
};
use smooth_compose::Bitmap;
use smooth_platform::wallpaper::movie::{Movie, State, Status};
use smooth_platform::{
    image::Pixels,
    util::{self, Monitor},
    wallpaper::studio::{self, Frame, Mode, Size, Target},
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Arc,
    },
};

pub const BATCH: usize = 9;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Location {
    #[default]
    Gallery,
    Pictures,
    Place(Place),
}
#[derive(Clone, Debug)]
pub enum Action {
    Browse(Location),
    Up,
    Go,
    Page(usize),
    Back,
    Reset,
    SetMode(Mode),
    Screen(usize),
    Apply(Target),
    Play,
    Stop,
    Retry,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
    Zoom,
    X,
    Y,
}
pub struct Photo {
    pub path: PathBuf,
    pub image: Rc<Bitmap>,
    pub size: Size,
}
#[derive(Default)]
pub struct Browser {
    pub location: Location,
    pub folder: PathBuf,
    pub rows: Vec<files::Row>,
    pub limited: bool,
    pub offset: usize,
    pub monitors: Vec<Monitor>,
    pub screen: usize,
    pub photo: Option<Photo>,
    pub video: Option<PathBuf>,
    pub frame: Frame,
    pub busy: bool,
    pub message: &'static str,
    pub applied: bool,
    pub serial: usize,
    token: Option<Arc<AtomicBool>>,
}
impl Browser {
    pub fn display(&self) -> Option<&Monitor> {
        self.monitors.get(self.screen)
    }
    pub fn reset(&mut self) {
        if let Some(flag) = self.token.take() {
            flag.store(true, Relaxed);
        }
        *self = Self { serial: self.serial.wrapping_add(1), ..Default::default() };
    }
    fn begin(&mut self) -> Arc<AtomicBool> {
        if let Some(flag) = self.token.take() {
            flag.store(true, Relaxed);
        }
        let flag = Arc::new(AtomicBool::new(false));
        self.token = Some(flag.clone());
        self.busy = true;
        self.message = "";
        flag
    }
}
pub enum Loaded {
    List(Location, PathBuf, files::Listing, Vec<Monitor>),
    Picture(PathBuf, Size, Pixels, Vec<Monitor>),
    Video(PathBuf, Vec<Monitor>),
    Applied(Target, bool, String),
    Error(&'static str),
}
pub struct Reply(Arc<AtomicBool>, Loaded);

pub fn is_video(p: &Path) -> bool {
    matches!(extension(p).as_str(), "mp4" | "m4v" | "wmv")
}
fn extension(p: &Path) -> String {
    p.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase()
}
fn accepted(p: &Path) -> bool {
    matches!(extension(p).as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "jxl" | "tif" | "tiff") || is_video(p)
}
fn load(loc: Location, flag: &AtomicBool) -> Result<Loaded, &'static str> {
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};
    let monitors = util::monitors();
    let folder = match &loc {
        Location::Gallery => {
            let rows = smooth_platform::wallpaper::choices(72).into_iter().map(|p| files::Row { path: p.into(), directory: false, bytes: None }).collect();
            return Ok(Loaded::List(loc, PathBuf::new(), files::Listing { rows, ..Default::default() }, monitors));
        }
        Location::Pictures => {
            let p = unsafe { SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DONT_VERIFY, None) }.map(util::take).map_err(|_| "Cannot read this folder")?;
            if p.is_empty() {
                return Err("Cannot read this folder");
            }
            PathBuf::from(p)
        }
        Location::Place(Place::Drives) => return Ok(Loaded::List(loc, PathBuf::new(), files::drives(), monitors)),
        Location::Place(place) => place.path()?,
    };
    if !folder.is_absolute() {
        return Err("Cannot read this folder");
    }
    if folder.is_file() {
        if !accepted(&folder) {
            return Err("Unsupported picture format");
        }
        if is_video(&folder) {
            return Ok(Loaded::Video(folder, monitors));
        }
        let (size, px) = studio::preview(&folder).map_err(|_| "Cannot decode this picture")?;
        return Ok(Loaded::Picture(folder, size, px, monitors));
    }
    let items = files::list_filtered(&folder, false, false, "", flag, accepted, 1024)?;
    Ok(Loaded::List(loc, folder, items, monitors))
}
#[derive(Default)]
pub struct Live {
    pub movie: Option<Movie>,
    serial: usize,
    pub status: Option<State>,
}
fn may_play(visible: bool, game: bool, covered: bool, expanded: bool) -> bool {
    visible && !game && !covered && !expanded
}
impl App {
    fn can_play(&self, m: &Monitor) -> bool {
        let foreground = smooth_platform::wins::foreground();
        let covered = self.covered.contains(&m.id) || smooth_platform::wins::fullscreen(foreground) == Some(m.id);
        let expanded = crate::browser::desktop_covered(&self.st.wins, m);
        may_play(self.visible, self.game, covered, expanded)
    }
    pub fn movie_visibility(&self) {
        if let Some(p) = &self.st.live.movie {
            p.show(self.can_play(&p.monitor));
        }
    }
    pub fn reconcile_movie(&mut self, replace: bool) {
        let cfg = &self.st.cfg.look;
        if self.run.hands_off || self.run.trial || cfg.live_path.is_empty() {
            if self.st.live.status.is_some() {
                self.st.live = Live { serial: self.st.live.serial.wrapping_add(1), ..Default::default() };
            }
            return;
        }
        let m = util::monitors().into_iter().find(|m| m.name == cfg.live_monitor);
        if !replace && self.st.live.movie.as_ref().is_some_and(|p| Some(&p.monitor) == m.as_ref()) {
            self.movie_visibility();
            return;
        }
        let serial = self.st.live.serial.wrapping_add(1);
        self.st.live = Live { serial, status: Some(State::Failed), movie: None };
        let Some(m) = m else { return };
        self.st.live.status = Some(State::Starting);
        self.st.live.movie = Some(Movie::new(cfg.live_path.clone().into(), m.clone(), self.can_play(&m), serial, self.link.post(Msg::Movie)));
    }
    pub fn movie_status(&mut self, Status(serial, state): Status) {
        let live = &mut self.st.live;
        if live.serial == serial && live.movie.is_some() && live.status != Some(state) {
            live.status = Some(state);
            if self.screens.preferences.as_ref().is_some_and(|p| p.native_page == Some(What::Settings(Page::Wall))) {
                self.dirty |= topic::VIEW;
            }
        }
    }
    pub fn stop_movie(&mut self) {
        self.set(|c| {
            c.look.live_path.clear();
            c.look.live_monitor.clear();
        });
    }
    pub fn scene_start(&mut self, where_: Location) {
        let flag = self.st.studio.begin();
        let link = self.link.clone();
        let quiet = self.st.cfg.modules.activity.background_io;
        util::thread("wallpaper choices", move || {
            let _priority = smooth_platform::activity::Background::enter(quiet);
            let result = load(where_, &flag).unwrap_or_else(Loaded::Error);
            if !flag.load(Relaxed) {
                link.send(Msg::Studio(Reply(flag, result)));
            }
        });
        self.dirty |= topic::VIEW;
    }
    pub fn scene_reply(&mut self, Reply(flag, result): Reply) {
        if let Loaded::Applied(Target::Desktop, true, screen) = &result {
            if self.st.cfg.look.live_monitor == *screen {
                self.stop_movie();
            }
            self.wallpaper();
        }
        let b = &mut self.st.studio;
        if !b.token.as_ref().is_some_and(|t| Arc::ptr_eq(t, &flag)) {
            return;
        }
        b.busy = false;
        b.token = None;
        b.applied = false;
        match result {
            Loaded::List(loc, dir, listing, monitors) => {
                let text = dir.to_string_lossy();
                self.st.drafts.entry(Field::PicturePath).or_default().set(&text);
                b.folder = dir;
                b.location = loc;
                b.rows = listing.rows;
                b.limited = listing.limited;
                b.offset = 0;
                b.photo = None;
                b.video = None;
                b.monitors = monitors;
                b.serial = b.serial.wrapping_add(1);
                self.trim_gallery();
            }
            Loaded::Video(path, monitors) => {
                b.video = Some(path);
                b.photo = None;
                b.monitors = monitors;
                b.screen = b.screen.min(b.monitors.len().saturating_sub(1));
                b.serial = b.serial.wrapping_add(1);
            }
            Loaded::Picture(path, size, p, monitors) => {
                b.video = None;
                b.monitors = monitors;
                b.screen = b.screen.min(b.monitors.len().saturating_sub(1));
                b.photo = Some(Photo { path, image: Bitmap::new(p.w, p.h, p.bgra), size });
                b.frame = Frame::default();
                b.serial = b.serial.wrapping_add(1);
            }
            Loaded::Error(s) => b.message = s,
            Loaded::Applied(t, ok, _) => {
                b.applied = ok;
                b.message = match (t, ok) {
                    (Target::Desktop, true) => "Desktop background changed",
                    (Target::Lock, true) => "Lock screen background changed",
                    (Target::Desktop, false) => "Could not change the background. Check the display and Windows personalization.",
                    (Target::Lock, false) => "Windows could not apply the lock image. Open Lock screen settings.",
                };
            }
        }
        self.dirty |= topic::VIEW;
    }

    pub fn trim_gallery(&mut self) {
        let b = &self.st.studio;
        let pages = &b.rows[b.offset.min(b.rows.len())..];
        self.st.icons.borrow_mut().retain(|key, _| key.strip_prefix("wall:").is_none_or(|path| pages.iter().take(BATCH).any(|r| r.path == Path::new(path))));
    }
    pub fn scene_adjust(&mut self, axis: Axis, value: f32) {
        let b = &mut self.st.studio;
        let value = value.clamp(0., 1.);
        if b.busy {
            return;
        }
        match axis {
            Axis::Zoom => b.frame.zoom = 1. + 3. * value,
            Axis::X => b.frame.x = value,
            Axis::Y => b.frame.y = value,
        }
        b.message = "";
        self.dirty |= topic::EDIT;
    }
    pub fn scene_action(&mut self, action: Action) {
        if !matches!(self.panel(), Some(What::Settings(Page::Wall))) {
            return;
        }
        self.set_field(None);
        let b = &mut self.st.studio;
        if b.busy {
            return;
        }
        b.message = "";
        match action {
            Action::Browse(loc) => self.scene_start(loc),
            Action::Go => {
                let value = self.st.draft(Field::PicturePath).trim().trim_matches('"');
                if !value.is_empty() {
                    self.scene_start(Location::Place(Place::Folder(value.into())))
                }
            }
            Action::Up => {
                let path = b.folder.parent().map_or(Place::Drives, |p| Place::Folder(p.to_owned()));
                self.scene_start(Location::Place(path))
            }
            Action::Page(offset) => {
                if offset < b.rows.len() {
                    b.offset = offset;
                    b.serial = b.serial.wrapping_add(1);
                    self.trim_gallery();
                }
            }
            Action::Back => {
                b.photo = None;
                b.video = None;
                b.serial = b.serial.wrapping_add(1);
            }
            Action::Reset => b.frame = Frame::default(),
            Action::SetMode(mode) => b.frame = Frame { mode, ..Default::default() },
            Action::Screen(i) => {
                if i < b.monitors.len() {
                    b.screen = i;
                }
            }
            Action::Stop => self.stop_movie(),
            Action::Retry => self.reconcile_movie(true),
            Action::Play => {
                if self.run.hands_off || self.run.trial {
                    return;
                }
                let (Some(path), Some(screen)) = (&b.video, b.display()) else { return };
                let (path, name) = (path.to_string_lossy().to_string(), screen.name.clone());
                if self.st.cfg.look.live_path == path && self.st.cfg.look.live_monitor == name {
                    self.reconcile_movie(true);
                } else {
                    self.set(|c| {
                        c.look.live_path = path;
                        c.look.live_monitor = name;
                    });
                }
            }
            Action::Apply(target) => {
                if self.run.hands_off {
                    return;
                }
                let (Some(photo), Some(m)) = (&b.photo, b.display()) else { return };
                let (path, size, frame, display) = (photo.path.clone(), photo.size, b.frame, m.clone());
                let token = b.begin();
                let link = self.link.clone();
                util::thread("apply wallpaper", move || {
                    if token.load(Relaxed) {
                        return;
                    }
                    let changed = studio::apply(&path, size, frame, &display, target).unwrap_or(false);
                    link.send(Msg::Studio(Reply(token, Loaded::Applied(target, changed, display.name))));
                });
            }
        }
        self.dirty |= topic::VIEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paused_on_lock_game_or_covered_desktop() {
        for mask in 0..16 {
            assert_eq!(may_play(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0, mask & 8 != 0), mask == 1);
        }
        assert!(accepted(Path::new("LOCAL.MP4")));
        assert!(!accepted(Path::new("LOCAL.MP4.lnk")));
    }
    #[test]
    fn a_change_of_folder_makes_in_flight_work_obsolete() {
        let mut b = Browser::default();
        let old = b.begin();
        let new = b.begin();
        assert!(old.load(Relaxed));
        assert!(!new.load(Relaxed));
        b.reset();
        assert!(new.load(Relaxed));
        assert!(accepted(Path::new("IMG.JPG")));
        assert!(!accepted(Path::new("a.jpg.exe")));
        assert!(!accepted(Path::new("a.unknown")));
    }
}
