use smooth_core::config::{Feel, Scroll};
use smooth_core::scroll::{Turn, Wheel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{Owned, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const OURS: usize = 0x554D_5343;
const LOCK: &str = r"Local\SmoothScrollSingleInstanceMutex";
const ASK_AGAIN: Duration = Duration::from_secs(1);

const KNOWN: Duration = Duration::from_secs(30);
const MOST_KNOWN: usize = 64;
const MEASURED: Duration = Duration::from_secs(10);
const LINES: u32 = 3;
const HZ: u32 = 60;

const PHASE: f64 = 0.75;
const TOO_SOON: f64 = 0.75;
const REGULAR: std::ops::RangeInclusive<f64> = 0.65..=1.45;
const STEP: std::ops::RangeInclusive<f64> = 0.0001..=0.05;
const SPIN: Duration = Duration::from_micros(1200);
const RETRY: Duration = Duration::from_secs(2);

static WAITING: AtomicBool = AtomicBool::new(false);
static HOOKED: Mutex<Option<Hooked>> = Mutex::new(None);
thread_local!(static SHARED: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) });

struct Hooked {
    shared: Arc<Shared>,
    thread: std::thread::JoinHandle<()>,
}

struct Shared {
    run: Mutex<Run>,
    wake: Condvar,
}

