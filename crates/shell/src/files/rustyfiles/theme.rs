// Smooth Liquid. Added by Startupingarage on 2026-12-28. See CHANGES.md.
//! Only the private module profile follows Liquid. An unrelated installation
//! of RustyFiles never receives a signal and keeps its themes and preferences.
use super::{instance, Options, Outcome, BAD_PROFILE};
use smooth_core::color::{rgb, Palette};
use smooth_core::store::write_atomic;
use smooth_platform::util;
use std::{fs, path::Path};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, OpenEventW, ReleaseMutex, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE};

const FOLDER: &str = "Smooth Liquid";
const HEADER: &str = "# Smooth Liquid SHA256 ";

fn colors(p: Palette, opaque: bool) -> toml::Value {
    // RustyFiles uses straight #RRGGBBAA. Keep menus opaque for readability.
    // HyperGlass applies its own surface alpha to window_bg and content_bg.
    // The shell palette borrows its hue from the accent. File surfaces keep
    // their own neutral grey. Only opacity tracks the Liquid tint setting.
    let base = if p.dark { rgb(0x17181b) } else { rgb(0xf4f5f7) };
    let card = base.mix(p.text, 0.045);
    let body = if opaque { 1. } else { (p.tint.0.a * 0.46 + 0.44).clamp(0.58, 0.90) };
    let neutral = if p.dark { rgb(0xffffff) } else { rgb(0x10141a) };
    let mut out = toml::Table::new();
    for (key, c) in [
        ("window_bg", base.alpha(body)),
        ("titlebar_bg", base.alpha(0.12)),
        ("sidebar_bg", base.alpha(0.24)),
        ("content_bg", card.alpha(0.36)),
        ("address_bar_bg", p.well),
        ("card_bg", card.alpha(1.)),
        ("bar_bg", p.card),
        ("tile_bg", p.card),
        ("tile_hover", p.raised),
        ("border", p.rim),
        ("divider", p.line),
        ("text", p.text),
        ("text_secondary", p.dim),
        ("text_tertiary", p.faint),
        ("accent", p.accent),
        ("accent_text", p.on_accent),
        ("hover", p.glow),
        ("menu_hover_bg", neutral.alpha(0.095)),
        ("menu_hover_text", p.text),
        ("pressed", neutral.alpha(0.18)),
        ("selection", neutral.alpha(if p.dark { 0.13 } else { 0.09 })),
        ("selection_border", p.accent),
        ("tab_active", neutral.alpha(if p.dark { 0.15 } else { 0.10 })),
        ("danger", p.bad),
    ] {
        let rgb = c.hex();
        let value = if c.a >= 1. { rgb } else { format!("{rgb}{:02x}", (255. * c.a).round() as u8) };
        out.insert(key.into(), value.into());
    }
    out.into()
}

impl Options {
    fn face(&self) -> &str {
        let face = self.font.trim();
        if face.is_empty() || face.chars().any(char::is_control) || face.encode_utf16().count() > 63 {
            if util::win11() {
                "Segoe UI Variable Text"
            } else {
                "Segoe UI"
            }
        } else {
            face
        }
    }

    pub(super) fn theme_text(&self) -> Outcome<String> {
        let mut theme = toml::Table::new();
        theme.insert("font".into(), self.face().into());
        for (name, dark) in [("dark", true), ("light", false)] {
            let pal = if dark == self.palette.dark { self.palette } else { Palette::new(dark, self.palette.accent, self.tint).for_widgets() };
            theme.insert(name.into(), colors(pal, self.material == "solid"));
        }
        let body = toml::to_string(&theme).map_err(|_| BAD_PROFILE)?;
        Ok(format!("{HEADER}{}\n{body}", util::sha256(body.as_bytes())))
    }

    pub(super) fn appearance(&self, t: &mut toml::Table) {
        for (key, value) in [
            ("theme", if self.palette.dark { "dark" } else { "light" }),
            ("backdrop", self.material),
            ("menu_material", if util::win11() { self.material } else { "solid" }),
            ("theme_folder", FOLDER),
            ("font", self.face()),
        ] {
            t.insert(key.into(), value.into());
        }
        t.insert("accent_color".into(), self.palette.accent.hex().into());
        t.insert("windows_file_explorer_theme".into(), false.into());
        // RustyFiles applies its own accent wash after loading a custom theme.
        for key in ["accent_active_tab", "accent_address_bar", "accent_commandbar"] {
            t.insert(key.into(), false.into());
        }
        t.insert("toolbar_accent_icons".into(), true.into());
        let tint = (self.tint - 0.30).clamp(0., 0.65);
        for (key, value) in [
            ("hg_frost", 62),
            ("hg_tint", 56 + (tint * 56.).round() as i64),
            ("hg_surface", 54 + (tint * 48.).round() as i64),
            ("hg_refraction", if self.material == "glass" && self.lens { 37 } else { 0 }),
            // Zero is unity in HyperGlass. No extra boost before the backdrop grade.
            ("hg_saturation", 0),
        ] {
            t.insert(key.into(), value.into());
        }
    }

    pub(super) fn write_theme(&self, root: &Path) -> Outcome<bool> {
        let path = root.join("themes").join(FOLDER).join("theme.toml");
        let text = self.theme_text()?;
        match fs::read_to_string(&path) {
            Ok(old) => {
                if old == text {
                    return Ok(false);
                }
                // Do not overwrite another theme or a hand-edited copy.
                let owned = old.strip_prefix(HEADER).and_then(|s| s.split_once('\n')).is_some_and(|(sum, body)| sum == util::sha256(body.as_bytes()));
                if !owned {
                    return Ok(false);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(BAD_PROFILE),
        }
        write_atomic(&path, text.as_bytes()).map_err(|_| BAD_PROFILE)?;
        Ok(true)
    }
}

// Use the same session-local lock and path normalization as rf-settings 1.3.4
// so a theme write never races a native read/merge/save of the open tabs.
pub(super) struct SettingsLock(HANDLE);
impl SettingsLock {
    pub(super) fn acquire(path: &Path) -> Outcome<Self> {
        let key = path.to_string_lossy().to_lowercase();
        let hash = key.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
        let name = HSTRING::from(format!(r"Local\rustyfiles-settings-{hash:08x}"));
        unsafe {
            let h = CreateMutexW(None, false, &name).map_err(|_| BAD_PROFILE)?;
            match WaitForSingleObject(h, 3000) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(h)),
                _ => {
                    let _ = CloseHandle(h);
                    Err(BAD_PROFILE)
                }
            }
        }
    }
}

impl Drop for SettingsLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

pub(super) fn notify(root: &Path) {
    let Ok(id) = instance(root) else { return };
    let name = HSTRING::from(format!(r"Local\SmoothLiquid-Appearance-{id}"));
    unsafe {
        // Never start or focus the manager just to refresh its style.
        if let Ok(signal) = OpenEventW(EVENT_MODIFY_STATE, false, &name) {
            let _ = SetEvent(signal);
            let _ = CloseHandle(signal);
        }
    }
}
