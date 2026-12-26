// Smooth Liquid. Added by Startupingarage on 2026-12-26. See CHANGES.md.
//! Serialize wallpaper selection and loading. Windows can announce a change before
//! the new path is readable, or omit the notification altogether.
use super::{Link, Msg};
use smooth_platform::util::thread;
use smooth_platform::wallpaper::{self, Picture};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, SystemTime};

type Screen = (isize, i32, i32, i32, i32); // monitor id, x, y, width, height
struct Layout {
    main: (i32, i32),
    screens: Vec<Screen>,
}
enum Request {
    Refresh(Layout),
    Set(String),
}

pub struct Worker(Sender<Request>);

impl Worker {
    pub fn new(link: &Link) -> Self {
        let (tx, rx) = channel();
        let link = link.clone();
        thread("wallpaper", move || run(rx, wallpaper::current, wallpaper::set, |m| link.send(m), Duration::from_secs(5)));
        Self(tx)
    }

    pub fn refresh(&self, main: (i32, i32), screens: Vec<Screen>) {
        let _ = self.0.send(Request::Refresh(Layout { main, screens }));
    }

    pub fn set(&self, path: String) {
        let _ = self.0.send(Request::Set(path));
    }
}

// TranscodedWallpaper and slideshow tools can replace an image in place.
#[derive(Clone, PartialEq, Eq)]
struct Source {
    picture: Picture,
    file: Option<(u64, Option<SystemTime>)>,
}

impl Source {
    fn new(picture: Picture) -> Self {
        let file = match &picture {
            Picture::File(path) => std::fs::metadata(path).ok().map(|m| (m.len(), m.modified().ok())),
            Picture::Colour(..) => None,
        };
        Self { picture, file }
    }
}

#[derive(PartialEq, Eq)]
struct Snapshot {
    main: Source,
    screens: Vec<(isize, u32, u32, Source)>,
}

impl Layout {
    fn snapshot(&self, current: &impl Fn(i32, i32) -> Picture) -> Snapshot {
        let main = Source::new(current(self.main.0, self.main.1));
        let screens = self
            .screens
            .iter()
            .map(|&(id, x, y, w, h)| {
                let at = (x + w / 2, y + h / 2);
                let source = if at == self.main { main.clone() } else { Source::new(current(at.0, at.1)) };
                (id, w.max(1) as u32, h.max(1) as u32, source)
            })
            .collect();
        Snapshot { main, screens }
    }
}

impl Snapshot {
    fn render(&self) -> Msg {
        let small = wallpaper::pixels(&self.main.picture, 320, 180);
        let accent = smooth_core::color::accent(&small.rgba());
        let blurred = self
            .screens
            .iter()
            .map(|(id, w, h, source)| {
                let p = wallpaper::pixels(&source.picture, *w, *h);
                let mut soft = p.shrink(p.w / 4, p.h / 4);
                soft.blur(2);
                (*id, p, soft)
            })
            .collect();
        Msg::Wallpaper(small, accent, blurred)
    }
}

