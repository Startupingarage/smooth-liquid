// Smooth Liquid. Modified by Startupingarage on 2026-12-28. See CHANGES.md.
//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, row, Item, Placed};
use smooth_core::{rect, Rect};

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0 - 4.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    // The pill and launchers have stable anchors even while a notification changes width.
    let zone = |i: Island| match i {
        Island::Pill => 0,
        Island::Apps => 1,
        Island::Status => 3,
        _ => 2,
    };
    // Place the status end first when mirrored. Reverse just its movable
    // neighbours so their on-screen order still follows the saved drag order.
    if st.cfg.bar.status_left { items.reverse(); }
    items.sort_by_key(|i| zone(i.kind));
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let left = items.iter().find(|i| i.kind == Island::Pill).map_or(0., |i| i.w + GAP);
        let limit = ctx.w - 2. * MARGIN;
        let balanced = limit - 2. * left.max(others - left);
        let least = 10.0 + bar::SLOT * if st.cfg.bar.files_button { 2.0 } else { 1.0 };
        let room = if balanced >= least + bar::SLOT * (n.min(4) as f32 + 1.) { balanced } else { limit - others };
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // Mirror the resting widget group. Opening a widget must not drag the
    // greeting along, and a growing home panel keeps its centre when it can.
    let widgets = items.iter().filter(|i| zone(i.kind) >= 2).map(|i| i.w + GAP).sum::<f32>();
    let mirror = MARGIN + (widgets - GAP).max(0.0);
    let mut placed = row(&items, ctx.w, GAP);
    if let Some((owner, (width, _))) = grown {
        if let Some(p) = placed.iter_mut().find(|p| p.kind == owner) {
            p.w = width.min(ctx.w - 2. * MARGIN);
        }
        // Only while a large panel is expanded, omit outer widgets that would collide.
        while placed.iter().map(|p| p.w + GAP).sum::<f32>() > ctx.w - 2. * MARGIN + GAP {
            let Some(k) = placed
                .iter()
                .position(|p| !p.kind.fixed() && p.kind != owner)
                .or_else(|| placed.iter().position(|p| p.kind == Island::Apps && p.kind != owner))
                .or_else(|| placed.iter().position(|p| p.kind != owner))
            else {
                break;
            };
            placed.remove(k);
        }
    }
    let mut right = ctx.w - MARGIN;
    for p in placed.iter_mut().rev().filter(|p| zone(p.kind) >= 2) {
        p.x = right - p.w;
        right = p.x - GAP;
    }
    // Centre the launchers first. Narrow screens give up the spare gap before any icons.
    let left = MARGIN + placed.iter().find(|p| p.kind == Island::Pill).map_or(0.0, |p| p.w + GAP);
    let apps_x = placed.iter_mut().find(|p| p.kind == Island::Apps).map(|p| {
        p.x = ((ctx.w - p.w) * 0.5).round().clamp(left, (right - p.w).max(left));
        p.x
    });
    if let Some(p) = placed.iter_mut().find(|p| p.kind == Island::Pill) {
        let closed = items.iter().find(|i| i.kind == Island::Pill).map_or(p.w, |i| i.w);
        let centre = (mirror - closed * 0.5).max(MARGIN + closed * 0.5);
        let limit = apps_x.map_or(right, |x| x - GAP) - p.w;
        p.x = (centre - p.w * 0.5).round().clamp(MARGIN, limit.max(MARGIN));
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    if st.cfg.bar.status_left {
        for p in &mut placed { p.x = ctx.w - p.x - p.w; }
        placed.reverse();
    }
    placed.into_iter().map(place).collect()
}

pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    popover_at(st, ctx, from.cx(), size)
}

/// Centre Start horizontally on the invoking monitor. Its near edge stays
/// attached to the bar when switching between pins, the catalogue and search.
pub fn start(st: &State, ctx: Ctx, size: (f32, f32)) -> Rect {
    popover_at(st, ctx, ctx.w * 0.5, size)
}

