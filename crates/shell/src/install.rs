// Smooth Liquid. Modified by Startupingarage on 2026-12-30. See CHANGES.md.
//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Smooth Liquid";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn login_command(path: &Path) -> String {
    format!("\"{}\" --login", path.display())
}

/// The optional early logon trigger and Run must obey the same user switch.
/// Do not start a stale installation after a move, rollback or uninstall.
pub fn login_enabled() -> bool {
    autostart() && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some_and(|s| s.eq_ignore_ascii_case(&login_command(&exe())))
}

pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &login_command(&exe()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Smooth Liquid")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smooth Liquid.lnk")
}

pub fn installed() -> bool {
    exe() == home().join("smooth.exe")
}

/// Copy into a temporary neighbour before replacing a previous installation.
/// A full disk or interrupted download must not truncate the working file.
fn put_program(from: &Path, to: &Path) -> Done {
    let path = to.with_extension(format!("{}.installing", std::process::id()));
    let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(wrong)?;
    let copy = || -> std::io::Result<()> {
        std::io::copy(&mut std::fs::File::open(from)?, &mut file)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&path, to)
    };
    if let Err(e) = copy() {
        let _ = std::fs::remove_file(&path);
        return Err(wrong(e));
    }
    Ok(())
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    if let Some(pid) = call(Call::Quit) {
        if !crate::guard::ended(pid, Duration::from_secs(8)) {
            return Err(wrong(tr("Smooth is still running")));
        }
    }
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install(launch: bool) -> Done {
    install_from(exe(), launch)
}

