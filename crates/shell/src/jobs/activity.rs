// Smooth Liquid. Added by Startupingarage on 2026-12-29.
//! The Home modules are independent of the existing taskbar and Start index.
//! No periodic timer while closed. Only an opted-in folder watcher may remain.
use super::{Link, Msg};
use crate::diagnostics::Event as Log;
use crate::files::Place;
use smooth_core::config::ActivityModules;
use smooth_platform::{
    activity::{Background, Download, Downloads},
    rtop, steam_activity, util,
};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub disks: Option<rtop::Sample>,
    pub disk_error: bool,
    pub steam: Option<steam_activity::Summary>,
    pub steam_checked: bool,
    pub downloads: Download,
    pub background: Option<bool>,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Demand {
    disk: bool,
    detail: bool,
    steam: bool,
    watch: bool,
    show_watch: bool,
    background: bool,
}

impl Demand {
    fn new(flags: &ActivityModules, home: bool, detail: bool) -> Self {
        let disk = flags.rtop && (home || detail);
        Self { disk, detail: disk && detail, steam: flags.steamlocate && home, watch: flags.notify, show_watch: flags.notify && home, background: flags.background_io && (home || disk) }
    }

    fn periodic(self) -> bool {
        self.disk || self.steam || self.show_watch
    }
    fn needed(self) -> bool {
        self.periodic() || self.watch || self.background
    }
}

#[derive(Default)]
pub struct Worker {
    demand: Demand,
    generation: u64,
    tx: Option<Sender<(u64, Demand)>>,
}

impl Worker {
    pub fn current(&self, generation: u64) -> bool {
        generation == self.generation && self.tx.is_some()
    }

    pub fn update(&mut self, link: &Link, flags: &ActivityModules, home: bool, detail: bool, status: &mut Status) {
        let request = Demand::new(flags, home, detail);
        if self.demand == request {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        self.demand = request;
        *status = Status::default();
        if !request.needed() {
            self.tx = None;
            return;
        }
        let message = (self.generation, request);
        if self.tx.as_ref().is_some_and(|tx| tx.send(message).is_ok()) {
            return;
        }
        let (tx, rx) = channel();
        let _ = tx.send(message);
        self.tx = Some(tx);
        let target = link.clone();
        util::thread("liquid-activity", move || run(target, rx));
    }
}

fn run(link: Link, rx: Receiver<(u64, Demand)>) {
    let mut previous = Demand::default();
    let mut monitor = None;
    let mut watch = None;
    let mut steam = None;
    let mut background = None;
    let mut last = None;
    let mut generation = 0;
    let mut ticks = 0u32;
    loop {
        let command = if previous.periodic() {
            let period = if previous.disk || previous.show_watch { 1000 } else { 3000 };
            match rx.recv_timeout(Duration::from_millis(period)) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => None,
            }
        } else {
            let Ok(command) = rx.recv() else { break };
            Some(command)
        };
        let reconfigure = command.is_some();
        let mut d = previous;
        if let Some(mut message) = command {
            while let Ok(next) = rx.try_recv() {
                message = next
            }
            (generation, d) = message;
            last = None;
            ticks = 0;
        } else {
            ticks = ticks.wrapping_add(1);
        }
        if d.background != previous.background {
            background = Background::enter(d.background);
            if d.background && background.is_none() {
                Log::BackgroundError.record();
            }
        }
        if d.watch != previous.watch {
            watch = if d.watch { Place::Downloads.path().ok().and_then(|path| Downloads::start(&path)) } else { None };
            if d.watch && watch.is_none() {
                Log::DownloadsError.record();
            }
        }
        if d.steam != previous.steam {
            steam = if d.steam { steam_activity::Client::locate() } else { None };
        }
        if d.disk != previous.disk || d.detail != previous.detail {
            monitor = if d.disk { rtop::Collector::open(d.detail) } else { None };
        }
        previous = d;
        if !d.periodic() && !d.background {
            continue;
        }
        let mut result = Status {
            background: d.background.then_some(background.is_some()),
            downloads: if d.show_watch { watch.as_ref().map_or(Download::Unavailable, Downloads::latest) } else { Download::Waiting },
            ..Default::default()
        };
        if d.steam {
            result.steam_checked = true;
            result.steam = if reconfigure || (!d.disk && !d.show_watch) || ticks.is_multiple_of(3) {
                steam.as_mut().and_then(steam_activity::Client::read)
            } else {
                last.as_ref().and_then(|r: &Status| r.steam.clone())
            };
        }
        if d.disk {
            if !reconfigure {
                result.disks = monitor.as_mut().and_then(|collector| collector.sample(d.detail));
            }
            result.disk_error = monitor.is_none() || (!reconfigure && result.disks.is_none());
            if ticks != 0 && ticks.is_multiple_of(30) {
                // Pick up added/removed volumes without polling drive labels for each sample.
                monitor = rtop::Collector::open(d.detail);
            }
        }
        // Observe availability transitions only. Never log disk samples, game or file names.
        if result.disk_error && !last.as_ref().is_some_and(|s| s.disk_error) {
            Log::DiskError.record();
        }
        if result.steam_checked && result.steam.is_none() && last.as_ref().is_none_or(|s| !s.steam_checked || s.steam.is_some()) {
            Log::SteamMissing.record();
        }
        if last.as_ref() != Some(&result) {
            last = Some(result.clone());
            link.send(Msg::Activity(generation, result));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visibility_stops_sampling_and_only_opted_in_watcher_survives() {
        for mask in 0..16 {
            let a = ActivityModules { rtop: mask & 1 != 0, steamlocate: mask & 2 != 0, notify: mask & 4 != 0, background_io: mask & 8 != 0 };
            let hidden = Demand::new(&a, false, false);
            assert!(!hidden.periodic());
            assert_eq!(hidden.needed(), a.notify);
            let detail = Demand::new(&a, false, true);
            assert_eq!(detail.disk, a.rtop);
            assert!(!detail.steam && !detail.show_watch);
            let shown = Demand::new(&a, true, false);
            assert_eq!(shown.needed(), mask != 0);
            assert_eq!(shown.periodic(), mask & 7 != 0);
            assert_eq!(shown.watch, a.notify);
            assert_eq!(shown.steam, a.steamlocate);
        }
    }
}
