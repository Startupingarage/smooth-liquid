// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! What each piece of glass shows. Views only read the state; clicking returns an `Act`.
mod activity;
pub mod bar;
pub mod clips;
pub mod files;
pub mod home;
pub mod menu;
pub mod news;
pub mod quick;
pub mod settings;
pub mod start;
pub mod switcher;
pub mod update;
pub mod welcome;
pub mod widgets;

use crate::state::*;
use crate::ui::{Ctx, Ui};
use smooth_compose::painter::Shared;

/// Parts of the state. A view is painted again only when one of its parts changed.
pub mod topic {
    pub const CLOCK: u32 = 1;
    pub const MEDIA: u32 = 1 << 1;
    pub const SOUND: u32 = 1 << 2;
    pub const NET: u32 = 1 << 3;
    pub const POWER: u32 = 1 << 4;
    pub const STATS: u32 = 1 << 5;
    pub const APPS: u32 = 1 << 6;
    pub const ICONS: u32 = 1 << 7;
    pub const NOTES: u32 = 1 << 8;
    pub const TRAY: u32 = 1 << 9;
    pub const WEATHER: u32 = 1 << 10;
    pub const AGENDA: u32 = 1 << 11;
    pub const LISTS: u32 = 1 << 12;
    pub const TIMER: u32 = 1 << 13;
    pub const SEARCH: u32 = 1 << 14;
    pub const LIMITS: u32 = 1 << 15;
    pub const GITHUB: u32 = 1 << 16;
    pub const SCREEN: u32 = 1 << 17;
    pub const WALL: u32 = 1 << 18;
    pub const EDIT: u32 = 1 << 19;
    pub const PRIVACY: u32 = 1 << 20;
    pub const PILL: u32 = 1 << 21;
    pub const VIEW: u32 = 1 << 22;
    pub const UPDATE: u32 = 1 << 23;
    pub const PLAYERS: u32 = 1 << 24;
    pub const INPUT_LANGUAGE: u32 = 1 << 25;
    pub const ZONES: u32 = 1 << 26;
    pub const ACTIVITY: u32 = 1 << 27;
    pub const ALL: u32 = u32::MAX;
}

/// What a surface is called, for those who cannot see it.
pub fn title(st: &State, w: &What) -> String {
    use smooth_core::i18n::tr;
    match w {
        What::Home => tr("Home").into(),
        What::Calendar => tr("Calendar").into(),
        What::Files => tr("Files").into(),
        What::Start => tr("Start").into(),
        What::Code => tr("Login code").into(),
        What::Clips => tr("Clipboard").into(),
        What::Shot => tr("Screenshot").into(),
        What::Update => tr("New version").into(),
        What::Quick(_) => tr("Quick settings").into(),
        What::Weather => tr("Weather").into(),
        What::Windows(id) => st.app_name(id),
        What::Carried(w) => st.wins.iter().find(|x| x.hwnd == *w).map_or(String::new(), |x| x.title.clone()),
        What::Settings(_) => tr("Settings").into(),
        What::Welcome(_) => smooth_core::APP.into(),
        What::Switcher => tr("Switch windows").into(),
        What::Menu(Menu::Uninstall(id)) => menu::question(st, id),
        What::Menu(_) => tr("Menu").into(),
        What::Zones => tr("Window zones").into(),
        What::Tip(t) => t.clone(),
        What::Island(i) | What::Widget(i) => settings::island_name(*i).into(),
    }
}

pub fn topics(w: &What) -> u32 {
    use smooth_core::config::Island as I;
    use topic::*;
    match w {
        What::Island(I::Pill) => PILL | MEDIA | TIMER | NOTES | ICONS | AGENDA | CLOCK | SOUND | LISTS,
        What::Island(I::Status) => CLOCK | NET | SOUND | POWER | WEATHER | PRIVACY | INPUT_LANGUAGE,
        What::Island(I::Tray) => TRAY | ICONS,
        What::Island(I::Apps) | What::Widget(I::Apps) => APPS | ICONS,
        What::Island(I::Memory | I::Cpu | I::Disk | I::Network) => STATS,
        What::Widget(I::Disk) => STATS | ICONS | ACTIVITY,
        What::Widget(I::Memory | I::Cpu | I::Network) => STATS | ICONS,
        What::Island(I::Ai) | What::Widget(I::Ai) => LIMITS | CLOCK,
        What::Island(I::Github) | What::Widget(I::Github) => GITHUB,
        What::Island(I::ScreenTime) | What::Widget(I::ScreenTime) => SCREEN | ICONS | VIEW,
        What::Island(I::Wallpaper) | What::Widget(I::Wallpaper) => WALL | ICONS,
        What::Widget(_) => VIEW,
        What::Home => MEDIA | TIMER | NOTES | ICONS | ACTIVITY | CLOCK | LISTS | EDIT | VIEW | UPDATE,
        What::Calendar => CLOCK | AGENDA | VIEW | EDIT,
        What::Files => EDIT | VIEW,
        What::Start => SEARCH | ICONS | APPS | EDIT | VIEW,
        What::Code => PILL | VIEW,
        What::Clips => LISTS | ICONS | EDIT | VIEW | CLOCK,
        What::Shot => PILL | LISTS | ICONS | VIEW,
        What::Update => UPDATE | VIEW,
        What::Switcher => VIEW | ICONS | EDIT,
        What::Quick(_) => SOUND | NET | POWER | TRAY | ICONS | VIEW | EDIT | TIMER,
        What::Weather => WEATHER,
        What::Windows(_) => APPS | ICONS | PLAYERS | MEDIA,
        What::Carried(_) => APPS | ICONS,
        What::Menu(_) => VIEW,
        What::Zones => ZONES,
        What::Tip(_) => 0,
        What::Settings(Page::Processes) => VIEW | EDIT | STATS | APPS,
        What::Settings(_) | What::Welcome(_) => VIEW | EDIT | ICONS | UPDATE,
    }
}

/// Changes to module values keep the panel and list in place.
pub struct Key {
    shell: String,
    content: String,
}

/// How much of a surface a change replaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same list: paint in place.
    InPlace,
    /// The same panel, another list in it: the chrome stays, only the list cross-fades.
    Content,
    /// Another panel: the whole page cross-fades.
    Page,
}

