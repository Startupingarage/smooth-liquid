// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Memory review. The only possible action is a normal Close request for
//! one minimized window that the user has just identified and confirmed.
use crate::app::App;
use crate::state::{State, What};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_platform::{
    util,
    wins::{self, Win},
};

#[derive(Clone, Debug)]
pub struct Choice {
    pub window: Win,
    pub memory: u64,
}

#[derive(Default)]
pub enum Review {
    #[default]
    Summary,
    Choose(Vec<Choice>),
    Confirm(Choice),
    Result(bool),
}

#[derive(Clone)]
pub enum Action {
    Summary,
    Review,
    Inspect(Win),
    Request(Win),
}

fn protected(exe: &str) -> bool {
    let path = exe.to_ascii_lowercase();
    let stem = util::file_stem(&path);
    path.contains(r"\windows\")
        || path.contains(r"\windowsapps\microsoftwindows.client.")
        || [
            "explorer",
            "smooth",
            "system",
            "startmenuexperiencehost",
            "shellexperiencehost",
            "securityhealthsystray",
            "taskmgr",
            "msedgewebview2",
            "searchhost",
            "applicationframehost",
            "svchost",
            "textinputhost",
            "runtimebroker",
            "dwm",
            "conhost",
            "node",
            "cmd",
            "code",
            "devenv",
            "powershell",
            "pwsh",
            "windowsterminal",
            "python",
            "pythonw",
            "wsl",
            "bash",
            "git",
            "steam",
            "steamwebhelper",
            "msiexec",
            "mstsc",
            "anydesk",
            "teamviewer",
            "rustdesk",
            "schtasks",
            "obs64",
            "obs32",
            "outlook",
            "winword",
            "excel",
            "powerpnt",
            "notepad",
            "notepad++",
            "chrome",
            "firefox",
            "msedge",
            "browser",
            "brave",
            "opera",
            "vivaldi",
            "chatgpt",
        ]
        .contains(&stem.as_str())
        || ["t3 code", "codex", "liquid", "wireguard", "proxy", "vpn", "antivirus", "defender", "install", "update", "setup", "backup", "torrent", "remote", "sync", "onedrive"]
            .iter()
            .any(|s| stem.contains(s))
}

fn eligible(w: &Win, apps: &[Win], active: isize) -> bool {
    w.minimized
        && w.hwnd != 0
        && w.hwnd != active
        && w.pid > 4
        && w.pid != std::process::id()
        && !w.title.trim().is_empty()
        && !w.title.contains(['*', '●'])
        && !w.exe.is_empty()
        && !protected(&w.exe)
        && apps.iter().filter(|v| v.pid == w.pid || v.exe.eq_ignore_ascii_case(&w.exe)).count() == 1
}

pub(crate) fn allowed(st: &State, w: &Win) -> bool {
    if !st.wins.contains(w) || !eligible(w, &st.wins, st.active) {
        return false;
    }
    let windows = st.wins.iter().filter_map(|v| Some((st.owner.get(&v.hwnd)?.as_str(), v.aumid.as_str(), v.exe.as_str())));
    !st.players.iter().any(|p| p.playing && smooth_core::tasks::media_owner(&p.app, windows.clone()) == st.owner.get(&w.hwnd).map(String::as_str))
}

pub fn choices(st: &State) -> Vec<Choice> {
    // Freeze the list during selection. A fresh sample must not move an action
    // under the pointer. The final request rechecks the entire window identity.
    st.top
        .iter()
        .filter(|p| p.memory >= 32 << 20)
        .filter_map(|p| {
            let w = st.wins.iter().find(|w| w.exe.eq_ignore_ascii_case(&p.exe))?;
            allowed(st, w).then(|| Choice { window: w.clone(), memory: p.memory })
        })
        .take(4)
        .collect()
}

impl App {
    pub fn review_memory(&mut self, action: Action) {
        if self.game || self.panel() != Some(&What::Widget(Island::Memory)) {
            return;
        }
        let st = &mut self.st;
        st.review = match action {
            Action::Summary => Review::Summary,
            Action::Review => Review::Choose(choices(st)),
            Action::Inspect(w) => {
                let Review::Choose(list) = &st.review else { return };
                let Some(c) = list.iter().find(|c| c.window == w) else { return };
                if allowed(st, &w) {
                    Review::Confirm(c.clone())
                } else {
                    Review::Result(false)
                }
            }
            Action::Request(w) => {
                if !matches!(&st.review, Review::Confirm(c) if c.window == w) {
                    return;
                }
                let ok = !self.run.hands_off && !self.run.trial && allowed(st, &w) && wins::request_reviewed_close(&w);
                Review::Result(ok)
            }
        };
        self.focus = None;
        self.dirty |= topic::VIEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app(name: &str) -> Win {
        Win { hwnd: 91, pid: 0x7ffffff0, title: "Test".into(), aumid: String::new(), minimized: true, exe: format!(r"D:\Apps\{name}.exe"), monitor: 1 }
    }
    #[test]
    fn only_a_single_minimized_noncritical_window_is_eligible() {
        let w = app("SampleApp");
        assert!(eligible(&w, std::slice::from_ref(&w), 0));
        assert!(!eligible(&w, std::slice::from_ref(&w), w.hwnd));
        assert!(!eligible(&w, &[w.clone(), w.clone()], 0));
        for unsafe_app in ["T3 Code (Beta)", "smooth", "explorer", "TgWsProxy", "Steam", "node", "Code", "WireGuard", "chrome", "pwsh", "WINWORD", "AmneziaVPN"] {
            let protected = app(unsafe_app);
            assert!(!eligible(&protected, std::slice::from_ref(&protected), 0));
        }
        let mut editing = w.clone();
        editing.title = "*Draft".into();
        assert!(!eligible(&editing, std::slice::from_ref(&editing), 0));
        editing.title = "Saved".into();
        editing.minimized = false;
        assert!(!eligible(&editing, std::slice::from_ref(&editing), 0));
    }
}
