// Smooth Liquid. Added by Startupingarage on 2026-12-29. See CHANGES.md.
//! Bounded pages keep drawing cheap even on machines with many processes.
use super::List;
use crate::{
    processes::{file, Action, Sort, PAGE},
    state::{Act, Field},
    ui::*,
    views::widgets::share,
};
use smooth_core::{i18n::tr, Rect};

fn action(a: Action) -> Act {
    Act::Processes(a)
}

fn columns(mut r: Rect) -> [Rect; 4] {
    let len = r.w;
    let mem = r.cut_right((len * 0.23).min(111.));
    let cpu = r.cut_right((len * 0.17).min(77.));
    let pid = r.cut_right((len * 0.19).min(78.));
    [r, pid, cpu, mem]
}

pub(super) fn draw(l: &mut List) {
    let st = l.ui.st;
    let data = &st.processes;
    let s = &st.stats;
    let c = l.ui.c;
    let query = st.draft(Field::Process);
    let list = data.filtered(query);
    let count = list.len();
    let from = data.from.min(count.saturating_sub(1) / PAGE * PAGE);
    let page = list.iter().skip(from).take(PAGE);
    let mut bar = l.a.cut_top(42.).inset(0., 3.);
    if !l.dry {
        let tm = bar.cut_right(36.);
        bar.cut_right(6.);
        l.ui.icon_button(tm, g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())).tip = Some(tr("Task Manager").into());
        l.ui.field(bar, Field::Process, tr("Name or PID"), Some(g::SEARCH), 13.);
    }
    let mut pager = l.a.cut_top(40.);
    if !l.dry {
        let next = pager.cut_right(32.).center(32., 32.);
        let prev = pager.cut_right(32.).center(32., 32.);
        if from + PAGE < count {
            l.ui.icon_button(next, g::RIGHT, tr("Next page"), action(Action::Page(from + PAGE)));
        }
        if from > 0 {
            l.ui.icon_button(prev, g::LEFT, tr("Previous page"), action(Action::Page(from - PAGE)));
        }
        let total = if count == 0 { "0".into() } else { format!("{}–{} / {}", from + 1, (from + PAGE).min(count), count) };
        l.ui.right(&total, pager.cut_right(90.), 12., 500, c.dim);
        let short =
            if pager.w < 210. { format!("CPU {}  ·  {}", share(s.cpu), bytes(s.mem_used)) } else { format!("CPU {}    ·    RAM {} / {}", share(s.cpu), bytes(s.mem_used), bytes(s.mem_total)) };
        l.ui.text(&short, pager.inset(3., 0.), 12.5, 600, c.text);
    }
    if !data.message.is_empty() {
        l.note(tr(data.message));
    }
    if let Some(selected) = data.selected.and_then(|id| data.get(id)) {
        let id = selected.identity();
        let win = st.wins.iter().find(|w| w.pid == selected.pid && w.exe.eq_ignore_ascii_case(&selected.process.exe) && w.pid != std::process::id());
        let mut line = l.a.cut_top(47.).inset(0., 4.);
        if !l.dry {
            l.ui.p.fill(line, 10., c.card);
            line = line.inset(6., 0.);
            let reveal = line.cut_right(34.).center(32., 32.);
            l.ui.icon_button(reveal, g::FOLDER, tr("Show in folder"), action(Action::Reveal(id))).tip = Some(tr("Show in folder").into());
            if let Some(w) = win {
                let raise = line.cut_right(34.).center(32., 32.);
                l.ui.icon_button(raise, g::WINDOW, tr("Switch to window"), action(Action::Focus(id, w.hwnd))).tip = Some(w.title.clone());
                if crate::mem_review::allowed(st, w) {
                    let close = line.cut_right(34.).center(32., 32.);
                    l.ui.icon_button(close, g::CLOSE, tr("Request close"), action(Action::Confirm(id, w.hwnd))).tip = Some(tr("Request close").into());
                }
            }
            l.ui.text(&format!("{}  ·  {}", selected.pid, file(selected)), line.inset(7., 0.), 13., 600, c.text);
        }
        if let Some(w) = data.confirm.as_ref().filter(|w| Some(*w) == win) {
            l.note(tr("Ask this minimized window to close? The app can still prompt to save."));
            let buttons = l.a.cut_top(44.).inset(0., 4.).columns(2, 8.);
            if !l.dry {
                l.ui.button(buttons[0], None, tr("Cancel"), Kind::Normal, action(Action::Cancel));
                l.ui.button(buttons[1], None, tr("Request close"), Kind::Normal, action(Action::Close(id, w.hwnd)));
            }
        }
    }
    let head = l.a.cut_top(35.);
    if !l.dry {
        let labels = [(tr("Name"), Sort::Name), ("PID", Sort::Pid), ("CPU", Sort::Cpu), ("RAM", Sort::Ram)];
        for (r, (title, sort)) in columns(head).into_iter().zip(labels) {
            let on = sort == data.sort;
            let arrow = if data.descending { "↓" } else { "↑" };
            let label = if on { format!("{title} {arrow}") } else { title.into() };
            let text = r.inset(7., 0.);
            let ink = if on { c.accent } else { c.dim };
            if sort == Sort::Name {
                l.ui.text(&label, text, 12., 600, ink);
            } else {
                l.ui.right(&label, text, 12., 600, ink);
            }
            let spot = l.ui.spot(r, title, 8., action(Action::Sort(sort)));
            spot.role = Role::Radio(on);
            if on {
                spot.detail = if data.descending { tr("Descending") } else { tr("Ascending") }.into();
            }
        }
    }
    if count == 0 {
        l.note(if data.ready { tr("No matching processes") } else { tr("Reading processes…") });
    }
    for p in page {
        let r = l.a.cut_top(36.);
        if l.dry {
            continue;
        }
        let active = Some(p.identity()) == data.selected;
        if active {
            l.ui.p.fill(r, 9., c.track);
        }
        let [name, pid, cpu, mem] = columns(r.inset(0., 1.));
        let load = if p.measured { share(p.process.cpu) } else { "—".into() };
        let size = if p.process.memory > 0 { bytes(p.process.memory) } else { "—".into() };
        l.ui.text(file(p), name.inset(7., 0.), 12.5, 500, c.text);
        l.ui.right(&p.pid.to_string(), pid.inset(7., 0.), 12., 400, c.dim);
        l.ui.right(&load, cpu.inset(7., 0.), 12., 500, c.text);
        l.ui.right(&size, mem.inset(7., 0.), 12., 500, c.text);
        let spot = l.ui.spot(r, file(p), 9., action(Action::Select(p.identity())));
        spot.role = Role::Radio(active);
        spot.detail = format!("PID {} · CPU {load} · RAM {size}", p.pid);
        spot.tip = Some(p.process.exe.clone());
    }
    l.a.cut_top(8.);
    l.note(tr("Only processes Windows allows Liquid to read are listed. Select a row for actions."));
    l.toggle(tr("CPU temperature"), tr("Read an existing LibreHardwareMonitor or OpenHardwareMonitor sensor while viewing CPU or processes."), st.cfg.bar.cpu_temperature, |cfg| {
        cfg.bar.cpu_temperature ^= true
    });
    if st.cfg.bar.cpu_temperature {
        if let Some(h) = data.fresh() {
            l.note(&format!("{}  ·  {}  ·  {:.1} °C", h.source, h.name, h.celsius));
        } else {
            l.note(tr("No current CPU reading. Liquid does not install a driver."));
        }
    }
}
