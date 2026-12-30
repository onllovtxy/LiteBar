//! Desktop players without Windows media metadata. Identify known players
//! by their audio session and title, including their tray windows.
mod netease;
use super::{Button, DesktopTarget, Track};
use crate::{audio::MusicOutput, util, wins};
pub(super) use netease::Op;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

fn brand(exe: &str) -> Option<&'static str> {
    match exe.rsplit(['\\', '/']).next()?.to_ascii_lowercase().as_str() {
        "cloudmusic.exe" => Some("网易云音乐"),
        "qqmusic.exe" => Some("QQ音乐"),
        "kugou.exe" | "kugoumusic.exe" => Some("酷狗音乐"),
        "kwmusic.exe" | "kuwo.exe" => Some("酷我音乐"),
        "spotify.exe" => Some("Spotify"),
        "foobar2000.exe" => Some("foobar2000"),
        _ => None,
    }
}

fn metadata(brand: &str, raw: &str) -> Option<(String, String)> {
    let mut text = raw.trim();
    for suffix in ["[foobar2000]", brand] {
        if let Some(rest) = text.strip_suffix(suffix) {
            text = rest.trim_end_matches([' ', '-', '–', '|']);
            break;
        }
    }
    let (a, b) = [" - ", " – ", " — "].into_iter().find_map(|sep| text.rsplit_once(sep))?;
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() || b.is_empty() || [a, b].contains(&brand) {
        return None;
    }
    let (title, artist) = match brand {
        "Spotify" | "酷狗音乐" | "酷我音乐" | "foobar2000" => (b, a),
        _ => (a, b),
    };
    Some((title.into(), artist.into()))
}

fn track(exe: &str, title: String, artist: String, playing: bool) -> Track {
    Track {
        app: exe.to_owned(),
        desktop: brand(exe),
        desktop_target: None,
        details: Default::default(),
        title,
        artist,
        playing,
        cover: None,
        rate: 1.0,
        position: 0.,
        duration: 0.,
        timeline_valid: false,
        at: Instant::now(),
        can_next: false,
        can_prev: false,
        can_seek: false,
        source: None,
        sources: 1,
    }
}

#[derive(Clone)]
pub(super) struct Desktop {
    pub track: Track,
    pid: u32,
    window: isize,
    feedback: Feedback,
}

// NetEase 3.1 can leave the audio stream active indefinitely after a pause.
// Give explicit requests time to settle, then follow the session's own meter.
#[derive(Clone, Copy, Default)]
struct Feedback {
    request: Option<(Instant, bool)>,
    quiet: Option<Instant>,
}

impl Feedback {
    fn observe(&mut self, active: bool, signal: Option<bool>, previous: Option<bool>, now: Instant) -> bool {
        if let Some((at, playing)) = self.request {
            if now.saturating_duration_since(at) < Duration::from_millis(2200) {
                return playing;
            }
            self.request = None;
        }
        if !active || signal != Some(false) {
            self.quiet = None;
            return active && (signal == Some(true) || previous.unwrap_or(true));
        }
        // Ignore short silences between phrases. A new silent session alone
        // must not bring up the music widget at startup.
        let since = *self.quiet.get_or_insert(now);
        previous == Some(true) && now.saturating_duration_since(since) < Duration::from_secs(4)
    }
}

fn cloud_music(exe: &str) -> bool {
    exe.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case("cloudmusic.exe"))
}

fn cloud_main(h: HWND) -> bool {
    let mut class = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut class) };
    n > 0 && class[..n as usize].iter().copied().eq("OrpheusBrowserHost".encode_utf16()) && unsafe { GetAncestor(h, GA_ROOT) == h }
}

impl Desktop {
    fn new(track: Track, pid: u32, window: isize) -> Self {
        Self { track, pid, window, feedback: Feedback::default() }
    }

    pub(super) fn request(&mut self, button: Button) -> bool {
        if netease::request(self, netease::Op::Press(button)).is_none() {
            return false;
        }
        if matches!(button, Button::Play | Button::Pause) {
            self.track.playing = button == Button::Play;
            self.feedback = Feedback { request: Some((Instant::now(), self.track.playing)), quiet: None };
        }
        true
    }

