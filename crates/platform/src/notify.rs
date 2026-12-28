// Smooth Liquid. Modified by Startupingarage on 2026-12-28. See CHANGES.md.
//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{face, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Watch(bool),
    Look,
    Remove(u32),
    Clear,
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = database()?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

fn database() -> Option<Db> {
    let dir = std::env::var_os("LOCALAPPDATA")?;
    Db::open(&Path::new(&dir).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}

// GetNotificationsAsync can make WpnUserService rewrite megabytes, even for
// an unchanged list. Probe only toast metadata through the existing read-only
// connection. Windows still decides which IDs we can actually read.
type Stamp = Vec<Vec<String>>;
fn stamp() -> Option<Stamp> {
    database()?.rows(c"SELECT Id, ArrivalTime, DataVersion FROM Notification WHERE Type='toast' ORDER BY Id, ArrivalTime", 0)
}

#[derive(Default)]
struct Refresh {
    stamp: Option<Stamp>,
    checked: Option<Instant>,
    retry: Option<Instant>,
}

impl Refresh {
    fn needed(&self, stamp: &Option<Stamp>, explicit: bool, now: Instant) -> bool {
        if let Some(deadline) = self.retry {
            return now >= deadline;
        }
        let Some(last) = self.checked else { return true };
        match (&self.stamp, stamp) {
            // Opening Home checks the stamp immediately. It must not force a
            // WinRT fetch when the previous snapshot is still current.
            (Some(old), Some(new)) => old != new,
            (None, Some(_)) => true,
            // A locked database or an unknown schema still allows a bounded
            // fallback. Repeated UI requests must respect a cooldown, too.
            (_, None) => now.duration_since(last) >= Duration::from_secs(if explicit { 30 } else { 300 }),
        }
    }

    fn complete(&mut self, stamp: Option<Stamp>, now: Instant) {
        self.stamp = stamp;
        self.checked = Some(now);
        self.retry = None;
    }
}

pub fn start(post: Post<Event>, mut enabled: bool) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        let mut requested = false;
        let mut denied = false;
        let mut last: Vec<Note> = vec![];
        let mut late: u32 = 0;
        let mut seen: Option<HashSet<u32>> = None;
        let mut refresh = Refresh::default();
        let mut delay = Duration::from_millis(1500);
        loop {
            let cmd = if enabled {
                match rx.recv_timeout(delay) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                let Ok(c) = rx.recv() else { break };
                Some(c)
            };
            if let Some(Cmd::Watch(on)) = cmd {
                enabled = on;
                if !on {
                    refresh = Refresh::default();
                    last.clear();
                    seen = None;
                    late = 0;
                    post(Event::All(vec![], vec![]));
                }
            }
            if !enabled {
                continue;
            }
            if !allowed(l.GetAccessStatus()) && (requested || !allowed(l.RequestAccessAsync().and_then(|a| a.join()))) {
                requested = true;
                delay = Duration::from_secs(30);
                if !denied {
                    denied = true;
                    refresh = Refresh::default();
                    seen = None;
                    late = 0;
                    last.clear();
                    post(Event::All(vec![], vec![]));
                    post(Event::Denied);
                }
                continue;
            }
            requested = true;
            delay = Duration::from_secs(2);
            // The UI dismisses optimistically. Reconcile even if Windows
            // rejected a removal and its metadata therefore stayed the same.
            let reconcile = match cmd {
                Some(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    true
                }
                Some(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    true
                }
                _ => false,
            };
            let current = stamp();
            if !reconcile && !refresh.needed(&current, matches!(cmd, Some(Cmd::Look)), Instant::now()) {
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                refresh.retry = Some(Instant::now() + Duration::from_secs(60));
                continue;
            };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 2 => {
                    late += 1;
                    refresh.retry = Some(Instant::now() + Duration::from_secs(5 * late as u64));
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // Store the pre-fetch stamp so a change during the call is not lost.
            refresh.complete(current, Instant::now());
            if now.len() < ids.len() && late < 2 {
                late += 1;
                refresh.retry = Some(Instant::now() + Duration::from_secs(5 * late as u64));
            } else {
                late = 0;
            }
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            let first = seen.is_none();
            seen = Some(ids);
            if first || now != last || denied || reconcile {
                denied = false;
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, version: &str) -> Option<Stamp> {
        Some(vec![vec![id.into(), "100".into(), version.into()]])
    }
    #[test]
    fn unchanged_toasts_skip_winrt_even_after_a_day() {
        let t = Instant::now();
        let mut r = Refresh::default();
        assert!(r.needed(&Some(vec![]), false, t));
        r.complete(Some(vec![]), t);
        assert!(!r.needed(&Some(vec![]), false, t + Duration::from_secs(86400)));
        assert!(r.needed(&row("11", "1"), false, t));
        r.complete(row("11", "1"), t);
        for n in 1..=600 {
            assert!(!r.needed(&row("11", "1"), false, t + Duration::from_secs(n * 2)));
        }
        assert!(r.needed(&row("11", "2"), false, t));
        assert!(r.needed(&row("22", "1"), false, t));
        assert!(r.needed(&Some(vec![]), false, t));
    }
    #[test]
    fn opening_home_never_refetches_an_unchanged_snapshot() {
        let t = Instant::now();
        let mut r = Refresh::default();
        r.complete(row("11", "1"), t);
        for seconds in [1, 30, 60, 300, 3600, 86400] {
            let when = t + Duration::from_secs(seconds);
            assert!(!r.needed(&row("11", "1"), true, when));
            assert!(r.needed(&row("11", "2"), true, when));
        }
    }
    #[test]
    fn locked_database_and_failed_queries_never_hot_loop() {
        let t = Instant::now();
        let mut r = Refresh::default();
        r.complete(row("11", "1"), t);
        assert!(!r.needed(&None, false, t + Duration::from_secs(2)));
        r.complete(None, t);
        assert!(r.needed(&row("11", "1"), false, t + Duration::from_secs(4)));
        assert!(!r.needed(&None, true, t + Duration::from_secs(29)));
        assert!(r.needed(&None, true, t + Duration::from_secs(30)));
        assert!(!r.needed(&None, false, t + Duration::from_secs(299)));
        assert!(r.needed(&None, false, t + Duration::from_secs(300)));
        r.retry = Some(t + Duration::from_secs(60));
        assert!(!r.needed(&row("12", "1"), false, t + Duration::from_secs(58)));
        assert!(!r.needed(&None, true, t + Duration::from_secs(59)));
        assert!(r.needed(&row("12", "1"), false, t + Duration::from_secs(60)));
    }
}
