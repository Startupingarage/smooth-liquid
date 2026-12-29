// Smooth Liquid. Added by Startupingarage on 2026-12-29. See CHANGES.md.
//! A short-lived view of accessible processes. Never saved to the profile or log.
use crate::{
    app::{App, Tick},
    jobs::{Link, Msg},
    state::{Field, Page, What},
    views::topic,
};
use smooth_platform::{
    stats::{Instance, Process, Sampler},
    temperature, util, wins,
};
use std::time::{Duration, Instant};

pub const PAGE: usize = 9;
pub type Id = (u32, u64);
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Name,
    Pid,
    #[default]
    Cpu,
    Ram,
}

#[derive(Clone, Debug)]
pub enum Action {
    Open(Sort),
    Sort(Sort),
    Select(Id),
    Page(usize),
    Reveal(Id),
    Focus(Id, isize),
    Confirm(Id, isize),
    Close(Id, isize),
    Cancel,
}
pub struct Demand {
    pub widget: Option<bool>,
    pub list: bool,
}
#[derive(Default)]
pub struct Sample {
    pub top: Option<Vec<Process>>,
    pub rows: Option<Vec<Instance>>,
}
impl Demand {
    pub fn sample(self, sampler: &mut Sampler) -> Sample {
        if self.widget.is_none() && !self.list {
            return Sample::default();
        }
        let rows = sampler.instances(self.list || self.widget == Some(true));
        let top = self.widget.map(|m| Sampler::group(&rows, if m { 32 } else { 6 }, m));
        Sample { top, rows: self.list.then_some(rows) }
    }
}

pub struct Tasks {
    pub rows: Vec<Instance>,
    pub ready: bool,
    pub sort: Sort,
    pub descending: bool,
    pub from: usize,
    pub selected: Option<Id>,
    pub confirm: Option<wins::Win>,
    pub heat: Option<temperature::Reading>,
    pub message: &'static str,
    pending: bool,
    last: Option<Instant>,
}
impl Default for Tasks {
    fn default() -> Self {
        Self { rows: vec![], ready: false, sort: Sort::Cpu, descending: true, from: 0, selected: None, confirm: None, heat: None, message: "", pending: false, last: None }
    }
}
impl Tasks {
    pub fn clear(&mut self) {
        self.rows = vec![];
        self.ready = false;
        self.reset();
    }
    pub fn reset(&mut self) {
        self.from = 0;
        self.selected = None;
        self.confirm = None;
        self.message = "";
    }
    fn sort_by(&mut self, sort: Sort, toggle: bool) {
        self.descending = if toggle && self.sort == sort { !self.descending } else { matches!(sort, Sort::Cpu | Sort::Ram) };
        self.sort = sort;
        self.reset();
    }
    pub fn receive(&mut self, rows: Vec<Instance>) {
        self.ready = true;
        self.rows = rows;
        if self.selected.is_some_and(|id| self.get(id).is_none()) {
            self.selected = None;
            self.confirm = None;
            self.message = "This process has exited";
        }
    }
    pub fn get(&self, id: Id) -> Option<&Instance> {
        self.rows.iter().find(|row| row.identity() == id)
    }
    pub fn filtered(&self, q: &str) -> Vec<&Instance> {
        let q = q.trim().to_lowercase();
        let mut rows: Vec<_> = self.rows.iter().filter(|row| q.is_empty() || file(row).to_lowercase().contains(&q) || row.pid.to_string().contains(&q)).collect();
        if self.sort == Sort::Name {
            rows.sort_by_cached_key(|row| (file(row).to_lowercase(), row.pid));
            if self.descending {
                rows.reverse();
            }
        } else {
            rows.sort_unstable_by(|a, b| {
                let order = match self.sort {
                    Sort::Pid => a.pid.cmp(&b.pid),
                    Sort::Cpu => a.process.cpu.total_cmp(&b.process.cpu),
                    _ => a.process.memory.cmp(&b.process.memory),
                };
                (if self.descending { order.reverse() } else { order }).then(a.pid.cmp(&b.pid))
            });
        }
        rows
    }
    pub fn refresh_temperature(&mut self, link: &Link) {
        let delay = if self.heat.is_some() { 5 } else { 60 };
        if self.pending || self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(delay)) {
            return;
        }
        self.pending = true;
        self.heat = None;
        let post = link.post(Msg::Temperature);
        util::thread("cpu sensor", move || post(temperature::current()));
    }
    pub fn temperature_done(&mut self, r: Option<temperature::Reading>, enabled: bool) {
        self.pending = false;
        self.last = enabled.then(Instant::now);
        self.heat = if enabled { r } else { None };
    }
    pub fn hide_temperature(&mut self) {
        self.heat = None;
        self.last = None;
    }
    pub fn fresh(&self) -> Option<&temperature::Reading> {
        self.heat.as_ref().filter(|_| self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(8)))
    }
}
pub fn file(row: &Instance) -> &str {
    row.process.exe.rsplit(['\\', '/']).next().unwrap_or(&row.process.exe)
}

