// Smooth Liquid. Modified by Startupingarage on 2026-12-29. See CHANGES.md.
//! Optional muted local video behind desktop icons. The player never owns a
//! top-level or input window. Default profiles load no media DLL or worker.
//! The classic and raised Explorer desktops have different host hierarchies.
use crate::{
    util::{self, Monitor},
    Post,
};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, AtomicU8, Ordering::SeqCst},
        Arc, OnceLock,
    },
};
use windows::core::*;
use windows::Win32::{
    Foundation::{E_FAIL, HWND, LPARAM, POINT, SIZE, WPARAM},
    Graphics::Gdi::ScreenToClient,
    Media::MediaFoundation::*,
    Storage::FileSystem::GetDriveTypeW,
    System::{
        Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0},
        LibraryLoader::*,
        Threading::GetCurrentThreadId,
        Variant::VT_I8,
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Playing,
    Paused,
    Failed,
}
pub struct Status(pub usize, pub State);
const PAUSE: u8 = 0;
const START: u8 = 1;
const FINISH: u8 = 2;
const COMMAND: u32 = WM_APP + 10;
const EVENT: u32 = WM_APP + 11;
#[derive(Default)]
struct Channel {
    thread: AtomicU32,
    wanted: AtomicU8,
}
impl Channel {
    fn send(&self, cmd: u8) {
        if self.wanted.swap(cmd, SeqCst) == cmd {
            return;
        }
        let id = self.thread.load(SeqCst);
        if id != 0 {
            unsafe {
                let _ = PostThreadMessageW(id, COMMAND, WPARAM(0), LPARAM(0));
            }
        }
    }
}
pub struct Movie {
    channel: Arc<Channel>,
    pub monitor: Monitor,
}
impl Movie {
    pub fn new(path: PathBuf, monitor: Monitor, start: bool, serial: usize, post: Post<Status>) -> Self {
        let channel = Arc::new(Channel::default());
        let out = Self { channel: channel.clone(), monitor: monitor.clone() };
        channel.send(if start { START } else { PAUSE });
        util::thread("desktop video", move || {
            let report = |state| post(Status(serial, state));
            let result = run(&path, &monitor, &channel, report);
            channel.thread.store(0, SeqCst);
            if result.is_err() && channel.wanted.load(SeqCst) != FINISH {
                report(State::Failed);
            }
        });
        out
    }
    pub fn show(&self, on: bool) {
        self.channel.send(if on { START } else { PAUSE });
    }
}
impl Drop for Movie {
    fn drop(&mut self) {
        self.channel.send(FINISH);
    }
}

#[implement(IMFPMediaPlayerCallback)]
struct Callback(u32);
impl IMFPMediaPlayerCallback_Impl for Callback_Impl {
    fn OnMediaPlayerEvent(&self, header: *const MFP_EVENT_HEADER) {
        unsafe {
            let Some(event) = header.as_ref() else { return };
            let kind = if event.hrEvent.is_err() { MFP_EVENT_TYPE_ERROR } else { event.eEventType };
            // No COM object or event pointer crosses threads.
            let _ = PostThreadMessageW(self.0, EVENT, WPARAM(kind.0 as usize), LPARAM(0));
        }
    }
}

fn local(path: &Path) -> bool {
    let Some(s) = path.to_str() else {
        return false;
    };
    let raw = s.as_bytes();
    if raw.len() < 4 || !raw[0].is_ascii_alphabetic() || raw[1] != b':' || !matches!(raw[2], b'\\' | b'/') {
        return false;
    }
    if !matches!(path.extension().and_then(|x| x.to_str()).unwrap_or_default().to_ascii_lowercase().as_str(), "mp4" | "m4v" | "wmv") {
        return false;
    }
    let drive = [raw[0] as u16, 58, 92, 0];
    matches!(unsafe { GetDriveTypeW(PCWSTR(drive.as_ptr())) }, 2 | 3 | 6) && path.is_file()
}

