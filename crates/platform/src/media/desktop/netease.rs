//! Use the player's existing accessible controls. Launching cloudmusic.exe
//! with an Orpheus URL would restore its window and take foreground focus.
use super::{util, wins, Button, Desktop};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows::core::{w, IUnknown, Interface, GUID};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::STATE_SYSTEM_UNAVAILABLE;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, OBJID_CLIENT};

// While minimized, Chromium can reparent its render window into a hidden
// top-level widget. A browser belonging to any other process must be ignored.
fn renderers(host: HWND, pid: u32) -> Vec<HWND> {
    let mut views = Vec::new();
    unsafe {
        let mut add = |widget| {
            if wins::pid(widget) == pid {
                if let Ok(view) = FindWindowExW(Some(widget), None, w!("Chrome_RenderWidgetHostHWND"), None) {
                    if wins::pid(view) == pid {
                        views.push(view);
                    }
                }
            }
        };
        if let Ok(cef) = FindWindowExW(Some(host), None, w!("CefBrowserWindow"), None) {
            if let Ok(widget) = FindWindowExW(Some(cef), None, w!("Chrome_WidgetWin_0"), None) {
                add(widget);
            }
        }
        let mut after = None;
        while let Ok(widget) = FindWindowExW(None, after, w!("Chrome_WidgetWin_0"), None) {
            add(widget);
            after = Some(widget);
        }
    }
    views
}

pub(super) fn has_renderer(host: HWND, pid: u32) -> bool {
    !renderers(host, pid).is_empty()
}

fn accessible(view: HWND, id: u32) -> Option<IAccessible> {
    let mut raw = std::ptr::null_mut();
    unsafe {
        AccessibleObjectFromWindow(view, id, &IAccessible::IID, &mut raw).ok()?;
        (!raw.is_null()).then(|| IAccessible::from_raw(raw))
    }
}

// Cold Chromium documents can expose only a stub until an accessibility
// client queries the alert object and the IAccessible2 service.
fn document(view: HWND, deadline: Instant) -> Option<IAccessible> {
    let doc = accessible(view, OBJID_CLIENT.0 as u32)?;
    if unsafe { doc.accChildCount() }.ok()? > 0 {
        return Some(doc);
    }
    let _alert = accessible(view, 1);
    let child = VARIANT::from(0i32);
    unsafe {
        let _ = doc.get_accRole(&child);
        let _ = doc.get_accState(&child);
        if let Ok(provider) = doc.cast::<IServiceProvider>() {
            const IA2: GUID = GUID::from_u128(0xe89f726e_c4f4_4c19_bb19_b647d7fa8478);
            let mut raw = std::ptr::null_mut();
            let hr = (provider.vtable().QueryService)(provider.as_raw(), &IAccessible::IID, &IA2, &mut raw);
            if hr.is_ok() && !raw.is_null() {
                // QueryService transferred one reference. No IA2 methods are needed.
                drop(IUnknown::from_raw(raw));
            }
        }
        let _ = doc.get_accName(&child);
    }
    for _ in 0..6 {
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
        let current = accessible(view, OBJID_CLIENT.0 as u32)?;
        if unsafe { current.accChildCount() }.ok()? > 0 {
            return Some(current);
        }
    }
    None
}

fn children(node: &IAccessible) -> Vec<IAccessible> {
    let mut count = 0;
    unsafe {
        let size = node.accChildCount().unwrap_or_default();
        if !(1..=64).contains(&size) {
            return Vec::new();
        }
        let mut values = vec![VARIANT::default(); size as usize];
        if AccessibleChildren(node, 0, &mut values, &mut count).is_err() {
            return Vec::new();
        }
        values.iter().take(count as usize).filter_map(|v| IDispatch::try_from(v).ok()?.cast().ok()).collect()
    }
}

fn classify(label: &str) -> Option<Button> {
    match label.trim().to_ascii_lowercase().as_str() {
        "pre" | "prev" | "previous" | "上一首" | "上一曲" => Some(Button::Previous),
        "next" | "下一首" | "下一曲" => Some(Button::Next),
        "play" | "播放" => Some(Button::Play),
        "pause" | "暂停" | "暫停" => Some(Button::Pause),
        _ => None,
    }
}

fn button(node: &IAccessible) -> Option<Button> {
    let child = VARIANT::from(0i32);
    let role = unsafe { node.get_accRole(&child) }.ok()?;
    let role = u32::try_from(&role).ok()?;
    if !matches!(role, ROLE_SYSTEM_PUSHBUTTON | ROLE_SYSTEM_BUTTONMENU) {
        return None;
    }
    classify(&unsafe { node.get_accName(&child) }.ok()?.to_string())
}

