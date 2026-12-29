// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(SnapMode { Top, Shift, Off });
choice!(SnapLayout { All, Halves, WideFirst, WideLast, Thirds, Main, Quarters });
choice!(FileGlass { Auto, Live, Matte });
choice!(GlassPreset { Custom, Economy, Frosted, Liquid });

/// The fields a material can change. Theme, accent, motion and capture
/// consent are independent. Keep the last manual mix across restarts.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct GlassMix {
    glass: Glass,
    edge_lens: bool,
    tint: f32,
    file_glass: FileGlass,
}

impl GlassPreset {
    pub fn recommended(dedicated_bytes: Option<usize>) -> Self {
        // Conservative default for shared-memory adapters, not a GPU rating.
        if dedicated_bytes.is_some_and(|bytes| bytes > (2usize << 30)) {
            Self::Liquid
        } else {
            Self::Frosted
        }
    }

    fn mix(self) -> Option<GlassMix> {
        Some(match self {
            Self::Economy => GlassMix { glass: Glass::Solid, edge_lens: false, tint: 0.90, file_glass: FileGlass::Matte },
            Self::Frosted => GlassMix { glass: Glass::Live, edge_lens: false, tint: 0.56, file_glass: FileGlass::Matte },
            Self::Liquid => GlassMix { glass: Glass::Widgets, edge_lens: true, tint: 0.32, file_glass: FileGlass::Auto },
            Self::Custom => return None,
        })
    }
}

impl Config {
    fn glass_mix(&self) -> GlassMix {
        GlassMix { glass: self.look.glass, edge_lens: self.look.edge_lens, tint: self.look.tint, file_glass: self.modules.file_glass }
    }

    /// Preview the saved manual mix without applying or mutating it.
    pub fn glass_sample(&self, preset: GlassPreset) -> (Glass, f32, bool) {
        let custom = if self.look.glass_preset == GlassPreset::Custom { None } else { self.look.custom_glass };
        let m = preset.mix().or(custom).unwrap_or_else(|| self.glass_mix());
        (m.glass, m.tint, m.edge_lens)
    }

    pub fn set_glass_preset(&mut self, preset: GlassPreset) {
        if self.look.glass_preset == preset {
            return;
        }
        let current = self.glass_mix();
        if self.look.glass_preset == GlassPreset::Custom {
            self.look.custom_glass = Some(current);
        }
        let mix = preset.mix().or(self.look.custom_glass).unwrap_or(current);
        self.look.glass_preset = preset;
        self.look.glass = mix.glass;
        self.look.edge_lens = mix.edge_lens;
        self.look.tint = mix.tint;
        self.modules.file_glass = mix.file_glass;
    }
}
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Glass { Live, Wallpaper, Widgets, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(WindowMotion { System, Smooth, ToIcon });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl, Ru });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Tray,
}

impl Island {
    pub const ALL: &'static [Island] =
        &[Island::Status, Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Disk, Island::Network, Island::Ai, Island::Github, Island::ScreenTime, Island::Wallpaper, Island::Tray];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub modules: Modules,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    pub dismissed_news: String,
    /// Ask GitHub for new versions.
    pub updates: bool,
    /// Legacy profiles without this flag keep their check-only behavior.
    pub auto_install_updates: bool,
    /// Only typed local events, capped at one MiB. No automatic uploads.
    pub diagnostics: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    pub glass_preset: GlassPreset,
    custom_glass: Option<GlassMix>,
    /// Use the Smooth lens on the perimeter of live widgets.
    pub edge_lens: bool,
    /// Ask Windows for permission to omit its window-capture indicator.
    pub request_borderless: bool,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// Optional RGB for solid panels only.
    pub panel_color: String,
    /// Opt-in muted local movie. No player is started for the default profile.
    pub live_path: String,
    pub live_monitor: String,
    pub font: String,
    pub style: MotionStyle,
    pub windows: WindowMotion,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    /// Put clock, language and status indicators on the left as one group.
    pub status_left: bool,
    pub snap: SnapMode,
    /// Only explicit choices. An unrecognised display starts with all layouts.
    pub snap_layouts: BTreeMap<String, SnapLayout>,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Reveal the bar at the screen edge while the browser is maximised.
    pub hide_in_browser: bool,
    /// Separate from browsers so existing browser-only profiles keep their behaviour.
    pub hide_in_apps: bool,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// Stored here for compatibility with the first file panel.
    pub files_button: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    /// Real transmission of the collapsed bar on Windows 10, independent of wallpaper tint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub win10_transparency: Option<u8>,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    pub cpu_temperature: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

impl Bar {
    /// An appbar reservation is permanent across applications. Suspend it
    /// while the browser can expand to the edge, preserving the preference.
    pub fn reserves_space(&self) -> bool {
        self.reserve_space && self.hide == Hide::Never && !self.hide_in_browser && !self.hide_in_apps
    }

    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const TRANSPARENCY_MAX: u8 = 35;

