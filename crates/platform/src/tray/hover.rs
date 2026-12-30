//! 只把悬停通知交给图标所属的应用，预览的内容和操作由应用自己负责。
use super::*;

/// 一次悬停始终对应同一个回调窗口，托盘列表刷新后不能按原来的下标发送关闭消息。
pub struct Hover {
    icon: Icon,
    pid: u32,
    place: RECT,
    pointer: (i32, i32),
    before: Vec<isize>,
    opened: bool,
}

impl Hover {
    pub fn begin(icon: &Icon, x: i32, y: i32, place: RECT) -> Option<Self> {
        let pid = owner_pid(icon);
        if icon.callback == 0 || pid == 0 {
            return None;
        }
        // 有些客户端收到第一次移动就会弹窗，并立刻查询图标位置。悬停不授予前台权限。
        // 只排除原先就在图标附近的窗口。客户端也可能把已有的浮窗从屏幕外移回来。
        let before = popup::windows(pid).into_iter().filter(|&w| beside_icon(place, w)).collect();
        let hover = Self { icon: icon.clone(), pid, place, pointer: (x, y), before, opened: false };
        *HOVERED.lock().unwrap() = Some(Anchor::new(icon, place));
        notify(icon, WM_MOUSEMOVE, x, y).then(|| {
            notify(icon, WM_MOUSEHOVER, x, y);
            hover
        })
    }

    /// 图标闪烁及提示文字变化不打断悬停，窗口、回调和协议变化则需要重新开始。
    pub fn is_for(&self, i: &Icon) -> bool {
        let a = &self.icon;
        (a.hwnd, a.uid, a.guid, a.callback, a.version, a.show_tip) == (i.hwnd, i.uid, i.guid, i.callback, i.version, i.show_tip) && owner_pid(i) == self.pid
    }

    pub fn at(&self, place: RECT) -> bool {
        self.place == place
    }

    pub fn moved(&mut self, x: i32, y: i32) {
        if self.pointer != (x, y) && owner_pid(&self.icon) == self.pid {
            self.pointer = (x, y);
            notify(&self.icon, WM_MOUSEMOVE, x, y);
        }
    }

    /// 成功发送只说明应用收到请求，仍要给异步创建的预览留出时间。
    pub fn open(&mut self) -> bool {
        if self.opened || self.icon.version < NOTIFYICON_VERSION_4 || self.icon.show_tip || owner_pid(&self.icon) != self.pid {
            return false;
        }
        self.opened = notify(&self.icon, NIN_POPUPOPEN, self.pointer.0, self.pointer.1);
        self.opened
    }

    /// 只认悬停后出现在图标附近的同进程窗口，避免误认已打开的聊天主窗口。
    fn preview(&self, window: isize) -> bool {
        !self.before.contains(&window) && beside_icon(self.place, window)
    }

    pub fn popup_visible(&self) -> bool {
        popup::windows(self.pid).into_iter().any(|w| self.preview(w))
    }

    /// 光标进入预览后，任务栏收不到移动事件。只在这段时间检查光标所在的顶层窗口。
    pub fn over_popup(&self) -> bool {
        let (x, y) = crate::util::cursor();
        let root = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        crate::wins::pid(root) == self.pid && self.preview(id(root))
    }
}

fn beside_icon(icon: RECT, window: isize) -> bool {
    let mut bounds = RECT::default();
    crate::wins::visible(window) && unsafe { GetWindowRect(hwnd(window), &mut bounds) }.is_ok() && near(icon, bounds)
}

/// 给浮窗阴影和任务栏边距留出两个图标的间距，随显示器缩放。
fn near(icon: RECT, window: RECT) -> bool {
    let gap = (icon.right - icon.left).max(icon.bottom - icon.top) * 2;
    window.right >= icon.left - gap && window.left <= icon.right + gap && window.bottom >= icon.top - gap && window.top <= icon.bottom + gap
}

impl Drop for Hover {
    fn drop(&mut self) {
        // 只为已打开的预览配对发送关闭通知，防止窗口句柄被其他进程复用。
        if owner_pid(&self.icon) == self.pid {
            notify(&self.icon, WM_MOUSELEAVE, self.pointer.0, self.pointer.1);
        }
        if self.opened && owner_pid(&self.icon) == self.pid {
            notify(&self.icon, NIN_POPUPCLOSE, self.pointer.0, self.pointer.1);
        }
        *HOVERED.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_must_be_near_its_icon() {
        let icon = RECT { left: -320, top: 1000, right: -280, bottom: 1040 };
        assert!(near(icon, RECT { left: -450, top: 600, right: -150, bottom: 984 }));
        assert!(near(icon, RECT { left: -460, top: 1060, right: -160, bottom: 1300 }));
        assert!(!near(icon, RECT { left: 100, top: 600, right: 380, bottom: 980 }));
        assert!(!near(icon, RECT { left: -460, top: 200, right: -160, bottom: 610 }));
    }
}
