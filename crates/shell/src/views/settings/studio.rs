// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
use super::List;
use crate::{
    files::Place,
    state::{Act, Field, Slide},
    studio::{self, Action, Axis, Location, BATCH},
    ui::*,
};
use smooth_core::{color::Color, i18n::tr, rect};
use smooth_platform::wallpaper::movie::State;
use smooth_platform::wallpaper::studio::{monitor_size, Mode, Target};

fn act(a: Action) -> Act {
    Act::Studio(a)
}
pub(super) fn draw(l: &mut List) {
    let b = &l.ui.st.studio;
    if b.busy {
        l.note(tr("Preparing the preview or applying changes…"));
    }
    if !b.message.is_empty() {
        l.note(tr(b.message));
    }
    if let Some(status) = l.ui.st.live.status {
        let desc = match status {
            State::Starting => "Preparing video…",
            State::Playing => "Playing on the desktop without sound",
            State::Paused => "Paused while the screen is locked or covered",
            State::Failed => "Cannot play. Check the display, codec and local file.",
        };
        l.button(tr("Live wallpaper"), tr(desc), tr("Turn off"), act(Action::Stop));
        if status == State::Failed {
            l.button(tr("Video playback is unavailable"), "", tr("Try again"), act(Action::Retry));
        }
    }
    if b.video.is_some() {
        movie(l);
    } else if b.photo.is_some() {
        editor(l);
    } else {
        gallery(l);
    }
    l.section("Windows");
    l.button(tr("Personalisation"), tr("Desktop slideshow, themes and multiple displays"), tr("Open"), Act::Url("ms-settings:personalization-background".into()));
    l.button(tr("Lock screen"), tr("Windows controls the sign-in background and the clock on the lock screen."), tr("Open"), Act::Url("ms-settings:lockscreen".into()));
    l.note(tr("To use the same picture at sign-in, enable the sign-in background in Windows lock screen settings."));
}