// Only accept a complete transport row, never an isolated play button in
// a playlist. The centre button's name describes the action it will perform.
fn row(labels: &[Option<Button>]) -> Option<usize> {
    let mut found = labels.windows(3).enumerate().filter_map(|(i, group)| matches!(group, [Some(Button::Previous), Some(Button::Play | Button::Pause), Some(Button::Next)]).then_some(i));
    let index = found.next()?;
    found.next().is_none().then_some(index)
}

use crate::media::{Details, Mode};
#[derive(Default)]
struct Row {
    keys: Vec<IAccessible>,
    mode: Option<(IAccessible, Mode)>,
    progress: Option<(i32, i32, i32, f64)>,
}
fn name(node: &IAccessible) -> String {
    unsafe { node.get_accName(&VARIANT::from(0i32)) }.unwrap_or_default().to_string()
}
fn bounds(node: &IAccessible) -> Option<(i32, i32, i32, i32)> {
    let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
    unsafe { node.accLocation(&mut x, &mut y, &mut w, &mut h, &VARIANT::from(0i32)) }.ok()?;
    Some((x, y, w, h))
}
fn mode_name(s: &str) -> Option<Mode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "loop" | "listloop" | "列表循环" | "列表循環" => Some(Mode::List),
        "single" | "singleloop" | "loopone" | "oneloop" | "loop-single" | "单曲循环" | "單曲循環" => Some(Mode::One),
        "shuffle" | "random" | "随机播放" | "隨機播放" => Some(Mode::Shuffle),
        "order" | "sequence" | "sequential" | "顺序播放" | "順序播放" => Some(Mode::Order),
        "intelligence" | "heartbeat" | "心动模式" => Some(Mode::Smart),
        _ => None,
    }
}
fn mode_node(n: &IAccessible) -> Option<(IAccessible, Mode)> {
    let k = VARIANT::from(0i32);
    let mut node = n.clone();
    for _ in 0..3 {
        let r = unsafe { node.get_accRole(&k) }.ok()?;
        if matches!(u32::try_from(&r).ok()?, ROLE_SYSTEM_PUSHBUTTON | ROLE_SYSTEM_BUTTONMENU) {
            let m = mode_name(&name(&node))?;
            return Some((node, m));
        }
        let kids = children(&node);
        if kids.len() != 1 {
            break;
        }
        node = kids[0].clone();
    }
    None
}
fn rail(node: &IAccessible, origin: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, f64)> {
    let (x, y, w, h) = bounds(node)?;
    let (ox, oy, width, height) = origin;
    let (left, top) = (x.checked_sub(ox)?, y.checked_sub(oy)?);
    if !(120..=16384).contains(&w) || !(1..=24).contains(&h) || left < 0 || top < 0 || left.checked_add(w)? > width || top.checked_add(h)? > height || height - top > 300 {
        return None;
    }
    // Playing versions can hide the thumb. The last fill follows playback,
    // while an earlier, longer fill can represent only buffered data.
    let kids = children(node);
    let mut fill = None;
    let mut thumb = None;
    for n in kids.iter().skip(2) {
        let Some((a, b, c, d)) = bounds(n) else { continue };
        let pos = a.checked_sub(x)?;
        if b != y || d != h || !(0..=w).contains(&pos) {
            continue;
        }
        if pos == 0 && (0..=w).contains(&c) {
            fill = Some(c as f64 / w as f64);
        } else if (1..=16).contains(&c) {
            thumb = Some((pos as f64 + c as f64 / 2.) / w as f64);
        }
    }
    let fraction = thumb.or(fill)?;
    Some((left, top + h / 2, w, fraction.min(1.)))
}
fn controls(root: IAccessible, deadline: Instant, seek: bool) -> Option<Row> {
    let origin = seek.then(|| bounds(&root)).flatten();
    let mut todo = VecDeque::from([(root, 0, None::<IAccessible>)]);
    let mut remaining = 900usize;
    while let Some((node, depth, progress)) = todo.pop_front() {
        if Instant::now() >= deadline {
            return None;
        }
        if depth > 17 {
            continue;
        }
        let kids = children(&node);
        remaining = remaining.checked_sub(kids.len())?;
        if kids.len() >= 3 {
            let labels = kids.iter().map(button).collect::<Vec<_>>();
            if let Some(i) = row(&labels) {
                let mode = i.checked_sub(1).and_then(|n| mode_node(&kids[n]));
                let progress = progress.filter(|n| matches!(name(n).as_str(), "播放进度调节" | "播放進度調節" | "Playback progress")).and_then(|n| rail(&n, origin?));
                return Some(Row { keys: kids[i..i + 3].to_vec(), mode, progress });
            }
        }
        // Only use the named rail immediately preceding the verified footer.
        let mut before = None;
        for n in kids {
            let prev = if seek { before.replace(n.clone()) } else { None };
            todo.push_back((n, depth + 1, prev));
        }
    }
    None
}

