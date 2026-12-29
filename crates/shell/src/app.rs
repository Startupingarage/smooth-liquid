// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::diagnostics::{self, Event as Log};
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::Color;
use smooth_core::config::{Agents, Config, Edge, Glass, Hide, Island, Lang, MotionSpeed, MotionStyle, Seat, Theme};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::{audio, keys, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Zones,
    Optics,
    Minute,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Health,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    Apps,
    Browse,
    FileTheme,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    InstallUpdate,
    /// What an update has left behind can go.
    Clean,
    Save,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 6 * 60 * 60_000;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<crate::processes::Demand>,
    activity: jobs::activity::Worker,
    pub clips: Sender<()>,
    pub loader: Loader,
    pub wallpaper: jobs::wallpaper::Worker,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: crate::overlay::Screens,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, (Rc<Bitmap>, Rc<Bitmap>)>,
    desktop: jobs::desktop::Desktop,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    mouse_watch: Option<win::MouseWatch>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    zone_drag: Option<crate::snap::Drag>,
    edge_dwell: crate::browser::Dwell,
    pub game: bool,
    pub(crate) visible: bool,
    listening: bool,
    used: (String, i64),
    /// The last notification shown, and when.
    said: (String, Instant),
    // Hand off only after a full paint and a live, independent watcher.
    painted: bool,
    protected: bool,
    retry_display: bool,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    pending_update: Option<Vec<u8>>,
    checking: bool,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

fn needs_notifications(cfg: &Config) -> bool {
    cfg.home.notifications || cfg.alerts.in_pill || cfg.alerts.codes
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let started = Instant::now();
        let _ = std::fs::create_dir_all(util::data_dir());
        let mut cfg = Config::load(&file("config.toml"));
        diagnostics::configure(cfg.general.diagnostics);
        if run.trial { Log::Trial } else { Log::Started }.record();
        let migrated_folders = !run.trial && !run.hands_off && cfg.apply_folder_defaults();
        if run.hands_off {
            cfg.look.request_borderless = false;
        }
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new()?;
        if !run.hands_off && matches!(file("config.toml").try_exists(), Ok(false)) {
            cfg.set_glass_preset(smooth_core::config::GlassPreset::recommended(gfx.dedicated_video_memory()));
        }
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.battery = power::battery();
        st.autostart = crate::install::autostart();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            media: media::start(link.post(Msg::Track), link.post(Msg::Players)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes), needs_notifications(&st.cfg)),
            light: power::brightness(link.post(Msg::Screens)),
            stats: jobs::stats(&link),
            activity: Default::default(),
            clips: jobs::clips(&link),
            loader: Loader::new(&link),
            wallpaper: jobs::wallpaper::Worker::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: Default::default(),
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            desktop: jobs::desktop::Desktop::default(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            turned: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            mouse_watch: None,
            covered: vec![],
            reached: vec![],
            revealed: None,
            zone_drag: None,
            edge_dwell: crate::browser::Dwell::default(),
            game: false,
            visible: true,
            listening: false,
            used: (String::new(), util::now()),
            said: (String::new(), Instant::now()),
            painted: false,
            protected: false,
            retry_display: false,
            tray_click: None,
            starting: vec![],
            switch_all: vec![],
            pasting: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            pending_update: None,
            checking: false,
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        if migrated_folders {
            a.unsaved.config = true;
            a.after(Tick::Save, 400);
        }
        a.tidy();
        a.look();
        a.windows();
        a.build(a.monitors())?;
        if a.screens.is_empty() {
            a.later(Tick::Display, 800);
        }
        // The first settle paints the islands before Health can hide Explorer.
        a.after(Tick::Health, 0);
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        a.wallpaper();
        a.reconcile_movie(false);
        a.power();
        let now = Instant::now();
        for t in [Tick::Optics, Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !run.hands_off && !a.game {
            a.prime_file_glass();
        }
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Log::Ready.elapsed(started);
        diagnostics::request_flush();
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in self.screens.all_mut() {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn update_glass_label(&mut self) -> bool {
        if self.screens.preferences.as_ref().is_none_or(|p| p.minimized || p.native_page != Some(What::Settings(Page::Look))) {
            return false;
        }
        let material = self.screens.first().map_or("", |s| s.material_note(&self.st));
        std::mem::replace(&mut self.st.material, material) != material
    }

    fn refresh(&mut self, mut dirty: u32) {
        if self.update_glass_label() {
            dirty |= topic::VIEW;
        }
        let mut failed = false;
        for s in self.screens.all_mut() {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        let recovered = failed && self.gfx.recover();
        if recovered {
            self.restyle();
            failed = false;
            for s in self.screens.all_mut() {
                failed |= s.refresh(&self.st, self.motion, &self.shown, topic::ALL).is_err();
            }
        }
        if failed {
            self.painted = false;
            self.retry_display = true;
            self.after(Tick::Display, 2000);
        } else if dirty == topic::ALL || recovered {
            self.painted = !self.screens.is_empty();
        }
        // Populate new composition surfaces before the compositor presents them.
        for s in &mut self.screens {
            s.gpu_tick(&self.st, self.visible && !self.game);
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network);
        let stats = self.processes_visible() || widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home);
        self.to.activity.update(&self.link, &self.st.cfg.modules.activity, home, widget == Some(Island::Disk), &mut self.st.activity);
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if home && playing {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; 5], Duration::from_millis(250));
                }
            }
        }
    }

    fn zones_allowed(&self) -> bool {
        self.visible
            && !self.run.hands_off
            && !self.game
            && self.painted
            && self.st.cfg.bar.snap != smooth_core::config::SnapMode::Off
            && self.shown.panel.is_none()
            && self.shown.menu.is_none()
            && self.shown.picker.is_none()
            && self.shown.cargo.is_none()
            && self.shown.held.is_none()
    }

    fn cancel_zones(&mut self) {
        self.zone_drag = None;
        self.cancel(Tick::Zones);
        if self.st.zones.take().is_some() {
            self.dirty |= topic::ZONES;
        }
    }

    fn track_zones(&mut self) {
        if !self.zones_allowed() {
            self.cancel_zones();
            return;
        }
        let Some(drag) = &mut self.zone_drag else { return };
        let Ok(next) = drag.tick(&self.st, &self.screens, &self.covered) else {
            self.cancel_zones();
            return;
        };
        if self.st.zones != next {
            self.st.zones = next;
            self.dirty |= topic::ZONES;
        }
        self.after(Tick::Zones, 16);
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Zones => self.track_zones(),
            Tick::Optics => {
                // A double-click on the title bar can resize the same foreground
                // window without changing the app list. Use the existing timer.
                if self.visible && !self.game {
                    if self.st.input_language.refresh() {
                        self.dirty |= topic::INPUT_LANGUAGE;
                    }
                    if self.screens.iter().any(|s| s.front != crate::browser::front(crate::browser::top(&self.st.wins, s.m.id), &s.m)) {
                        self.look_around();
                    }
                }
                self.poll_edge();
                self.desktop.poll(self.visible && !self.game && !self.run.hands_off && self.st.cfg.look.glass == Glass::Widgets, &self.screens, &self.link);
                let mut busy = false;
                for s in &mut self.screens {
                    busy |= s.gpu_tick(&self.st, self.visible && !self.game);
                }
                if self.update_glass_label() {
                    self.dirty |= topic::VIEW;
                }
                self.after(Tick::Optics, if busy || self.edge_dwell.pending() { 33 } else { 125 });
            }
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Home) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) => Some(true),
                    Some(What::Widget(Island::Cpu)) => Some(false),
                    _ => None,
                };
                let list = self.processes_visible();
                if self.visible && !self.game && self.st.cfg.bar.cpu_temperature && (top == Some(false) || list) {
                    self.st.processes.refresh_temperature(&self.link);
                }
                let _ = self.to.stats.send(crate::processes::Demand { widget: top, list });
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.toast.as_ref().is_some_and(|t| t.until <= now) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                if std::env::var_os("SMOOTH_TRAY_CHECK").is_some() && !self.run.trial {
                    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                    if START.get_or_init(Instant::now).elapsed() < Duration::from_secs(14) {
                        let native = taskbar::explorer_bars().iter().any(|h| unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(*h).as_bool() });
                        let count = self.st.tray.iter().filter(|i| i.available()).count();
                        let _ = std::fs::write(file(&format!("tray-{}.txt", std::process::id())), format!("available={count} explorer_visible={native}"));
                    }
                }
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Health => {
                self.check_bar();
                self.after(Tick::Health, 2000);
            }
            Tick::Cover => {
                if self.protected && self.st.cfg.general.replace_taskbar {
                    taskbar::cover();
                }
            }
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.side != Side::Here && !s.passive_edge && self.at_edge(s)) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Browse => self.browse(),
            Tick::FileTheme => self.sync_file_theme(),
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                if self.st.cfg.general.updates {
                    self.check_release(false);
                    self.after(Tick::Update, LOOK);
                }
            }
            Tick::InstallUpdate => self.install_when_idle(),
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::WindowLayout(h) => {
                if let Some(s) = self.screens.preferences.as_mut().filter(|s| s.input == h) {
                    let old_scale = s.scale;
                    if s.position(&self.st) {
                        if old_scale != s.scale {
                            let solid = !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid;
                            let _ = s.restyle(&self.st, self.motion, solid, None);
                        }
                        self.dirty |= topic::VIEW;
                    }
                }
            }
            Ev::WindowClose(h) => {
                if self.screens.is_preferences(h) { self.close_preferences(); }
            }
            Ev::Active(h, on) if self.screens.is_preferences(h) => {
                if on {
                    self.resume_preferences();
                } else if self.in_preferences() && !self.click_protected() {
                    // Release keyboard ownership only. The native window remains.
                    self.close(false);
                }
            }
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // Focus can also change without a mouse click, or move to our other monitor.
                if on || self.click_protected() {
                    return;
                }
                let front = wins::foreground();
                if self.screens.iter().any(|s| s.input == front) {
                    return;
                }
                if !self.soft && self.shown.panel.is_some() && !matches!(self.panel(), Some(What::Switcher | What::Welcome(_))) {
                    self.close(false);
                } else {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                self.st.windows_snap_bar = wins::windows_snap_bar_enabled();
                // SPI_SETDESKWALLPAPER or a general settings broadcast.
                if matches!(what, 0 | 0x14) {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            // Wait for the last resolution and DPI message of a hot-plug burst.
            Ev::Display => {
                self.cancel_zones();
                self.later(Tick::Display, 400);
            }
            Ev::Resumed => {
                Log::Resume.record();
                self.wallpaper();
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.movie_visibility();
                if !on {
                    self.cancel_zones();
                }
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power(),
            Ev::Explorer => {
                Log::Restored.record();
                self.reconcile_movie(true);
                // A new taskbar knows nothing about the old one, nor about our strips.
                if self.protected && self.st.cfg.general.replace_taskbar {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => {
                Log::SessionEnd.record();
                self.screen_time();
                self.save();
                diagnostics::request_flush();
            }
            Ev::Folder(path) => {
                if self.protected && self.st.cfg.modules.folders && !self.game {
                    self.open_files(Some(path));
                }
            }
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Restore) => {
                if !self.run.trial && self.st.cfg.general.replace_taskbar {
                    self.set(|c| c.general.replace_taskbar = false);
                    self.save();
                }
            }
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                // A tray app's own popup must be free to appear over Quick settings.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { 8 }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                self.poke(id, Poke::Hop(LEAP));
            }
            on
        });
        self.starting = list;
        let time = self.motion.hop();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::LogExport(result) => self.diagnostics_done(result),
            Msg::FilePanel(reply) => self.file_reply(reply),
            Msg::FileWindowFallback => self.say(tr("Files"), tr("RustyFiles unavailable. Opened Windows Explorer.")),
            Msg::FileWindowFailed => self.say(tr("Files"), tr("Cannot open the file manager")),
            Msg::Key(k) => self.key(k),
            Msg::Players(players) => {
                st.players = players;
                self.dirty |= topic::PLAYERS;
            }
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                st.track = t;
                self.dirty |= topic::MEDIA;
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    st.sound = s;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::MoveStart(h)) => {
                self.cancel_zones();
                if self.zones_allowed() {
                    self.zone_drag = crate::snap::Drag::begin(h);
                    if self.zone_drag.is_some() {
                        self.after(Tick::Zones, 16);
                    }
                }
            }
            Msg::Windows(wins::Change::MoveEnd(h, pos)) => {
                if self.zone_drag.as_ref().is_some_and(|d| d.window.handle == h) {
                    if self.zones_allowed() && self.st.zones.is_some_and(|z| !self.covered.contains(&z.monitor)) {
                        if let Some(drag) = self.zone_drag.take() {
                            drag.finish(&self.st, &self.screens, pos);
                        }
                    }
                    self.cancel_zones();
                }
                self.after(Tick::Windows, 40);
            }
            Msg::Windows(wins::Change::Foreground) => {
                if self.zone_drag.as_ref().is_some_and(|d| d.window.handle != wins::foreground()) {
                    self.cancel_zones();
                }
                self.tray_foreground(false);
                self.after(Tick::Windows, 40);
            }
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Taskbar) => {
                if self.protected && self.st.cfg.general.replace_taskbar {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Activity(generation, update) => {
                if self.to.activity.current(generation) && st.activity != update {
                    st.activity = update;
                    self.dirty |= topic::ACTIVITY;
                }
            }
            Msg::Temperature(value) => {
                st.processes.temperature_done(value, st.cfg.bar.cpu_temperature);
                self.dirty |= topic::STATS;
            }
            Msg::Stats(s, sample) => {
                st.cpu.push_back(s.cpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = sample.top { st.top = t; }
                if let Some(rows) = sample.rows.filter(|_| self.processes_visible()) {
                    self.st.processes.receive(rows);
                }
                self.dirty |= topic::STATS;
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(v) => {
                st.recent = v;
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Downloaded(bytes) => {
                Log::UpdateFetched.record();
                self.pending_update = Some(bytes);
                st.update.stage = Stage::Waiting;
                self.dirty |= topic::UPDATE;
                self.install_when_idle();
            }
            Msg::Updated(Ok(())) => {
                Log::Updated.record();
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                Log::UpdateFailed.record();
                if self.panel() != Some(&What::Update) {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p, soft)| (id, (Bitmap::new(p.w, p.h, p.bgra), Bitmap::new(soft.w, soft.h, soft.bgra)))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Desktop(revision, frames) => {
                self.desktop.finish(revision, frames, &mut self.screens, |id| self.walls.get(&id).map(|p| p.0.clone()));
            }
            Msg::Studio(r) => self.scene_reply(r),
            Msg::Movie(r) => self.movie_status(r),
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::Picked(p) => self.picked(p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        let lang = cfg.general.language;
        smooth_core::i18n::set_language(lang == Lang::Pl || (lang == Lang::Auto && sys.polish), lang == Lang::Ru || (lang == Lang::Auto && util::russian_ui()));
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = match cfg.look.accent.as_str() {
            "windows" => sys.accent.map(|c| smooth_core::color::readable(smooth_core::color::rgb(c))),
            c => Color::parse(c),
        };
        let accent = accent.unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
        };
        let solid = (!sys.transparency || cfg.look.glass == Glass::Solid).then(|| Color::parse(&cfg.look.panel_color)).flatten();
        self.st.pal = crate::palette::palette(dark, accent, cfg.look.tint, solid);
        if cfg.look.glass == Glass::Widgets {
            self.st.pal = self.st.pal.for_widgets();
        }
        if !self.run.hands_off {
            self.later(Tick::FileTheme, 600);
        }
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        matches!(self.st.cfg.look.glass, Glass::Wallpaper | Glass::Widgets) || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        self.desktop.invalidate(650);
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in self.screens.all_mut() {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let _ = s.restyle(&self.st, self.motion, solid, wall);
        }
        self.dirty = topic::ALL;
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        self.to.wallpaper.refresh(main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self, monitors: Vec<util::Monitor>) -> Result<()> {
        self.cancel_zones();
        self.st.displays = monitors.iter().map(crate::snap::Display::from).collect();
        self.screens.physical.clear();
        for m in monitors {
            self.screens.physical.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        self.st.main = self.st.monitor;
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        self.reserve();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        self.reconcile_movie(false);
        let now = self.monitors();
        if !self.retry_display && !now.is_empty() && now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m) {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        self.start_over_on(now);
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    pub fn start_over(&mut self) {
        self.start_over_on(self.monitors());
    }
    fn start_over_on(&mut self, monitors: Vec<util::Monitor>) {
        if monitors.is_empty() {
            // Some drivers report no screens briefly while switching modes.
            self.later(Tick::Display, 800);
            return;
        }
        let editing = self.in_preferences();
        self.mouse_watch = None;
        if self.panel() == Some(&What::Files) {
            self.leave_files();
            self.set_field(None);
        }
        win::reset_pointer(self.screens.iter().map(|s| s.input));
        self.revealed = None;
        self.edge_dwell = Default::default();
        for t in [Tick::Reveal, Tick::Haul, Tick::Unhover, Tick::Tip] {
            self.cancel(t);
        }
        if !self.run.hands_off {
            self.last = util::cursor();
        }
        self.st.tray_open = false;
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        self.painted = false;
        self.retry_display = self.build(monitors).is_err();
        if editing { self.resume_preferences(); }
        if !self.retry_display {
            // New input windows start visible. An ongoing game may not produce
            // another change of state in look_around.
            if self.game {
                for s in &self.screens {
                    s.vanish(true);
                }
            }
        } else {
            self.release_bar("display-build");
            self.after(Tick::Display, 2000);
        }
        self.wallpaper();
        self.look_around();
    }

    fn release_bar(&mut self, reason: &str) {
        if std::mem::take(&mut self.protected) {
            win::accept_folders(None);
            keys::stop();
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.reserve();
            match reason {
                "display-build" => Log::DisplayBuild,
                "watcher-unavailable" => Log::GuardLost,
                _ => Log::DisplayLost,
            }.record();
            crate::guard::record(reason);
        }
    }

    fn check_bar(&mut self) {
        let ready = self.painted && !self.retry_display && !self.screens.is_empty() && self.screens.iter_mut().all(|s| s.reconcile(self.game));
        if !ready {
            self.release_bar("display-unavailable");
            self.retry_display = true;
            self.after(Tick::Display, 800);
            return;
        }
        if self.run.trial {
            return;
        }
        if !crate::guard::pulse() {
            self.release_bar("watcher-unavailable");
            return;
        }
        if !self.protected {
            Log::Protected.record();
            self.protected = true;
            self.take_over();
            if self.st.cfg.modules.folders {
                self.folder_setting();
            }
        } else if self.st.cfg.general.replace_taskbar && !taskbar::hidden() {
            // The watcher restored Explorer during a stall. Only take over
            // again after the UI has painted and can answer on this desktop.
            taskbar::hide();
        }
    }

    fn folder_setting(&mut self) {
        let on = self.st.cfg.modules.folders;
        let ok = !self.run.trial
            && !self.run.hands_off
            && std::env::current_exe().is_ok_and(|exe| if on { self.protected && crate::folder_default::enable(&exe).is_ok() } else { crate::folder_default::disable(&exe) });
        if !ok {
            Log::FolderError.record();
            self.st.cfg.modules.folders = !on;
            self.unsaved.config = true;
            self.after(Tick::Save, 400);
            self.say(tr("Files"), tr("Could not change the default file manager"));
        }
        win::accept_folders((self.st.cfg.modules.folders && !self.game && self.protected).then_some(self.host));
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let g = &self.st.cfg.general;
        let on = self.protected;
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::ALT_TAB.store(on && g.alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        let files = self.st.cfg.modules.win_e;
        keys::FILES.store(on && files, Relaxed);
        if on && !self.game && (g.win_key || g.alt_tab || g.media_keys || clips || files) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered || c.bar.hide_in_browser || c.bar.hide_in_apps, Relaxed);
        let on = c.bar.reserves_space() && c.general.replace_taskbar && self.protected;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link, self.st.cfg.modules.activity.background_io);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &mut self.screens {
            let active = crate::browser::top(&self.st.wins, s.m.id);
            let next = crate::browser::front(active, &s.m);
            if s.front != next && self.revealed == Some(s.m.id) {
                self.revealed = None;
            }
            s.front = next;
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = active.map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let game = self.st.cfg.games.step_aside && !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
            wins::fullscreen(front).is_some() && known || wins::game_running()
        };
        if game != self.game {
            self.game = game;
            if game {
                self.cancel_zones();
            }
            win::accept_folders((self.protected && !game && self.st.cfg.modules.folders).then_some(self.host));
            if game {
                self.close(false);
                keys::stop();
            } else {
                self.take_over();
            }
            for s in &self.screens {
                s.vanish(game);
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = self.screens.iter().any(|s| s.m.id == m && (!covered.contains(&m) || s.front.can_reveal(&self.st.cfg.bar, true)) && self.near(s));
            let busy = self.shown.panel.as_ref().is_some_and(|p| p.monitor == m) || self.shown.menu.as_ref().is_some_and(|p| p.monitor == m) || !matches!(self.grab, crate::input::Grab::None);
            if self.game || (!near && !busy) {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 200);
            }
        }
        self.covered = covered;
        self.movie_visibility();
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let away = s.passive_edge || self.st.cfg.bar.hide == Hide::Always || self.reached.contains(&id);
            // A pointer over the app's bottom controls is not an explicit reveal.
            if away && !s.passive_edge && s.side == Side::Here && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // A screenshot preview can float above the pill while the other islands stay hidden.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id) || self.st.zones.is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(full),
            });
            if s.side != side {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.volume_until.is_some_and(|t| t > now) || !full && (shot || st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if self.st.cfg.bar.edge == Edge::Bottom { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    /// The app underneath keeps the entire screen, including clicks on the last pixel.
    /// Only a sustained hover with the mouse up asks the bar to come back.
    fn poll_edge(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
        let screen = if self.visible && !self.game && matches!(self.grab, crate::input::Grab::None) {
            let bottom = i32::from(self.st.cfg.bar.edge == Edge::Bottom);
            self.screens
                .iter()
                .find(|s| s.side != Side::Here && s.front.can_reveal(&self.st.cfg.bar, self.covered.contains(&s.m.id)) && self.depth(s).is_some_and(|depth| (0..2).contains(&(depth - bottom))))
                .map(|s| s.m.id)
        } else {
            None
        };
        let down = screen.is_some() && !self.run.hands_off && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|key| unsafe { GetAsyncKeyState(key.0 as i32) < 0 });
        if let Some(id) = self.edge_dwell.poll(screen, down, Instant::now()) {
            self.revealed = Some(id);
            self.look_around();
        }
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < 80.0 * s.scale)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < 180 && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            self.st.screen.add(self.st.today(), &id, secs);
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.all().find(|s| s.m.id == id)
    }

    fn watch_clicks(&mut self) {
        if !self.shown.needs_mouse_watch(self.run.hands_off) {
            self.mouse_watch = None;
        } else if self.mouse_watch.is_none() {
            self.mouse_watch = win::MouseWatch::start().ok();
        }
    }

    pub fn click_protected(&self) -> bool {
        crate::input::click_protected(&self.grab, self.tray_menu.is_some(), self.shown.picker.is_some() || crate::pick::active())
    }

    pub fn in_preferences(&self) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == crate::overlay::PREFERENCES)
    }

    /// The settings window is independent of the currently open dock popup.
    /// Restore keyboard routing on activation without rebuilding its contents.
    pub fn resume_preferences(&mut self) {
        let Some(what) = self.screens.preferences.as_ref().and_then(|w| w.native_page.clone()) else { return };
        if self.in_preferences() && self.panel() == Some(&what) { return; }
        self.close(false);
        self.shown.panel = Some(Panel { what, monitor: crate::overlay::PREFERENCES, from: Rect::default() });
        self.watch_clicks();
        self.dirty |= topic::VIEW;
    }

    pub fn close_preferences(&mut self) {
        let Some(h) = self.screens.preferences.as_ref().map(|s| s.input) else { return };
        if self.in_preferences() {
            self.let_go();
            self.close(false);
        }
        if self.hover.is_some_and(|p| p.0 == h) { self.hover = None; }
        if self.pointer.is_some_and(|p| p.0 == h) { self.pointer = None; }
        self.screens.preferences = None;
        self.st.processes.clear();
        self.st.drafts.remove(&Field::Process);
        self.st.studio.reset();
        self.trim_gallery();
        self.st.color_picker = None;
        self.dirty |= topic::VIEW;
    }

    fn show_preferences(&mut self, page: Page, origin: Option<isize>) -> Result<()> {
        let mut what = What::Settings(page);
        let fresh = self.screens.preferences.is_none();
        if fresh {
            let at = origin.unwrap_or_else(|| self.here());
            let m = self.screens.iter().find(|s| s.m.id == at).or_else(|| self.screens.first()).ok_or_else(windows::core::Error::empty)?.m.clone();
            self.screens.preferences = Some(Overlay::preferences(&self.gfx, &self.st, self.motion, &m, what.clone(), self.solid())?);
        } else if page == Page::General && origin != Some(crate::overlay::PREFERENCES) {
            // The gear and a second invocation return to the last open section.
            if let Some(old) = self.screens.preferences.as_ref().and_then(|w| w.native_page.clone()) {
                what = old;
            }
        }
        let window = self.screens.preferences.as_mut().unwrap();
        let changed = window.native_page.as_ref() != Some(&what);
        window.native_page = Some(what.clone());
        let h = window.input;
        self.resume_preferences();
        if fresh || changed {
            self.st.color_picker = None;
            self.prepare(&what);
        }
        if fresh {
            if let Some(s) = &mut self.screens.preferences {
                s.refresh(&self.st, self.motion, &self.shown, topic::ALL)?;
            }
        }
        win::show_preferences(h, !self.run.hands_off);
        self.dirty |= topic::VIEW;
        Ok(())
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        if self.panel().is_none() {
            self.desktop.reveal();
        }
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        if let What::Settings(page) = what {
            if self.show_preferences(page, monitor).is_ok() { return; }
            // A failed native creation must leave a route back into settings.
            self.close_preferences();
        }
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| *m != crate::overlay::PREFERENCES && self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) if p.monitor != crate::overlay::PREFERENCES => p.monitor,
            Some(_) => self.here(),
            None => self.here(),
        });
        let island = match &what {
            What::Widget(i) => *i,
            What::Weather | What::Calendar | What::Quick(_) => Island::Status,
            What::Start | What::Files | What::Windows(_) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            if !crate::overlay::floats_above_bar(&self.st, &what) {
                return s.island(island).or_else(|| s.island(Island::Pill));
            }
            // Keyboard shortcuts and deeper Quick settings pages use the same button as a click.
            let target = if matches!(what, What::Quick(_)) { &What::Quick(Quick::Main) } else { &what };
            let bar = s.surface(Slot::Bar(island)).or_else(|| s.surface(Slot::Bar(Island::Pill)))?;
            let button = bar.page.out.spots.iter().find(|b| matches!(&b.act, Act::Toggle(w) if w == target));
            Some(button.map_or(bar.rect, |b| b.r.offset(bar.rect.x, bar.rect.y)))
        });
        if self.panel() == Some(&What::Files) && what != What::Files {
            self.leave_files();
        }
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.watch_clicks();
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if what != What::Switcher && !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        if self.panel().is_none() {
            self.desktop.reveal();
        }
        if self.panel() == Some(&What::Files) {
            self.leave_files();
            self.set_field(None);
        }
        self.shown.panel = Some(Panel { what, monitor, from });
        self.watch_clicks();
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        if !matches!(w, What::Quick(_)) {
            self.st.tray_open = false;
        }
        self.st.mixer = false;
        let watch = matches!(w, What::Quick(Quick::Sound));
        let _ = self.to.audio.send(audio::Cmd::Watch(watch));
        match w {
            What::Start => {
                self.st.start_all = false;
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                if self.st.cfg.search.recent {
                    jobs::recent(&self.link, self.st.cfg.modules.activity.background_io);
                }
            }
            What::Files => self.file_action(crate::files::Action::Visit(self.st.files.place.clone())),
            What::Clips => self.open_clips(),
            What::Home | What::Calendar => {
                if *w == What::Home && self.st.cfg.home.notifications {
                    let _ = self.to.notes.send(notify::Cmd::Look);
                }
                self.st.now = util::local_now();
                self.st.day = self.st.today();
            }
            What::Quick(q) => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link, self.st.cfg.modules.activity.background_io),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.st.review = Default::default();
                self.later(Tick::Stats, 0);
            }
            What::Settings(page) => {
                if *page == Page::Processes {
                    self.later(Tick::Stats, 0);
                } else {
                    self.st.processes.clear();
                    self.st.drafts.remove(&Field::Process);
                }
                if *page == Page::Wall {
                    if self.st.studio.rows.is_empty() && !self.st.studio.busy {
                        self.scene_start(crate::studio::Location::Gallery);
                    }
                } else if self.st.studio.photo.is_some() || self.st.studio.video.is_some() || !self.st.studio.rows.is_empty() || self.st.studio.busy {
                    self.st.studio.reset();
                    self.trim_gallery();
                }
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                if matches!(page, Page::Ai) {
                    self.st.claude_ready = crate::install::claude_ready();
                }
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        if self.panel() == Some(&What::Files) {
            self.leave_files();
        }
        let panel = self.shown.panel.take();
        self.close_menu();
        self.cancel(Tick::Unhover);
        self.cancel(Tick::Tip);
        self.shown.tip = None;
        self.st.tray_open = false;
        self.st.mixer = false;
        self.focus_tray = false;
        self.focus_name.clear();
        // Leaving the field commits its setting exactly once.
        self.set_field(None);
        let Some(p) = panel else {
            self.before = 0;
            return;
        };
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) && wins::exists(self.before) {
            wins::activate(self.before);
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
        self.watch_clicks();
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.clear_tray_menu();
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.watch_clicks();
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => {
                if !self.st.notes_denied {
                    Log::NotesDenied.record();
                }
                self.st.notes_denied = true;
            }
            notify::Event::All(v, new) => {
                if self.st.notes_denied {
                    Log::NotesAllowed.record();
                }
                self.st.notes_denied = false;
                self.st.notes = v;
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// Whether the tray icons are shown in a panel, which has the keyboard. On the bar they leave it where it is.
    fn tray_in_panel(&self) -> bool {
        self.panel() == Some(&What::Quick(Quick::Main))
    }
    /// A tray app can only take focus for its menu if the foreground app grants it. Until the menu is gone the bar stays
    /// below it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        let panel = self.tray_in_panel();
        if panel && wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        // On the bar nothing waits to be closed, so a slow program may take its time.
        self.later(Tick::TrayMenu, if panel { 500 } else { 3000 });
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_in_panel() && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                if self.tray_in_panel() {
                    win::focus(input);
                }
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, link: None });
                }
            }
        }
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        if self.st.cfg.general.updates {
            self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 15_000 });
        }
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Smooth is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Smooth {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    pub fn look_for_update(&mut self) {
        self.check_release(true);
    }

    fn check_release(&mut self, manual: bool) {
        if self.st.update.busy() {
            return;
        }
        if manual {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
        }
        if !self.checking {
            self.checking = true;
            crate::update::look(&self.link);
        }
    }

    fn automatic(&self, v: Version) -> bool {
        let g = &self.st.cfg.general;
        self.memory.may_install(v, g.updates, g.auto_install_updates, self.run.trial)
    }

    pub fn start_update(&mut self, automatic: bool) {
        if self.checking || self.st.update.busy() {
            return;
        }
        let Some(r) = self.st.update.newer().cloned() else { return };
        self.st.update.stage = Stage::Fetching(0.0);
        self.dirty |= topic::UPDATE;
        crate::update::fetch(&self.link, r, self.run.trial, automatic);
    }

    // A borderless game may cover a screen without matching a known game executable.
    fn defer_auto_install(&self) -> bool {
        self.game
            || !self.covered.is_empty()
            || self.panel().is_some()
            || self.shown.menu.is_some()
            || self.click_protected()
            || self.unsaved.config
            || matches!(self.st.diagnostics.export, diagnostics::Export::Busy)
            || self.unsaved.todos
            || self.unsaved.stash
            || self.unsaved.own
            || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }

    fn install_when_idle(&mut self) {
        if self.pending_update.is_none() {
            return;
        }
        let Some(r) = self.st.update.newer().filter(|r| self.automatic(r.version)) else {
            self.pending_update = None;
            self.st.update.stage = Stage::Rest;
            self.dirty |= topic::UPDATE;
            return;
        };
        // Re-check at the point of installation. A panel or a game can open during the download.
        if self.defer_auto_install() {
            self.after(Tick::InstallUpdate, 2500);
            return;
        }
        if let Some(b) = self.pending_update.take() {
            crate::update::install(&self.link, r.clone(), b);
            self.st.update.stage = Stage::Installing;
            self.dirty |= topic::UPDATE;
        }
    }

    fn newest(&mut self, a: Answer) {
        self.checking = false;
        match &a {
            Answer::Newest(_) => Log::UpdateOk,
            Answer::Nothing => Log::UpdateMissing,
            Answer::Silence => Log::UpdateOffline,
        }.record();
        let u = &mut self.st.update;
        let asked = u.stage == Stage::Looking;
        self.dirty |= topic::UPDATE;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing | Answer::Silence => {
                // Incomplete releases are not evidence that the current copy is up to date.
                let message = if matches!(a, Answer::Nothing) { tr("No verified release found") } else { tr("GitHub does not answer") };
                u.release = None;
                u.stage = Stage::Failed(message.into());
                if self.st.cfg.general.updates {
                    self.later(Tick::Update, 30 * 60_000);
                }
                return;
            }
        }
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        if self.automatic(v) {
            self.start_update(true);
            return;
        }
        if !asked && !self.st.cfg.general.updates {
            return;
        }
        let looking = asked || matches!(self.panel(), Some(What::Update | What::Settings(Page::Updates)));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Smooth {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        unsafe {
            let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
        }
        let len = smooth_core::date::exact(t.total);
        self.say(if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        if was.look.live_path != now.look.live_path || was.look.live_monitor != now.look.live_monitor {
            self.reconcile_movie(true);
        }
        if was.bar.cpu_temperature != now.bar.cpu_temperature {
            self.st.processes.hide_temperature();
            self.after(Tick::Stats, 0);
        }
        if was.general.diagnostics != now.general.diagnostics {
            diagnostics::configure(now.general.diagnostics);
            Log::Enabled.record();
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            self.look();
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            self.after(Tick::Restyle, 25);
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (g.replace_taskbar, g.win_key, g.alt_tab, g.media_keys, g.clips_key && c.feeds.clipboard, c.modules.win_e, c.bar.reserve_space, c.bar.hide, c.bar.hide_in_browser, c.bar.hide_in_apps)
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if needs_notifications(&was) != needs_notifications(&now) {
            let _ = self.to.notes.send(notify::Cmd::Watch(needs_notifications(&now)));
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if was.general.updates != now.general.updates || was.general.auto_install_updates != now.general.auto_install_updates {
            self.cancel(Tick::Update);
            if now.general.updates {
                self.after(Tick::Update, 0);
            }
            if self.pending_update.is_some() {
                self.later(Tick::InstallUpdate, 0);
            }
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if (was.modules.show_hidden, was.modules.newest, was.modules.fd) != (now.modules.show_hidden, now.modules.newest, now.modules.fd) && self.panel() == Some(&What::Files) {
            self.queue_files(0);
        }
        if was.modules.folders != now.modules.folders {
            self.folder_setting();
        }
        if (was.modules.directlook, was.modules.browse_archives, was.modules.file_glass, was.modules.show_hidden)
            != (now.modules.directlook, now.modules.browse_archives, now.modules.file_glass, now.modules.show_hidden)
            || was.look != now.look
        {
            self.later(Tick::FileTheme, 200);
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.files_button != now.bar.files_button || was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify || was.bar.icon_size != now.bar.icon_size {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
        }
        if !ok {
            Log::SaveError.record();
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.st.live.movie = None;
        self.mouse_watch = None;
        win::accept_folders(None);
        if self.st.cfg.modules.folders && !self.run.trial && !self.run.hands_off {
            if let Ok(exe) = std::env::current_exe() {
                crate::folder_default::disable(&exe);
            }
        }
        self.leave_files();
        self.screen_time();
        self.save();
        audio::stop_listening();
        keys::stop();
        tray::stop();
        self.screens = Default::default();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}

#[cfg(test)]
fn check_panel_motion(a: &mut App) -> Result<()> {
    use windows::Win32::Foundation::RECT;
    let (visual, id, height) = (a.screens[0].show, a.screens[0].m.id, a.screens[0].m.h);
    let bounds = || -> Result<RECT> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(util::hwnd(visual), &mut r)? };
        Ok(r)
    };
    let slot = Slot::Bar(Island::Pill);
    let saved = (a.motion, a.st.cfg.bar.edge, a.st.cfg.bar.floating_panels);
    a.st.cfg.bar.floating_panels = false;
    let later = || Instant::now() + Duration::from_secs(2);
    for edge in [Edge::Top, Edge::Bottom] {
        a.motion = Motion { reduced: true, ..Default::default() };
        a.st.cfg.bar.edge = edge;
        a.dirty = topic::ALL;
        a.settle();
        let strip = bounds()?;
        assert!(strip.bottom - strip.top < height);
        let picker = crate::snap::Picker::example(&a.screens[0].m, a.screens[0].scale, &a.st.cfg.bar);
        a.st.zones = Some(picker);
        a.dirty = topic::ZONES;
        a.settle();
        assert_eq!(bounds()?.bottom - bounds()?.top, height);
        assert!(a.screens[0].hit(&a.st, picker.bounds.cx(), picker.bounds.cy()).is_none(), "must not steal the active drag");
        a.screens[0].check_zone_surfaces(&a.st, true);
        a.event(Ev::Display);
        a.cancel(Tick::Display);
        a.settle();
        a.screens[0].tick(later());
        assert!(a.st.zones.is_none() && !a.waiting(Tick::Zones));
        a.screens[0].check_zone_surfaces(&a.st, false);
        assert_eq!(bounds()?, strip, "zone preview left a full-screen host behind");
        println!("Window zones: {edge:?}, click-through, preview and display reset passed");
        a.motion = Motion::default();
        a.open(What::Home, Some(id), None);
        a.settle();
        let home = a.screens[0].surface(slot).unwrap().rect;
        assert!(a.screens[0].surface(slot).unwrap().glass.morphing());
        a.screens[0].tick(later());
        assert!(a.screens[0].surface(slot).unwrap().glass.gpu_ready());
        for repeat in 0..2 {
            a.close(true);
            a.settle();
            let fold = bounds()?;
            assert_eq!(fold.bottom - fold.top, height, "the native window clipped a closing panel");
            assert!(a.screens[0].surface(slot).unwrap().glass.morphing());
            assert!(a.screens[0].hit(&a.st, home.cx(), home.cy()).is_none(), "a closing panel intercepted a click");
            if repeat == 0 {
                a.open(What::Home, Some(id), None);
                a.settle();
                a.screens[0].tick(later());
                assert_eq!(a.panel(), Some(&What::Home));
                assert!(a.screens[0].surface(slot).unwrap().glass.gpu_ready());
            }
        }
        a.screens[0].tick(later());
        let closed = bounds()?;
        assert_eq!((closed.top, closed.bottom), (strip.top, strip.bottom));
        a.motion.reduced = true;
        a.open(What::Home, Some(id), None);
        a.settle();
        a.close(true);
        a.settle();
        assert!(!a.screens[0].surface(slot).unwrap().glass.morphing());
        let closed = bounds()?;
        assert_eq!((closed.top, closed.bottom), (strip.top, strip.bottom));
        a.open(What::Start, Some(id), None);
        a.settle();
        let s = &a.screens[0];
        let r = s.surface(Slot::Pop).unwrap().rect;
        let (w, h) = (s.ctx.w, s.ctx.h);
        let inset = crate::layout::MARGIN + crate::views::bar::pill_height(&a.st) + if a.st.cfg.bar.magnify { 16.0 } else { 10.0 };
        let check_anchor = |panel: Rect| {
            assert!((panel.cx() - w / 2.0).abs() <= 0.51);
            let near = if edge == Edge::Top { panel.y } else { h - panel.bottom() };
            assert!((near - inset).abs() <= 0.51, "{edge:?} {panel:?} on {w}x{h}");
        };
        check_anchor(r);
        a.act(Act::ToggleAllApps, a.keyboard());
        a.settle();
        assert_eq!(a.screens[0].surface(Slot::Pop).unwrap().rect, r);
        a.close(true);
        a.settle();
        a.open(What::Start, Some(id), None);
        a.settle();
        assert!(!a.st.start_all);
        a.st.drafts.insert(Field::Search, TextBox::new("notepad"));
        a.edited(Field::Search);
        a.settle();
        let search = a.screens[0].surface(Slot::Pop).unwrap().rect;
        check_anchor(search);
        a.close(true);
        a.settle();
        println!("Home {edge:?} kept {height}px through close, released input and restored {}px. Start {r:?}, search {search:?} on {w}x{h}.", strip.bottom - strip.top);
    }
    (a.motion, a.st.cfg.bar.edge, a.st.cfg.bar.floating_panels) = saved;
    a.dirty = topic::ALL;
    a.settle();
    Ok(())
}

/// Run on a separate Windows desktop with an empty test profile. Drive the
/// same Win-key handler as the keyboard hook, without sending keys to a game.
#[cfg(test)]
#[test]
#[ignore = "requires a Windows compositor and an isolated SMOOTH_LIQUID_HOME"]
fn win_panels_over_fullscreen() -> Result<()> {
    use crate::browser::Front;
    assert!(std::env::var_os("SMOOTH_TEST").is_some());
    let profile = std::env::var_os("SMOOTH_LIQUID_HOME").expect("set SMOOTH_LIQUID_HOME to an empty directory");
    assert!(std::fs::read_dir(profile).expect("missing test profile").next().is_none());
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        windows::Win32::System::Ole::OleInitialize(None)?;
    }
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    let mut a = App::new(Run { trial: true, hands_off: true, screens: 1 })?;
    // Rebuild using real monitor handles without changing the Windows desktop.
    // The test is also runnable with one monitor.
    let original_input = a.screens[0].input;
    a.start_over_on(Vec::new());
    assert_eq!(a.screens[0].input, original_input);
    assert!(a.waiting(Tick::Display));
    a.cancel(Tick::Display);
    let count = util::monitors().len().min(2);
    for mask in [3, 1, 3, 1] {
        let m = a.screens[0].m.id;
        a.edge_dwell.poll(Some(m), false, Instant::now());
        assert!(a.edge_dwell.pending());
        a.revealed = Some(m);
        a.after(Tick::Reveal, 30);
        win::capture(Some(a.screens[0].input));
        assert!(win::captured());
        win::reset_pointer(std::iter::empty());
        assert!(win::captured(), "an unrelated window must retain its capture");
        a.run.screens = mask;
        if count == 2 {
            a.rebuild();
        } else {
            a.start_over();
        }
        assert_eq!(a.screens.len(), if mask == 1 { 1 } else { count });
        assert!(!win::captured());
        assert!(!a.edge_dwell.pending());
        assert!(!a.waiting(Tick::Reveal));
        assert!(a.revealed.is_none());
        assert!(a.screens.iter().all(|s| unsafe { IsWindow(Some(util::hwnd(s.input))).as_bool() }));
        println!("After display change: {} monitors, no stale capture or hover", a.screens.len());
    }
    let m = a.screens[0].m.clone();
    a.st.cfg.look.glass = Glass::Widgets;
    a.st.cfg.look.edge_lens = true;
    a.st.cfg.look.request_borderless = false;
    a.st.cfg.bar.hide_in_apps = true;
    a.st.look.transparency = true;
    a.st.wins.clear();
    let base = Bitmap::new(m.w as u32, m.h as u32, vec![255; (m.w * m.h * 4) as usize]);
    a.walls.insert(m.id, (base.clone(), base));
    a.look();
    a.restyle();
    a.covered.clear();
    a.screens[0].front = Front::Normal;
    a.settle();
    let status = Slot::Bar(Island::Status);
    assert!(a.screens[0].surface(status).unwrap().glass.gpu_ready());
    assert!(a.painted);
    let visual = a.screens[0].show;
    let input = a.screens[0].input;
    let visible = |h| unsafe { IsWindowVisible(util::hwnd(h)).as_bool() };
    win::visible(visual, false);
    win::visible(input, false);
    assert!(!visible(visual) && !visible(input));
    a.tick(Tick::Health);
    assert!(visible(visual) && visible(input));
    assert!(!a.protected, "trial must never hide Explorer");
    a.screens[0].side = Side::Gone;
    win::visible(visual, false);
    a.tick(Tick::Health);
    assert!(!visible(visual), "respect intentional auto-hide");
    a.game = true;
    win::visible(input, false);
    a.tick(Tick::Health);
    assert!(!visible(visual) && !visible(input), "no game overlay");
    a.game = false;
    a.screens[0].side = Side::Here;
    a.tick(Tick::Health);
    assert!(visible(visual) && visible(input));
    println!("Hidden visual/input recovered, trial, auto-hide and game respected");
    check_panel_motion(&mut a)?;

    if let Some(dir) = std::env::var_os("SMOOTH_FILES_FIXTURE") {
        use crate::files::{Action, Place};
        a.st.files.place = Place::Folder(dir.into());
        let original_edge = a.st.cfg.bar.edge;
        let await_files = |a: &mut App| {
            let since = Instant::now();
            a.cancel(Tick::Browse);
            a.tick(Tick::Browse);
            while a.st.files.busy && since.elapsed() < Duration::from_secs(8) {
                if let Ok(Msg::FilePanel(reply)) = a.rx.recv_timeout(Duration::from_millis(50)) {
                    a.message(Msg::FilePanel(reply));
                }
            }
            assert!(!a.st.files.busy && a.st.files.error.is_none(), "{:?}", a.st.files.error);
            a.settle();
        };
        let monitor = a.screens[0].m.id;
        for edge in [smooth_core::config::Edge::Top, smooth_core::config::Edge::Bottom] {
            a.st.cfg.bar.edge = edge;
            a.dirty = topic::ALL;
            a.settle();
            let bar = a.screens[0].surface(Slot::Bar(Island::Apps)).unwrap();
            let button = bar.page.out.spots.iter().find(|s| matches!(s.act, Act::Files(crate::files::Action::Launch))).unwrap();
            let click = crate::acts::At { monitor, slot: Slot::Bar(Island::Apps), from: button.r.offset(bar.rect.x, bar.rect.y), x: 0., y: 0. };
            let (left, right) = (button.act.clone(), button.alt.clone());
            a.act(right, click);
            a.settle();
            assert_eq!(a.panel(), Some(&What::Settings(Page::Modules)));
            let settings = a.screens.preferences.as_ref().expect("native settings");
            assert!(settings.surface(Slot::Sheet).is_some());
            assert!(a.screens[0].surface(Slot::Sheet).is_none());
            let hw = settings.input;
            let native = util::hwnd(hw);
            let style = unsafe { GetWindowLongW(native, GWL_STYLE) } as u32;
            assert_eq!(style & WS_OVERLAPPEDWINDOW.0, WS_OVERLAPPEDWINDOW.0);
            assert_eq!(unsafe { GetWindowLongW(native, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST.0, 0);
            // Exercise the non-client path without driving the user's mouse.
            let (x, y, cw, ch, _) = win::preferences_frame(hw).expect("client area");
            unsafe {
                let mut r = windows::Win32::Foundation::RECT::default();
                GetWindowRect(native, &mut r)?;
                SetWindowPos(native, None, r.left + 20, r.top + 10, r.right - r.left - 100, r.bottom - r.top - 65, SWP_NOZORDER | SWP_NOACTIVATE)?;
            }
            a.event(Ev::WindowLayout(hw));
            a.settle();
            let (xx, yy, nw, nh, _) = win::preferences_frame(hw).unwrap();
            assert_ne!((xx, yy), (x, y));
            assert_ne!((nw, nh), (cw, ch));
            assert_eq!(a.screens.preferences.as_ref().map(|s| (s.m.x, s.m.y, s.m.w, s.m.h)), Some((xx, yy, nw, nh)));
            unsafe { let _ = ShowWindow(native, SW_SHOWMINNOACTIVE); }
            a.event(Ev::WindowLayout(hw));
            a.settle();
            assert!(a.screens.preferences.as_ref().unwrap().minimized);
            a.event(Ev::Active(hw, false));
            a.settle();
            assert!(a.panel().is_none() && wins::exists(hw));
            a.event(Ev::Call(Call::Show));
            assert_eq!(a.panel(), Some(&What::Settings(Page::Modules)));
            assert_eq!(a.screens.preferences.as_ref().unwrap().input, hw);
            a.event(Ev::WindowLayout(hw));
            a.settle();
            assert!(!a.screens.preferences.as_ref().unwrap().minimized);
            a.event(Ev::Active(hw, false));
            a.open(What::Start, Some(monitor), None);
            a.settle();
            assert!(wins::exists(hw));
            assert_eq!(a.panel(), Some(&What::Start));
            a.event(Ev::Active(hw, true));
            a.settle();
            assert_eq!(a.panel(), Some(&What::Settings(Page::Modules)));
            a.event(Ev::WindowClose(hw));
            assert!(!wins::exists(hw));
            a.settle();
            assert!(matches!(left, Act::Files(Action::Launch)));
            a.act(Act::Open(What::Files), click);
            await_files(&mut a);
            assert_eq!(a.panel(), Some(&What::Files));
            assert_eq!(a.st.field, Some(Field::Filename));
            let pop = a.screens[0].surface(Slot::Pop).unwrap();
            assert!(pop.glass.gpu_ready());
            let wide = pop.rect.w;
            a.set(|c| c.modules.wide = false);
            a.settle();
            let compact = a.screens[0].surface(Slot::Pop).unwrap().rect.w;
            assert!(compact <= 560.0 && compact <= wide);
            assert!(a.unsaved.config && a.defer_auto_install());
            a.cancel(Tick::Save);
            a.save();
            assert!(!a.unsaved.config);
            assert!(!Config::load(&file("config.toml")).modules.wide);
            a.set(|c| c.modules.wide = true);
            a.settle();
            assert_eq!(a.screens[0].surface(Slot::Pop).unwrap().rect.w, wide);
            println!("Files {:?} GPU ready, widths {wide} / {compact}", edge);
            let root = a.st.files.path.clone();
            let child = root.join("Папка 1");
            a.file_action(Action::Visit(Place::Folder(child.clone())));
            await_files(&mut a);
            for (forward, expected) in [(false, &root), (true, &child), (false, &root)] {
                a.file_action(Action::History(forward));
                await_files(&mut a);
                assert_eq!(&a.st.files.path, expected);
            }
            a.set(|c| c.modules.fd = false);
            a.st.drafts.insert(Field::Filename, TextBox::new("отчет"));
            a.edited(Field::Filename);
            await_files(&mut a);
            assert!(a.st.files.listing.rows.is_empty());
            a.set(|c| c.modules.fd = true);
            a.st.drafts.insert(Field::Filename, TextBox::new("отчет"));
            a.edited(Field::Filename);
            assert!(a.waiting(Tick::Browse));
            await_files(&mut a);
            assert_eq!(a.st.files.listing.rows.len(), 1);
            let hit = a.st.files.listing.rows[0].path.clone();
            a.file_action(Action::Inspect(hit.clone()));
            a.settle();
            assert_eq!(a.st.files.selected, Some(hit));
            a.set(|c| c.modules.dust = false);
            a.file_action(Action::Usage);
            assert!(!a.st.files.usage && !a.st.files.busy);
            a.set(|c| c.modules.dust = true);
            a.file_action(Action::Usage);
            assert!(a.st.files.selected.is_none());
            await_files(&mut a);
            assert!(a.st.files.listing.total.is_some());
            a.file_action(Action::Refresh);
            a.close(true);
            assert!(!a.waiting(Tick::Browse));
            assert!(!a.st.files.busy && a.st.files.listing.rows.is_empty());
            a.settle();
            println!("Files {:?} opened, searched, measured and closed", edge);
        }
        a.st.cfg.bar.edge = original_edge;
        a.dirty |= topic::ALL;
        a.settle();
        // Changes to the file tools postpone updates until the profile is saved.
        assert!(a.unsaved.config && a.defer_auto_install());
        a.cancel(Tick::Save);
        a.save();
        assert_eq!(Config::load(&file("config.toml")).modules, a.st.cfg.modules);
    }

    assert!(!a.defer_auto_install());
    a.covered.push(m.id);
    assert!(a.defer_auto_install());
    a.screens[0].front = Front::App;
    a.aside();
    assert_eq!(a.screens[0].side, Side::Gone);
    a.key(keys::Key::Win);
    a.settle();
    assert_eq!(a.panel(), Some(&What::Start));
    assert_eq!(a.screens[0].side, Side::Here);
    let matte = |a: &App, slot: Slot| {
        let s = a.screens[0].surface(slot).unwrap();
        assert!(!s.glass.uses_lens(), "unpainted or stale GPU texture for {:?}", s.what);
        println!("matte {:?} {:.0} x {:.0}", s.what, s.rect.w, s.rect.h);
    };
    matte(&a, Slot::Pop);
    for floating in [false, true] {
        a.st.cfg.bar.floating_panels = floating;
        a.key(keys::Key::Quick);
        a.settle();
        matte(&a, if floating { Slot::Pop } else { status });
        a.open(What::Widget(Island::Cpu), Some(m.id), None);
        a.settle();
        matte(&a, Slot::Pop);
        matte(&a, status);
    }
    a.key(keys::Key::Win);
    a.settle();
    assert_eq!(a.screens[0].side, Side::Gone);
    a.covered.clear();
    a.screens[0].front = Front::Normal;
    a.dirty |= topic::CLOCK;
    a.settle();
    assert!(!a.defer_auto_install());
    assert_eq!(a.screens[0].side, Side::Here);
    assert!(a.screens[0].surface(status).unwrap().glass.gpu_ready());
    // Win+E must start the packaged tabbed manager. The compact panel is a
    // separate action in Module settings. Only close this test's own window.
    a.st.cfg.modules.win_e = true;
    a.game = false;
    {
        a.key(keys::Key::Files);
        a.settle();
        assert!(a.panel().is_none());
        {
            use windows::core::{w, PCWSTR};
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindow, PostMessageW, WM_CLOSE};
            let (folder, class, name) = ("modules/rustyfiles", w!("GPUI::Window"), "rustyfiles.exe");
            let owned = util::data_dir().join(folder).to_string_lossy().to_lowercase();
            let start = Instant::now();
            let manager = loop {
                let mut last = None;
                let mut found = None;
                while let Ok(h) = unsafe { FindWindowExW(None, last, class, PCWSTR::null()) } {
                    last = Some(h);
                    let path = util::process_path(smooth_platform::wins::pid(h)).unwrap_or_default().to_lowercase();
                    if std::path::Path::new(&path).starts_with(&owned) && path.ends_with(name) && unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h).as_bool() } {
                        found = Some(h);
                        break;
                    }
                }
                if let Some(h) = found {
                    break h;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "missing Liquid file manager, tabs, search or sidebar");
                std::thread::sleep(Duration::from_millis(50));
            };
            eprintln!("Win+E opened the embedded {name}");
            if option_env!("SMOOTH_RF_PAYLOAD").is_some() {
                let profile = util::data_dir().join("modules/rustyfiles/profile");
                let logfile = profile.join("rustyfiles.log");
                let reloads = || std::fs::read_to_string(&logfile).unwrap_or_default().matches("Liquid appearance applied").count();
                let wait = |before: usize| {
                    let since = Instant::now();
                    while reloads() <= before {
                        assert!(since.elapsed() < Duration::from_secs(8), "missing Liquid appearance event");
                        std::thread::sleep(Duration::from_millis(60));
                    }
                };
                wait(0);
                let pid = smooth_platform::wins::pid(manager);
                for (dark, glass, accent, material) in [(false, Glass::Solid, "#28469a", "solid"), (true, Glass::Widgets, "#df7461", "acrylic")] {
                    let before = reloads();
                    a.st.cfg.look.glass = glass;
                    a.st.cfg.look.theme = if dark { Theme::Dark } else { Theme::Light };
                    a.st.cfg.look.accent = accent.into();
                    a.st.cfg.look.font = "Calibri".into();
                    a.st.cfg.modules.file_glass = smooth_core::config::FileGlass::Live;
                    // In compatibility mode even an old explicit Live preference must stay matte.
                    a.st.cfg.look.request_borderless = !util::win11();
                    a.look();
                    a.run.hands_off = false;
                    a.sync_file_theme();
                    a.run.hands_off = true;
                    wait(before);
                    let settings = std::fs::read_to_string(profile.join("settings.toml")).unwrap().parse::<toml::Table>().unwrap();
                    assert_eq!(settings["backdrop"].as_str(), Some(material));
                    assert_eq!(settings["theme"].as_str(), Some(if dark { "dark" } else { "light" }));
                    assert_eq!(settings["accent_color"].as_str(), Some(accent));
                    assert_eq!(settings["font"].as_str(), Some("Calibri"));
                    for key in ["accent_active_tab", "accent_address_bar", "accent_commandbar"] {
                        assert_eq!(settings[key].as_bool(), Some(false));
                    }
                    assert_eq!(settings["toolbar_accent_icons"].as_bool(), Some(true));
                    assert!(unsafe { IsWindow(Some(manager)).as_bool() });
                    assert_eq!(smooth_platform::wins::pid(manager), pid);
                    let log = std::fs::read_to_string(&logfile).unwrap();
                    assert!(log.contains("theme Smooth Liquid: 24 dark and 24 light colours"));
                    println!("RustyFiles applied {accent} {material} to the same window");
                }
            }
            unsafe {
                PostMessageW(Some(manager), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            let start = Instant::now();
            while unsafe { IsWindow(Some(manager)).as_bool() } {
                assert!(start.elapsed() < Duration::from_secs(6), "manager did not close");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    a.leave();
    Ok(())
}
