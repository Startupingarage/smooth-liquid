// Smooth Liquid. Added by Startupingarage on 2026-12-29. See CHANGES.md.
//! File window from the pinned RustyFiles sources or portable release. Only the manager is
//! bundled. DirectLook runs the same executable with --directlook.
mod load;
mod theme;
use super::{Manager, Outcome};
use crate::diagnostics::Event as Log;
use smooth_core::color::Palette;
use smooth_core::config::FileGlass;
use smooth_core::store::write_atomic;
use smooth_platform::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

const PACKED: &[u8] = include_bytes!(env!("SMOOTH_RF_PACKED"));
const LICENSE: &[u8] = include_bytes!("../../../../bundled/rustyfiles/LICENSE.txt");
include!(concat!(env!("OUT_DIR"), "/manager.rs"));
const BAD_FILE: &str = "File module missing or changed";
const BAD_PROFILE: &str = "Cannot open the file manager";
// Reuse a running manager's adaptive choice when only its colours change.
static PREPARE: Mutex<Option<&'static str>> = Mutex::new(None);
static LAST_STYLE: AtomicU64 = AtomicU64::new(0);

pub(super) struct Options {
    pub palette: Palette,
    pub font: String,
    revision: u64,
    pub language: &'static str,
    pub file_glass: FileGlass,
    pub material: &'static str,
    pub tint: f32,
    pub lens: bool,
    pub hidden: bool,
    pub preview: bool,
    pub archives: bool,
}

// Prefer the compositor's matte material on shared-memory and small
// adapters even at idle. This is a conservative default, not a GPU rating.
// The Live setting bypasses this heuristic but never the capture policy.
pub(super) fn has_headroom(dedicated_bytes: Option<usize>) -> bool {
    use smooth_core::config::GlassPreset;
    GlassPreset::recommended(dedicated_bytes) == GlassPreset::Liquid
}

impl Options {
    pub fn from_app(app: &crate::app::App, transparent: bool, live: bool) -> Self {
        use smooth_core::i18n;
        let cfg = &app.st.cfg;
        Self {
            palette: app.st.theme_colors(false),
            font: cfg.look.font.clone(),
            revision: LAST_STYLE.fetch_add(1, Ordering::Relaxed) + 1,
            language: if i18n::russian() {
                "ru-RU"
            } else if i18n::polish() {
                "pl-PL"
            } else {
                "en"
            },
            file_glass: cfg.modules.file_glass,
            material: if !transparent {
                "solid"
            } else if live && std::env::var_os("SMOOTH_NO_GPU").is_none() && (cfg.modules.file_glass != FileGlass::Auto || has_headroom(app.gfx.dedicated_video_memory())) {
                "glass"
            } else {
                "acrylic"
            },
            tint: cfg.look.tint,
            lens: cfg.look.edge_lens,
            hidden: cfg.modules.show_hidden,
            preview: cfg.modules.directlook,
            archives: cfg.modules.browse_archives,
        }
    }

    // A cold PDH provider can take hundreds of milliseconds. Start it once
    // asynchronously after the bar is ready, never at the expense of a click.
    pub(super) fn prime() {
        drop(load::begin());
    }

    // A module preference cannot re-enable capture if Liquid has turned it off.
    fn adjust_glass(&mut self, busy: Option<bool>) {
        if self.material == "glass" && (self.file_glass == FileGlass::Matte || self.file_glass == FileGlass::Auto && busy != Some(false)) {
            self.material = "acrylic";
        }
    }

