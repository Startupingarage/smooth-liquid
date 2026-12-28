// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Optional, per-user filesystem folder verb. The Windows desktop, taskbar,
//! special folders, drives, shell CLSIDs and open commands are left alone.
use smooth_platform::util;
use std::path::{Component, Path, Prefix};
use windows::core::HSTRING;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHChangeNotify, SHDeleteEmptyKeyW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

const SHELL: &str = r"Software\Classes\Directory\shell";
const NAME: &str = "SmoothLiquidBrowse";
const VERB: &str = r"Software\Classes\Directory\shell\SmoothLiquidBrowse";
const COMMAND: &str = r"Software\Classes\Directory\shell\SmoothLiquidBrowse\command";
const TITLE: &str = "Smooth Liquid";
const LEGACY_TITLE: &str = "rexplorer · Smooth Liquid";

fn command(exe: &Path) -> String {
    format!(r#""{}" --folder "%1""#, exe.display())
}

fn selected() -> bool {
    util::reg_text(HKEY_CURRENT_USER, SHELL, "").as_deref() == Some(NAME)
}

fn ours(exe: &Path) -> bool {
    util::reg_text(HKEY_CURRENT_USER, COMMAND, "").as_deref() == Some(command(exe).as_str())
}

fn notify() {
    if std::env::var_os("SMOOTH_TEST").is_none() {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
}

// Commit the verb first, select it last. Never replace another user choice.
pub fn enable(exe: &Path) -> Result<(), ()> {
    if !exe.is_absolute() {
        return Err(());
    }
    if selected() && ours(exe) {
        return Ok(());
    }
    if util::reg_bytes(HKEY_CURRENT_USER, SHELL, "").is_some()
        || util::reg_keys(HKEY_CURRENT_USER, SHELL).iter().any(|k| k.eq_ignore_ascii_case(NAME) || k.eq_ignore_ascii_case("open"))
        || util::reg_bytes(HKEY_CURRENT_USER, COMMAND, "").is_some()
    {
        return Err(());
    }
    let install = || -> windows::core::Result<()> {
        util::reg_set_text(HKEY_CURRENT_USER, COMMAND, "", &command(exe))?;
        util::reg_set_text(HKEY_CURRENT_USER, VERB, "", TITLE)?;
        util::reg_set_text(HKEY_CURRENT_USER, SHELL, "", NAME)
    };
    if install().is_err() || !selected() || !ours(exe) {
        disable(exe);
        return Err(());
    }
    notify();
    Ok(())
}

pub fn disable(exe: &Path) -> bool {
    if !ours(exe) {
        return true;
    }
    if selected() {
        util::reg_delete(HKEY_CURRENT_USER, SHELL, "");
        if selected() {
            return false;
        }
    }
    if matches!(util::reg_text(HKEY_CURRENT_USER, VERB, "").as_deref(), Some(TITLE | LEGACY_TITLE)) {
        util::reg_delete(HKEY_CURRENT_USER, VERB, "");
    }
    util::reg_delete(HKEY_CURRENT_USER, COMMAND, "");
    for key in [COMMAND, VERB] {
        unsafe {
            let _ = SHDeleteEmptyKeyW(HKEY_CURRENT_USER, &HSTRING::from(key));
        }
    }
    notify();
    !ours(exe)
}

// This channel only navigates to local, absolute directories. It can never
// open a file, interpret an option, invoke a URL or relay executable content.
pub fn local(name: &str) -> bool {
    let path = Path::new(name);
    if name.contains(['"', '\0']) || !path.is_absolute() {
        return false;
    }
    let mut parts = path.components();
    matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && matches!(parts.next(), Some(Component::RootDir))
        && parts.all(|part| matches!(part, Component::Normal(n) if !n.to_string_lossy().contains(':')))
}

pub fn request(name: &str) {
    let path = Path::new(name);
    if !path.is_absolute() || name.contains(['"', '\0']) {
        return;
    }
    if local(name) && path.is_dir() && crate::win::send_folder(name) {
        return;
    }
    // A shell verb can outlive a session after a hard power cut. Hand that
    // request to Explorer without invoking the Directory default recursively.
    if !local(name) && !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::UNC(_, _))) {
        return;
    }
    explorer(path);
}

pub fn explorer(path: &Path) -> bool {
    if !path.is_absolute() || !path.is_dir() {
        return false;
    }
    let Some(root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let exe = Path::new(&root).join("explorer.exe");
    exe.is_absolute() && std::process::Command::new(exe).arg(path).spawn().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_are_not_shell_commands_or_unc_paths() {
        assert!(local(r"C:\Program Files\Тест & [1]"));
        for bad in ["", "relative", r"C:relative", r"..\folder", r"C:\Windows\..\other", r"\\?\C:\", r"\\server\share", "shell:appsFolder", "https://example.com", "--quit", "D:\\A\0B", r"D:\A:x"] {
            assert!(!local(bad), "{bad}");
        }
    }

    pub fn exercise(exe: &Path) {
        assert!(!selected());
        enable(exe).unwrap();
        assert!(selected() && ours(exe));
        assert!(enable(exe).is_ok());
        assert!(enable(&exe.with_file_name("other.exe")).is_err());
        assert!(disable(exe));
        assert!(!selected() && !ours(exe));
        util::reg_set_text(HKEY_CURRENT_USER, SHELL, "", "OtherManager").unwrap();
        assert!(enable(exe).is_err());
        assert_eq!(util::reg_text(HKEY_CURRENT_USER, SHELL, "").unwrap(), "OtherManager");
        util::reg_delete(HKEY_CURRENT_USER, SHELL, "");
        enable(exe).unwrap();
        util::reg_set_text(HKEY_CURRENT_USER, SHELL, "", "OtherManager").unwrap();
        assert!(disable(exe));
        assert_eq!(util::reg_text(HKEY_CURRENT_USER, SHELL, "").unwrap(), "OtherManager");
        util::reg_delete(HKEY_CURRENT_USER, SHELL, "");
        enable(exe).unwrap();
    }
}

#[cfg(test)]
pub use tests::exercise;
