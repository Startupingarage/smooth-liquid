// Smooth Liquid. Added by Startupingarage on 2026-12-27. See CHANGES.md.
//! Request one desktop paint per settled change. A late reply cannot replace
//! a newer wallpaper, jump to a different monitor, or survive a game switch.
use super::{Link, Msg};
use crate::overlay::Overlay;
use smooth_compose::Bitmap;
use smooth_platform::desktop::{Layers, Observer};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Desktop {
    observer: Observer,
    revision: u64,
    busy: bool,
    due: Option<Instant>,
    earliest: Option<Instant>,
    enabled: bool,
}

impl Desktop {
    // Opening a larger lens reveals pixels that the collapsed bar never
    // showed. Recheck even if Explorer missed both the hook and gesture.
    // Throttle repeated menu hops and keep pending wallpaper work intact.
    pub fn reveal(&mut self) {
        if self.enabled && !self.busy && self.due.is_none() {
            self.invalidate(0);
        }
    }

    pub fn invalidate(&mut self, delay_ms: u64) {
        self.revision = self.revision.wrapping_add(1);
        self.due = Some(Instant::now() + Duration::from_millis(delay_ms));
    }

    pub fn poll(&mut self, active: bool, displays: &[Overlay], link: &Link) {
        let enabled = active && displays.iter().any(Overlay::uses_desktop);
        let changed = self.observer.poll(enabled);
        if self.enabled != enabled {
            self.enabled = enabled;
            self.invalidate(550);
        } else if changed {
            self.invalidate(95);
        }
        let now = Instant::now();
        if !enabled || self.busy || self.due.is_none_or(|t| t > now) || self.earliest.is_some_and(|t| t > now) {
            return;
        }
        let screens: Vec<_> = displays.iter().filter(|s| s.uses_desktop()).map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect();
        let link = link.clone();
        let revision = self.revision;
        self.earliest = Some(now + Duration::from_millis(460));
        self.busy = std::thread::Builder::new()
            .name("liquid-desktop".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                use windows::Win32::System::Threading::*;
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let layers = smooth_platform::desktop::layers(&screens);
                link.send(Msg::Desktop(revision, layers));
            })
            .is_ok();
        if self.busy {
            self.due = None;
        }
    }

    pub fn finish(&mut self, revision: u64, frames: Layers, displays: &mut [Overlay], mut fallback: impl FnMut(isize) -> Option<std::rc::Rc<Bitmap>>) {
        self.busy = false;
        if !self.enabled || self.revision != revision {
            return;
        }
        let mut frames = frames;
        for display in displays.iter_mut().filter(|s| s.uses_desktop()) {
            let id = display.m.id;
            let source = frames.iter().position(|(key, p)| *key == id && p.w == display.m.w as u32 && p.h == display.m.h as u32);
            match source {
                Some(index) => {
                    let p = frames.swap_remove(index).1;
                    display.set_desktop(Bitmap::new(p.w, p.h, p.bgra), true);
                }
                None => {
                    if let Some(bitmap) = fallback(id) {
                        display.set_desktop(bitmap, false);
                    }
                }
            }
        }
    }
}