impl App {
    pub fn processes_visible(&self) -> bool {
        self.visible
            && !self.game
            && self
                .screens
                .preferences
                .as_ref()
                .map_or_else(|| self.panel() == Some(&What::Settings(Page::Processes)), |win| !win.minimized && win.native_page == Some(What::Settings(Page::Processes)))
    }
    pub fn process_action(&mut self, action: Action, monitor: isize) {
        use crate::state::Page as Screen;
        use Action::*;
        if let Open(sort) = action {
            self.st.processes.sort_by(sort, false);
            self.st.drafts.remove(&Field::Process);
            self.open(What::Settings(Screen::Processes), Some(monitor), None);
            return;
        }
        if self.panel() != Some(&What::Settings(Screen::Processes)) {
            return;
        }
        self.set_field(None);
        let tasks = &mut self.st.processes;
        tasks.message = "";
        match action {
            Open(_) => unreachable!(),
            Sort(order) => tasks.sort_by(order, true),
            Page(offset) => {
                tasks.reset();
                tasks.from = offset;
            }
            Select(id) => {
                tasks.confirm = None;
                tasks.selected = (tasks.selected != Some(id) && tasks.get(id).is_some()).then_some(id);
            }
            Reveal(id) => {
                if tasks.selected == Some(id) {
                    if let Some(row) = tasks.get(id) {
                        let path = row.process.exe.clone().into();
                        self.select_file(path);
                    }
                }
            }
            Focus(id, h) | Confirm(id, h) | Close(id, h) => {
                if tasks.selected != Some(id) || id.1 == 0 {
                    return;
                }
                let Some(row) = tasks.get(id) else { return };
                let Some(win) = self.st.wins.iter().find(|w| w.hwnd == h && w.pid == row.pid && w.exe.eq_ignore_ascii_case(&row.process.exe)).cloned() else { return };
                if !smooth_platform::stats::same_process(id.0, id.1) || wins::pid(util::hwnd(h)) != row.pid {
                    return;
                }
                if matches!(action, Focus(..)) {
                    self.close(false);
                    wins::activate(h);
                } else if matches!(action, Confirm(..)) && crate::mem_review::allowed(&self.st, &win) {
                    self.st.processes.confirm = Some(win);
                } else if matches!(action, Close(..)) {
                    let matched = self.st.processes.confirm.take().is_some_and(|w| w == win);
                    let ok = matched && !self.run.hands_off && !self.run.trial && !self.game && crate::mem_review::allowed(&self.st, &win) && wins::request_reviewed_close(&win);
                    self.st.processes.message = if ok { "Close requested" } else { "The window changed. Nothing was closed." };
                    self.after(Tick::Windows, 200);
                }
            }
            Cancel => tasks.confirm = None,
        }
        self.dirty |= topic::VIEW;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(pid: u32, n: &str, mem: u64, cpu: f32) -> Instance {
        Instance { pid, created: 100 + pid as u64, process: Process { exe: format!(r"C:\Apps\{n}.exe"), memory: mem, cpu }, measured: true }
    }
    #[test]
    fn name_pid_cpu_memory_and_reused_process() {
        let mut page = Tasks::default();
        page.receive(vec![row(10, "Z", 30, 0.5), row(52, "abc", 50, 0.), row(37, "ABC", 40, 0.1)]);
        assert_eq!(page.filtered("aBc").len(), 2);
        assert_eq!(page.filtered("52")[0].pid, 52);
        for (sort, first) in [(Sort::Pid, 10), (Sort::Name, 37), (Sort::Cpu, 10), (Sort::Ram, 52)] {
            page.sort_by(sort, false);
            assert_eq!(page.filtered("")[0].pid, first);
            page.sort_by(sort, true);
            assert_ne!(page.filtered("")[0].pid, first);
        }
        page.selected = Some((10, 110));
        let mut replaced = row(10, "other", 12, 0.);
        replaced.created = 999;
        page.receive(vec![replaced]);
        assert_eq!(page.selected, None);
        assert!(!page.message.is_empty());
    }
    #[test]
    fn no_sensor_placeholders_and_no_idle_snapshot() {
        let mut p = Tasks::default();
        p.temperature_done(None, true);
        assert!(p.fresh().is_none());
        p.temperature_done(Some(temperature::Reading { source: "Test", name: "CPU Package".into(), celsius: 53. }), true);
        assert_eq!(p.fresh().unwrap().celsius, 53.);
        p.last = Some(Instant::now() - Duration::from_secs(10));
        assert!(p.fresh().is_none());
        let sample = Demand { widget: None, list: false }.sample(&mut Sampler::default());
        assert!(sample.rows.is_none() && sample.top.is_none());
    }
}