    pub fn transparency_percent(&self) -> u8 {
        self.win10_transparency.unwrap_or(22).min(Self::TRANSPARENCY_MAX)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            dismissed_news: String::new(),
            updates: false,
            auto_install_updates: false,
            diagnostics: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            glass_preset: GlassPreset::Custom,
            custom_glass: None,
            theme: Theme::Dark,
            glass: Glass::Widgets,
            edge_lens: true,
            request_borderless: true,
            tint: 0.32,
            accent: String::new(),
            panel_color: String::new(),
            live_path: String::new(),
            live_monitor: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            windows: WindowMotion::System,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
/// The file browser itself is always available, including with all helpers off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActivityModules {
    pub rtop: bool,
    pub steamlocate: bool,
    pub notify: bool,
    pub background_io: bool,
}

impl Default for ActivityModules {
    fn default() -> Self {
        Self { rtop: false, steamlocate: true, notify: false, background_io: false }
    }
}

impl ActivityModules {
    pub fn count(&self) -> usize {
        [self.rtop, self.steamlocate, self.notify, self.background_io].into_iter().filter(|v| *v).count()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modules {
    pub activity: ActivityModules,
    // Always true in newly saved profiles, even after an explicit opt-out.
    pub folder_defaults_applied: bool,
    pub wide: bool,
    pub fd: bool,
    pub dust: bool,
    pub preview_in_rustyfiles: bool,
    pub directlook: bool,
    pub browse_archives: bool,
    pub file_glass: FileGlass,
    pub collapsed: bool,
    pub win_e: bool,
    pub folders: bool,
    pub show_hidden: bool,
    pub newest: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self {
            activity: ActivityModules::default(),
            folder_defaults_applied: true,
            wide: true,
            fd: true,
            dust: true,
            preview_in_rustyfiles: true,
            directlook: true,
            browse_archives: true,
            file_glass: FileGlass::Auto,
            collapsed: false,
            win_e: false,
            folders: false,
            show_hidden: false,
            newest: false,
        }
    }
}

impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            status_left: false,
            snap: SnapMode::Top,
            snap_layouts: BTreeMap::new(),
            order: vec![Pill, Memory, Cpu, Tray, Ai, Status, Apps],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            hide_in_browser: false,
            hide_in_apps: false,
            reserve_space: false,
            files_button: true,
            icon_size: 26.0,
            win10_transparency: None,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            cpu_temperature: false,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: false }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: false, codex: false, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            modules: section(&t, "modules"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
        };
        if t.get("look").is_some_and(|l| l.get("glass_preset").is_none()) && Some(c.glass_mix()) == GlassPreset::Liquid.mix() {
            c.look.glass_preset = GlassPreset::Liquid;
        }
        if let Some(m) = t.get("modules").and_then(toml::Value::as_table) {
            // The old preview button flag was independent of the manager picker.
            if !m.contains_key("preview_in_rustyfiles") {
                if let Some(v) = m.get("rexplorer").and_then(toml::Value::as_bool) {
                    c.modules.preview_in_rustyfiles = v;
                }
            }
            // Only old RustyFiles profiles qualify. A trial can save the
            // pending migration before the first normal start, without a picker.
            let previous = m.get("rustyfiles");
            let pending = match m.get("folder_defaults_applied") {
                Some(toml::Value::Boolean(false)) => previous.is_none() || previous.and_then(toml::Value::as_bool) == Some(true),
                None => previous.and_then(toml::Value::as_bool) == Some(true),
                _ => false,
            };
            c.modules.folder_defaults_applied = !pending;
        }
        c.repair();
        c
    }
    pub fn apply_folder_defaults(&mut self) -> bool {
        if self.modules.folder_defaults_applied {
            return false;
        }
        self.modules.folder_defaults_applied = true;
        self.modules.win_e = true;
        self.modules.folders = true;
        true
    }
    pub fn repair(&mut self) {
        self.general.auto_install_updates &= self.general.updates;
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.32 };
        if self.look.custom_glass.is_some_and(|mix| !(0.3..=0.95).contains(&mix.tint)) {
            self.look.custom_glass = None;
        }
        if self.look.glass_preset.mix().is_some_and(|mix| mix != self.glass_mix()) {
            self.look.glass_preset = GlassPreset::Custom;
        }
        self.bar.win10_transparency = self.bar.win10_transparency.map(|v| v.min(Bar::TRANSPARENCY_MAX));
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        if Color::parse(&self.look.panel_color).is_none() {
            self.look.panel_color.clear();
        }
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    // Keep legacy parsing defaults for partial profiles. A first run uses the
    // Liquid layout regardless of the path or the display used to install it.
    fn first_run() -> Self {
        let mut c = Self::default();
        // Apply only to a new profile. Serde defaults stay conservative for upgrades.
        c.general.updates = true;
        c.general.auto_install_updates = true;
        c.modules.win_e = true;
        c.modules.folders = true;
        c.look.glass_preset = GlassPreset::Liquid;
        c.look.accent = "#4ade80".into();
        c.bar.hide_in_apps = true;
        c.bar.hide_in_browser = true;
        c.bar.reserve_space = false;
        c
    }
    pub fn load(path: &Path) -> Config {
        // A locked or unreadable file also gives None. Do not treat it as a new installation.
        let missing = matches!(path.try_exists(), Ok(false));
        let Some(t) = crate::store::read(path) else { return if missing { Self::first_run() } else { Self::default() } };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn activity_defaults_and_folder_upgrade_are_independent() {
        let fresh = Config::first_run();
        assert!(fresh.modules.win_e && fresh.modules.folders);
        assert!(fresh.modules.activity.steamlocate);
        assert_eq!(fresh.modules.activity.count(), 1);
        let mut old = Config::parse("[modules]\nrustyfiles = true\nwin_e = false\nfolders = false\n[home]\ncalendar = true\ntimer = false");
        // Preview mode may save other settings before the first normal start.
        let mut after_trial = Config::parse(&toml::to_string_pretty(&old).unwrap());
        assert!(after_trial.apply_folder_defaults());
        assert!(after_trial.modules.win_e && after_trial.modules.folders);
        assert!(old.apply_folder_defaults());
        assert!(old.modules.win_e && old.modules.folders && !old.home.timer);
        assert_eq!(old.modules.activity, fresh.modules.activity);
        old.modules.folders = false;
        old.modules.win_e = false;
        old.modules.activity = ActivityModules { rtop: true, steamlocate: false, notify: true, background_io: true };
        let mut after = Config::parse(&toml::to_string_pretty(&old).unwrap());
        assert!(!after.apply_folder_defaults());
        assert!(!after.modules.win_e && !after.modules.folders);
        assert_eq!(after.modules.activity, old.modules.activity);
        let mut other = Config::parse("[modules]\nrustyfiles = false\nwin_e = true\nfolders = false");
        assert!(!other.apply_folder_defaults());
        assert!(other.modules.win_e && !other.modules.folders);
        let mut broken = Config::parse("[modules]\nrustyfiles = 42");
        assert!(!broken.apply_folder_defaults());
    }
    #[test]
    fn snap_preferences_follow_the_display_and_preserve_existing_profiles() {
        let mut c = Config::parse("[bar]\nedge = 'top'\nlabels = true\n");
        assert_eq!(c.bar.snap, SnapMode::Top);
        assert!(c.bar.snap_layouts.is_empty());
        c.bar.snap = SnapMode::Shift;
        c.bar.snap_layouts.insert(r"\\?\DISPLAY#A".into(), SnapLayout::Thirds);
        c.bar.snap_layouts.insert(r"\\?\DISPLAY#B".into(), SnapLayout::Quarters);
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert_eq!(saved.bar, c.bar);
        assert_eq!(saved.bar.edge, Edge::Top);
        assert!(saved.bar.labels);
    }

    #[test]
    fn bar_transparency_is_optional_bounded_and_independent_of_glass_presets() {
        let c = Config::parse("[bar]\nicon_size = 27.0");
        assert_eq!(c.bar.transparency_percent(), 22);
        assert!(!toml::to_string(&c).unwrap().contains("win10_transparency"));
        let mut c = Config::parse("[bar]\nwin10_transparency = 90");
        assert_eq!(c.bar.win10_transparency, Some(Bar::TRANSPARENCY_MAX));
        c.bar.win10_transparency = Some(0);
        c.set_glass_preset(GlassPreset::Economy);
        c.set_glass_preset(GlassPreset::Liquid);
        assert_eq!(Config::parse(&toml::to_string(&c).unwrap()).bar.transparency_percent(), 0);
    }

    #[test]
    fn glass_presets_restore_manual_values_without_changing_permissions() {
        let mut cfg = Config::first_run();
        assert_eq!(cfg.look.glass_preset, GlassPreset::Liquid);
        cfg.look.request_borderless = false;
        cfg.look.tint = 0.71;
        cfg.modules.file_glass = FileGlass::Live;
        cfg.repair();
        assert_eq!(cfg.look.glass_preset, GlassPreset::Custom);
        let manual = cfg.glass_mix();
        for p in [GlassPreset::Economy, GlassPreset::Frosted, GlassPreset::Liquid] {
            cfg.set_glass_preset(p);
            cfg = Config::parse(&toml::to_string(&cfg).unwrap());
            assert_eq!(cfg.look.glass_preset, p);
            assert_eq!(Some(cfg.glass_mix()), p.mix());
            assert!(!cfg.look.request_borderless);
        }
        cfg.set_glass_preset(GlassPreset::Custom);
        assert_eq!(cfg.glass_mix(), manual);
        cfg.set_glass_preset(GlassPreset::Frosted);
        cfg.modules.file_glass = FileGlass::Auto;
        cfg.repair();
        assert_eq!(cfg.look.glass_preset, GlassPreset::Custom);
    }

    #[test]
    fn glass_presets_handle_legacy_profiles_and_invalid_manual_tint() {
        let mut cfg = Config::parse("[look]\nglass = 'widgets'\nedge_lens = true\ntint = 0.32");
        assert_eq!(cfg.look.glass_preset, GlassPreset::Liquid);
        cfg.look.custom_glass = Some(GlassMix { tint: f32::NAN, ..cfg.glass_mix() });
        cfg.repair();
        cfg.set_glass_preset(GlassPreset::Custom);
        assert_eq!(cfg.look.tint, 0.32);
        assert_eq!(GlassPreset::recommended(None), GlassPreset::Frosted);
        assert_eq!(GlassPreset::recommended(Some(2 << 30)), GlassPreset::Frosted);
        assert_eq!(GlassPreset::recommended(Some(4usize << 30)), GlassPreset::Liquid);
    }

    use super::*;
    #[test]
    fn maximised_apps_do_not_change_the_browser_preference() {
        let mut c = Config::parse("[bar]\nreserve_space = true\nhide = 'never'\nhide_in_browser = true");
        assert!(c.bar.hide_in_browser && !c.bar.hide_in_apps);
        c.bar.hide_in_browser = false;
        c.bar.hide_in_apps = true;
        let mut saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.hide_in_apps && !saved.bar.hide_in_browser && !saved.bar.reserves_space());
        saved.bar.hide_in_apps = false;
        assert!(saved.bar.reserves_space());
    }