fn run(rx: Receiver<Request>, current: impl Fn(i32, i32) -> Picture, set: impl Fn(&str) -> bool, publish: impl Fn(Msg), period: Duration) {
    let mut layout = None;
    let mut last = None;
    let mut wait = period;
    loop {
        let first = match rx.recv_timeout(wait) {
            Ok(request) => Some(request),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => None,
        };
        // Apply the last selection even when Windows queues a display change behind it.
        let mut selection = None;
        for request in first.into_iter().chain(rx.try_iter()) {
            match request {
                Request::Refresh(next) => layout = Some(next),
                Request::Set(path) => selection = Some(path),
            }
        }
        let applied = selection.as_deref().is_some_and(&set);
        let Some(display) = &layout else { continue };
        let retry = Duration::from_millis(350).min(period);
        wait = if applied { retry } else { period };
        let next = display.snapshot(&current);
        if last.as_ref() == Some(&next) {
            continue;
        }
        let message = next.render();
        // A 4K decode can straddle another change. Never mix revisions in one frame.
        if display.snapshot(&current) != next {
            wait = retry;
            continue;
        }
        publish(message);
        last = Some(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
    use std::sync::Arc;

    const LIMIT: Duration = Duration::from_secs(3);

    fn frame(rx: &Receiver<Msg>) -> (u8, Vec<(isize, u32, u8)>) {
        let Msg::Wallpaper(small, _, screens) = rx.recv_timeout(LIMIT).expect("no wallpaper update") else { panic!("unexpected message") };
        let images = screens
            .into_iter()
            .map(|(id, raw, soft)| {
                assert_eq!(raw.bgra[..4], soft.bgra[..4]);
                (id, raw.w, raw.bgra[1])
            })
            .collect();
        (small.bgra[1], images)
    }

    #[test]
    fn picker_refreshes_without_a_broadcast_and_skips_duplicate_signals() {
        let (output, frames) = channel();
        let (tx, rx) = channel();
        let worker = Worker(tx);
        let join = std::thread::spawn(move || {
            let green = AtomicU8::new(220);
            run(
                rx,
                |x, _| Picture::Colour(60, if x < 0 { 125 } else { green.load(SeqCst) }, 60),
                |path| {
                    assert_eq!(path, "grey.png");
                    green.store(60, SeqCst);
                    true
                },
                |m| output.send(m).unwrap(),
                Duration::from_secs(60),
            );
        });
        let screens = vec![(11, 0, 0, 32, 24), (12, -32, 0, 32, 24)];
        worker.refresh((16, 12), screens.clone());
        assert_eq!(frame(&frames), (220, vec![(11, 32, 220), (12, 32, 125)]));
        worker.set("grey.png".into());
        assert_eq!(frame(&frames), (60, vec![(11, 32, 60), (12, 32, 125)]));
        worker.refresh((16, 12), screens);
        worker.refresh((16, 12), vec![(11, 0, 0, 48, 24)]);
        assert_eq!(frame(&frames), (60, vec![(11, 48, 60)]));
        drop(worker);
        join.join().unwrap();
        assert!(frames.try_recv().is_err());
    }

    #[test]
    fn periodic_check_picks_up_a_silent_change_on_the_secondary_screen() {
        let (output, frames) = channel();
        let (tx, rx) = channel();
        let worker = Worker(tx);
        let second = Arc::new(AtomicU8::new(201));
        let current = second.clone();
        let join = std::thread::spawn(move || {
            run(rx, |x, _| Picture::Colour(42, if x < 0 { current.load(SeqCst) } else { 42 }, 42), |_| unreachable!(), |m| output.send(m).unwrap(), Duration::from_millis(20))
        });
        worker.refresh((16, 12), vec![(11, 0, 0, 32, 24), (12, -32, 0, 32, 24)]);
        assert_eq!(frame(&frames).1[1].2, 201);
        second.store(58, SeqCst);
        assert_eq!(frame(&frames), (42, vec![(11, 32, 42), (12, 32, 58)]));
        drop(worker);
        join.join().unwrap();
    }

    #[test]
    fn change_during_decode_discards_the_stale_frame() {
        let (output, frames) = channel();
        let (tx, rx) = channel();
        let worker = Worker(tx);
        let join = std::thread::spawn(move || {
            let first = std::cell::Cell::new(true);
            run(rx, |_, _| Picture::Colour(70, if first.replace(false) { 202 } else { 70 }, 70), |_| unreachable!(), |m| output.send(m).unwrap(), Duration::from_millis(20));
        });
        worker.refresh((16, 12), vec![(11, 0, 0, 32, 24)]);
        assert_eq!(frame(&frames), (70, vec![(11, 32, 70)]));
        drop(worker);
        join.join().unwrap();
    }

    #[test]
    fn changing_a_file_in_place_changes_the_source() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("smooth-wallpaper-{}-{}.tmp", std::process::id(), SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos()));
        let f = std::fs::OpenOptions::new().create_new(true).write(true).custom_flags(0x04000000).open(&path).unwrap(); // FILE_FLAG_DELETE_ON_CLOSE
        let read = || Source::new(Picture::File(path.to_string_lossy().into_owned()));
        let before = read();
        assert!(before.file.is_some());
        f.set_len(128).unwrap();
        assert!(before != read());
    }
}