    fn apply(&self, table: &mut toml::Table) {
        use toml::Value;
        // Liquid owns the desktop, global shortcuts and update channel. Set
        // background_offered explicitly, or the upstream migration opts back in.
        for key in [
            "dock_enabled",
            "dock_own_start",
            "dock_own_control_centre",
            "dock_own_calendar",
            "dock_own_notifications",
            "dock_win_search",
            "dock_hypertask",
            "dock_minimize_flight",
            "shell_desktop_cover",
            "shell_win_key",
            "shell_own_switcher",
            "shell_tray_host",
            "shell_hide_taskbar",
            "shell_taskbar_fully_hidden",
            "shell_volume_keys",
            "shell_clip_panel",
            "cursor_blur",
            "seasonal_desktop_snow",
            "desktop_live_wallpaper",
            "catch_explorer_windows",
            "hypertask_key",
            "hypersnip_snip",
            "usb_stop_hotkey",
            "quick_search",
            "emoji_panel",
            "run_in_background",
            "background_notice_due",
            "auto_update",
            "addons_auto_update",
            "name_index",
            "index_hard_drives",
            "state_api",
            "show_whats_new",
            "ferry_enabled",
            "hyperdrive_enabled",
            "space_quicklook",
            "space_seer",
            "show_system_files",
            "this_pc_opens_home",
        ] {
            table.insert(key.into(), Value::Boolean(false));
        }
        for key in ["background_offered", "flight_offered", "adaptive_offered", "quick_setup_closed", "live_wallpaper_offered", "hide_tray_icon", "hg_flat_maximized", "hg_freeze_behind"] {
            table.insert(key.into(), Value::Boolean(true));
        }
        for (key, enabled) in [("browse_archives", self.archives), ("directlook_enabled", self.preview), ("show_hidden", self.hidden)] {
            table.insert(key.into(), Value::Boolean(enabled));
        }
        table.insert("language".into(), Value::String(self.language.to_owned()));
        self.appearance(table);
        // Hybrid Auto may move the entire file window to WARP after just
        // three slow frames during a game. Keep live glass on the adapter.
        // Leave an explicit renderer preference and other materials alone.
        if self.material != "solid" {
            table.entry("renderer").or_insert_with(|| Value::String("gpu".into()));
        }
    }

    pub(super) fn sync(mut self) -> Outcome<()> {
        let profile = manager_dir().join("profile");
        let mut adaptive = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
        if self.revision != LAST_STYLE.load(Ordering::Relaxed) || !profile.join("settings.toml").is_file() {
            return Ok(());
        }
        if self.file_glass == FileGlass::Auto && self.material == "glass" {
            if let Some(current) = *adaptive {
                self.material = current;
            } else {
                self.adjust_glass(load::begin().recv_timeout(std::time::Duration::from_millis(95)).ok());
                *adaptive = Some(self.material);
            }
        } else {
            self.adjust_glass(None);
            *adaptive = None;
        }
        self.persist(&profile, false)
    }

    fn prepare(&self, root: &Path) -> Outcome<()> {
        edit(&root.join("directlook.toml"), |t| {
            t.insert("look_system_wide".into(), false.into());
            t.insert("look_tray_icon".into(), false.into());
        })?;
        self.persist(root, true)
    }

    fn persist(&self, root: &Path, opening: bool) -> Outcome<()> {
        let path = root.join("settings.toml");
        let lock = theme::SettingsLock::acquire(&path)?;
        if !opening && !path.is_file() {
            return Ok(());
        }
        let changed = edit(&path, |t| {
            if !opening {
                self.appearance(t);
                return;
            }
            if t.is_empty() {
                t.insert("show_extensions".into(), true.into());
                t.insert("restore_session".into(), false.into());
                // Keep navigation inside each pane instead of escaping into a new tab.
                t.insert("open_folders_in_new_tab".into(), false.into());
            }
            self.apply(t)
        })?;
        let palette_changed = self.write_theme(root)?;
        drop(lock);
        if changed || palette_changed {
            theme::notify(root);
        }
        Ok(())
    }

    pub fn open(&mut self, target: &Manager) -> Outcome<Option<std::process::Child>> {
        let since = std::time::Instant::now();
        let root = manager_dir();
        let mut adaptive = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
        let load_adaptive = self.file_glass == FileGlass::Auto && self.material == "glass";
        let load = load_adaptive.then(load::begin);
        let exe = install(&root).inspect_err(|_| Log::RfInstall.record())?;
        // A missing counter or slow provider must never block folder navigation.
        self.adjust_glass(load.and_then(|rx| rx.recv_timeout(std::time::Duration::from_millis(95)).ok()));
        let profile = root.join("profile");
        *adaptive = load_adaptive.then_some(self.material);
        self.prepare(&profile).inspect_err(|_| Log::RfPrepare.record())?;
        let mut cmd = launch(&exe, &profile, target).inspect_err(|_| Log::RfPrepare.record())?;
        let mut child = cmd.spawn().map_err(|error| {
            Log::RfSpawn.with(error.raw_os_error().unwrap_or_default() as u32);
            BAD_FILE
        })?;
        Log::RfStart.elapsed(since);
        drop(adaptive);
        // Forwarding to an existing manager exits successfully. A loader error
        // on a cold launch should leave the folder accessible in the fallback.
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            match child.try_wait() {
                Ok(Some(status)) if status.success() => {
                    Log::RfForward.elapsed(since);
                    return Ok(None);
                }
                Ok(Some(status)) => {
                    Log::RfFault.with(status.code().unwrap_or_default() as u32);
                    return Err(BAD_FILE);
                }
                Ok(None) => (),
                Err(_) => break,
            }
        }
        Ok(Some(child))
    }
}