struct Run {
    conf: Arc<Scroll>,
    known: HashMap<u32, (Option<Arc<Feel>>, Instant)>,
    wheel: Wheel,
    pid: u32,
    feel: Arc<Feel>,
    monitor: isize,
    hz: u32,
    lines: u32,
    measured: Option<Instant>,
    trying: Option<Arc<Feel>>,
    quit: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn waiting() -> bool {
    WAITING.load(Relaxed)
}

pub fn start(c: &Scroll) {
    let mut hooked = lock(&HOOKED);
    if let Some(h) = hooked.as_ref().filter(|h| !h.thread.is_finished()) {
        let mut r = lock(&h.shared.run);
        r.conf = Arc::new(c.clone());
        r.known.clear();
        return;
    }
    let run = Run {
        conf: Arc::new(c.clone()),
        known: HashMap::new(),
        wheel: Wheel::default(),
        pid: 0,
        feel: Arc::new(c.feel.clone()),
        monitor: 0,
        hz: HZ,
        lines: LINES,
        measured: None,
        trying: None,
        quit: false,
    };
    let shared = Arc::new(Shared { run: Mutex::new(run), wake: Condvar::new() });
    let s = shared.clone();
    match std::thread::Builder::new().name("wheel".into()).stack_size(512 * 1024).spawn(move || listen(s)) {
        Ok(thread) => *hooked = Some(Hooked { shared, thread }),
        Err(e) => eprintln!("cannot start a thread: {e}"),
    }
}

pub fn try_here(f: Option<&Feel>) {
    if let Some(h) = lock(&HOOKED).as_ref() {
        lock(&h.shared.run).trying = f.cloned().map(Arc::new);
    }
}

pub fn stop() {
    let Some(h) = lock(&HOOKED).take() else { return };
    let mut r = lock(&h.shared.run);
    r.quit = true;
    r.wheel.stop();
    drop(r);
    h.shared.wake.notify_all();
    unsafe {
        let _ = PostThreadMessageW(GetThreadId(HANDLE(h.thread.as_raw_handle())), WM_QUIT, WPARAM(0), LPARAM(0));
    }
    let _ = h.thread.join();
}

fn alone(s: &Shared) -> Option<Owned<HANDLE>> {
    loop {
        if let Some(o) = own() {
            WAITING.store(false, Relaxed);
            return Some(o);
        }
        WAITING.store(true, Relaxed);
        if s.wake.wait_timeout_while(lock(&s.run), ASK_AGAIN, |r| !r.quit).map_or(true, |(r, _)| r.quit) {
            WAITING.store(false, Relaxed);
            return None;
        }
    }
}

fn own() -> Option<Owned<HANDLE>> {
    unsafe {
        let h = Owned::new(CreateMutexW(None, false, &HSTRING::from(LOCK)).ok()?);
        (GetLastError() != ERROR_ALREADY_EXISTS).then_some(h)
    }
}

fn listen(s: Arc<Shared>) {
    let Some(_alone) = alone(&s) else { return };
    let steps = s.clone();
    crate::util::thread("glide", move || glide(&steps));
    SHARED.set(Some(s.clone()));
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0) else { return };
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
        if !lock(&s.run).quit {
            while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        }
        let _ = UnhookWindowsHookEx(h);
    }
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let what = w.0 as u32;
        if code == HC_ACTION as i32 && what != WM_MOUSEMOVE {
            let m = &*(l.0 as *const MSLLHOOKSTRUCT);
            if m.dwExtraInfo as u32 != OURS as u32 {
                let taken = SHARED.with_borrow(|s| s.as_ref().is_some_and(|s| s.heard(what, m)));
                if taken {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(k.0 as i32) < 0 }
}
fn meant_otherwise() -> bool {
    [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(held)
}
fn owner_at(p: POINT) -> u32 {
    let mut pid = 0;
    unsafe {
        let h = WindowFromPoint(p);
        let root = GetAncestor(h, GA_ROOT);
        GetWindowThreadProcessId(if root.is_invalid() { h } else { root }, Some(&mut pid));
    }
    pid
}
fn owner_here() -> u32 {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.map_or(0, |_| owner_at(p))
}

impl Shared {
    fn heard(&self, what: u32, m: &MSLLHOOKSTRUCT) -> bool {
        match what {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                lock(&self.run).wheel.stop();
                false
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let delta = (m.mouseData >> 16) as i16 as i32;
                if delta == 0 || meant_otherwise() {
                    lock(&self.run).wheel.stop();
                    return false;
                }
                let pid = owner_at(m.pt);
                let mut r = lock(&self.run);
                let Some(feel) = r.feel_in(pid) else {
                    r.wheel.stop();
                    return false;
                };
                if r.pid != pid {
                    r.wheel.stop();
                    r.pid = pid;
                }
                r.feel = feel;
                r.measure(m.pt);
                let turn = Turn { delta, sideways: what == WM_MOUSEHWHEEL, shift: held(VK_SHIFT) };
                let (conf, feel, lines) = (r.conf.clone(), r.feel.clone(), r.lines);
                r.wheel.turn(turn, lines, Instant::now(), &conf, &feel);
                drop(r);
                self.wake.notify_all();
                true
            }
            _ => false,
        }
    }
}

impl Run {
    fn feel_in(&mut self, pid: u32) -> Option<Arc<Feel>> {
        if pid == std::process::id() {
            return self.trying.clone();
        }
        if let Some((f, _)) = self.known.get(&pid).filter(|k| k.1.elapsed() < KNOWN) {
            return f.clone();
        }
        let other = pid != 0 && !crate::wins::elevated(pid);
        let feel = other.then(|| crate::util::process_path(pid)).flatten().and_then(|p| self.conf.feel_in(&p).cloned()).map(Arc::new);
        if self.known.len() >= MOST_KNOWN {
            self.known.clear();
        }
        self.known.insert(pid, (feel.clone(), Instant::now()));
        feel
    }
    fn measure(&mut self, p: POINT) {
        let m = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) };
        if self.monitor == m.0 as isize && self.measured.is_some_and(|t| t.elapsed() < MEASURED) {
            return;
        }
        (self.monitor, self.measured) = (m.0 as isize, Some(Instant::now()));
        self.hz = refresh_rate(m).unwrap_or(HZ);
        let mut lines = 0u32;
        let ok = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines as *mut _ as _), Default::default()) }.is_ok();
        self.lines = if ok && (1..=100).contains(&lines) { lines } else { LINES };
    }
}