pub fn change(old: &Key, new: &Key) -> Change {
    if old.shell != new.shell {
        Change::Page
    } else if old.content != new.content {
        Change::Content
    } else {
        Change::InPlace
    }
}

pub fn key(st: &State, w: &What) -> Key {
    use smooth_core::config::Island as I;
    let (shell, content) = match w {
        What::Island(I::Pill) => (
            match st.pill() {
                Pill::Media => format!("m{}", st.track.as_ref().map_or("", |t| t.title.as_str())),
                Pill::Shot => format!("s{}", st.shot.map_or(0, |s| s.id)),
                Pill::Toast => st.toast.as_ref().map_or(String::new(), |t| format!("t{}{}", t.note.id, t.note.title)),
                p => format!("{p:?}"),
            },
            String::new(),
        ),
        What::Island(i) => (format!("{i:?}"), String::new()),
        What::Home => ("home".into(), format!("{:?}", st.tab)),
        What::Calendar => ("calendar".into(), String::new()),
        What::Files => (format!("files-{}", st.cfg.modules.wide), st.files.serial.to_string()),
        What::Clips => ("clips".into(), format!("{:?}", st.sort)),
        // The results are chrome, not a list, and the panel changes size: a page change.
        What::Start => (format!("start{}", st.draft(Field::Search).trim().is_empty()), start::expanded(st).to_string()),
        What::Update => (format!("update{:?}", std::mem::discriminant(&st.update.stage)), String::new()),
        What::Settings(Page::Wall) => ("settings".into(), format!("wall-{}", st.studio.serial)),
        What::Settings(p) => ("settings".into(), format!("{p:?}")),
        w => (format!("{w:?}"), String::new()),
    };
    Key { shell, content }
}

/// Size in units of the interface, before scaling.
pub fn size(st: &State, sh: &Shared, ctx: Ctx, w: &What) -> (f32, f32) {
    match w {
        What::Island(i) => bar::size(st, sh, ctx, *i),
        What::Home => home::size(st, ctx),
        What::Calendar => home::calendar_size(st, ctx),
        What::Files => files::size(st, ctx),
        What::Start => start::size(st, ctx),
        What::Code => bar::CODE_SIZE,
        What::Clips => clips::size(ctx),
        What::Shot => clips::shot_size(st),
        What::Update => update::size(st, sh, ctx),
        What::Switcher => switcher::size(st, ctx),
        What::Quick(q) => quick::size(st, ctx, *q),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::size(st, ctx, w),
        What::Carried(_) => widgets::PREVIEW,
        What::Menu(m) => menu::size(st, sh, ctx, m),
        What::Zones => st.zones.map_or((1.0, 1.0), |p| (p.bounds.w, p.bounds.h)),
        What::Tip(t) => (sh.measure(t, 12.5, 400, None).0.min(420.0).ceil() + 22.0 + if swatch(t).is_some() { 22.0 } else { 0.0 }, 30.0),
        What::Settings(_) => (settings::W.min(ctx.w - 24.0), settings::H.min(ctx.h - 90.0)),
        What::Welcome(_) => welcome::SIZE,
    }
}

/// Whether one simply takes the place of the other, as colours under a moving pointer do.
pub fn flows(a: &What, b: &What) -> bool {
    matches!((a, b), (What::Tip(a), What::Tip(b)) if swatch(a).is_some() && swatch(b).is_some())
}
/// A tip that names a colour shows it too.
fn swatch(t: &str) -> Option<smooth_core::color::Color> {
    t.starts_with('#').then(|| smooth_core::color::Color::parse(t)).flatten()
}

/// Corner radius of the glass.
pub fn radius(w: &What, h: f32) -> f32 {
    match w {
        What::Island(_) => (h / 2.0).min(24.0),
        What::Menu(_) | What::Zones => 18.0,
        What::Carried(_) => 15.0,
        What::Tip(_) => 11.0,
        What::Widget(_) | What::Weather | What::Calendar | What::Windows(_) => 24.0,
        _ => 28.0,
    }
}

pub fn draw(ui: &mut Ui, w: &What) {
    match w {
        What::Island(i) => bar::draw(ui, *i),
        What::Home => home::draw(ui),
        What::Calendar => home::draw_calendar(ui),
        What::Files => files::draw(ui),
        What::Start => start::draw(ui),
        What::Code => bar::code(ui),
        What::Clips => clips::draw(ui),
        What::Shot => clips::shot(ui),
        What::Update => update::draw(ui),
        What::Switcher => switcher::draw(ui),
        What::Quick(q) => quick::draw(ui, *q),
        What::Widget(_) | What::Weather | What::Windows(_) | What::Carried(_) => widgets::draw(ui, w),
        What::Menu(m) => menu::draw(ui, m),
        What::Zones => {
            if let Some(p) = ui.st.zones {
                p.draw(ui);
            }
        }
        What::Tip(t) => {
            let mut a = ui.p.area();
            if let Some(c) = swatch(t) {
                a.cut_left(9.0);
                ui.p.fill(a.cut_left(16.0).center(16.0, 16.0), 5.0, c);
            }
            ui.center(t, a.inset(6.0, 0.0), 12.5, 400, ui.c.text)
        }
        What::Settings(p) => settings::draw(ui, *p),
        What::Welcome(n) => welcome::draw(ui, *n),
    }
}