fn install_from(from: PathBuf, launch: bool) -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let to = home().join("smooth.exe");
    if !home().is_absolute() || !shortcut().is_absolute() {
        return Err(wrong("Windows user profile unavailable"));
    }
    if from != to {
        if crate::setup::other_shell() && !crate::win::there() && std::env::var_os("SMOOTH_TEST").is_none() {
            return Err(wrong(tr("Smooth is still running")));
        }
        std::fs::create_dir_all(home()).map_err(wrong)?;
        stop(&to)?;
        put_program(&from, &to)?;
    }
    std::fs::create_dir_all(shortcut().parent().ok_or(E_FAIL)?).map_err(wrong)?;
    write_notices()?;
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 10 and 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("URLInfoAbout", "https://github.com/Startupingarage/smooth-liquid"),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &login_command(&to))?;
        }
        if launch && !crate::guard::launch_independent(&to) {
            Command::new(&to).current_dir(home()).spawn().map_err(wrong)?;
        }
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("smooth.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = write_notices();
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

const LEGAL: [(&str, &[u8]); 2] = [("LICENSE.txt", include_bytes!("../../../LICENSE")), ("THIRD-PARTY-NOTICES.txt", include_bytes!("../../../THIRD-PARTY-NOTICES.txt"))];

fn write_notices() -> Done {
    for (name, bytes) in LEGAL {
        let path = home().join(name);
        if !std::fs::read(&path).is_ok_and(|v| v == bytes) {
            write_atomic(&path, bytes).map_err(wrong)?;
        }
    }
    Ok(())
}

fn unregister(to: &Path) -> Done {
    if !crate::folder_default::disable(to) {
        return Err(wrong(tr("Could not change the default file manager")));
    }
    for (name, bytes) in LEGAL {
        let path = home().join(name);
        if std::fs::read(&path).is_ok_and(|content| content == bytes) {
            let _ = std::fs::remove_file(path);
        }
    }
    if claude_ready() {
        claude_undo().map_err(wrong)?;
    }
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    if exe() == to {
        crate::update::clean();
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    Ok(())
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("smooth.exe");
    if !home().is_absolute() || !shortcut().is_absolute() {
        return Err(wrong("Windows user profile unavailable"));
    }
    if let Some(pid) = call(Call::Quit) {
        if !crate::guard::ended(pid, Duration::from_secs(8)) {
            return Err(wrong(tr("Smooth is still running")));
        }
    }
    if !crate::setup::other_shell() && util::data_dir().join("taskbar.txt").exists() {
        taskbar::restore();
    }
    unregister(&to)?;
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_LIQUID_HOME").is_none() && util::data_dir().exists() && util::data_dir().file_name().is_some_and(|n| n == APP);
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let system = folder("SystemRoot", "System32");
        if !system.is_absolute() {
            return Err(wrong("SystemRoot unavailable"));
        }
        // cmd expands each environment variable once. Never interpolate a profile
        // directory into the command itself, even if it appears to be quoted.
        Command::new(system.join("cmd.exe"))
            .env("LIQUID_EXE", &to)
            .env("LIQUID_HOME", home())
            .raw_arg(r#"/D /V:OFF /C ping.exe -n 4 127.0.0.1 >nul & del /q "%LIQUID_EXE%" & rmdir "%LIQUID_HOME%""#)
            .current_dir(system)
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Smooth Liquid"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--liquid-claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::*;

    /// Run in a new process to override HKCU for this test alone. The real
    /// registry, taskbar, Start menu and Smooth profile are never test data.
    #[test]
    fn install_repair_and_remove_in_private_hive() {
        let root = std::env::temp_dir().join(format!("smooth-liquid-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let status = Command::new(exe())
            .args(["--exact", "install::tests::private_hive_child", "--nocapture", "--test-threads=1"])
            .env("SMOOTH_TEST_HIVE", &root)
            .env("LOCALAPPDATA", root.join("Local Профиль & 10%"))
            .env("APPDATA", root.join("Roaming"))
            .env("CLAUDE_CONFIG_DIR", root.join("no-integration"))
            .env_remove("SMOOTH_LIQUID_HOME")
            .env("SMOOTH_TEST", "1")
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(std::fs::read(root.join("passed")).unwrap(), b"ok");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn private_hive_child() {
        let Some(dir) = std::env::var_os("SMOOTH_TEST_HIVE") else { return };
        let root = PathBuf::from(dir);
        assert!(root.file_name().unwrap().to_string_lossy().starts_with("smooth-liquid-"));
        assert_eq!(std::env::current_dir().unwrap(), root);
        assert!(home().starts_with(&root) && shortcut().starts_with(&root));
        assert!(util::data_dir().starts_with(&root));
        let path = root.join("test.dat");
        let mut key = HKEY::default();
        unsafe {
            RegLoadAppKeyW(&HSTRING::from(path.as_os_str()), &mut key, KEY_ALL_ACCESS.0, REG_PROCESS_APPKEY, None).ok().unwrap();
            RegOverridePredefKey(HKEY_CURRENT_USER, Some(key)).ok().unwrap();
        }
        let app = home().join("smooth.exe");
        let release = std::env::var_os("SMOOTH_QA_RELEASE").map(PathBuf::from);
        let binary = release.clone().unwrap_or_else(exe);
        let from = std::fs::read(&binary).unwrap();
        let entry = |k| util::reg_text(HKEY_CURRENT_USER, REMOVE, k);
        assert!(entry("DisplayName").is_none());
        assert!(!installed());
        install_from(binary.clone(), false).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), from);
        assert!(shortcut().is_file());
        if release.is_some() {
            use std::os::windows::process::CommandExt;
            let status =
                Command::new(&app).arg("--verify-modules").creation_flags(0x08000000).env("PATH", std::env::var_os("SystemRoot").map(PathBuf::from).unwrap().join("System32")).status().unwrap();
            assert!(status.success(), "installed build failed with {status:?}");
            assert!(!util::data_dir().join("modules/rexplorer").exists());
            assert!(util::data_dir().join("modules/rustyfiles").is_dir());
            println!("Fresh install verified from the release, no tools on PATH");
        }
        assert!(LEGAL.iter().all(|(name, data)| std::fs::read(home().join(name)).unwrap() == *data));
        assert_eq!(entry("DisplayName").as_deref(), Some(APP));
        assert_eq!(entry("DisplayVersion").as_deref(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(entry("UninstallString"), Some(format!("\"{}\" --uninstall", app.display())));
        assert!(!autostart());
        // A failed copy cannot destroy the existing program.
        assert!(put_program(&root.join("missing.exe"), &app).is_err());
        assert_eq!(std::fs::read(&app).unwrap(), from);
        let cfg = util::data_dir().join("config.toml");
        write_atomic(&cfg, b"[look]\ntint = 0.41\n").unwrap();
        let other_profile = util::data_dir().parent().unwrap().join("Smooth/config.toml");
        write_atomic(&other_profile, b"original").unwrap();
        set_autostart(true).unwrap();
        install_from(binary.clone(), false).unwrap();
        assert_eq!(util::reg_text(HKEY_CURRENT_USER, RUN, APP), Some(login_command(&app)));
        assert_eq!(std::fs::read(&app).unwrap(), from);
        crate::folder_default::exercise(&app);
        unregister(&app).unwrap();
        assert!(util::reg_bytes(HKEY_CURRENT_USER, r"Software\Classes\Directory\shell", "").is_none());
        assert!(!shortcut().exists());
        assert!(LEGAL.iter().all(|(name, _)| !home().join(name).exists()));
        assert!(entry("DisplayName").is_none() && !autostart());
        assert_eq!(std::fs::read(&cfg).unwrap(), b"[look]\ntint = 0.41\n");
        assert_eq!(std::fs::read(&other_profile).unwrap(), b"original");
        unsafe {
            RegOverridePredefKey(HKEY_CURRENT_USER, None).ok().unwrap();
            RegCloseKey(key).ok().unwrap();
        }
        std::fs::write(root.join("passed"), b"ok").unwrap();
    }
}
