//! Some desktop messengers use FlashWindowEx or blink their tray icon instead
//! of posting a Windows toast. Never read conversations or display raw tips.
use super::*;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

pub(crate) fn messenger(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "qq" | "qqnt" => "QQ",
        "wechat" | "weixin" | "微信" => "微信",
        "dingtalk" | "dingding" | "钉钉" => "钉钉",
        "wxwork" | "wecom" | "企业微信" => "企业微信",
        "tim" => "TIM",
        "feishu" | "飞书" => "飞书",
        _ => return None,
    })
}
fn unread(s: &str) -> bool {
    let s = s.to_lowercase();
    ["新消息", "未读", "新訊息", "未讀", "新信息", "new message", "unread"].iter().any(|x| s.contains(x)) && !["无新", "没有新", "暂无", "0 条", "0条", "no new"].iter().any(|x| s.starts_with(x))
}

#[derive(Default)]
pub(super) struct Signals {
    recent: HashMap<&'static str, Instant>,
    pending: HashMap<&'static str, (String, Instant, MessageSource)>,
    last_frame: HashMap<(isize, u32), (u64, Instant)>,
}
fn fingerprint(icon: &tray::Icon) -> u64 {
    let mut hash = DefaultHasher::new();
    icon.image.as_ref().map(|i| &i.bgra).hash(&mut hash);
    hash.finish()
}
impl Signals {
    pub(super) fn native(&mut self, n: &notify::Note) {
        if let Some(app) = messenger(&n.app).or_else(|| messenger(&util::file_stem(&n.aumid))) {
            self.pending.remove(app);
            self.recent.insert(app, Instant::now());
        }
    }
    fn queue(&mut self, app: &'static str, id: String, now: Instant, source: MessageSource) {
        // Every subsequent blink prolongs the same burst. A real notification
        // arriving during the grace period takes priority over the generic one.
        if self.recent.insert(app, now).is_none_or(|t| now.duration_since(t) > Duration::from_secs(5)) {
            // Start a separate burst for this client.
            self.pending.insert(app, (id, now + Duration::from_millis(900), source));
        } else if let Some((_, _, origin)) = self.pending.get_mut(app) {
            if source.pid == origin.pid && source.uid.is_some() {
                *origin = source;
            }
        }
    }
}
impl App {
    fn messenger_id(&self, h: isize) -> Option<(&'static str, String)> {
        let path = util::process_path(wins::pid(util::hwnd(h)))?;
        let app = messenger(&util::file_stem(&path))?;
        let id = self.st.owner.get(&h).cloned().or_else(|| self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&path)).map(|a| a.id.clone())).unwrap_or(path);
        Some((app, id))
    }
    pub(super) fn flash_message(&mut self, h: isize) {
        if !self.st.cfg.alerts.in_pill || self.quiet() {
            return;
        }
        if let Some((app, id)) = self.messenger_id(h) {
            self.im.queue(app, id, Instant::now(), MessageSource { pid: wins::pid(util::hwnd(h)), hwnd: h, uid: None });
            self.after(Tick::Chat, 900);
        }
    }
    pub(super) fn tray_messages(&mut self, icons: &[tray::Icon]) {
        self.im.last_frame.retain(|&(h, u), _| icons.iter().any(|i| i.hwnd == h && i.uid == u));
        if !self.st.cfg.alerts.in_pill || self.quiet() {
            return;
        }
        let now = Instant::now();
        for icon in icons {
            let Some(old) = self.st.tray.iter().find(|i| i.hwnd == icon.hwnd && i.uid == icon.uid && i.pin_key == icon.pin_key) else { continue };
            let changed = icon.image != old.image;
            let tip = icon.tip != old.tip && unread(&icon.tip);
            if !changed && !tip {
                continue;
            }
            let Some((app, id)) = self.messenger_id(icon.hwnd) else { continue };
            let blink = changed
                && self.im.last_frame.insert((icon.hwnd, icon.uid), (fingerprint(old), now)).is_some_and(|(prev, t)| now.duration_since(t) < Duration::from_millis(1600) && prev == fingerprint(icon));
            if tip || blink {
                self.im.queue(app, id, now, MessageSource { pid: tray::owner_pid(icon), hwnd: icon.hwnd, uid: Some(icon.uid) });
                self.after(Tick::Chat, 900);
            }
        }
    }
    pub(super) fn chat_due(&mut self) {
        let now = Instant::now();
        if !self.st.cfg.alerts.in_pill || self.quiet() {
            self.im.pending.clear();
            return;
        }
        if let Some((&app, _)) = self.im.pending.iter().find(|(_, (_, due, _))| *due <= now) {
            let (id, _, source) = self.im.pending.remove(app).unwrap();
            if !self.st.cfg.alerts.muted.contains(&id) && self.st.owner.get(&self.st.active) != Some(&id) {
                let text = match smooth_core::i18n::language_code() {
                    "zh-cn" => "收到新消息",
                    "zh-tw" => "收到新訊息",
                    _ => "New message",
                };
                self.toast_from(
                    notify::Note { id: 0, app: app.into(), aumid: id, title: app.into(), body: text.into(), at: util::now(), face: None, click: None, source: None, tray: None, asks: false },
                    Some(source),
                );
            }
        }
        if let Some(due) = self.im.pending.values().map(|(_, due, _)| *due).min() {
            self.at(Tick::Chat, due.max(now + Duration::from_millis(800)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messenger_signals_are_scoped() {
        for name in ["QQ", "WeChat", "Weixin", "DingTalk", "WXWork", "TIM", "Feishu"] {
            assert!(messenger(name).is_some());
        }
        assert_eq!(messenger("qqmusic"), None);
        assert!(unread("微信 3 条新消息"));
        assert!(!unread("暂无新消息"));
        assert!(!unread("QQ 在线"));
    }
    #[test]
    fn toast_supersedes_blink_burst() {
        let mut signals = Signals::default();
        let now = Instant::now();
        let source = MessageSource { pid: 12, hwnd: 99, uid: None };
        signals.queue("QQ", "qq".into(), now, source);
        signals.queue("QQ", "qq".into(), now + Duration::from_millis(400), MessageSource { uid: Some(5), ..source });
        assert_eq!(signals.pending["QQ"].2.uid, Some(5));
        assert_eq!(signals.pending["QQ"].1, now + Duration::from_millis(900));
        signals.native(&notify::Note { id: 9, app: "QQ".into(), aumid: "qq".into(), title: String::new(), body: String::new(), at: 0, face: None, click: None, source: None, tray: None, asks: false });
        signals.queue("QQ", "qq".into(), now + Duration::from_secs(1), source);
        assert!(signals.pending.is_empty());
    }
}