// Merge the fields Liquid owns. Preserve bookmarks, tabs, key bindings and
// other native preferences. Never overwrite an unreadable or damaged profile.
fn edit(path: &Path, update: impl FnOnce(&mut toml::Table)) -> Outcome<bool> {
    let source = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Err(BAD_PROFILE),
    };
    let mut t = source.parse::<toml::Table>().map_err(|_| BAD_PROFILE)?;
    let before = t.clone();
    update(&mut t);
    if t != before {
        let contents = toml::to_string(&t).map_err(|_| BAD_PROFILE)?;
        write_atomic(path, contents.as_bytes()).map_err(|_| BAD_PROFILE)?;
    }
    Ok(t != before)
}

pub(super) fn install(root: &Path) -> Outcome<PathBuf> {
    if !root.is_absolute() {
        return Err(BAD_FILE);
    }
    let dir = root.join(&SHA[..16]);
    let exe = dir.join("rustyfiles.exe");
    if !exe.try_exists().map_err(|_| BAD_FILE)? {
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(PACKED, SIZE).map_err(|_| BAD_FILE)?;
        if bytes.len() != SIZE || util::sha256(&bytes) != SHA {
            return Err(BAD_FILE);
        }
        write_atomic(&dir.join("LICENSE.txt"), LICENSE).map_err(|_| BAD_FILE)?;
        write_atomic(&exe, &bytes).map_err(|_| BAD_FILE)?;
    }
    let meta = fs::symlink_metadata(&exe).map_err(|_| BAD_FILE)?;
    if !meta.is_file() || meta.len() != SIZE as u64 || util::sha256(&fs::read(&exe).map_err(|_| BAD_FILE)?) != SHA {
        return Err(BAD_FILE);
    }
    Ok(exe)
}

fn manager_dir() -> PathBuf {
    util::data_dir().join("modules").join("rustyfiles")
}

fn instance(profile: &Path) -> Outcome<String> {
    use std::os::windows::ffi::OsStrExt;
    // Equivalent Windows path separators must address the same live instance.
    let profile = profile.components().collect::<PathBuf>();
    let key = profile.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    let hash = util::sha256(&key);
    Ok(format!("Liquid-{}-{}", &SHA[..8], hash.get(..16).ok_or(BAD_PROFILE)?))
}