    #[test]
    fn browser_hover_is_opt_in_and_restores_the_space_preference() {
        let mut c = Config::parse("[bar]\nreserve_space = true\nhide = 'never'");
        assert!(!c.bar.hide_in_browser);
        assert!(c.bar.reserves_space());
        c.bar.hide_in_browser = true;
        let mut saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.hide_in_browser && !saved.bar.reserves_space());
        assert_eq!(saved.bar.hide, Hide::Never);
        saved.bar.hide_in_browser = false;
        assert!(saved.bar.reserves_space());
        saved.bar.hide = Hide::Covered;
        assert!(!saved.bar.reserves_space());
        saved.bar.hide = Hide::Always;
        assert!(!saved.bar.reserves_space());
    }

    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn liquid_defaults_and_opt_out_survive_a_restart() {
        let mut c = Config::parse("[look]\nglass = \"widgets\"\ntint = 0.32");
        assert_eq!(c.look.glass, Glass::Widgets);
        assert!(c.look.edge_lens);
        assert!(c.look.request_borderless);
        c.look.edge_lens = false;
        c.look.request_borderless = false;
        c.repair(); // The same normalization App::set runs after a manual edit.
        assert_eq!(c.look.glass_preset, GlassPreset::Custom);
        assert!(!c.look.edge_lens && !c.look.request_borderless);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn only_a_new_profile_starts_with_automatic_updates() {
        let path = std::env::temp_dir().join(format!("liquid-fresh-{}-{}.toml", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let mut c = Config::load(&path);
        assert!(c.general.updates && c.general.auto_install_updates);
        for (check, install) in [(true, true), (true, false), (false, false)] {
            c.general.updates = check;
            c.general.auto_install_updates = install;
            c.save(&path).unwrap();
            assert_eq!(Config::load(&path), c);
        }
        for (saved, check) in [("", false), ("[general]\nupdates = false", false), ("[general]\nupdates = true", true), ("[general]\nupdates = false\nauto_install_updates = true", false)] {
            std::fs::write(&path, saved).unwrap();
            let old = Config::load(&path);
            assert_eq!((old.general.updates, old.general.auto_install_updates), (check, false));
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn legacy_checks_do_not_enable_installation() {
        let mut c = Config::parse("[general]\nupdates = true");
        assert!(c.general.updates && !c.general.auto_install_updates);
        c.general.auto_install_updates = true;
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.general.updates = false;
        c.repair();
        assert!(!c.general.auto_install_updates);
        assert!(!Config::default().general.auto_install_updates);
        assert_eq!(Config::default().bar.edge, Edge::Bottom);
    }
    #[test]
    fn public_profile_enables_rustyfiles_and_keeps_apps_centred() {
        let fresh = Config::first_run();
        assert!(fresh.bar.files_button && fresh.bar.hide_in_apps && fresh.bar.hide_in_browser);
        assert!(fresh.modules.win_e && fresh.modules.folders && !fresh.feeds.clipboard);
        let c = Config::default();
        use Island::*;
        assert_eq!(c.bar.order, [Pill, Memory, Cpu, Tray, Ai, Status, Apps]);
        assert!(!c.bar.reserve_space && c.general.replace_taskbar);
        assert!(c.general.name.is_empty() && c.bar.pins.is_none());
        assert!(!c.general.updates && !c.feeds.clipboard && !c.ai.t3 && !c.ai.codex);
        assert_eq!(c.look.glass, Glass::Widgets);
        assert!(c.look.edge_lens && c.look.request_borderless);
        assert_eq!(Config::parse(""), c);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.32, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}

#[test]
fn file_module_defaults_are_backward_compatible_and_independent() {
    let old = Config::parse("[bar]\nfiles_button = false");
    assert!(!old.bar.files_button);
    assert_eq!(old.modules, Modules::default());
    assert!(old.modules.preview_in_rustyfiles && old.modules.directlook && old.modules.browse_archives);
    assert_eq!(old.modules.file_glass, FileGlass::Auto);
    assert_eq!(Config::parse("[modules]\nfile_glass = 'matte'").modules.file_glass, FileGlass::Matte);
    let fallback = Config::parse("[modules]\nrustyfiles = false\ndirectlook = false\nbrowse_archives = false").modules;
    assert!(!fallback.directlook && !fallback.browse_archives && fallback.preview_in_rustyfiles);
    assert!(!old.modules.win_e && !old.modules.folders && !old.modules.show_hidden && !old.modules.newest && !old.modules.collapsed);
    let enabled = Config::parse("[modules]\nwin_e = true\nshow_hidden = true\nnewest = true").modules;
    assert!(enabled.win_e && enabled.show_hidden && enabled.newest && enabled.fd && enabled.dust);
    let saved = Config::parse("[modules]\nfd = false\ndust = false\nrexplorer = false\nwide = false");
    let migrated = toml::to_string(&saved.modules).unwrap();
    let keys = migrated.parse::<toml::Table>().unwrap();
    assert!(!keys.contains_key("rexplorer") && !keys.contains_key("rustyfiles"));
    assert_eq!(Config::parse(&format!("[modules]\n{migrated}")).modules, saved.modules);
    assert!(Config::parse("[modules]\nrexplorer = false\npreview_in_rustyfiles = true").modules.preview_in_rustyfiles);
    assert!(saved.bar.files_button);
    assert!(!saved.modules.fd && !saved.modules.dust && !saved.modules.preview_in_rustyfiles && !saved.modules.wide);
    assert_eq!(Config::parse(&toml::to_string(&saved).unwrap()).modules, saved.modules);
    let broken = Config::parse("[modules]\nfd = false\ndust = 'no'\nrexplorer = false");
    assert!(!broken.modules.fd && broken.modules.dust && !broken.modules.preview_in_rustyfiles);
}
