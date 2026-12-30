use super::*;

const CALLBACK: u32 = WM_APP + 1;
const UID: u32 = 7;

thread_local! {
    static MESSAGES: RefCell<Vec<(usize, isize)>> = const { RefCell::new(Vec::new()) };
}

// 同线程发送的消息会直接进入窗口过程，按收到的顺序记录原始参数。
unsafe extern "system" fn record(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == CALLBACK {
        MESSAGES.with(|messages| messages.borrow_mut().push((w.0, l.0)));
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}

#[test]
fn hover_callbacks() {
    let _guard = TEST_HOVER.lock().unwrap();
    let class = w!("SmoothU.HoverTest");
    let instance = unsafe { GetModuleHandleW(None) }.expect("无法获取测试模块句柄").into();
    let window = unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(record), hInstance: instance, lpszClassName: class, ..Default::default() };
        assert_ne!(RegisterClassW(&wc), 0, "无法注册测试窗口类");
        CreateWindowExW(Default::default(), class, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None).expect("无法创建消息窗口")
    };

    // 负横坐标模拟主屏左侧的显示器，旧协议只传图标编号和消息。
    let place = RECT { left: -20, top: 0, right: 0, bottom: 20 };
    let mut results = Vec::new();
    for (version, show_tip) in [(NOTIFYICON_VERSION_4, false), (NOTIFYICON_VERSION, false), (NOTIFYICON_VERSION_4, true)] {
        let icon = Icon { hwnd: id(window), uid: UID, callback: CALLBACK, version, show_tip, ..Default::default() };
        let mut hover = Hover::begin(&icon, -10, 8, place).expect("悬停初始化失败");
        assert_eq!(HOVERED.lock().unwrap().as_ref().map(|a| a.place), Some(place));
        assert!(hover.is_for(&Icon { tip: "新状态".into(), ..icon.clone() }));
        assert!(!hover.is_for(&Icon { uid: UID + 1, ..icon }));
        hover.moved(-10, 8);
        hover.moved(-9, 9);
        let opened = hover.open();
        let repeated = hover.open();
        drop(hover);
        assert!(HOVERED.lock().unwrap().is_none());
        results.push((opened, repeated, MESSAGES.with(|messages| messages.take())));
    }
    // 快速划过图标时不请求预览，也不应凭空发出关闭消息。
    let icon = Icon { hwnd: id(window), uid: UID, callback: CALLBACK, version: NOTIFYICON_VERSION_4, ..Default::default() };
    drop(Hover::begin(&icon, -10, 8, place));
    let passed = MESSAGES.with(|messages| messages.take());
    unsafe {
        DestroyWindow(window).expect("无法销毁消息窗口");
        UnregisterClassW(class, Some(instance)).expect("无法注销测试窗口类");
    }

    let modern = |point, msg| (point, ((UID << 16) | msg) as isize);
    let moves = vec![modern(0x0008_fff6, WM_MOUSEMOVE), modern(0x0008_fff6, WM_MOUSEHOVER), modern(0x0009_fff7, WM_MOUSEMOVE)];
    assert_eq!(passed, [moves[0], moves[1], modern(0x0008_fff6, WM_MOUSELEAVE)]);
    let mut popup = moves.clone();
    popup.push(modern(0x0009_fff7, NIN_POPUPOPEN));
    popup.push(modern(0x0009_fff7, WM_MOUSELEAVE));
    popup.push(modern(0x0009_fff7, NIN_POPUPCLOSE));
    assert_eq!(results[0], (true, false, popup), "新版协议应只打开和关闭一次预览");
    let legacy = [WM_MOUSEMOVE, WM_MOUSEHOVER, WM_MOUSEMOVE, WM_MOUSELEAVE].map(|m| (UID as usize, m as isize)).to_vec();
    let mut moves = moves;
    moves.push(modern(0x0009_fff7, WM_MOUSELEAVE));
    assert_eq!(results[1], (false, false, legacy), "旧版协议应只发送两次移动消息");
    assert_eq!(results[2], (false, false, moves), "要求显示提示文字时应只发送移动消息");
}