#[derive(Debug, PartialEq)]
enum Action {
    Press(usize),
    AlreadySet,
}

fn resolve(want: Button, middle: Button) -> Action {
    match want {
        Button::Previous => Action::Press(0),
        Button::Next => Action::Press(2),
        _ if want == middle => Action::Press(1),
        _ => Action::AlreadySet,
    }
}

#[derive(Clone, Copy)]
pub(in crate::media) enum Op {
    Read,
    Press(Button),
    Seek(f64),
    Mode,
}

// MSAA bounds are physical pixels. Ask for the renderer's client rectangle
// in the DPI context it uses for its own mouse messages, even when minimized.
fn client_size(view: HWND) -> Option<(i32, i32)> {
    use windows::Win32::UI::{HiDpi::*, WindowsAndMessaging::GetClientRect};
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe {
        let original = SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(view));
        if original.0.is_null() {
            return None;
        }
        let result = GetClientRect(view, &mut r);
        let _ = SetThreadDpiAwarenessContext(original);
        result.ok()?;
    }
    Some((r.right, r.bottom))
}

fn seek_point(x: i32, y: i32, w: i32, width: i32, height: i32, value: f64) -> Option<i32> {
    if !(0.0..=1.0).contains(&value) || x < 0 || y < 0 || !(120..=16384).contains(&w) || x.checked_add(w)? > width.min(32767) || y >= height.min(32768) {
        return None;
    }
    let px = x + ((w - 1) as f64 * value).round() as i32;
    Some((y << 16) | px)
}
fn run(player: &Desktop, op: Op, deadline: Instant) -> Option<Details> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP};
    let host = player.target()?;
    for view in renderers(host, player.pid) {
        let Some(found) = document(view, deadline).and_then(|doc| controls(doc, deadline, matches!(op, Op::Seek(_)))) else { continue };
        if player.target() != Some(host) || !renderers(host, player.pid).contains(&view) || Instant::now() >= deadline {
            return None;
        }
        let labels = found.keys.iter().map(button).collect::<Vec<_>>();
        row(&labels)?;
        let progress = found.progress.and_then(|(x, y, w, f)| {
            let (width, height) = client_size(view)?;
            seek_point(x, y, w, width, height, f)?;
            Some((x, y, w, width, height, f))
        });
        let snapshot = Details { mode: found.mode.as_ref().map(|(_, m)| *m), fraction: progress.map(|p| p.5), ..Default::default() };
        let key = match op {
            Op::Read => return Some(snapshot),
            Op::Mode => found.mode.as_ref().map(|p| &p.0)?,
            Op::Press(want) => {
                let Action::Press(i) = resolve(want, labels[1]?) else { return Some(snapshot) };
                &found.keys[i]
            }
            Op::Seek(value) => {
                if !(0.0..=1.0).contains(&value) {
                    return None;
                }
                let (x, y, w, width, height, _) = progress?;
                let at = LPARAM(seek_point(x, y, w, width, height, value)? as isize);
                let (title, artist) = super::metadata(player.track.desktop?, &crate::wins::title(player.window))?;
                if player.track.title != title || player.track.artist != artist || Instant::now() >= deadline {
                    return None;
                }
                // CEF exposes this as a group, not a writable range. Address the renderer directly.
                unsafe {
                    PostMessageW(Some(view), WM_LBUTTONDOWN, WPARAM(1), at).ok()?;
                    PostMessageW(Some(view), WM_LBUTTONUP, WPARAM(0), at).ok()?;
                }
                return Some(snapshot);
            }
        };
        let child = VARIANT::from(0i32);
        let state = unsafe { key.get_accState(&child) }.ok()?;
        if u32::try_from(&state).ok()? & STATE_SYSTEM_UNAVAILABLE.0 != 0 || Instant::now() >= deadline {
            return None;
        }
        unsafe { key.accDoDefaultAction(&child) }.ok()?;
        return Some(snapshot);
    }
    None
}

