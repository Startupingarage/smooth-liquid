// Smooth Liquid. Added by Startupingarage on 2026-12-27. See ORIGIN.md.
//! The parent supplies a private module profile, never a global association.
pub struct Options {
    pub hidden: Option<bool>,
    pub tint: f32,
    pub edge: bool,
    pub live: bool,
    pub fd: bool,
    pub dust: bool,
}
pub fn options() -> Options {
    let path = rexplorer_core::settings::dir().join("liquid.options");
    let text = std::fs::metadata(&path)
        .ok()
        .filter(|m| m.is_file() && m.len() <= 2048)
        .and_then(|_| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let get = |key| text.lines().filter_map(|line| line.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v);
    Options {
        hidden: get("hidden").and_then(|v| v.parse().ok()),
        tint: get("tint").and_then(|s| s.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.32).clamp(0., 1.),
        edge: get("edge") != Some("false"),
        live: get("live") == Some("true"),
        fd: get("fd") == Some("true"),
        dust: get("dust") == Some("true"),
    }
}

use rexplorer_core::usage::Found;
use smooth_platform::{scan::run, util::sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};
const FD: &str = "2fe8ed92c57e0d1b3a84b66cf69ec8fac15330d0012147a64b4be521bbddfa83";
const DUST: &str = "e2e5f2be765d11245e0422a9ff9b6d7c7fb0ddf16ad28426142f1ac3f054e923";

fn tool(name: &str, hash: &str) -> Option<Command> {
    let dir = rexplorer_core::settings::dir();
    let modules = dir.parent()?.parent()?;
    if !modules.is_absolute() || !modules.ends_with("modules") {
        return None;
    }
    let bin = modules.join(name).join(&hash[..16]).join(format!("{name}.exe"));
    let meta = std::fs::symlink_metadata(&bin).ok()?;
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 || sha256(&std::fs::read(&bin).ok()?) != hash {
        return None;
    }
    let mut command = Command::new(&bin);
    command.current_dir(bin.parent()?);
    Some(command)
}

fn local(root: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::HSTRING;
    let Some(prefix) = root.ancestors().last().filter(|p| p.is_absolute()) else {
        return false;
    };
    matches!(unsafe { GetDriveTypeW(&HSTRING::from(prefix.as_os_str())) }, 2 | 3 | 6)
}
fn plain(query: &str) -> bool {
    !query.is_empty() && query.len() <= 1024 && !query.chars().any(|c| c.is_control() || r#":*?<>|!"/\"#.contains(c))
}
/// Bare names take the short path. Keep the native query engine for content,
/// tags, dates, wildcards, non-file Shell namespaces and failed helpers.
pub fn names(root: &str, query: &str, hidden: bool, recursive: bool, cancel: &AtomicBool) -> Option<Vec<String>> {
    let path = Path::new(root);
    if !plain(query) || !local(path) || !options().fd || cancel.load(Relaxed) {
        return None;
    }
    let mut cmd = tool("fd", FD)?;
    if hidden {
        cmd.arg("--hidden");
    }
    if !recursive {
        cmd.args(["--max-depth", "1"]);
    }
    cmd.args([
        "--threads",
        "2",
        "--max-results",
        "5000",
        "--color",
        "never",
        "--print0",
        "--absolute-path",
        "--no-ignore",
        "--ignore-case",
        "--fixed-strings",
        "--",
        query,
    ])
    .arg(path);
    let data = run(cmd, cancel).ok()?;
    let mut hits = vec![];
    for value in data.split(|b| *b == 0).filter(|v| !v.is_empty()) {
        let v = std::str::from_utf8(value).ok()?;
        let rel = Path::new(v).strip_prefix(path).ok()?;
        if rel.as_os_str().is_empty() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
            return None;
        }
        hits.push(v.trim_end_matches(['\\', '/']).to_string());
    }
    Some(hits)
}

/// One level of allocated bytes is enough for the native disk map. Reject
/// truncated or foreign paths. A counted directory opens in the file list.
pub fn sizes(root: &Path, cancel: &AtomicBool) -> Option<Vec<Found>> {
    if !options().dust || root.parent().is_none() || !local(root) || cancel.load(Relaxed) {
        return None;
    }
    let mut cmd = tool("dust", DUST)?;
    cmd.args(["--threads", "2", "-j", "-P", "-p", "-x", "-d", "1", "-n", "4097", "-o", "b", "--"]).arg(root);
    let json: serde_json::Value = serde_json::from_slice(&run(cmd, cancel).ok()?).ok()?;
    let children = json["children"].as_array()?;
    if children.len() > 4096 {
        return None;
    }
    let mut batch = Vec::with_capacity(children.len());
    for c in children {
        let path = PathBuf::from(c["name"].as_str()?);
        if path.parent() != Some(root) || cancel.load(Relaxed) {
            return None;
        }
        let name = path.file_name()?.to_str()?.to_owned();
        let size = c["size"].as_str()?.strip_suffix('B')?.parse().ok()?;
        batch.push(Found { parent: 0, name, size, dir: path.is_dir() });
    }
    Some(batch)
}

// Executed by the installer's isolated package test, before a window, COM
// registration or session restore. Never traverse a caller's arbitrary path.
pub fn verify_package() -> bool {
    let Some(root) = std::env::var_os("SMOOTH_TEST_HIVE").map(PathBuf::from) else {
        return false;
    };
    if !root.is_absolute()
        || !root.file_name().is_some_and(|s| s.to_string_lossy().starts_with("smooth-liquid-"))
        || !rexplorer_core::settings::dir().starts_with(&root)
    {
        return false;
    }
    let path = root.join("Files & [1]");
    let stop = AtomicBool::new(false);
    names(&path.to_string_lossy(), "-ОТЧЕТ [01]", false, true, &stop)
        .is_some_and(|hits| hits.len() == 1 && hits[0].ends_with("-отчет [01].txt"))
        && sizes(&path, &stop).is_some_and(|rows| rows.iter().any(|f| f.name == "Папка 1" && f.dir && f.size >= 65536))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_filters_keep_their_operators() {
        for s in ["tag:Travel", "*.png", "name:Q", "content:ok", "a?", "size:>12", "!test"] {
            assert!(!plain(s));
        }
        for s in ["Отчет 2026", "-draft", "[new]"] {
            assert!(plain(s));
        }
    }
    #[test]
    #[ignore = "requires isolated package fixture"]
    fn packaged_helpers_are_used_by_the_full_window() {
        let cancel = AtomicBool::new(false);
        let fixture = std::env::var("SMOOTH_RX_FIXTURE").unwrap();
        let hits = names(&fixture, "-ОТЧЕТ [01]", false, true, &cancel).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].ends_with("-отчет [01].txt"));
        assert!(names(&fixture, "-ОТЧЕТ [01]", false, false, &cancel).unwrap().is_empty());
        let rows = sizes(Path::new(&fixture), &cancel).unwrap();
        assert!(rows.iter().any(|f| f.name == "Папка 1" && f.dir && f.size >= 65536));
        assert!(rows.iter().any(|f| f.name == "notes.txt" && !f.dir && f.size >= 8192));
        cancel.store(true, Relaxed);
        assert!(sizes(Path::new(&fixture), &cancel).is_none());
        assert!(names(&fixture, "example", false, true, &cancel).is_none());
    }
}