fn gallery(l: &mut List) {
    l.note(tr("Choose a picture or a local MP4, M4V or WMV video."));
    let b = &l.ui.st.studio;
    let c = l.ui.c;
    let cols = if l.a.w < 460. { 2 } else { 4 };
    let mut bar = l.a.cut_top(42. * (4 / cols) as f32);
    if !l.dry {
        let keys = [(tr("Gallery"), Location::Gallery), (tr("Pictures"), Location::Pictures), (tr("Downloads"), Location::Place(Place::Downloads)), (tr("Drives"), Location::Place(Place::Drives))];
        for group in keys.chunks(cols) {
            for ((label, place), slot) in group.iter().zip(bar.cut_top(42.).columns(cols, 6.)) {
                let kind = if b.location == *place { Kind::Primary } else { Kind::Normal };
                l.ui.button(slot.inset(0., 4.), None, label, kind, act(Action::Browse(place.clone())));
            }
        }
    }
    let mut path = l.a.cut_top(46.).inset(0., 5.);
    if !l.dry {
        let up = path.cut_left(39.).center(34., 34.);
        if b.folder.is_absolute() {
            l.ui.icon_button(up, g::UP, tr("Up one level"), act(Action::Up)).tip = Some(tr("Up one level").into());
        } else {
            l.ui.icon_button(up, g::HOME, tr("Desktop"), act(Action::Browse(Location::Place(Place::Desktop)))).tip = Some(tr("Desktop").into());
        }
        let go = path.cut_right(40.).center(34., 34.);
        l.ui.icon_button(go, g::RIGHT, tr("Open"), act(Action::Go));
        l.ui.field(path, Field::PicturePath, tr("Paste a folder or image path"), None, 12.5);
    }
    let rows = &b.rows[b.offset.min(b.rows.len())..];
    if b.rows.len() > BATCH {
        let mut r = l.a.cut_top(38.);
        if !l.dry {
            let previous = r.cut_left(36.);
            let next = r.cut_right(36.);
            if b.offset > 0 {
                l.ui.icon_button(previous, g::LEFT, tr("Previous"), act(Action::Page(b.offset.saturating_sub(BATCH))));
            }
            if rows.len() > BATCH {
                l.ui.icon_button(next, g::RIGHT, tr("Next"), act(Action::Page(b.offset + BATCH)));
            }
            l.ui.center(&format!("{} / {}", 1 + b.offset / BATCH, b.rows.len().div_ceil(BATCH)), r, 12., 600, c.dim);
        }
    }
    if rows.is_empty() && !b.busy && b.message.is_empty() {
        l.note(tr("No pictures in this folder"));
    }
    for line in rows[..rows.len().min(BATCH)].chunks(3) {
        let area = l.a.cut_top(104.);
        if l.dry {
            continue;
        }
        for (row, r) in line.iter().zip(area.columns(3, 8.)) {
            let p = &row.path;
            let file = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy();
            let tile = r.inset(0., 4.);
            let mut img = tile;
            let caption = img.cut_bottom(24.);
            if row.directory {
                l.ui.p.fill(img, 11., c.card);
                l.ui.p.icon(g::FOLDER, img, 29., c.accent);
            } else if studio::is_video(p) {
                l.ui.p.fill(img, 11., c.card);
                l.ui.p.icon(g::PLAY, img, 25., c.accent);
            } else if let Some(bitmap) = l.ui.st.icon(&format!("wall:{}", p.to_string_lossy())) {
                l.ui.p.image(&bitmap, img, 11., 1.);
            } else {
                l.ui.p.fill(img, 11., c.card);
                l.ui.p.icon(g::PICTURE, img, 22., c.faint);
            }
            l.ui.center(&file, caption.inset(3., 0.), 11.5, 500, c.text);
            let spot = l.ui.spot(tile, &file, 11., act(Action::Browse(Location::Place(Place::Folder(p.clone())))));
            spot.tip = Some(file.to_string());
        }
    }
    if b.limited {
        l.note(tr("Only part of this folder is shown. Paste the full file path to open it."));
    }
}
fn displays(l: &mut List) {
    let b = &l.ui.st.studio;
    if b.monitors.len() > 1 {
        let line = l.a.cut_top(39.).inset(0., 3.);
        if !l.dry {
            let choices = b
                .monitors
                .iter()
                .enumerate()
                .map(|(i, m)| {
                    let name = if line.w / b.monitors.len() as f32 > 142. { format!("{} · {} × {}", i + 1, m.w, m.h) } else { (i + 1).to_string() };
                    (name, b.screen == i, act(Action::Screen(i)))
                })
                .collect::<Vec<_>>();
            l.ui.segments(line, &choices);
        }
    }
}