// An unresponsive external COM provider must not stall the media loop or
// accumulate workers. The deadline also prevents stale clicks after timeout.
static BUSY: AtomicBool = AtomicBool::new(false);
struct Permit;
impl Drop for Permit {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

pub(super) fn request(player: &Desktop, op: Op) -> Option<Details> {
    if BUSY.swap(true, Ordering::Acquire) {
        return None;
    }
    let permit = Permit;
    let player = player.clone();
    let deadline = Instant::now() + Duration::from_secs(2);
    let (tx, rx) = mpsc::sync_channel(1);
    util::thread("music-buttons", move || {
        let ok = run(&player, op, deadline);
        drop(permit);
        let _ = tx.send(ok);
    });
    rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seek_stays_on_the_verified_rail() {
        assert_eq!(seek_point(20, 10, 201, 300, 100, 0.), Some((10 << 16) | 20));
        assert_eq!(seek_point(20, 10, 201, 300, 100, 1.), Some((10 << 16) | 220));
        assert_eq!(seek_point(20, 10, 201, 300, 100, 0.5), Some((10 << 16) | 120));
        for v in [f64::NAN, 1.01, -0.2] {
            assert!(seek_point(20, 10, 201, 300, 100, v).is_none());
        }
        assert!(seek_point(20, 10, 201, 200, 100, 0.5).is_none());
        assert!(seek_point(20, 10, 201, 300, 10, 0.5).is_none());
        assert!(seek_point(i32::MAX, 10, 201, 300, 100, 0.5).is_none());
    }
    #[test]
    fn playback_modes_require_a_known_label() {
        assert_eq!(mode_name("loop"), Some(Mode::List));
        assert_eq!(mode_name("单曲循环"), Some(Mode::One));
        assert_eq!(mode_name("shuffle"), Some(Mode::Shuffle));
        assert_eq!(mode_name("playlist"), None);
    }
    #[test]
    fn exact_control_names_only() {
        assert_eq!(classify(" pre "), Some(Button::Previous));
        assert_eq!(classify("Play"), Some(Button::Play));
        assert_eq!(classify("pause"), Some(Button::Pause));
        assert_eq!(classify("下一首"), Some(Button::Next));
        for other in ["", "playlist", "player-mode", "play all", "preview", "next page", "播放全部"] {
            assert_eq!(classify(other), None);
        }
    }

    #[test]
    fn requires_one_contiguous_transport_row() {
        let find = |names: &[&str]| row(&names.iter().map(|s| classify(s)).collect::<Vec<_>>());
        assert_eq!(find(&["player-mode", "pre", "pause", "next", "playlist"]), Some(1));
        assert_eq!(find(&["上一首", "播放", "下一首"]), Some(0));
        assert_eq!(find(&["play"]), None);
        assert_eq!(find(&["pre", "playlist", "next"]), None);
        assert_eq!(find(&["next", "play", "pre"]), None);
        assert_eq!(find(&["pre", "play", "next", "pre", "pause", "next"]), None);
    }

    #[test]
    fn repeated_play_or_pause_must_not_toggle_back() {
        for middle in [Button::Pause, Button::Play] {
            assert_eq!(resolve(Button::Previous, middle), Action::Press(0));
            assert_eq!(resolve(Button::Next, middle), Action::Press(2));
            assert_eq!(resolve(middle, middle), Action::Press(1));
        }
        assert_eq!(resolve(Button::Play, Button::Pause), Action::AlreadySet);
        assert_eq!(resolve(Button::Pause, Button::Play), Action::AlreadySet);
    }

    #[test]
    #[ignore = "requires a running Cloud Music desktop player; discovers controls without pressing them"]
    fn finds_live_transport_without_activating_the_player() {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
        let players = super::super::scan(&[]);
        let player = players.iter().find(|p| p.track.desktop_target.is_some()).expect("no NetEase window");
        let host = player.target().unwrap();
        let snapshot = || unsafe { (GetForegroundWindow(), IsIconic(host).as_bool(), IsWindowVisible(host).as_bool()) };
        let before = snapshot();
        let details = request(player, Op::Read).expect("verified NetEase row");
        eprintln!("mode {:?}, progress available {}, seconds {:?}", details.mode, details.fraction.is_some(), crate::media::artwork::duration(&player.track));
        let deadline = Instant::now() + Duration::from_secs(2);
        let found = renderers(host, player.pid).into_iter().any(|view| {
            let Some(row) = document(view, deadline).and_then(|doc| controls(doc, deadline, true)) else { return false };
            if let Some((x, y, w, f)) = row.progress {
                let (width, height) = client_size(view).unwrap();
                for value in [0., 0.5, 1., f] {
                    assert!(seek_point(x, y, w, width, height, value).is_some(), "progress outside the renderer");
                }
            }
            true
        });
        let after = snapshot();
        unsafe { CoUninitialize() };
        assert!(found, "no transport row");
        assert_eq!(before, after);
    }
}