/// Keep the whole row clear, even when a notification makes the pill taller.
fn popover_at(st: &State, ctx: Ctx, centre_x: f32, size: (f32, f32)) -> Rect {
    let gap = if st.cfg.bar.magnify { 16.0 } else { 10.0 };
    let inset = MARGIN + bar::pill_height(st) + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (centre_x - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn left_status_keeps_widget_order_and_the_launcher_anchor() {
        let sh = shared();
        for width in [1024., 1280., 1920., 3840.] {
            let (mut ctx, mut st) = screen(width, 1080.);
            st.cfg.bar.order = vec![Island::Pill, Island::Cpu, Island::Memory, Island::Status, Island::Apps];
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                for grown in [None, Some((Island::Pill, (460., 530.))), Some((Island::Status, (400., 600.)))] {
                    st.cfg.bar.status_left = true;
                    let v = islands(&st, &sh, &mut ctx, grown);
                    assert!(v.windows(2).all(|p| p[0].1.right() <= p[1].1.x));
                    assert_eq!(v[0].0, Island::Status);
                    assert!((v[0].1.x - MARGIN).abs() < 0.1);
                    assert!(v.last().unwrap().1.right() <= width - MARGIN + 0.5);
                    if width >= 1920. {
                        assert_eq!(v.iter().map(|p| p.0).collect::<Vec<_>>(), [Island::Status, Island::Cpu, Island::Memory, Island::Apps, Island::Pill]);
                        assert!((v[3].1.cx() - width * 0.5).abs() <= 0.51);
                    }
                }
            }
        }
    }
    #[test]
    fn anchored_dock() {
        let sh = shared();
        for width in [1920., 2560., 3840.] {
            let (mut ctx, mut st) = screen(width, 1080.);
            st.cfg.bar.order = vec![Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Ai, Island::Tray, Island::Status];
            for grown in [None, Some((Island::Pill, (460., 530.))), Some((Island::Status, (400., 600.)))] {
                let v = islands(&st, &sh, &mut ctx, grown);
                let at = |kind| v.iter().find(|p| p.0 == kind).unwrap().1;
                assert!(at(Island::Pill).right() + GAP <= at(Island::Apps).x);
                if grown.is_none() {
                    let a = at(Island::Apps);
                    let left = a.x - at(Island::Pill).right();
                    let right = at(Island::Memory).x - a.right();
                    assert!((left - right).abs() <= 1.5, "uneven spacing {left} vs {right}");
                }
                assert!((at(Island::Apps).cx() - width * 0.5).abs() <= 0.51);
                assert_eq!(at(Island::Status).right(), width - MARGIN);
                assert!(at(Island::Memory).x > width * 0.5 && at(Island::Cpu).x > width * 0.5);
                assert!(v.windows(2).all(|p| p[0].1.right() <= p[1].1.x));
            }
        }
    }
    #[test]
    fn centred_on_laptop_widths() {
        let sh = shared();
        for width in [1204., 1280., 1366., 1440.] {
            let (mut ctx, mut st) = screen(width, 768.);
            st.tasks = (0..5).map(|id| smooth_core::tasks::Task { id: id.to_string(), pinned: true, windows: vec![] }).collect();
            let placed = islands(&st, &sh, &mut ctx, None);
            let at = |kind| placed.iter().find(|p| p.0 == kind).unwrap().1;
            assert_eq!(ctx.apps, 5);
            assert!((at(Island::Apps).cx() - width * 0.5).abs() <= 0.51);
            assert_eq!(at(Island::Status).right(), width - MARGIN);
            assert!(placed.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x));
        }
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn start_is_centred_horizontally_and_tracks_the_bar_on_either_edge() {
        for (w, h) in [(2560., 1440.), (2000., 1125.), (1365., 767.), (800., 480.), (540., 960.), (512., 360.)] {
            let (ctx, mut st) = screen(w, h);
            for edge in [Edge::Top, Edge::Bottom] {
                st.cfg.bar.edge = edge;
                for magnify in [false, true] {
                    st.cfg.bar.magnify = magnify;
                    let inset = MARGIN + bar::PILL_H + if magnify { 16.0 } else { 10.0 };
                    for size in [(640., 740.), (800., 478.), (512., 294.)] {
                        let r = start(&st, ctx, size);
                        assert!((r.cx() - w / 2.).abs() <= 0.51);
                        assert_eq!(if edge == Edge::Top { r.y } else { h - r.bottom() }, inset);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN);
                        assert!(r.y >= MARGIN && r.bottom() <= h - MARGIN);
                        assert_eq!(r.h, size.1.min(h - inset - MARGIN));
                    }
                }
            }
        }
    }

    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let near = |r: Rect| if edge == Edge::Top { r.y } else { r.bottom() };
            let reference = popover(&st, ctx, rect(36., 8., 46., 46.), (384., 500.));
            for size in [(664.0, 516.0), (800.0, 478.0)] {
                let r = start(&st, ctx, size);
                assert_eq!((r.w, r.h), size);
                assert_eq!((r.cx(), near(r)), (ctx.w / 2., near(reference)));
            }
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (last.right() - (w - MARGIN)).abs() <= 1.0, "{first:?} {last:?} on {w}");
            assert_eq!(first.right() + GAP, v.iter().find(|i| i.0 == Island::Apps).unwrap().1.x);
            assert!(v.windows(2).all(|pair| pair[0].1.right() <= pair[1].1.x));
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