fn launch(exe: &Path, profile: &Path, target: &Manager) -> Outcome<Command> {
    let name = instance(profile)?;
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().ok_or(BAD_FILE)?)
        .env("RUSTYFILES_CONFIG_DIR", profile)
        .env("RUSTYFILES_INSTANCE", &name)
        .env("RUSTYFILES_LOOK_INSTANCE", &name)
        .env("RUSTYFILES_NO_DOCK", "1")
        .env("RUSTYFILES_NO_INDEX", "1")
        // The pinned GPUI fork can present a complete first frame before ShowWindow.
        .env("GPUI_SHOW_AT_CREATION", "0")
        .env_remove("RUSTYFILES_MULTI_INSTANCE")
        .env_remove("RUSTYFILES_STATE_API")
        .env_remove("RUSTYFILES_AFTER_EXIT")
        .env_remove("RUSTYFILES_FAKE_UPDATE");
    if !util::win11() {
        cmd.env("RUSTYFILES_NO_BACKDROP", "1");
    }
    match target {
        Manager::Home => {}
        Manager::Computer => {
            cmd.arg("shell:MyComputerFolder");
        }
        Manager::Select(p) if p.is_absolute() => {
            cmd.arg("--select").arg(p);
        }
        Manager::Select(_) => return Err(BAD_PROFILE),
        Manager::Folder(place) => {
            let path = place.path()?;
            if !path.is_absolute() {
                return Err(BAD_PROFILE);
            }
            cmd.arg(path);
        }
    }
    Ok(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::Place;

    fn sample() -> Options {
        Options {
            palette: Palette::new(true, smooth_core::color::rgb(0x4ade80), 0.32).for_widgets(),
            font: "Segoe UI".into(),
            revision: 0,
            language: "ru-RU",
            file_glass: FileGlass::Auto,
            material: "glass",
            tint: 0.32,
            lens: true,
            hidden: false,
            preview: true,
            archives: true,
        }
    }

    // Prepare an isolated theme for reproducing the screenshots in tools/tour.
    // This never launches the manager or reads the desktop user's file profile.
    #[test]
    #[ignore = "requires an empty LIQUID_TOUR_PROFILE"]
    fn prepare_tour_profile() {
        let path = PathBuf::from(std::env::var_os("LIQUID_TOUR_PROFILE").unwrap());
        assert!(path.is_absolute() && path.read_dir().unwrap().next().is_none());
        let mut options = sample();
        options.material = "acrylic";
        options.font = "Segoe UI Variable Text".into();
        options.prepare(&path).unwrap();
        let data = fs::read_to_string(path.join("settings.toml")).unwrap().parse::<toml::Table>().unwrap();
        assert_eq!(data["theme_folder"].as_str(), Some("Smooth Liquid"));
        assert_eq!(data["accent_active_tab"].as_bool(), Some(false));
        assert_eq!(data["accent_address_bar"].as_bool(), Some(false));
        assert_eq!(data["toolbar_accent_icons"].as_bool(), Some(true));
    }

    #[test]
    fn changing_accent_only_recolors_foreground_details() {
        use smooth_core::color::rgb;
        for dark in [true, false] {
            for surface in ["glass", "acrylic", "solid"] {
                let mut options = sample();
                options.material = surface;
                let mut settings: toml::Table = "accent_commandbar = true\naccent_active_tab = true\naccent_address_bar = true".parse().unwrap();
                let mut theme = |accent| {
                    options.palette = Palette::new(dark, rgb(accent), 0.32).for_widgets();
                    options.appearance(&mut settings);
                    options.theme_text().unwrap().parse::<toml::Table>().unwrap()
                };
                let green = theme(0x4ade80);
                let purple = theme(0x9762f0);
                for key in ["accent_commandbar", "accent_active_tab", "accent_address_bar"] {
                    assert_eq!(settings[key].as_bool(), Some(false));
                }
                assert_eq!(settings["toolbar_accent_icons"].as_bool(), Some(true));
                assert_eq!(settings["hg_saturation"].as_integer(), Some(0));
                for mode in ["light", "dark"] {
                    for (key, value) in green[mode].as_table().unwrap() {
                        if !matches!(key.as_str(), "accent" | "accent_text" | "selection_border") {
                            assert_eq!(*value, purple[mode][key.as_str()], "{mode} {surface} {key}");
                        }
                    }
                    assert_ne!(green[mode]["accent"], purple[mode]["accent"]);
                    assert_eq!(green[mode]["accent"], green[mode]["selection_border"]);
                }
            }
        }
    }

    #[test]
    fn both_palettes_and_material_follow_liquid_without_touching_navigation() {
        let mut options = sample();
        let mut t: toml::Table = "session_tabs = ['A','B']\nsort = 'date'\nfont = 'Other'\n".parse().unwrap();
        for dark in [false, true] {
            options.palette = Palette::new(dark, smooth_core::color::rgb(0x3498ee), 0.6).for_widgets();
            options.tint = 0.6;
            options.font = "  Calibri  ".into();
            for surface in ["glass", "acrylic", "solid"] {
                options.material = surface;
                options.appearance(&mut t);
                assert_eq!(t["theme"].as_str(), Some(if dark { "dark" } else { "light" }));
                assert_eq!(t["theme_folder"].as_str(), Some("Smooth Liquid"));
                assert_eq!(t["font"].as_str(), Some("Calibri"));
                assert_eq!(t["backdrop"].as_str(), Some(surface));
                assert_eq!(t["hg_refraction"].as_integer(), Some(if surface == "glass" { 37 } else { 0 }));
                assert_eq!(t["hg_tint"].as_integer(), Some(73));
                let theme: toml::Table = options.theme_text().unwrap().parse().unwrap();
                for mode in ["light", "dark"] {
                    assert_eq!(theme[mode].as_table().unwrap().len(), 24);
                    assert_eq!(theme[mode]["window_bg"].as_str().unwrap().len(), if surface == "solid" { 7 } else { 9 });
                }
                let active = &theme[t["theme"].as_str().unwrap()];
                assert_eq!(active["accent"], t["accent_color"]);
                assert_eq!(active["text"].as_str().unwrap(), options.palette.text.hex());
                assert_eq!(t["session_tabs"].as_array().unwrap().len(), 2);
                assert_eq!(t["sort"].as_str(), Some("date"));
            }
        }
    }

    #[test]
    fn auto_prefers_matte_on_shared_small_or_unreported_gpus() {
        for memory in [None, Some(0), Some(128 << 20), Some(2usize << 30)] {
            assert!(!has_headroom(memory));
        }
        assert!(has_headroom(Some(4usize << 30)));
        let mut options = sample();
        options.adjust_glass(None);
        assert_eq!(options.material, "acrylic");
        let mut live = sample();
        live.file_glass = FileGlass::Live;
        live.adjust_glass(None);
        assert_eq!(live.material, "glass");
    }

    #[test]
    fn file_glass_respects_global_capture_and_explicit_choice() {
        for (choice, busy, expected) in [(FileGlass::Auto, true, "acrylic"), (FileGlass::Auto, false, "glass"), (FileGlass::Live, true, "glass"), (FileGlass::Matte, false, "acrylic")] {
            let mut options = sample();
            options.file_glass = choice;
            options.adjust_glass(Some(busy));
            assert_eq!(options.material, expected);
            for off in ["solid", "acrylic"] {
                options.material = off;
                options.adjust_glass(Some(false));
                assert_eq!(options.material, off);
            }
        }
    }

    #[test]
    fn managed_profile_keeps_tabs_and_native_preferences() {
        let mut table: toml::Table = r#"
dock_enabled = true
run_in_background = true
auto_update = true
name_index = true
session_tabs = ["A","B"]
[layout]
sort = "size"
"#
        .parse()
        .unwrap();
        sample().apply(&mut table);
        let mut data = toml::to_string(&table).unwrap().parse::<toml::Table>().unwrap();
        for key in ["dock_enabled", "auto_update", "catch_explorer_windows", "shell_desktop_cover", "shell_hide_taskbar", "run_in_background", "name_index", "show_hidden", "state_api"] {
            assert_eq!(data[key].as_bool(), Some(false), "{key}");
        }
        for key in ["background_offered", "browse_archives", "directlook_enabled", "hg_freeze_behind"] {
            assert_eq!(data[key].as_bool(), Some(true), "{key}");
        }
        assert_eq!(data["accent_active_tab"].as_bool(), Some(false));
        assert_eq!(data["hg_refraction"].as_integer(), Some(37));
        assert_eq!(data["hg_frost"].as_integer(), Some(62));
        assert_eq!(data["layout"]["sort"].as_str(), Some("size"));
        assert_eq!(data["session_tabs"].as_array().unwrap().len(), 2);
        assert_eq!(data["backdrop"].as_str(), Some("glass"));
        let mut options = sample();
        options.material = "solid";
        options.lens = false;
        options.archives = false;
        options.preview = false;
        options.apply(&mut data);
        assert_eq!(data["backdrop"].as_str(), Some("solid"));
        assert_eq!(data["hg_refraction"].as_integer(), Some(0));
        assert_eq!(data["directlook_enabled"].as_bool(), Some(false));
        assert_eq!(data["browse_archives"].as_bool(), Some(false));
    }

    #[test]
    fn glass_avoids_hybrid_fallback_without_overriding_explicit_choices() {
        let mut options = sample();
        options.material = "solid";
        let mut profile = toml::Table::new();
        options.apply(&mut profile);
        assert!(!profile.contains_key("renderer"));
        options.material = "acrylic";
        options.apply(&mut profile);
        assert_eq!(profile["renderer"].as_str(), Some("gpu"));
        options.material = "glass";
        let mut old: toml::Table = "backdrop = 'glass'\nadaptive_offered = true".parse().unwrap();
        options.apply(&mut old);
        assert_eq!(old["renderer"].as_str(), Some("gpu"));
        for preference in ["cpu", "gpu", "auto"] {
            old.insert("renderer".into(), preference.into());
            options.apply(&mut old);
            assert_eq!(old["renderer"].as_str(), Some(preference));
        }
    }

    #[test]
    fn theme_notifications_reach_the_launched_instance_with_mixed_separators() {
        let launched = Path::new(r"C:\Liquid\modules/rustyfiles\profile");
        let synced = Path::new(r"C:\Liquid\modules/rustyfiles/profile");
        assert_eq!(instance(launched).unwrap(), instance(synced).unwrap());
        assert_eq!(instance(launched).unwrap(), instance(Path::new(r"C:\Liquid\modules\rustyfiles\profile")).unwrap());
    }

    #[test]
    fn folders_and_selections_remain_single_arguments_on_a_private_channel() {
        let exe = Path::new(r"C:\Liquid\rustyfiles.exe");
        let profile = Path::new(r"C:\Liquid\profile");
        let path = Path::new(r"E:\A & B\Новая папка [4]");
        let folder = Manager::Folder(Place::Folder(path.to_owned()));
        let cmd = launch(exe, profile, &folder).unwrap();
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), [path.as_os_str()]);
        let env = |c: &Command, k: &str| c.get_envs().find(|(key, _)| *key == k).and_then(|(_, v)| v).map(|s| s.to_owned());
        assert_eq!(env(&cmd, "RUSTYFILES_CONFIG_DIR").unwrap(), profile.as_os_str());
        assert_eq!(env(&cmd, "RUSTYFILES_NO_DOCK").unwrap(), "1");
        assert_eq!(env(&cmd, "RUSTYFILES_NO_INDEX").unwrap(), "1");
        assert_eq!(env(&cmd, "GPUI_SHOW_AT_CREATION").unwrap(), "0");
        let select = launch(exe, Path::new(r"C:\Other"), &Manager::Select(path.to_owned())).unwrap();
        assert_ne!(env(&cmd, "RUSTYFILES_INSTANCE"), env(&select, "RUSTYFILES_INSTANCE"));
        assert_eq!(select.get_args().collect::<Vec<_>>(), [std::ffi::OsStr::new("--select"), path.as_os_str()]);
        assert!(launch(exe, profile, &Manager::Select("--dock".into())).is_err());
        assert!(launch(exe, profile, &Manager::Folder(Place::Folder("--shell".into()))).is_err());
        assert_eq!(launch(exe, profile, &Manager::Computer).unwrap().get_args().next().unwrap(), "shell:MyComputerFolder");
    }
    #[test]
    #[ignore = "requires an isolated fixture"]
    fn packaged_rustyfiles_profile_and_tamper_checks() {
        let home = PathBuf::from(std::env::var_os("SMOOTH_LIQUID_HOME").unwrap());
        assert!(std::env::var_os("SMOOTH_TEST").is_some() && home.is_absolute() && home.read_dir().unwrap().next().is_none());
        let root = home.join("modules/rustyfiles");
        let profile = root.join("profile");
        let settings = profile.join("settings.toml");
        let window = install(&root).unwrap();
        assert_eq!(install(&root).unwrap(), window);
        assert!(window.parent().unwrap().join("LICENSE.txt").is_file());
        assert!(!window.parent().unwrap().join("Update.exe").exists());
        sample().prepare(&profile).unwrap();
        let data = fs::read_to_string(&settings).unwrap();
        let t: toml::Table = data.parse().unwrap();
        assert_eq!(t["open_folders_in_new_tab"].as_bool(), Some(false));
        let look = fs::read_to_string(profile.join("directlook.toml")).unwrap().parse::<toml::Table>().unwrap();
        assert!(!look["look_system_wide"].as_bool().unwrap());
        let theme = profile.join("themes/Smooth Liquid/theme.toml");
        let before = fs::read(&theme).unwrap();
        let mut other = sample();
        other.font = "Georgia".into();
        other.palette = Palette::new(false, smooth_core::color::rgb(0xd72048), 0.85);
        other.persist(&profile, false).unwrap();
        assert_ne!(before, fs::read(&theme).unwrap());
        assert!(!other.write_theme(&profile).unwrap());
        fs::write(&theme, "font = 'Personal'").unwrap();
        sample().persist(&profile, false).unwrap();
        assert_eq!(fs::read_to_string(&theme).unwrap(), "font = 'Personal'");
        fs::write(&settings, "[broken").unwrap();
        assert!(sample().prepare(&profile).is_err());
        assert_eq!(fs::read_to_string(&settings).unwrap(), "[broken");
        fs::write(&window, b"changed").unwrap();
        assert!(install(&root).is_err());
        assert_eq!(fs::read(&window).unwrap(), b"changed");
    }
}