fn movie(l: &mut List) {
    let b = &l.ui.st.studio;
    let Some(path) = &b.video else { return };
    let mut head = l.a.cut_top(39.);
    if !l.dry {
        l.ui.icon_button(head.cut_left(37.), g::LEFT, tr("Back"), act(Action::Back));
        l.ui.text(&path.file_name().unwrap_or_default().to_string_lossy(), head.inset(8., 0.), 13., 600, l.ui.c.text);
    }
    let Some(m) = b.display() else {
        l.note(tr("No display available"));
        return;
    };
    displays(l);
    let scale = ((l.a.w - 4.) / m.w.max(1) as f32).min(162. / m.h.max(1) as f32);
    let (w, h) = (scale * m.w as f32, scale * m.h as f32);
    let r = l.a.cut_top(h + 14.).center(w, h);
    if !l.dry {
        l.ui.p.fill(r, 0., Color::BLACK);
        if let Some(pic) = l.ui.st.icon(&format!("preview:{}", path.to_string_lossy())) {
            l.ui.p.image(&pic, r, 0., 1.);
        } else {
            l.ui.center("MP4 · M4V · WMV", r, 13., 600, l.ui.c.dim);
        }
    }
    l.note(tr("One display, silent loop. Pauses on lock, during games and behind maximized windows."));
    if !b.busy {
        let play = l.a.cut_top(45.).inset(0., 3.);
        if !l.dry {
            l.ui.button(play, None, tr("Use video wallpaper"), Kind::Primary, act(Action::Play));
        }
    }
}
fn editor(l: &mut List) {
    let b = &l.ui.st.studio;
    let Some(photo) = &b.photo else { return };
    let mut head = l.a.cut_top(39.);
    let c = l.ui.c;
    if !l.dry {
        l.ui.icon_button(head.cut_left(37.), g::LEFT, tr("Back"), act(Action::Back));
        l.ui.button(head.cut_right(99.).inset(0., 3.), None, tr("Reset"), Kind::Normal, act(Action::Reset));
        let name = photo.path.file_name().unwrap_or_default().to_string_lossy();
        l.ui.text(&name, head.inset(8., 0.), 13., 600, c.text);
    }
    let Some(m) = b.display() else {
        l.note(tr("No display available"));
        return;
    };
    displays(l);
    let (sw, sh) = monitor_size(m);
    let scale = ((l.a.w - 4.) / sw as f32).min(186. / sh as f32);
    let (w, h) = (scale * sw as f32, scale * sh as f32);
    let (x, y, iw, ih) = b.frame.layout(photo.size, (sw, sh));
    let image = l.a.cut_top(h + 14.).center(w, h);
    let info = l.a.cut_top(22.);
    if !l.dry {
        l.ui.p.fill(image, 0., Color::BLACK);
        l.ui.p.clip(image);
        let dest = rect(image.x + x * scale, image.y + y * scale, iw * scale, ih * scale);
        l.ui.p.image(&photo.image, dest, 0., 1.);
        l.ui.p.unclip();
        l.ui.p.stroke(image, 0., 1., c.line);
        l.ui.center(&format!("{} × {}   →   {sw} × {sh}", photo.size.0, photo.size.1), info, 12.5, 500, c.dim);
    }
    if iw > photo.size.0 as f32 + 0.5 || ih > photo.size.1 as f32 + 0.5 {
        l.note(tr("The picture will be enlarged and may look softer."));
    }
    let modes = l.a.cut_top(42.).inset(0., 4.);
    if !l.dry {
        l.ui.segments(modes, &[(tr("Fill"), Mode::Fill), (tr("Fit"), Mode::Fit), ("1:1", Mode::Actual)].map(|(t, k)| (t.to_string(), b.frame.mode == k, act(Action::SetMode(k)))));
    }
    for (name, axis, value, show) in [
        (tr("Zoom"), Axis::Zoom, (b.frame.zoom - 1.) / 3., true),
        (tr("Horizontal"), Axis::X, b.frame.x, (iw - sw as f32).abs() > 1.),
        (tr("Vertical"), Axis::Y, b.frame.y, (ih - sh as f32).abs() > 1.),
    ] {
        if !show {
            continue;
        }
        let mut r = l.a.cut_top(38.);
        if !l.dry {
            let part = r.w.min(345.) * 0.32;
            l.ui.text(name, r.cut_left(part), 12.5, 500, c.text);
            let pct = if axis == Axis::Zoom { b.frame.zoom } else { value };
            l.ui.right(&format!("{:.0}%", pct * 100.), r.cut_right(52.), 12., 500, c.dim);
            l.ui.slider(r.inset(0., 5.), value, None, name, Slide::Frame(axis));
        }
    }
    l.a.cut_top(10.);
    if !b.busy {
        let vertical = l.a.w < 412.;
        let buttons = l.a.cut_top(if vertical { 90. } else { 46. });
        if !l.dry {
            let cols = if vertical { 1 } else { 2 };
            for (i, (title, action)) in [(tr("Apply to desktop"), Target::Desktop), (tr("Set lock screen"), Target::Lock)].into_iter().enumerate() {
                let r = if vertical { rect(buttons.x, buttons.y + i as f32 * 45., buttons.w, 45.) } else { buttons.columns(cols, 8.)[i] };
                l.ui.button(r.inset(0., 4.), None, title, if i == 0 { Kind::Primary } else { Kind::Normal }, act(Action::Apply(action)));
            }
        }
    }
}