    pub(super) fn detail(&self, op: Op) -> Option<super::Details> {
        netease::request(self, op)
    }
    fn accepts(&self, pid: u32, exe: &str, main: bool) -> bool {
        main && pid != 0 && pid == self.pid && cloud_music(exe) && self.track.app.eq_ignore_ascii_case(exe) && self.track.desktop == Some("网易云音乐")
    }

    fn target(&self) -> Option<HWND> {
        let h = util::hwnd(self.window);
        if !cloud_music(&self.track.app) || h.is_invalid() || h == HWND_BROADCAST || !wins::exists(self.window) {
            return None;
        }
        let path = util::process_path(self.pid)?;
        let main = cloud_main(h);
        self.accepts(wins::pid(h), &path, main).then_some(h)
    }

    fn check_controls(&mut self) {
        let available = self.target().is_some_and(|host| netease::has_renderer(host, self.pid));
        self.track.desktop_target = available.then_some(DesktopTarget { pid: self.pid, window: self.window });
        self.track.can_prev = available;
        self.track.can_next = available;
    }
}

pub(super) fn scan(previous: &[Desktop]) -> Vec<Desktop> {
    let Ok(mut audio) = crate::audio::music_outputs(|path| brand(path).is_some(), cloud_music) else {
        let mut players = previous.to_vec();
        players.iter_mut().for_each(Desktop::check_controls);
        return players;
    };
    // Keep paused sources until the window or its process goes away.
    for x in previous {
        if !audio.iter().any(|a| a.pid == x.pid) && wins::exists(x.window) && util::process_path(x.pid).as_ref() == Some(&x.track.app) {
            audio.push(MusicOutput { pid: x.pid, exe: x.track.app.clone(), active: false, signal: None });
        }
    }
    // A paused client may not have created an audio session yet.
    if !audio.iter().any(|a| cloud_music(&a.exe)) {
        if let Ok(h) = unsafe { windows::Win32::UI::WindowsAndMessaging::FindWindowW(windows::core::w!("OrpheusBrowserHost"), None) } {
            let pid = wins::pid(h);
            if let Some(exe) = util::process_path(pid).filter(|path| cloud_music(path)) {
                audio.push(MusicOutput { pid, exe, active: false, signal: None });
            }
        }
    }
    if audio.is_empty() {
        return Vec::new();
    }
    struct Scan<'a> {
        audio: &'a [MusicOutput],
        cloud_active: bool,
        found: Vec<Desktop>,
    }
    unsafe extern "system" fn visit(h: HWND, l: LPARAM) -> BOOL {
        let scan = unsafe { &mut *(l.0 as *mut Scan<'_>) };
        let pid = wins::pid(h);
        // Cloud Music can render in a helper while its main window is hidden in the tray.
        let source = scan.audio.iter().find(|a| a.pid == pid).or_else(|| {
            if !scan.cloud_active || !cloud_main(h) {
                return None;
            }
            let path = util::process_path(pid)?;
            scan.audio.iter().find(|a| a.active && cloud_music(&a.exe) && a.exe.eq_ignore_ascii_case(&path))
        });
        if let Some(MusicOutput { exe, .. }) = source {
            let existing = scan.found.iter().position(|d| &d.track.app == exe);
            if existing.is_none() || cloud_music(exe) && cloud_main(h) {
                let window = util::id(h);
                if let Some((title, artist)) = brand(exe).and_then(|b| metadata(b, &wins::title(window))) {
                    let playing = scan.audio.iter().any(|a| &a.exe == exe && a.active);
                    let track = track(exe, title, artist, playing);
                    let candidate = Desktop::new(track, pid, window);
                    if let Some(i) = existing {
                        scan.found[i] = candidate;
                    } else {
                        scan.found.push(candidate);
                    }
                }
            }
        }
        true.into()
    }
    let cloud_active = audio.iter().any(|a| a.active && cloud_music(&a.exe));
    let mut scan = Scan { audio: &audio, cloud_active, found: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut scan as *mut _ as isize));
    }
    // Some clients render audio in another process of the same executable.
    if audio.iter().any(|a| a.active && !scan.found.iter().any(|d| d.track.app == a.exe)) {
        for (win, _) in wins::Lister::default().list(false) {
            let Some(MusicOutput { exe, .. }) = audio.iter().find(|a| a.active && win.exe.eq_ignore_ascii_case(&a.exe)) else { continue };
            if scan.found.iter().any(|d| &d.track.app == exe) {
                continue;
            }
            if let Some((title, artist)) = brand(exe).and_then(|b| metadata(b, &win.title)) {
                scan.found.push(Desktop::new(track(exe, title, artist, true), win.pid, win.hwnd));
            }
        }
    }
    for player in &mut scan.found {
        player.check_controls();
        if !cloud_music(&player.track.app) {
            continue;
        }
        let previous = previous
            .iter()
            .find(|p| p.window == player.window && p.pid == player.pid && p.track.app == player.track.app && p.track.title == player.track.title && p.track.artist == player.track.artist);
        player.feedback = previous.map(|p| p.feedback).unwrap_or_default();
        let signal = audio.iter().filter(|a| a.exe == player.track.app && a.active).filter_map(|a| a.signal).max();
        player.track.playing = player.feedback.observe(player.track.playing, signal, previous.map(|p| p.track.playing), Instant::now());
    }
    scan.found.sort_by(|a, b| a.track.app.cmp(&b.track.app));
    scan.found
}

