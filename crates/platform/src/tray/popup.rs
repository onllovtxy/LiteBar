//! Some tray clients create their own borderless window at the cursor
//! instead of asking TrackPopupMenu to fit it to the monitor.
use crate::{util, wins};
use std::time::Duration;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn position(area: RECT, r: RECT, x: i32, y: i32, gap: i32) -> Option<(i32, i32)> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 48 || h < 32 || w > (area.right - area.left) * 2 / 3 || h > area.bottom - area.top {
        return None;
    }
    // A normal app window or a popup on another monitor is not ours to move.
    if x < r.left - gap * 8 || x > r.right + gap * 8 || y < r.top - gap * 8 || y > r.bottom + gap * 8 {
        return None;
    }
    if r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom {
        return None;
    }
    let top = if r.bottom > area.bottom {
        y - gap - h
    } else if r.top < area.top {
        y + gap
    } else {
        r.top
    };
    Some((r.left.clamp(area.left, area.right - w), top.clamp(area.top, area.bottom - h)))
}

fn menu_style(style: WINDOW_STYLE, class: &str, r: RECT, dpi: u32) -> bool {
    if style.contains(WS_CHILD) {
        return false;
    }
    // QQ NT uses a captioned, non-resizable Chromium tool window (0x14c20000).
    // Limit this exception to narrow transient windows close to the click.
    let chromium = class.starts_with("Chrome_WidgetWin_") && !style.contains(WS_THICKFRAME) && r.right - r.left <= (420 * dpi / 96) as i32 && r.bottom - r.top > (r.right - r.left) / 2;
    chromium || style.contains(WS_POPUP) && !style.contains(WS_CAPTION)
}

pub(super) fn windows(pid: u32) -> Vec<isize> {
    unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let (pid, out) = &mut *(l.0 as *mut (u32, Vec<isize>));
            if wins::pid(h) == *pid && IsWindowVisible(h).as_bool() {
                out.push(util::id(h));
            }
        }
        true.into()
    }
    let mut state = (pid, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut state as *mut _ as isize));
    }
    state.1
}

pub(super) fn watch(pid: u32, x: i32, y: i32) {
    let before = windows(pid);
    util::thread("tray-placement", move || unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        for delay in [25, 45, 80, 130, 210, 310, 420] {
            std::thread::sleep(Duration::from_millis(delay));
            for id in windows(pid) {
                if before.contains(&id) {
                    continue;
                }
                let h = util::hwnd(id);
                let style = WINDOW_STYLE(GetWindowLongW(h, GWL_STYLE) as u32);
                if IsIconic(h).as_bool() || IsZoomed(h).as_bool() {
                    continue;
                }
                let mut r = RECT::default();
                if GetWindowRect(h, &mut r).is_err() {
                    continue;
                }
                let dpi = windows::Win32::UI::HiDpi::GetDpiForWindow(h).max(96);
                let mut class = [0u16; 96];
                GetClassNameW(h, &mut class);
                if !menu_style(style, &util::text(&class), r, dpi) {
                    continue;
                }
                let gap = (dpi / 12) as i32;
                if let Some((left, top)) = position(info.rcWork, r, x, y, gap) {
                    let _ = SetWindowPos(h, None, left, top, 0, 0, SWP_ASYNCWINDOWPOS | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }
    #[test]
    fn qq_nt_at_125_percent() {
        let monitor = r(0, 0, 2560, 1440);
        let menu = r(1945, 1275, 2128, 1895);
        assert!(menu_style(WINDOW_STYLE(0x14c20000), "Chrome_WidgetWin_1", menu, 120));
        assert!(!menu_style(WINDOW_STYLE(0x14c20000) | WS_THICKFRAME, "Chrome_WidgetWin_1", menu, 120));
        assert_eq!(position(monitor, menu, 1945, 1275, 10), Some((1945, 645)));
    }
    #[test]
    fn bottom_corner_and_negative_monitor() {
        let a = r(-1920, -200, 0, 840);
        assert_eq!(position(a, r(-100, 810, 160, 1260), -100, 810, 12), Some((-260, 348)));
        assert_eq!(position(a, r(-500, 60, -200, 550), -400, 540, 8), None);
        assert_eq!(position(a, r(500, 810, 760, 1260), -100, 810, 12), None);
        assert_eq!(position(a, r(-800, -340, -580, -187), -600, -190, 8), Some((-800, -182)));
    }
}
