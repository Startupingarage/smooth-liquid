// Smooth Liquid integration. Compiled into the pinned file manager only.
// Wait for one auto-reset event per Liquid profile. No directory scan or idle timer.
use crate::settings::{Settings, SettingsExt};
use gpui::{App, AppContext, GlobalContext};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::HSTRING;

pub(crate) fn managed() -> bool {
    static MANAGED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MANAGED.get_or_init(|| std::env::var("RUSTYFILES_INSTANCE").is_ok_and(|id| id.starts_with("Liquid-"))
        && std::env::var_os("RUSTYFILES_CONFIG_DIR").is_some())
}

pub(crate) fn start(cx: &mut App) {
    if !managed() {
        return;
    }
    let Ok(instance) = std::env::var("RUSTYFILES_INSTANCE") else { return };
    let (mut tx, mut rx) = futures::channel::mpsc::channel::<()>(1);
    let _ = std::thread::Builder::new().name("liquid-look".into()).spawn(move || {
        let name = HSTRING::from(format!(r"Local\SmoothLiquid-Appearance-{instance}"));
        let Ok(signal) = (unsafe { CreateEventW(None, false, false, &name) }) else { return };
        // Include a change made during process startup, before the event existed.
        loop {
            if let Err(e) = tx.try_send(()) {
                if e.is_disconnected() {
                    break;
                }
            }
            if unsafe { WaitForSingleObject(signal, INFINITE) } != WAIT_OBJECT_0 {
                break;
            }
        }
        let _ = unsafe { CloseHandle(signal) };
    });
    cx.spawn(async move |cx| {
        use futures::StreamExt;
        while rx.next().await.is_some() {
            let Some(disk) = cx.background_spawn(async { Settings::load_readonly() }).await else { continue };
            if disk.theme_folder != "Smooth Liquid" {
                continue;
            }
            cx.update(|cx| {
                // Leave native navigation, selection, transfers, hotkeys and in-flight edits alone.
                // Liquid already persisted this change. Do not start a second settings save here.
                cx.update_global::<Settings, _>(|s, _| {
                    s.theme = disk.theme;
                    s.theme_folder = disk.theme_folder;
                    s.accent_color = disk.accent_color;
                    s.accent_active_tab = disk.accent_active_tab;
                    s.accent_address_bar = disk.accent_address_bar;
                    s.accent_commandbar = disk.accent_commandbar;
                    s.toolbar_accent_icons = disk.toolbar_accent_icons;
                    s.windows_file_explorer_theme = disk.windows_file_explorer_theme;
                    s.font = disk.font;
                    s.backdrop = disk.backdrop;
                    s.menu_material = disk.menu_material;
                    s.hg_frost = disk.hg_frost;
                    s.hg_tint = disk.hg_tint;
                    s.hg_refraction = disk.hg_refraction;
                    s.hg_saturation = disk.hg_saturation;
                    s.hg_surface = disk.hg_surface;
                });
                // The native theme cache is keyed by folder, not the contents of theme.toml.
                crate::themes::set("");
                cx.global::<Settings>().apply_side_effects();
                crate::settings::apply_window_theme(cx);
                cx.refresh_windows();
                log::info!(target: "rustyfiles::start", "Liquid appearance applied");
                cx.background_spawn(async {
                    crate::look::ipc::send(crate::look::ipc::Msg::Reload, false);
                })
                .detach();
            });
        }
    })
    .detach();
}