fn refresh_rate(m: HMONITOR) -> Option<u32> {
    unsafe {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
        let ok = GetMonitorInfoW(m, &mut i.monitorInfo).as_bool() && EnumDisplaySettingsW(windows::core::PCWSTR(i.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut d).as_bool();
        (ok && d.dmDisplayFrequency > 1).then(|| d.dmDisplayFrequency.clamp(30, 500))
    }
}

fn glide(s: &Shared) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let mut pace = Pace::default();
    loop {
        let r = s.wake.wait_while(lock(&s.run), |r| !r.quit && !r.wheel.moving()).unwrap_or_else(PoisonError::into_inner);
        if r.quit {
            return;
        }
        drop(r);
        let (mut last, mut first) = (Instant::now(), true);
        loop {
            let (monitor, period) = {
                let r = lock(&s.run);
                (r.monitor, Duration::from_secs(1) / r.hz)
            };
            let in_time = pace.next(monitor, last + period, period, first);
            let now = Instant::now();
            let (took, usual) = ((now - last).as_secs_f64(), period.as_secs_f64());
            let dt = if in_time && (first || REGULAR.contains(&(took / usual))) { usual } else { took.clamp(*STEP.start(), *STEP.end()) };
            (last, first) = (now, false);

            let (here, shift, otherwise) = (owner_here(), held(VK_SHIFT), meant_otherwise());
            let mut r = lock(&s.run);
            if otherwise || here != r.pid {
                r.wheel.stop();
            }
            let (conf, feel, lines) = (r.conf.clone(), r.feel.clone(), r.lines);
            let (up, side) = r.wheel.step(dt, shift, lines, &conf, &feel);
            let on = r.wheel.moving() && !r.quit;
            drop(r);
            send(up, side);
            if !on {
                break;
            }
        }
    }
}

fn send(up: i32, side: i32) {
    let step = |delta: i32, dw_flags| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { mouseData: delta as u32, dwFlags: dw_flags, dwExtraInfo: OURS, ..Default::default() } } };
    let v: Vec<INPUT> = [(up, MOUSEEVENTF_WHEEL), (side, MOUSEEVENTF_HWHEEL)].into_iter().filter(|x| x.0 != 0).map(|(d, f)| step(d, f)).collect();
    if !v.is_empty() {
        unsafe { SendInput(&v, size_of::<INPUT>() as i32) };
    }
}

#[derive(Default)]
struct Pace {
    timer: Option<Owned<HANDLE>>,
    outputs: HashMap<isize, IDXGIOutput>,
    failed: Option<Instant>,
    last: Option<(isize, Instant)>,
}
impl Pace {
    fn next(&mut self, monitor: isize, due: Instant, period: Duration, first: bool) -> bool {
        for _ in 0..if first { 2 } else { 1 } {
            let Some(o) = self.output(monitor) else { break };
            if unsafe { o.WaitForVBlank() }.is_err() {
                self.outputs.clear();
                break;
            }
            let now = Instant::now();
            if !self.last.is_some_and(|(m, at)| m == monitor && now - at < period.mul_f64(TOO_SOON)) {
                self.last = Some((monitor, now));
                self.until(now + period.mul_f64(PHASE));
                return true;
            }
        }
        self.until(due);
        false
    }
    fn output(&mut self, monitor: isize) -> Option<IDXGIOutput> {
        if !self.outputs.contains_key(&monitor) && self.failed.is_none_or(|t| t.elapsed() > RETRY) {
            self.outputs = outputs().unwrap_or_default();
            self.failed = (!self.outputs.contains_key(&monitor)).then(Instant::now);
        }
        self.outputs.get(&monitor).cloned()
    }
    fn until(&mut self, due: Instant) {
        let sleep = due.saturating_duration_since(Instant::now()).saturating_sub(SPIN);
        if !sleep.is_zero() {
            if self.timer.is_none() {
                self.timer = unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }.ok().map(|h| unsafe { Owned::new(h) });
            }
            let ticks = -((sleep.as_nanos() / 100) as i64);
            match &self.timer {
                Some(t) if unsafe { SetWaitableTimer(**t, &ticks, 0, None, None, false) }.is_ok() => unsafe {
                    WaitForSingleObject(**t, INFINITE);
                },
                _ => std::thread::sleep(sleep),
            }
        }
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }
}

fn outputs() -> windows::core::Result<HashMap<isize, IDXGIOutput>> {
    let mut found = HashMap::new();
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in (0..).map_while(|n| f.EnumAdapters1(n).ok()) {
            for o in (0..).map_while(|n| a.EnumOutputs(n).ok()) {
                if let Some(d) = o.GetDesc().ok().filter(|d| d.AttachedToDesktop.as_bool()) {
                    found.insert(d.Monitor.0 as isize, o);
                }
            }
        }
    }
    Ok(found)
}