pub(super) fn matches(exe: &str, source: &str) -> bool {
    let stem = util::file_stem(exe).to_ascii_lowercase();
    let id = source.to_ascii_lowercase();
    id.contains(&stem) || (stem == "cloudmusic" && id.contains("netease")) || (stem == "kwmusic" && id.contains("kuwo"))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_despite_an_active_session_and_a_short_fade_out() {
        let now = Instant::now();
        let mut feedback = Feedback { request: Some((now, false)), quiet: None };
        assert!(!feedback.observe(true, Some(true), Some(true), now + Duration::from_millis(800)));
        assert!(!feedback.observe(true, Some(false), Some(false), now + Duration::from_secs(3)));
        assert!(!feedback.observe(true, None, Some(false), now + Duration::from_secs(4)));
        assert!(feedback.observe(true, Some(true), Some(false), now + Duration::from_secs(5)));
        feedback.request = Some((now + Duration::from_secs(6), true));
        assert!(feedback.observe(false, None, Some(false), now + Duration::from_secs(7)));
    }

    #[test]
    fn brief_silence_and_muting_do_not_pause_a_playing_session() {
        let now = Instant::now();
        let mut feedback = Feedback::default();
        assert!(!feedback.observe(true, Some(false), None, now));
        assert!(feedback.observe(true, Some(true), Some(false), now));
        assert!(feedback.observe(true, Some(false), Some(true), now));
        assert!(feedback.observe(true, Some(false), Some(true), now + Duration::from_secs(2)));
        assert!(feedback.observe(true, None, Some(true), now + Duration::from_secs(6)));
        assert!(feedback.observe(true, Some(false), Some(true), now + Duration::from_secs(7)));
        assert!(!feedback.observe(true, Some(false), Some(true), now + Duration::from_secs(12)));
        assert!(!feedback.observe(false, None, Some(true), now + Duration::from_secs(13)));
    }

    #[test]
    fn only_the_matching_cloud_music_main_window_qualifies() {
        let path = r"D:\Music\CloudMusic.exe";
        let mut player = Desktop::new(track(path, "Song".into(), "Artist".into(), true), 42, 0);
        assert!(player.accepts(42, r"d:\Music\cloudmusic.exe", true));
        assert!(!player.accepts(43, path, true));
        assert!(!player.accepts(42, path, false));
        assert!(!player.accepts(42, r"C:\Other\cloudmusic.exe", true));
        player.track.can_prev = true;
        player.track.can_next = true;
        // Null and broadcast handles must never reach a real window.
        for window in [0, util::id(HWND_BROADCAST)] {
            player.window = window;
            player.check_controls();
            assert!(!player.track.can_prev && !player.track.can_next && !player.track.can_seek);
        }
        let other = r"D:\Music\QQMusic.exe";
        player.track = track(other, "Song".into(), "Artist".into(), true);
        assert!(!player.accepts(42, other, true));
    }

    #[test]
    fn transport_buttons_never_fall_through_to_another_player() {
        use crate::media::Cmd;
        let mut local = track("cloudmusic.exe", "Song".into(), "Artist".into(), false);
        assert_eq!(local.buttons(), [None; 3]);
        let id = DesktopTarget { window: 23, pid: 42 };
        local.desktop_target = Some(id);
        assert_eq!(local.buttons(), [Button::Previous, Button::Play, Button::Next].map(|b| Some(Cmd::Desktop(id, b))));
        local.playing = true;
        assert_eq!(local.buttons()[1], Some(Cmd::Desktop(id, Button::Pause)));
        local.desktop_target = None;
        local.desktop = None;
        local.can_prev = false;
        local.can_next = true;
        assert_eq!(local.buttons(), [None, Some(Cmd::Toggle), Some(Cmd::Next)]);
    }

    #[test]
    fn desktop_activity_is_not_a_timeline() {
        let local = track("cloudmusic.exe", "Song".into(), "Artist".into(), true);
        assert_eq!(local.rate, 1.0);
        assert!(!local.has_timeline());
        assert_eq!(local.position_at(local.at + std::time::Duration::from_secs(5)), 0.0);
    }

    #[test]
    fn native_clock_advances_at_rate_and_reports_resyncs() {
        let mut t = track("Browser", "Song".into(), "Artist".into(), true);
        t.position = 10.0;
        t.duration = 60.0;
        t.rate = 1.5;
        let later = t.at + std::time::Duration::from_secs(4);
        assert!(!t.has_timeline());
        assert_eq!(t.position_at(later), 10.0);
        t.timeline_valid = true;
        assert!(t.has_timeline());
        assert_eq!(t.position_at(later), 16.0);
        assert_eq!(t.position_at(t.at + std::time::Duration::from_secs(100)), 60.0);
        t.playing = false;
        assert_eq!(t.position_at(later), 10.0);
        assert_eq!(t, Track { position: 10.01, ..t.clone() });
        assert_ne!(t, Track { position: 10.15, ..t.clone() });
        assert_ne!(t, Track { rate: 1.0, ..t.clone() });
        assert_ne!(t, Track { timeline_valid: false, ..t.clone() });
    }

    #[test]
    fn source_selection() {
        use super::super::select;
        let mut local = Desktop::new(track("cloudmusic.exe", "Song".into(), "Artist".into(), true), 1, 1);
        let web = track("Chrome", "Video".into(), String::new(), true);
        let choose = |d: &Desktop, p| select(Some(web.clone()), &[d], p, 2, None).unwrap();
        assert_eq!(choose(&local, None).title, "Song");
        assert_eq!(choose(&local, Some("Chrome")).title, "Video");
        local.track.playing = false;
        let paused_web = Track { playing: false, ..web.clone() };
        assert_eq!(select(Some(paused_web), &[&local], None, 2, Some(&local.track)).unwrap().title, "Song");
        assert_eq!(choose(&local, None).title, "Video");
        assert_eq!(choose(&local, Some("cloudmusic.exe")).sources, 2);
        assert_eq!(choose(&local, Some("cloudmusic.exe")).title, "Song");
        local.track.playing = true;
        let mut native = track("NetEase.CloudMusic", "Native".into(), "Singer".into(), true);
        native.desktop = None;
        assert_eq!(select(Some(native), &[&local], None, 1, None).unwrap().title, "Native");
        assert!(select(None, &[], None, 0, None).is_none());
    }

    #[test]
    fn desktop_titles() {
        assert_eq!(brand(r"D:\音乐\CloudMusic.EXE"), Some("网易云音乐"));
        assert_eq!(brand("msedge.exe"), None);
        assert_eq!(metadata("网易云音乐", "Song - Live - Artist - 网易云音乐"), Some(("Song - Live".into(), "Artist".into())));
        assert_eq!(metadata("QQ音乐", "歌名 - 歌手"), Some(("歌名".into(), "歌手".into())));
        assert_eq!(metadata("酷狗音乐", "歌手 - 歌名 - 酷狗音乐"), Some(("歌名".into(), "歌手".into())));
        assert!(metadata("网易云音乐", "网易云音乐").is_none());
        assert!(metadata("QQ音乐", "设置 - QQ音乐").is_none());
        assert!(matches("cloudmusic.exe", "NetEase.CloudMusic"));
        assert!(!matches("cloudmusic.exe", "Chrome"));
    }
}