fn behind_icons() -> Option<(HWND, HWND)> {
    unsafe {
        let desktop = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(desktop, Some(&mut pid));
        let same = |h: HWND| {
            let mut p = 0;
            GetWindowThreadProcessId(h, Some(&mut p));
            p != 0 && p == pid
        };
        let find = |parent, after, class| FindWindowExW(parent, after, class, PCWSTR::null()).ok().filter(|h| same(*h));
        let host = || {
            if let Some(icons) = find(Some(desktop), None, w!("SHELLDLL_DefView")) {
                // Win11 raised desktop. An intervening sibling keeps the icon
                // list visible and clickable even with transparent icons.
                if find(Some(desktop), None, w!("WorkerW")).is_some() {
                    return Some((desktop, icons));
                }
            }
            let mut last = None;
            for _ in 0..64 {
                let top = FindWindowExW(None, last, w!("WorkerW"), PCWSTR::null()).ok()?;
                if same(top) && find(Some(top), None, w!("SHELLDLL_DefView")).is_some() {
                    let layer = find(None, Some(top), w!("WorkerW"))?;
                    if find(Some(layer), None, w!("SHELLDLL_DefView")).is_none() {
                        return Some((layer, HWND_TOP));
                    }
                }
                last = Some(top);
            }
            None
        };
        if let Some(slot) = host() {
            return Some(slot);
        }
        // Explorer's WorkerW request is not a public shell contract. Wait only
        // on this worker, and fail closed if the layer cannot be verified.
        for (w, l) in [(13, 0), (13, 1), (0, 0)] {
            let _ = SendMessageTimeoutW(desktop, 0x052c, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 350, None);
            if let Some(slot) = host() {
                return Some(slot);
            }
        }
        None
    }
}
struct Surface(HWND, HWND);
impl Surface {
    fn create(m: &Monitor) -> Result<Self> {
        let (parent, after) = behind_icons().ok_or(Error::from(E_FAIL))?;
        let mut pt = POINT { x: m.x, y: m.y };
        unsafe {
            ScreenToClient(parent, &mut pt).ok()?;
            let h = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("STATIC"),
                w!("Smooth Liquid Wallpaper"),
                WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                pt.x,
                pt.y,
                m.w,
                m.h,
                Some(parent),
                None,
                None,
                None,
            )?;
            Ok(Self(h, after))
        }
    }
    fn show(&self) -> Result<()> {
        unsafe { SetWindowPos(self.0, Some(self.1), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW) }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

struct Player(IMFPMediaPlayer);
impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Shutdown();
        }
    }
}
/// Optional on Windows N. Resolve once from System32, never from the user's directory.
type Create = unsafe extern "system" fn(PCWSTR, BOOL, MFP_CREATION_OPTIONS, *mut c_void, HWND, *mut *mut c_void) -> HRESULT;
fn factory() -> Result<Create> {
    static GET: OnceLock<Option<Create>> = OnceLock::new();
    GET.get_or_init(|| unsafe {
        let dll = LoadLibraryExW(w!("mfplay.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let ptr = GetProcAddress(dll, s!("MFPCreateMediaPlayer"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(ptr))
    })
    .ok_or(Error::from(E_FAIL))
}
fn crop((w, h): (i32, i32), (sw, sh): (i32, i32)) -> MFVideoNormalizedRect {
    let factor = (w.max(1) as f32 / h.max(1) as f32) / (sw.max(1) as f32 / sh.max(1) as f32);
    let dx = (1. - (1. / factor).min(1.)) * 0.5;
    let dy = (1. - factor.min(1.)) * 0.5;
    MFVideoNormalizedRect { left: dx, top: dy, right: 1. - dx, bottom: 1. - dy }
}
fn run(path: &Path, m: &Monitor, ch: &Channel, report: impl Fn(State)) -> Result<()> {
    if !local(path) {
        return Err(E_FAIL.into());
    }
    let create = factory()?;
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let id = GetCurrentThreadId();
        ch.thread.store(id, SeqCst);
        if ch.wanted.load(SeqCst) == FINISH {
            return Ok(());
        }
        let surface = Surface::create(m)?;
        let callback: IMFPMediaPlayerCallback = Callback(id).into();
        let mut raw = std::ptr::null_mut();
        create(PCWSTR::null(), false.into(), MFP_OPTION_FREE_THREADED_CALLBACK, callback.as_raw(), surface.0, &mut raw).ok()?;
        if raw.is_null() {
            return Err(E_FAIL.into());
        }
        let player = Player(IMFPMediaPlayer::from_raw(raw));
        let p = &player.0;
        let mut input = None;
        p.CreateMediaItemFromURL(&HSTRING::from(path.as_os_str()), true, 0, Some(&mut input))?;
        let item = input.ok_or(Error::from(E_FAIL))?;
        let mut has_video = BOOL::default();
        item.HasVideo(Some(&mut has_video), None)?;
        if !has_video.as_bool() {
            return Err(E_FAIL.into());
        }
        let mut audio = BOOL::default();
        item.HasAudio(None, Some(&mut audio))?;
        if ch.wanted.load(SeqCst) == FINISH {
            return Ok(());
        }
        p.SetMediaItem(&item)?;
        let mut ready = false;
        let mut active = false;
        let mut at_end = false;
        while ch.wanted.load(SeqCst) != FINISH {
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            if !IsWindow(Some(surface.0)).as_bool() {
                return Err(E_FAIL.into());
            }
            if msg.hwnd.0.is_null() && msg.message == EVENT {
                match MFP_EVENT_TYPE(msg.wParam.0 as i32) {
                    MFP_EVENT_TYPE_ERROR => return Err(E_FAIL.into()),
                    MFP_EVENT_TYPE_MEDIAITEM_SET => {
                        // Fail closed if the active audio track cannot be muted before playback.
                        if audio.as_bool() {
                            p.SetMute(true)?;
                        }
                        let mut size = SIZE::default();
                        p.GetNativeVideoSize(Some(&mut size), None)?;
                        if size.cx <= 0 || size.cy <= 0 {
                            return Err(E_FAIL.into());
                        }
                        let _ = p.SetVideoSourceRect(&crop((size.cx, size.cy), (m.w, m.h)));
                        let _ = p.SetAspectRatioMode(MFVideoARMode_None.0 as u32);
                        ready = true;
                        if ch.wanted.load(SeqCst) == PAUSE {
                            report(State::Paused);
                        }
                    }
                    MFP_EVENT_TYPE_PLAYBACK_ENDED => {
                        active = false;
                        at_end = true;
                    }
                    MFP_EVENT_TYPE_PLAY => {
                        surface.show()?;
                        let _ = p.UpdateVideo();
                        report(State::Playing);
                    }
                    MFP_EVENT_TYPE_PAUSE => report(State::Paused),
                    _ => {}
                }
            } else if !(msg.hwnd.0.is_null() && msg.message == COMMAND) {
                if msg.hwnd == surface.0 && msg.message == WM_PAINT && ready {
                    let _ = p.UpdateVideo();
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !ready {
                continue;
            }
            match ch.wanted.load(SeqCst) {
                START if !active => {
                    if at_end {
                        let zero = PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_I8, ..Default::default() }) } };
                        p.SetPosition(&MFP_POSITIONTYPE_100NS, &zero)?;
                        at_end = false;
                    }
                    p.Play()?;
                    active = true;
                }
                PAUSE if active => {
                    p.Pause()?;
                    active = false;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit test clip and an isolated interactive desktop required"]
    fn guest_play_loop_pause_resume_and_release() {
        use std::{sync::mpsc, time::Duration};
        let path = PathBuf::from(std::env::var_os("SMOOTH_TEST_MOVIE").expect("path to two-second test clip"));
        assert!(local(&path));
        let m = util::monitors().into_iter().next().unwrap();
        let (tx, rx) = mpsc::channel();
        let receive = |next| {
            let Status(generation, state) = rx.recv_timeout(Duration::from_secs(30)).unwrap();
            println!("movie {generation} {state:?}");
            assert_eq!(generation, 7);
            assert_eq!(state, next);
        };
        let player = Movie::new(
            path,
            m,
            false,
            7,
            Arc::new(move |x| {
                let _ = tx.send(x);
            }),
        );
        receive(State::Paused);
        player.show(true);
        receive(State::Playing);
        receive(State::Playing);
        player.show(false);
        receive(State::Paused);
        assert!(rx.recv_timeout(Duration::from_millis(650)).is_err());
        player.show(true);
        receive(State::Playing);
        let ch = player.channel.clone();
        drop(player);
        for _ in 0..200 {
            if ch.thread.load(SeqCst) == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("video worker did not leave");
    }
    #[test]
    fn crop_stays_centered_and_nonlocal_sources_are_rejected() {
        let wide = crop((3840, 1080), (1920, 1080));
        assert_eq!((wide.left, wide.right, wide.top, wide.bottom), (0.25, 0.75, 0., 1.));
        let high = crop((1920, 2160), (1920, 1080));
        assert_eq!((high.left, high.right, high.top, high.bottom), (0., 1., 0.25, 0.75));
        for text in [r"\\example\test.mp4", "https://example.org/bg.mp4", "file://test", "C:/sample.txt", "C:relative.mp4"] {
            assert!(!local(Path::new(text)));
        }
    }
}