/// The scrolled part, if `draw` declared one. The area is as wide as the window onto it.
pub fn body(ui: &mut Ui, w: &What) {
    match w {
        What::Home => home::body(ui),
        What::Calendar => home::calendar_body(ui),
        What::Files => files::body(ui),
        What::Start => start::body(ui),
        What::Clips => clips::body(ui),
        What::Quick(q) => quick::body(ui, *q),
        What::Settings(p) => settings::body(ui, *p),
        What::Update => update::body(ui),
        What::Widget(_) | What::Weather | What::Windows(_) => widgets::body(ui, w),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Role, Spot};
    use smooth_compose::Gfx;
    use smooth_core::config::{Edge, Island};
    use smooth_core::i18n::tr;

    // Keep all offscreen draws on one WinRT dispatcher, as in the running shell.
    #[test]
    fn quick_and_calendar_hit_targets() {
        use windows::Win32::System::WinRT::*;
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED).unwrap() };
        {
            let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
            let _queue = unsafe { CreateDispatcherQueueController(options).unwrap() };
            let gfx = Gfx::new().unwrap();
            let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
            let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
            let mut st = State::new(Default::default(), look);
            start_catalogue_replaces_pins_in_place(&gfx, State::new(Default::default(), look), ctx);
            update_settings_opt_in_and_out(&gfx, &mut st, ctx);
            background_expands_in_place_and_keeps_pin_separate(&gfx, &mut st, ctx);
            // The caption belongs to the standalone Settings surface only.
            {
                use crate::win::caption::Command::*;
                let mut local = State::new(Default::default(), look);
                for (w, h) in [(564., 485.), (902., 712.), (1600., 900.)] {
                    for zoom in [true, false] {
                        local.settings_maximized = zoom;
                        let native = Ctx { w, h, monitor: crate::overlay::PREFERENCES, ..ctx };
                        let page = What::Settings(Page::Updates);
                        let items = spots(&gfx, &local, native, &page);
                        let commands: Vec<_> = items.iter().filter_map(|s| match s.act {
                            Act::Caption(cmd) => {
                                assert!(s.r.y >= 12. && s.r.bottom() <= 58. && s.tip.as_ref() == Some(&s.label));
                                Some(cmd)
                            }
                            _ => None,
                        }).collect();
                        assert_eq!(commands, [Minimize, if zoom { Restore } else { Maximize }, Close]);
                        assert!(!items.iter().any(|s| matches!(s.act, Act::Close)));
                    }
                }
            }
            input_language_keeps_the_clock_still(&gfx, &mut st, ctx);
            zone_controls(&gfx, State::new(Default::default(), look), ctx);
            calendar_follows_the_clock_without_covering_the_bar(&gfx, &mut st, ctx);
            calendar_week_month_and_plans_fit_independently_of_home(&gfx, &mut st, ctx);
            small_quick_controls_fit(&gfx, &mut st, ctx);
            {
                use crate::mem_review::{Action, Choice, Review};
                for island in [Island::Cpu, Island::Memory] {
                    let controls = spots(&gfx, &st, ctx, &What::Widget(island));
                    let mut buttons = controls.iter().filter(|s| matches!(&s.act, Act::Url(path) if path == "taskmgr.exe"));
                    let button = buttons.next().expect("task manager shortcut");
                    assert!(buttons.next().is_none());
                    assert_eq!(button.label, tr("Task Manager"));
                    assert_eq!(button.tip.as_deref(), Some(tr("Task Manager")));
                    assert!(button.r.x > 260. && button.r.y < 32. && button.r.w >= 28. && button.r.h >= 28.);
                    assert!(controls.iter().all(|other| other.r.y >= button.r.bottom() || other.r.right() <= button.r.x || std::ptr::eq(other, button)));
                }
                let what = What::Widget(Island::Memory);
                let choices: Vec<_> = (0..4)
                    .map(|i| Choice {
                        window: smooth_platform::wins::Win {
                            hwnd: i + 10,
                            pid: i as u32 + 10,
                            title: format!("Sample {i}"),
                            aumid: String::new(),
                            exe: format!(r"D:\Test{i}.exe"),
                            minimized: true,
                            monitor: 1,
                        },
                        memory: 64 << 20,
                    })
                    .collect();
                let summary = spots(&gfx, &st, ctx, &what);
                assert!(summary.iter().any(|s| matches!(s.act, Act::Review(Action::Review))));
                let selected = choices[3].clone();
                st.review = Review::Choose(choices);
                let list = spots(&gfx, &st, ctx, &what);
                assert!(!list.iter().any(|s| matches!(s.act, Act::Review(Action::Request(_)) | Act::EndTask(_) | Act::EndProcess(_))));
                assert_eq!(list.iter().filter(|s| matches!(s.act, Act::Review(Action::Inspect(_)))).count(), 4);
                st.review = Review::Confirm(selected);
                let confirmation = spots(&gfx, &st, ctx, &what);
                let close = confirmation.iter().find(|s| matches!(s.act, Act::Review(Action::Request(_)))).unwrap();
                // A double click on a row must not land on the confirmation.
                assert!(list.iter().all(|s| s.r.bottom() < close.r.y));
                st.review = Review::Summary;
            }
            for (w, h) in [(640., 360.), (432., 480.), (790., 510.), (1920., 1080.)] {
                let ctx = Ctx { w, h, ..ctx };
                let mut local = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None });
                local.files.path = r"C:\Test".into();
                for i in 0..96 {
                    local.files.listing.rows.push(crate::files::Row { path: local.files.path.join(format!("item {i}")), directory: i % 2 == 0, bytes: Some(1024) });
                }
                let popup = What::Menu(Menu::File(local.files.listing.rows[0].path.to_string_lossy().into_owned()));
                assert!(spots(&gfx, &local, ctx, &popup).iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Visit(_)))));
                {
                    use smooth_core::config::GlassPreset;
                    use crate::palette::{Action, Picker, Target};
                    let look = What::Settings(Page::Look);
                    let top = spots(&gfx, &local, ctx, &look);
                    assert!(top.iter().any(|s| matches!(s.act, Act::Color(Action::Open(Target::Accent)))));
                    let chips = top.iter().filter(|s| matches!(s.act, Act::Color(Action::Preset(_)))).count();
                    assert_eq!(chips,20);
                    local.color_picker=Some(Picker::new(Target::Accent,local.pal.accent));
                    let mut controls=spots_at(&gfx,&local,ctx,&look,Some(130.));
                    controls.extend(spots_at(&gfx,&local,ctx,&look,Some(300.)));
                    controls.extend(spots_at(&gfx,&local,ctx,&look,Some(425.)));
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Color(Action::Wheel))));
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Color(Action::Apply))));
                    local.color_picker=None;
                    // The accent and its two rows now precede the material controls.
                    let presets = spots_at(&gfx, &local, ctx, &look, Some(if w<500. {194.} else {128.}));
                    let cards: Vec<_> = presets.iter().filter(|s| s.detail == tr("Glass presets")).collect();
                    assert_eq!(cards.len(), 4);
                    assert_eq!(cards.iter().filter(|s| matches!(s.role, Role::Radio(true))).count(), 1);
                    let mut cfg = local.cfg.clone();
                    for (card, choice) in cards.iter().zip([GlassPreset::Economy, GlassPreset::Frosted, GlassPreset::Liquid, GlassPreset::Custom]) {
                        assert!(card.r.w > 75. && card.r.h >= 45.);
                        let Act::Set(set) = &card.act else { panic!("no glass preset") };
                        set(&mut cfg);
                        cfg.repair();
                        assert_eq!(cfg.look.glass_preset, choice);
                    }
                }
                {
                    use crate::studio::{Action, Photo};
                    use smooth_platform::wallpaper::{movie, studio::Target};
                    let page = What::Settings(Page::Wall);
                    let all = |state: &State| {
                        [0., 137., 284., 453., 587., f32::MAX].into_iter().flat_map(|offset| spots_at(&gfx, state, ctx, &page, Some(offset))).collect::<Vec<_>>()
                    };
                    assert!(all(&local).iter().any(|s| matches!(s.act, Act::Studio(Action::Go))));
                    local.studio.monitors = vec![smooth_platform::util::Monitor { id: 1, name: "test".into(), x:0, y:0, w:1920, h:1080, scale:1., primary:true }];
                    local.studio.photo = Some(Photo {path:"image.png".into(), image: smooth_compose::Bitmap::new(192, 108, vec![120; 192*108*4]), size:(192,108)});
                    let edit = all(&local);
                    assert!(edit.iter().any(|s| matches!(s.act, Act::Studio(Action::Apply(Target::Desktop)))));
                    assert!(edit.iter().any(|s| matches!(s.act, Act::Studio(Action::Apply(Target::Lock)))));
                    local.studio.photo=None;
                    local.studio.video=Some("test.mp4".into());
                    local.live.status=Some(movie::State::Failed);
                    let motion = all(&local);
                    assert!(motion.iter().any(|s| matches!(s.act, Act::Studio(Action::Play))));
                    assert!(motion.iter().any(|s| matches!(s.act, Act::Studio(Action::Retry))));
                    assert!(motion.iter().any(|s| matches!(s.act, Act::Studio(Action::Stop))));
                    local.studio.reset();
                    local.live.status=None;
                }
                {
                    use crate::processes::{Action, Sort, PAGE};
                    use smooth_platform::stats::{Instance, Process};
                    for (widget, sort) in [(Island::Cpu, Sort::Cpu), (Island::Memory, Sort::Ram)] {
                        let top = spots(&gfx, &local, ctx, &What::Widget(widget));
                        assert!(top.iter().any(|s| matches!(s.act,Act::Processes(Action::Open(k)) if k == sort)));
                        assert!(top.iter().any(|s| matches!(&s.act,Act::Url(e) if e == "taskmgr.exe")));
                    }
                    let page = What::Settings(Page::Processes);
                    local.processes.receive((10..34).map(|pid|Instance {pid, created:pid as u64, process:Process { exe:format!(r"X:\Tools\Test{pid}.exe"),cpu:0.123,memory:4096 * 4096 }, measured:true }).collect());
                    let collect = |state: &State| [0.,145.,345.,460.,f32::MAX].into_iter().flat_map(|x|spots_at(&gfx,state,ctx,&page,Some(x))).collect::<Vec<_>>();
                    let all = collect(&local);
                    assert!(all.iter().any(|s|matches!(s.act,Act::Processes(Action::Page(PAGE)))));
                    assert!(all.iter().any(|s|matches!(s.act,Act::Processes(Action::Select(_)))));
                    local.processes.selected = Some((10,10));
                    let picked=collect(&local);
                    assert!(picked.iter().any(|s|matches!(s.act,Act::Processes(Action::Reveal((10,10))))));
                    assert!(!picked.iter().any(|s|matches!(s.act,Act::EndProcess(_) | Act::Processes(Action::Close(..)))));
                }
                {
                    use crate::diagnostics::{Action, Export, Period};
                    let page = What::Settings(Page::Diagnostics);
                    let mut controls = spots(&gfx, &local, ctx, &page);
                    controls.extend(spots_at(&gfx, &local, ctx, &page, Some(999.)));
                    for action in [Action::Period(Period::Week), Action::Period(Period::All), Action::RustyFiles, Action::Save] {
                        assert!(controls.iter().any(|s| matches!(s.act, Act::Diagnostics(a) if a == action)), "unreachable at {w}x{h}");
                    }
                    local.diagnostics.export = Export::Busy;
                    let saving = spots_at(&gfx, &local, ctx, &page, Some(999.));
                    assert!(!saving.iter().any(|s| matches!(s.act, Act::Diagnostics(_))));
                    local.diagnostics.export = Export::Saved("example.zip".into(), 1025);
                    let saved = spots_at(&gfx, &local, ctx, &page, Some(999.));
                    assert!(saved.iter().any(|s| matches!(s.act, Act::Diagnostics(Action::Reveal))));
                }
                let page = What::Settings(Page::Modules);
                let controls = spots(&gfx, &local, ctx, &page);
                assert!(controls.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Launch))));
                assert_eq!(controls.iter().filter(|s| matches!(s.act, Act::Open(What::Settings(_))) && matches!(s.role, Role::Radio(_))).count(), Page::ALL.len());
                if w == 1920. {
                    let expand = controls.iter().find(|s| s.label == tr("File manager settings")).unwrap();
                    let Act::Set(disclose) = &expand.act else { panic!("no disclosure") };
                    disclose(&mut local.cfg);
                    let collapsed = spots(&gfx, &local, ctx, &page);
                    assert!(collapsed.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Launch))));
                    assert!(!collapsed.iter().any(|s| s.label == tr("Open with Win+E")));
                    disclose(&mut local.cfg);
                    // Visit the quick-panel section and verify the actual scrolled hit targets too.
                    let middle = spots_at(&gfx, &local, ctx, &page, Some(325.));
                    let lower = spots_at(&gfx, &local, ctx, &page, Some(660.));
                    let end = spots_at(&gfx, &local, ctx, &page, Some(f32::MAX));
                    let extras = spots_at(&gfx, &local, ctx, &page, Some(990.));
                    let controls: Vec<_> = controls.iter().chain(&middle).chain(&lower).chain(&extras).chain(&end).collect();
                    for label in [tr("Disk activity"), "Steam", tr("Downloads"), tr("Background tasks")] {
                        let spot = collapsed.iter().find(|s| s.label == label).unwrap_or_else(|| panic!("missing {label}"));
                        let Act::Set(set) = &spot.act else { panic!("no module switch for {label}") };
                        let mut cfg = local.cfg.clone();
                        set(&mut cfg);
                        assert_eq!(cfg.modules.activity.count(), if label == "Steam" { 0 } else { 2 });
                        assert_eq!(cfg.modules.folders, local.cfg.modules.folders);
                    }
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Open(What::Files))));
                    for label in
                        ["Space preview", "Browse archives as folders", "Search subfolders", "Folder sizes", "Window from preview", "Compact view", "Open with Win+E", "Default for local folders"]
                    {
                        let spot = controls.iter().find(|s| s.label == tr(label)).unwrap_or_else(|| panic!("missing {label}"));
                        let Act::Set(set) = &spot.act else { panic!("no setter for {label}") };
                        set(&mut local.cfg);
                    }
                    let m = &local.cfg.modules;
                    assert!(!m.directlook && !m.browse_archives);
                    assert!(!m.wide && !m.fd && !m.dust && !m.preview_in_rustyfiles && m.win_e && m.folders);
                    let disabled = spots(&gfx, &local, ctx, &What::Files);
                    assert!(!disabled.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Usage))));
                    assert!(disabled.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Window)) && s.label == tr("File Explorer")));
                    for (label, effect) in [("Live glass", smooth_core::config::FileGlass::Live), ("Matte", smooth_core::config::FileGlass::Matte), ("Adaptive", smooth_core::config::FileGlass::Auto)]
                    {
                        let spot = controls.iter().find(|s| s.label == tr(label) && s.detail == tr("Window glass"));
                        // Windows 10 uses the matte fallback and must not offer live capture.
                        assert_eq!(spot.is_some(), smooth_platform::util::win11(), "unexpected availability of {label}");
                        let Some(spot) = spot else { continue };
                        let Act::Set(set) = &spot.act else { panic!("no glass picker") };
                        set(&mut local.cfg);
                        assert_eq!(local.cfg.modules.file_glass, effect);
                    }
                    assert!(!controls.iter().any(|s| s.label == "rexplorer"));
                    local.cfg.modules = Default::default();
                }
                for usage in [false, true] {
                    local.files.usage = usage;
                    local.files.listing.total = usage.then_some(1024 * 96);
                    let controls = spots(&gfx, &local, ctx, &What::Files);
                    assert!(controls.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Window))));
                    assert_eq!(controls.iter().any(|s| matches!(s.act, Act::Field(Field::Filename))), !usage);
                    for (i, a) in controls.iter().enumerate() {
                        for b in &controls[..i] {
                            let (r, s) = (a.r, b.r);
                            assert!(r.right() <= s.x || s.right() <= r.x || r.bottom() <= s.y || s.bottom() <= r.y, "{} overlaps {}", a.label, b.label);
                        }
                    }
                }
                local.files.usage = false;
                local.files.listing.total = None;
                local.files.selected = Some(local.files.listing.rows[1].path.clone());
                let selected = spots(&gfx, &local, ctx, &What::Files);
                assert!(selected.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Select(_)))));
                assert!(selected.iter().any(|s| matches!(s.act, Act::Url(_))));
                for on in [true, false] {
                    local.cfg.bar.files_button = on;
                    let buttons = spots(&gfx, &local, ctx, &What::Island(Island::Apps));
                    assert_eq!(buttons.iter().any(|s| matches!(s.act, Act::Files(crate::files::Action::Launch))), on);
                }
            }
            gfx.compositor.Close().unwrap();
        }
        unsafe { RoUninitialize() };
    }

    fn spots(gfx: &Gfx, st: &State, ctx: Ctx, what: &What) -> Vec<Spot> {
        spots_at(gfx, st, ctx, what, None)
    }

    fn spots_at(gfx: &Gfx, st: &State, ctx: Ctx, what: &What, position: Option<f32>) -> Vec<Spot> {
        let (mut w, mut h) = size(st, &gfx.shared, ctx, what);
        if matches!(what, What::Start) {
            let frame = crate::layout::start(st, ctx, (w, h));
            (w, h) = (frame.w, frame.h);
        }
        let mut spots = vec![];
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            let mut ui = Ui::new(p, st, ctx);
            draw(&mut ui, what);
            spots = ui.out.spots;
            if let Some((view, total)) = ui.out.body {
                assert!(view.h > 0.0 && view.y >= 0.0 && view.bottom() <= h && total > 0.0);
                for s in &spots {
                    assert!(s.r.bottom() <= view.y || s.r.y >= view.bottom() || s.r.right() <= view.x || s.r.x >= view.right(), "{} overlaps scroll area", s.label);
                }
                let scroll = position.or(ui.out.body_start).unwrap_or(0.0).clamp(0.0, (total - view.h).max(0.0));
                let mut first_tray_icon = true;
                ui.p.inner(smooth_core::rect(view.x, view.y - scroll, view.w, total), |p| {
                    let mut inner = Ui::new(p, st, ctx);
                    body(&mut inner, what);
                    assert!(inner.out.body.is_none(), "scroll regions must not nest");
                    for mut s in inner.out.spots {
                        let r = s.r;
                        assert!(r.x >= 0.0 && r.y >= 0.0 && r.w > 0.0 && r.h > 0.0 && r.bottom() <= total && r.right() <= view.w, "{} outside {} x {} at {:?}", s.label, view.w, total, r);
                        if matches!(s.act, Act::TrayOpen) || first_tray_icon && matches!(s.act, Act::Tray(_)) {
                            assert!(r.y >= scroll && r.bottom() <= scroll + view.h, "tray should be visible on expand");
                            first_tray_icon &= !matches!(s.act, Act::Tray(_));
                        }
                        // Compare visible hit targets in panel coordinates, including partially clipped rows.
                        let top = (r.y - scroll).max(0.0);
                        let bottom = (r.bottom() - scroll).min(view.h);
                        if bottom > top {
                            s.r = smooth_core::rect(view.x + r.x, view.y + top, r.w, bottom - top);
                            spots.push(s);
                        }
                    }
                });
            }
        })
        .unwrap();
        for s in &spots {
            let r = s.r;
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.w > 0.0 && r.h > 0.0 && r.right() <= w && r.bottom() <= h, "{} {r:?} in {w}x{h}", s.label);
        }
        spots
    }

    fn start_catalogue_replaces_pins_in_place(gfx: &Gfx, mut st: State, ctx: Ctx) {
        st.apps = (0..107).map(|i| smooth_platform::apps::App { id: format!("app-{i}"), name: format!("Example application {i}"), ..Default::default() }).collect();
        st.cfg.bar.start_pins = Some(st.apps.iter().take(13).map(|app| app.id.clone()).collect());
        st.recent = vec![("Read me".into(), "example.txt".into())];
        st.cfg.search.recent = true;
        st.cfg.search.all_apps = true;
        let start = What::Start;
        for (w, h) in [(1920., 1080.), (800., 480.), (540., 960.), (400., 600.)] {
            let ctx = Ctx { w, h, ..ctx };
            st.start_all = false;
            let old = key(&st, &start);
            let before = size(&st, &gfx.shared, ctx, &start);
            let pins = spots(gfx, &st, ctx, &start);
            let toggle = |items: &[Spot]| items.iter().find(|s| matches!(s.act, Act::ToggleAllApps)).unwrap().r;
            let button = toggle(&pins);
            assert!(pins.iter().any(|s| matches!(&s.alt, Act::Open(What::Menu(Menu::StartApp(id))) if id == "app-0")));
            assert!(!pins.iter().any(|s| matches!(&s.act, Act::Launch(id) if id == "app-13")));
            if w > 1000. {
                assert_eq!(pins.iter().filter(|s| matches!(s.act, Act::Launch(_))).count(), 13);
                assert!(pins.iter().any(|s| matches!(&s.act, Act::Url(path) if path == "example.txt")));
            }
            st.start_all = true;
            assert_eq!(change(&old, &key(&st, &start)), Change::Content);
            assert_eq!(before, size(&st, &gfx.shared, ctx, &start));
            let all = spots(gfx, &st, ctx, &start);
            assert_eq!(button, toggle(&all));
            if w > 1000. {
                // With 13 pins and one recent item, display seven whole rows.
                let visible: Vec<_> = all.iter().filter(|s| matches!(s.act, Act::Launch(_))).collect();
                assert_eq!(visible.len(), 14);
                assert!(visible.iter().all(|s| s.r.h == visible[0].r.h));
            }
            let end = spots_at(gfx, &st, ctx, &start, Some(f32::MAX));
            assert!(end.iter().any(|s| matches!(&s.act, Act::Launch(id) if id == "app-106")));
            for items in [&pins, &all, &end] {
                for (i, a) in items.iter().enumerate() {
                    for b in &items[..i] {
                        let (r, s) = (a.r, b.r);
                        assert!(r.right() <= s.x || s.right() <= r.x || r.bottom() <= s.y || s.bottom() <= r.y, "{} overlaps {}", a.label, b.label);
                    }
                }
            }
        }
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("Example"));
        st.results = crate::search::results(&st, "Example");
        assert!(st.results.len() >= start::ROWS);
        for (w, h) in [(1366., 768.), (800., 480.), (512., 360.)] {
            let ctx = Ctx { w, h, ..ctx };
            let first = spots(gfx, &st, ctx, &start);
            assert!(first.iter().any(|s| matches!(s.act, Act::Result(0))));
            assert!(!first.iter().any(|s| matches!(s.act, Act::ToggleAllApps)));
            let last = spots_at(gfx, &st, ctx, &start, Some(f32::MAX));
            assert!(last.iter().any(|s| matches!(s.act, Act::Result(i) if i == start::ROWS - 1)));
        }
        st.drafts.remove(&Field::Search);
        st.cfg.search.all_apps = false;
        assert!(!start::expanded(&st));
        assert!(!spots(gfx, &st, ctx, &start).iter().any(|s| matches!(s.act, Act::ToggleAllApps)));
        st.cfg.bar.start_pins = Some(Vec::new());
        st.recent.clear();
        assert!(!spots(gfx, &st, ctx, &start).iter().any(|s| matches!(s.act, Act::Launch(_))));
    }

    fn update_settings_opt_in_and_out(gfx: &Gfx, st: &mut State, ctx: Ctx) {
        let page = What::Settings(Page::Updates);
        let controls = spots(gfx, st, ctx, &page);
        assert!(controls.iter().any(|s| matches!(s.act, Act::LookForUpdate)));
        assert!(controls.iter().any(|s| matches!(&s.act, Act::Url(url) if url == "https://github.com/Startupingarage/smooth-liquid/releases")));
        for (key, checks, automatic) in [("Automatic updates", true, true), ("Look for new versions", false, false)] {
            let toggle = controls.iter().find(|s| s.label == tr(key)).unwrap();
            let Act::Set(change) = &toggle.act else { panic!("missing toggle") };
            change(&mut st.cfg);
            st.cfg.repair();
            assert_eq!((st.cfg.general.updates, st.cfg.general.auto_install_updates), (checks, automatic));
        }
        for height in [480., 600., 720.] {
            let small = spots(gfx, st, Ctx { h: height, ..ctx }, &page);
            assert!(small.iter().any(|s| matches!(s.act, Act::Open(What::Settings(Page::Updates)))));
        }
    }

    fn background_expands_in_place_and_keeps_pin_separate(gfx: &Gfx, st: &mut State, ctx: Ctx) {
        let main = What::Quick(Quick::Main);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray = vec![icon; 10];
        st.tray[0].hidden = true;
        let closed = quick::size(st, ctx, Quick::Main);
        let old = key(st, &main);
        assert!(!st.tray_open);
        for open in [false, true, false] {
            st.tray_open = open;
            assert_eq!(change(&old, &key(st, &main)), Change::InPlace);
            assert_eq!(quick::size(st, ctx, Quick::Main), (closed.0, closed.1 + if open { 84.0 } else { 0.0 }));
            let controls = spots(gfx, st, ctx, &main);
            let heading = controls.iter().find(|s| matches!(s.act, Act::TrayOpen)).unwrap();
            assert_eq!(heading.label, tr("In the background"));
            assert_eq!(heading.role, Role::Toggle(open));
            let pin = controls.iter().find(|s| matches!(s.act, Act::Open(What::Quick(Quick::Tray))));
            assert_eq!(pin.is_some(), open);
            if let Some(pin) = pin {
                assert!(heading.r.right() < pin.r.x);
            }
            assert_eq!(controls.iter().filter(|s| matches!(s.act, Act::Tray(_))).count(), if open { 9 } else { 0 });
        }
    }

    fn small_quick_controls_fit(gfx: &Gfx, st: &mut State, ctx: Ctx) {
        st.screens.push(smooth_platform::power::Screen { monitor: ctx.monitor, level: 0.6 });
        let icon = st.tray[1].clone();
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 7];
        for (height, count, floating, mixer) in [(480., 8, false, false), (512., 9, false, false), (512., 9, true, true), (360., 0, true, false), (360., 56, true, true), (720., 64, false, false)] {
            let ctx = Ctx { h: height, ..ctx };
            st.tray = vec![icon.clone(); count];
            st.cfg.bar.floating_panels = floating;
            st.mixer = mixer;
            st.tray_open = false;
            let main = What::Quick(Quick::Main);
            let closed = spots(gfx, st, ctx, &main);
            assert!(closed.iter().any(|s| matches!(s.act, Act::TrayOpen)));
            assert!(!closed.iter().any(|s| matches!(s.act, Act::Tray(_))));
            st.tray_open = true;
            let controls = spots(gfx, st, ctx, &main);
            let visible = controls.iter().filter(|s| matches!(s.act, Act::Tray(_))).count();
            assert!(visible >= count.min(9) && visible <= count);
            for panel in [What::Menu(Menu::Power), What::Settings(Page::General), What::Quick(Quick::Tray)] {
                assert!(controls.iter().any(|s| matches!(&s.act, Act::Open(w) if w == &panel) && s.r.h >= 28.0));
            }
            assert!(controls.iter().any(|s| matches!(s.act, Act::Session(_)) && s.r.h >= 32.0));
            for (i, a) in controls.iter().enumerate() {
                if matches!(a.act, Act::Tray(_) | Act::TrayOpen | Act::Open(What::Quick(Quick::Tray)) | Act::Session(_)) {
                    for b in &controls[..i] {
                        let (r, s) = (a.r, b.r);
                        assert!(r.right() <= s.x || s.right() <= r.x || r.bottom() <= s.y || s.bottom() <= r.y, "{} overlaps {}", a.label, b.label);
                    }
                }
            }
        }
        st.tray_open = false;
    }

    fn zone_controls(gfx: &Gfx, mut st: State, ctx: Ctx) {
        use crate::snap::{self, Display};
        use smooth_core::config::{SnapLayout, SnapMode};
        st.displays = vec![Display { id: 1, key: "wide".into(), width: 1920, height: 1080 }, Display { id: 2, key: "tall".into(), width: 1200, height: 1920 }];
        let page = What::Settings(Page::Bar);
        let mut rows = vec![];
        for offset in (0..=1200).step_by(200) {
            rows.extend(spots_at(gfx, &st, ctx, &page, Some(offset as f32)));
        }
        let change = |st: &mut State, label: &str, detail: &str| {
            let item = rows.iter().find(|s| s.label == label && s.detail.contains(detail)).expect("zone option in settings");
            let Act::Set(f) = &item.act else { panic!("no zone action") };
            f(&mut st.cfg);
        };
        change(&mut st, tr("Left"), tr("Status indicators"));
        assert!(st.cfg.bar.status_left);
        change(&mut st, tr("Right"), tr("Status indicators"));
        assert!(!st.cfg.bar.status_left);
        for (id, label) in [(bar::START, tr("Start")), (bar::FILES, "RustyFiles")] {
            change(&mut st, tr("Monochrome"), label);
            assert_eq!(st.cfg.bar.icons[id], bar::MONO);
            assert!(matches!(bar::launcher(&st, id, bar::MONO), crate::ui::Drawn::Symbol(_, x) if x == st.pal.text));
            assert!(rows.iter().any(|s| matches!(&s.act,Act::ChooseIcon(k) if k == id)));
            assert!(rows.iter().any(|s| matches!(&s.act,Act::ResetIcon(k) if k == id)));
        }
        change(&mut st, snap::name(SnapLayout::Main), "1920 × 1080");
        change(&mut st, snap::name(SnapLayout::Thirds), "1200 × 1920");
        assert_eq!(st.cfg.bar.snap_layouts["wide"], SnapLayout::Main);
        assert_eq!(st.cfg.bar.snap_layouts["tall"], SnapLayout::Thirds);
        change(&mut st, tr("All"), "1920 × 1080");
        assert_eq!(st.cfg.bar.snap_layouts.len(), 1);
        assert!(st.cfg.bar.snap_layouts.contains_key("tall"));
        change(&mut st, "Shift", tr("Show zones"));
        assert_eq!(st.cfg.bar.snap, SnapMode::Shift);
        change(&mut st, tr("Off"), tr("Show zones"));
        assert_eq!(st.cfg.bar.snap, SnapMode::Off);
        for offset in (0..=1200).step_by(300) {
            assert!(spots_at(gfx, &st, ctx, &page, Some(offset as f32)).iter().all(|s| !s.detail.contains("1920 × 1080")));
        }
    }

    fn input_language_keeps_the_clock_still(gfx: &Gfx, st: &mut State, ctx: Ctx) {
        let status = What::Island(Island::Status);
        assert_ne!(topics(&status) & topic::INPUT_LANGUAGE, 0);
        assert_eq!(topics(&What::Calendar) & topic::INPUT_LANGUAGE, 0);
        for w in [1024., 1366., 1920., 2560.] {
            let ctx = Ctx { w, ..ctx };
            let mut last = None;
            for (id, tag) in [(0x0409, "EN"), (0x0419, "RU"), (0x0464, "FIL")] {
                st.input_language.set(id);
                let items = spots(gfx, st, ctx, &status);
                let quick = items.iter().find(|s| s.label == tr("Quick settings")).unwrap();
                let clock = items.iter().find(|s| s.label == tr("Calendar")).unwrap();
                assert!(quick.detail.ends_with(tag));
                assert!(quick.r.right() <= clock.r.x);
                let geometry = (size(st, &gfx.shared, ctx, &status), quick.r, clock.r);
                assert_eq!(*last.get_or_insert(geometry), geometry);
            }
        }
    }

    fn calendar_follows_the_clock_without_covering_the_bar(gfx: &Gfx, st: &mut State, mut ctx: Ctx) {
        let calendar = What::Calendar;
        assert_eq!(crate::overlay::panel_owner(&calendar), None);
        assert_eq!(topics(&calendar), topic::CLOCK | topic::AGENDA | topic::VIEW | topic::EDIT);
        let status = spots(gfx, st, ctx, &What::Island(Island::Status));
        let clock = status.last().unwrap();
        assert_eq!(clock.label, tr("Calendar"));
        assert!(matches!(clock.act, Act::Toggle(What::Calendar)));
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let islands = crate::layout::islands(st, &gfx.shared, &mut ctx, None);
            let bar = islands.iter().find(|(i, _)| *i == Island::Status).unwrap().1;
            let from = clock.r.offset(bar.x, bar.y);
            let r = crate::layout::above(st, ctx, from, size(st, &gfx.shared, ctx, &calendar), 10.0);
            assert!(r.contains(from.cx(), r.cy()));
            assert!(if edge == Edge::Top { r.y > bar.bottom() } else { r.bottom() < bar.y });
        }
    }

    fn calendar_week_month_and_plans_fit_independently_of_home(gfx: &Gfx, st: &mut State, ctx: Ctx) {
        st.cfg.general.week_starts_monday = true;
        st.day = smooth_core::date::Date::new(2026, 3, 5);
        st.now = st.day.add(1).at(600);
        let calendar = What::Calendar;
        assert!(st.calendar_month);
        st.calendar_month = false;
        let week = key(st, &calendar);
        assert_eq!(size(st, &gfx.shared, ctx, &calendar), (400.0, 228.0));
        for (month, plans, h) in [(false, 0, 1080.0), (true, 0, 1080.0), (true, 5, 1080.0), (true, 5, 512.0), (true, 5, 360.0)] {
            let ctx = Ctx { h, ..ctx };
            st.calendar_month = month;
            st.own = (0..plans).map(|i| smooth_core::store::OwnEvent { title: format!("Plan {i}"), start: st.day.at(600 + i) }).collect();
            assert_eq!(change(&week, &key(st, &calendar)), Change::InPlace);
            let height = size(st, &gfx.shared, ctx, &calendar).1;
            assert!(height <= ctx.h - crate::layout::STRIP);
            if month && plans == 0 {
                assert_eq!(height, 428.0);
            }
            let controls = spots(gfx, st, ctx, &calendar);
            assert_eq!(controls.iter().filter(|s| matches!(s.role, Role::Radio(_))).count(), if month { 42 } else { 7 });
            assert!(controls.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda)) && s.r.h >= 32.0));
            assert!(controls.iter().any(|s| matches!(s.act, Act::Month)));
            assert!(controls.iter().any(|s| s.label == tr("Today")));
            assert_eq!(controls.iter().any(|s| matches!(s.act, Act::EventDelete(_))), plans != 0);
            for (i, a) in controls.iter().enumerate() {
                for b in &controls[..i] {
                    let (r, s) = (a.r, b.r);
                    assert!(r.right() <= s.x || s.right() <= r.x || r.bottom() <= s.y || s.bottom() <= r.y, "{} overlaps {}", a.label, b.label);
                }
            }
        }
        for mask in 0..16 {
            let flags = &mut st.cfg.modules.activity;
            flags.rtop = mask & 1 != 0;
            flags.steamlocate = mask & 2 != 0;
            flags.notify = mask & 4 != 0;
            flags.background_io = mask & 8 != 0;
            for h in [360., 510., 1080.] {
                let viewport = Ctx { h, ..ctx };
                let home = spots(gfx, st, viewport, &What::Home);
                assert!(!home.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda) | Act::Month | Act::EventDelete(_))));
                for (i, label) in [tr("Disk activity"), "Steam", tr("Downloads"), tr("Background tasks")].into_iter().enumerate() {
                    let tile = home.iter().find(|s| s.label == label);
                    assert_eq!(tile.is_some(), mask & (1 << i) != 0, "module {label}, mask {mask}");
                    if let Some(t) = tile {
                        assert!(t.r.y >= 0. && t.r.bottom() <= h && t.r.h >= 27.);
                    }
                }
            }
        }
        st.cfg.modules.activity = Default::default();
    }

    #[test]
    fn only_the_list_changes_under_the_same_chrome() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, polish: false, accent: None };
        let mut st = State::new(Default::default(), look);
        let home = key(&st, &What::Home);
        st.tab = Tab::Todo;
        let todo = key(&st, &What::Home);
        assert_eq!(change(&home, &todo), Change::Content);
        st.cfg.modules.activity.rtop = true;
        assert_eq!(change(&todo, &key(&st, &What::Home)), Change::InPlace);
        assert_eq!(change(&key(&st, &What::Settings(Page::General)), &key(&st, &What::Settings(Page::Look))), Change::Content);
        let clips = key(&st, &What::Clips);
        st.sort = smooth_core::stash::Sort::Pictures;
        assert_eq!(change(&clips, &key(&st, &What::Clips)), Change::Content);
        assert_eq!(change(&key(&st, &What::Quick(Quick::Main)), &key(&st, &What::Quick(Quick::Wifi))), Change::Page);
        assert_eq!(change(&key(&st, &What::Welcome(0)), &key(&st, &What::Welcome(1))), Change::Page);
        assert_eq!(change(&home, &key(&st, &What::Settings(Page::General))), Change::Page);
    }
}
