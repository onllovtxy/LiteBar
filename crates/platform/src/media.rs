//! What is playing, from whichever app plays it.
pub mod artwork;
mod desktop;
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::RecvTimeoutError;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;
use windows_future::{AsyncStatus, IAsyncOperation};

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    pub details: Details,
    pub app: String,
    /// Window metadata only: this source has no Windows transport controls.
    pub desktop: Option<&'static str>,
    /// Identity of a verified desktop control endpoint, independent of SMTC.
    pub desktop_target: Option<DesktopTarget>,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Media seconds per second of playback. Pausing does not change this.
    pub rate: f64,
    /// Seconds from the start of this track at the moment `at`.
    pub position: f64,
    pub duration: f64,
    /// The player supplied a usable position and timestamp.
    pub timeline_valid: bool,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// How many apps offer something to play.
    pub source: Option<usize>,
    pub sources: usize,
}
impl Track {
    pub fn buttons(&self) -> [Option<Cmd>; 3] {
        if let Some(key) = self.desktop_target {
            [Button::Previous, if self.playing { Button::Pause } else { Button::Play }, Button::Next].map(|b| Some(Cmd::Desktop(key, b)))
        } else if self.desktop.is_some() {
            [None, None, None]
        } else {
            [self.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), self.can_next.then_some(Cmd::Next)]
        }
    }

    /// A desktop title and an active audio session alone don't give us a playback clock.
    pub fn has_timeline(&self) -> bool {
        self.desktop.is_none() && self.timeline_valid && self.duration.is_finite() && self.duration > 0.0
    }

    pub fn now(&self) -> f64 {
        self.position_at(Instant::now())
    }

    fn position_at(&self, now: Instant) -> f64 {
        let p = self.position + if self.playing && self.has_timeline() { now.saturating_duration_since(self.at).as_secs_f64() * self.rate } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let now = Instant::now();
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && self.source == o.source
            && self.details == o.details
            && self.desktop == o.desktop
            && self.desktop_target == o.desktop_target
            && self.rate == o.rate
            && self.timeline_valid == o.timeline_valid
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek, self.sources)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek, o.sources)
            && (self.position_at(now) - o.position_at(now)).abs() < 0.1
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Order,
    List,
    One,
    Shuffle,
    Smart,
}
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Details {
    pub fraction: Option<f64>,
    pub mode: Option<Mode>,
    pub shuffle: Option<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    Expanded(bool),
    Mode,
    Shuffle,
    DesktopMode(DesktopTarget),
    DesktopSeek(DesktopTarget, f64),
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow the next app that has something to play.
    Source(usize),
    Other,
    Players,
    Preview(u64, Button),
    Desktop(DesktopTarget, Button),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopTarget {
    pub window: isize,
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

const TICKS: f64 = 1e7;

fn playback_rate(value: Option<f64>) -> f64 {
    value.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0)
}

/// Windows reports absolute positions in 100 ns units, including for tracks that start after zero.
#[derive(Default)]
struct Timeline {
    start: i64,
    end: i64,
    position: i64,
    updated: f64,
}

impl Timeline {
    fn read(s: &Session) -> Result<Self> {
        let t = s.GetTimelineProperties()?;
        Ok(Self {
            start: t.StartTime()?.Duration,
            end: t.EndTime()?.Duration,
            position: t.Position()?.Duration,
            updated: t.LastUpdatedTime().map_or(0.0, |d| d.UniversalTime as f64 / TICKS - 11_644_473_600.0),
        })
    }

    fn sample(&self, now: f64, playing: bool, rate: f64) -> (f64, f64, bool) {
        let duration = self.end.saturating_sub(self.start).max(0) as f64 / TICKS;
        let position = (self.position.saturating_sub(self.start) as f64 / TICKS).clamp(0.0, duration);
        let age = now - self.updated;
        // Some players return zero, a stale timestamp or the default position for a new track.
        // Keep their metadata, but never advance an untrusted clock.
        if duration == 0.0 || !(self.start..=self.end).contains(&self.position) || self.updated <= 0.0 || !(-1.0..=6.0 * 3600.0).contains(&age) {
            return (position, duration, false);
        }
        let current = position + if playing { age.max(0.0) * rate } else { 0.0 };
        (current.min(duration), duration, current <= duration + 1.0)
    }
}

fn seek_target(start: i64, end: i64, min: i64, max: i64, seconds: f64) -> Option<i64> {
    if !seconds.is_finite() || end <= start {
        return None;
    }
    let requested = start.saturating_add((seconds * TICKS).round() as i64);
    let (low, high) = (min.max(start), max.min(end));
    // A player may support seeking without providing a separate seek range.
    Some(if low < high { requested.clamp(low, high) } else { requested.clamp(start, end) })
}

fn seek(s: &Session, seconds: f64) -> Result<()> {
    let t = s.GetTimelineProperties()?;
    let start = t.StartTime()?.Duration;
    let end = t.EndTime()?.Duration;
    let min = t.MinSeekTime().map_or(start, |v| v.Duration);
    let max = t.MaxSeekTime().map_or(end, |v| v.Duration);
    if let Some(target) = seek_target(start, end, min, max, seconds) {
        s.TryChangePlaybackPositionAsync(target)?;
    }
    Ok(())
}

fn answer<T: RuntimeType + 'static>(asked: Result<IAsyncOperation<T>>) -> Result<T> {
    let (asked, until) = (asked?, Instant::now() + Duration::from_secs(3));
    while asked.Status()? == AsyncStatus::Started {
        if Instant::now() > until {
            let _ = asked.Cancel();
            return Err(Error::from_hresult(windows::Win32::Foundation::E_ABORT));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    asked.GetResults()
}
/// Windows refuses while players come and go. Without another try there would be no music until the next start.
fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    let n = s.Size().ok()?;
    if n == 0 || n > 20_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    image::decode(&b, 400).ok()
}

static QUIET: Mutex<Vec<String>> = Mutex::new(vec![]);
/// These players only come up when no other one plays. `Cmd::Sessions` makes it count at once.
pub fn quiet(players: &[String]) {
    *QUIET.lock().unwrap() = players.to_vec();
}
/// Whose music to follow. Windows says who is `current`; if that is a quiet one, whoever plays comes first, or the one `before`.
fn follow<'a>(current: &'a str, before: &'a str, players: &'a [Player], quiet: &[String]) -> &'a str {
    let loud = |p: &&Player| !quiet.contains(&p.app);
    if !quiet.iter().any(|q| q == current) {
        return current;
    }
    let plays = players.iter().filter(loud).find(|p| p.playing);
    plays.or_else(|| players.iter().filter(loud).find(|p| p.app == before)).map_or(current, |p| &p.app)
}

struct Watch {
    session: Session,
    tokens: [i64; 3],
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c);
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        Ok(Watch { session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

// A stopped source can keep reporting its previous title and a non-zero position.
fn playback(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> Option<bool> {
    use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    match status {
        Status::Playing => Some(true),
        Status::Paused | Status::Changing => Some(false),
        _ => None,
    }
}

type Song = (String, String, Option<Arc<Pixels>>);

/// The caller clears the song on every session switch. Within one session
/// SMTC can briefly omit the thumbnail when repeating the same metadata.
fn update_song(previous: Song, title: String, artist: String, thumbnail: Option<Pixels>) -> Song {
    let same = !title.trim().is_empty() && previous.0 == title && previous.1 == artist;
    if same && (thumbnail.is_none() || previous.2.as_deref() == thumbnail.as_ref()) {
        return previous;
    }
    (title, artist, thumbnail.map(Arc::new))
}

fn read(s: &Session, song: &Song, sources: usize) -> Result<Option<Track>> {
    let i = s.GetPlaybackInfo()?;
    let Some(playing) = playback(i.PlaybackStatus()?) else { return Ok(None) };
    let c = i.Controls()?;
    let rate = playback_rate(i.PlaybackRate().and_then(|r| r.Value()).ok());
    let t = Timeline::read(s).unwrap_or_default();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let at = Instant::now();
    let (position, duration, timeline_valid) = t.sample(now, playing, rate);
    Ok(Some(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        desktop: None,
        details: Details {
            mode: if c.IsRepeatEnabled().unwrap_or(false) {
                i.AutoRepeatMode().and_then(|v| v.Value()).ok().map(|v| match v.0 {
                    1 => Mode::One,
                    2 => Mode::List,
                    _ => Mode::Order,
                })
            } else {
                None
            },
            shuffle: if c.IsShuffleEnabled().unwrap_or(false) { i.IsShuffleActive().and_then(|v| v.Value()).ok() } else { None },
            fraction: None,
        },
        desktop_target: None,
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        rate,
        position,
        duration,
        timeline_valid,
        at,
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && duration > 0.0,
        source: None,
        sources,
    }))
}

// Prefer native metadata for the same app, but a playing desktop client
// should not be masked by a browser. An explicit source choice always wins.
fn select(native: Option<Track>, desktop: &[&desktop::Desktop], picked: Option<&str>, sources: usize, previous: Option<&Track>) -> Option<Track> {
    let mut local = desktop.iter().map(|d| &d.track).filter(|t| native.as_ref().is_none_or(|n| !desktop::matches(&t.app, &n.app)));
    let selected = local.clone().find(|t| picked.is_some_and(|p| p == t.app || desktop::matches(&t.app, p))).or_else(|| {
        if picked.is_some() && native.is_some() {
            return None;
        }
        local.clone().find(|t| t.playing).or_else(|| {
            if native.as_ref().is_some_and(|t| t.playing) {
                return None;
            }
            // Keep a paused desktop player ahead of an unrelated, idle browser.
            local.clone().find(|t| previous.is_some_and(|p| p.app == t.app && p.title == t.title)).or_else(|| if native.is_none() { local.next() } else { None })
        })
    });
    if let Some(t) = selected {
        let mut t = t.clone();
        t.sources = sources.max(1);
        Some(t)
    } else {
        native
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct News {
    sessions: bool,
    players: bool,
    song: bool,
}
/// Players announce every change several times over, and Windows does it on threads of its own that are still busy with the session
/// when the first word arrives. So let it finish before asking the same session about it.
const SETTLE: Duration = Duration::from_millis(40);

/// All the news of a moment, up to the first thing the user wants, which does not wait.
fn gather(first: Cmd, rx: &Receiver<Cmd>) -> (News, Option<Cmd>) {
    let (mut news, mut next, until) = (News::default(), first, Instant::now() + SETTLE);
    loop {
        match next {
            Cmd::Sessions => news.sessions = true,
            Cmd::Players => news.players = true,
            Cmd::Song => news.song = true,
            Cmd::Changed => {}
            wish => return (news, Some(wish)),
        }
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(c) => next = c,
            Err(_) => return (news, None),
        }
    }
}
fn place<T: PartialEq>(all: &[T], one: &T, app: &str, name: impl Fn(&T) -> String) -> Option<usize> {
    all.iter().position(|x| x == one).or_else(|| {
        let mut same = (0..all.len()).filter(|i| name(&all[*i]) == app);
        same.next().filter(|_| same.next().is_none())
    })
}
pub fn start(post: Post<Option<Track>>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    start_with_feedback(post, post_players, Arc::new(|_| {}))
}

pub fn start_with_feedback(post: Post<Option<Track>>, post_players: Post<Vec<Player>>, failed: Post<()>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let connect = || {
            let manager = answer(Manager::RequestAsync()).ok();
            if let Some(m) = &manager {
                let send = own.clone();
                let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Sessions);
                    Ok(())
                }));
                let send = own.clone();
                let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = send.send(Cmd::Sessions);
                    Ok(())
                }));
            }
            manager
        };
        let mut manager = connect();
        let mut retry = Instant::now() + Duration::from_secs(2);
        let mut manual: Option<Session> = None;
        let mut expanded = false;
        let mut sampled = None;
        let mut desktops = Vec::<desktop::Desktop>::new();
        let mut poll = Instant::now();
        let mut watch: Option<Watch> = None;
        let mut picked: Option<String> = None;
        let mut song = Song::default();
        let mut last: Option<Track> = None;
        let mut cmd = Cmd::Sessions;
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut all: Vec<Session> = vec![];
        loop {
            let (mut news, wish) = gather(cmd, &rx);
            cmd = wish.unwrap_or(Cmd::Changed);
            if manager.is_none() && Instant::now() >= retry {
                manager = connect();
                retry = Instant::now() + Duration::from_secs(15);
                news.sessions = true;
            }
            if news.sessions {
                all = manager.as_ref().and_then(|m| m.GetSessions().ok()).map(|v| v.into_iter().collect()).unwrap_or_default();
                // A stale preview click must never control a replacement session.
                transports = all
                    .iter()
                    .filter_map(|s| {
                        sequence += 1;
                        Transport::new(sequence, s.clone(), &own).ok()
                    })
                    .collect();
            }
            if let Cmd::Preview(key, button) = cmd {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            if news.sessions || news.players {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let name = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            if Instant::now() >= poll {
                desktops = desktop::scan(&desktops);
                poll = Instant::now() + Duration::from_millis(if desktops.is_empty() { 2400 } else { 800 });
            }
            let native_ids = all.iter().map(name).collect::<Vec<_>>();
            if let Cmd::Expanded(on) = cmd {
                expanded = on;
                sampled = None;
            }
            if let Cmd::DesktopSeek(key, _) | Cmd::DesktopMode(key) = cmd {
                let op = match cmd {
                    Cmd::DesktopSeek(_, v) => desktop::Op::Seek(v),
                    _ => desktop::Op::Mode,
                };
                let p = desktops.iter().find(|d| {
                    d.track.desktop_target == Some(key)
                        && last.as_ref().is_some_and(|l| l.desktop_target == Some(key) && l.title == d.track.title)
                        && !native_ids.iter().any(|id| desktop::matches(&d.track.app, id))
                });
                if p.and_then(|d| d.detail(op)).is_none() {
                    failed(());
                }
                sampled = None;
            }
            if let Cmd::Desktop(key, button) = cmd {
                sampled = None;
                let player = desktops.iter_mut().find(|d| {
                    d.track.desktop_target == Some(key)
                        && last.as_ref().is_some_and(|t| t.desktop_target == Some(key) && t.app == d.track.app)
                        && !native_ids.iter().any(|id| desktop::matches(&d.track.app, id))
                });
                if !player.is_some_and(|p| p.request(button)) {
                    failed(());
                }
                poll = poll.min(Instant::now() + Duration::from_millis(180));
            }
            let extras = desktops.iter().filter(|d| !native_ids.iter().any(|id| desktop::matches(&d.track.app, id))).collect::<Vec<_>>();
            let ids = native_ids.iter().chain(extras.iter().map(|d| &d.track.app)).collect::<Vec<_>>();
            if let Cmd::Source(i) = cmd {
                picked = ids.get(i).map(|id| (*id).clone());
                manual = all.get(i).cloned();
            }
            if cmd == Cmd::Other && ids.len() > 1 {
                let i = last.as_ref().and_then(|t| t.source).unwrap_or_default();
                manual = all.get((i + 1) % ids.len()).cloned();
                picked = Some(ids[(i + 1) % ids.len()].clone());
            }
            if picked.as_ref().is_some_and(|p| !ids.contains(&p)) {
                picked = None;
            }
            let target = last.as_ref().map(|t| &t.app);
            let transport = matches!(cmd, Cmd::Mode | Cmd::Shuffle | Cmd::Toggle | Cmd::Prev | Cmd::Next | Cmd::Seek(_));
            if news.sessions || news.players || matches!(cmd, Cmd::Other | Cmd::Source(_)) || watch.is_none() && !all.is_empty() {
                manual = manual.as_ref().and_then(|one| Some(all[place(&all, one, picked.as_ref()?, name)?].clone()));
                if manual.is_none() && picked.as_ref().is_some_and(|p| native_ids.contains(p)) {
                    picked = None;
                }
                let chosen = manual
                    .clone()
                    .or_else(|| {
                        let session = manager.as_ref()?.GetCurrentSession().ok()?;
                        let current = name(&session);
                        let id = follow(&current, target.map_or("", String::as_str), &players, &QUIET.lock().unwrap()).to_owned();
                        if current == id {
                            Some(session)
                        } else {
                            all.iter().find(|s| name(s) == id).cloned().or(Some(session))
                        }
                    })
                    .or_else(|| all.first().cloned());
                let same = matches!((&watch, &chosen), (Some(w), Some(c)) if w.session == *c);
                if !same {
                    watch = chosen.and_then(|c| Watch::new(c, &own).ok());
                    song = Default::default();
                    news.song = true;
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                if transport && last.as_ref().is_some_and(|t| t.desktop.is_none()) && target == Some(&name(s)) {
                    let _ = match cmd {
                        Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                        Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                        Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                        Cmd::Mode => {
                            use windows::Media::MediaPlaybackAutoRepeatMode as Repeat;
                            let next = match last.as_ref().and_then(|t| t.details.mode) {
                                Some(Mode::List) => Repeat::Track,
                                Some(Mode::One) => Repeat::None,
                                _ => Repeat::List,
                            };
                            if !s.TryChangeAutoRepeatModeAsync(next).and_then(|a| a.join()).unwrap_or(false) {
                                failed(());
                            }
                            Ok(())
                        }
                        Cmd::Shuffle => {
                            if let Some(active) = last.as_ref().and_then(|t| t.details.shuffle) {
                                if !s.TryChangeShuffleActiveAsync(!active).and_then(|a| a.join()).unwrap_or(false) {
                                    failed(());
                                }
                            }
                            Ok(())
                        }
                        Cmd::Seek(t) => seek(s, t),
                        _ => Ok(()),
                    };
                }
                if news.song || song.0.is_empty() {
                    if let Ok(p) = answer(s.TryGetMediaPropertiesAsync()) {
                        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
                        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
                        let thumbnail = p.Thumbnail().ok().and_then(|t| cover(&t));
                        song = update_song(song, title, artist, thumbnail);
                    }
                }
            } else {
                song = Default::default();
            }
            let native = watch.as_ref().and_then(|w| read(&w.session, &song, ids.len()).ok().flatten()).filter(|t| !t.title.trim().is_empty());
            let quiet = QUIET.lock().unwrap().clone();
            let audible: Vec<_> = extras.iter().copied().filter(|d| !quiet.contains(&d.track.app)).collect();
            let preferred = if picked.is_none() && (native.as_ref().is_some_and(|t| !quiet.contains(&t.app)) || !audible.is_empty()) { &audible } else { &extras };
            let mut now = select(native, preferred, picked.as_deref(), ids.len(), last.as_ref());
            if let Some(t) = &mut now {
                t.source = if t.desktop.is_none() { watch.as_ref().and_then(|w| place(&all, &w.session, &t.app, name)) } else { ids.iter().position(|id| **id == t.app) };
            }
            if let Some(t) = now.as_mut().filter(|t| expanded && t.desktop_target.is_some()) {
                let at = Instant::now();
                let key = (t.desktop_target, t.title.clone(), t.artist.clone());
                if sampled.as_ref().is_none_or(|(id, until, _)| *id != key || *until <= at) {
                    let details = desktops.iter().find(|d| d.track.desktop_target == t.desktop_target).and_then(|d| d.detail(desktop::Op::Read)).unwrap_or_default();
                    sampled = Some((key, at + Duration::from_millis(2200), details));
                }
                if let Some((_, _, details)) = &sampled {
                    t.details = *details;
                }
            }
            if let (Some(prev), Some(t)) = (&last, &mut now) {
                if t.desktop.is_some() && prev.desktop.is_some() && t.app == prev.app && t.title == prev.title && t.artist == prev.artist && t.playing == prev.playing {
                    t.at = prev.at;
                }
            }
            if now != last || transport {
                last = now.clone();
                post(now);
            }
            cmd = match rx.recv_timeout(poll.saturating_duration_since(Instant::now())) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => Cmd::Changed,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_player_leaves_the_place_to_another() {
        let player = |app: &str, playing| Player { key: 0, app: app.into(), playing, can_play_pause: true, can_prev: true, can_next: true };
        let quiet = ["video".to_string()];
        let both = [player("video", true), player("songs", true)];
        assert_eq!(follow("video", "", &both, &[]), "video");
        assert_eq!(follow("video", "", &both, &quiet), "songs");
        assert_eq!(follow("songs", "", &both, &quiet), "songs");
        // Paused, it stays until something else plays.
        let paused = [player("video", true), player("songs", false), player("radio", false)];
        assert_eq!(follow("video", "songs", &paused, &quiet), "songs");
        assert_eq!(follow("video", "", &paused, &quiet), "video");
    }
    #[test]
    fn a_player_is_found_by_its_name_only_if_that_is_its_own() {
        let name = |s: &(i32, &str)| s.1.to_string();
        let all = [(1, "browser"), (2, "browser"), (3, "songs")];
        assert_eq!(place(&all, &(2, "browser"), "browser", name), Some(1));
        assert_eq!(place(&all, &(7, "songs"), "songs", name), Some(2));
        assert_eq!(place(&all, &(7, "browser"), "browser", name), None);
        assert_eq!(place(&all, &(7, "radio"), "radio", name), None);
    }
    #[test]
    fn news_come_together_and_wishes_at_once() {
        let (tx, rx) = channel();
        [Cmd::Players, Cmd::Changed, Cmd::Song, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Changed, &rx), (News { players: true, song: true, sessions: false }, None));
        [Cmd::Toggle, Cmd::Changed].iter().for_each(|c| tx.send(*c).unwrap());
        assert_eq!(gather(Cmd::Sessions, &rx), (News { sessions: true, ..Default::default() }, Some(Cmd::Toggle)));
        assert_eq!(rx.try_recv(), Ok(Cmd::Changed), "what came later is still there");
    }
    #[test]
    fn same_song_keeps_its_thumbnail_until_a_new_picture_arrives() {
        let picture = |v| Pixels { w: 1, h: 1, bgra: vec![v, 0, 0, 255] };
        let update = |song, art| update_song(song, "Example".into(), "Artist".into(), art);
        let song = update(Song::default(), Some(picture(1)));
        let original = song.2.clone().unwrap();
        let song = update(song, None);
        assert!(Arc::ptr_eq(song.2.as_ref().unwrap(), &original));
        let song = update(song, Some(picture(1)));
        assert!(Arc::ptr_eq(song.2.as_ref().unwrap(), &original));
        let song = update(song, Some(picture(2)));
        assert_eq!(song.2.as_deref(), Some(&picture(2)));
    }

    #[test]
    fn a_missing_thumbnail_never_carries_over_to_another_song_or_session() {
        let song = update_song(Song::default(), "Example".into(), "Artist".into(), Some(Pixels { w: 1, h: 1, bgra: vec![255; 4] }));
        for (title, artist) in [("Other", "Artist"), ("Example", "Other"), ("", "Artist")] {
            assert!(update_song(song.clone(), title.into(), artist.into(), None).2.is_none());
        }
        // A replacement watch starts empty even when its title and artist match.
        assert!(update_song(Song::default(), song.0, song.1, None).2.is_none());
    }

    #[test]
    fn stop_discards_stale_metadata_but_pause_keeps_it() {
        use GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
        for status in [Status::Stopped, Status::Closed, Status::Opened] {
            assert_eq!(playback(status), None);
        }
        assert_eq!(playback(Status::Playing), Some(true));
        assert_eq!(playback(Status::Paused), Some(false));
        assert_eq!(playback(Status::Changing), Some(false));
    }

    fn timeline() -> Timeline {
        Timeline { start: 100_000_000, end: 700_000_000, position: 155_000_000, updated: 1_700_000_000.0 }
    }

    #[test]
    fn playback_rate_defaults_only_when_unusable() {
        assert_eq!(playback_rate(Some(0.75)), 0.75);
        assert_eq!(playback_rate(Some(2.0)), 2.0);
        for rate in [None, Some(0.0), Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
            assert_eq!(playback_rate(rate), 1.0);
        }
    }

    #[test]
    fn timeline_is_relative_and_only_advances_while_playing() {
        let t = timeline();
        let now = t.updated + 2.0;
        assert_eq!(t.sample(now, true, 1.5), (8.5, 60.0, true));
        assert_eq!(t.sample(now, false, 1.5), (5.5, 60.0, true));
        assert_eq!(t.sample(t.updated - 0.25, true, 1.5), (5.5, 60.0, true));
        assert_eq!(t.sample(t.updated + 55.0, true, 1.0), (60.0, 60.0, true));
        let jumped = Timeline { position: 110_000_000, updated: now, ..t };
        assert_eq!(jumped.sample(now, true, 1.5), (1.0, 60.0, true));
    }

    #[test]
    fn missing_or_unusable_clocks_are_not_extrapolated() {
        let t = timeline();
        let now = t.updated + 2.0;
        for updated in [0.0, now + 5.0, now - 30_000.0] {
            assert_eq!(Timeline { updated, ..timeline() }.sample(now, true, 2.0), (5.5, 60.0, false));
        }
        assert_eq!(Timeline { end: t.start, ..timeline() }.sample(now, true, 1.0), (0.0, 0.0, false));
        assert_eq!(Timeline { position: 0, ..timeline() }.sample(now, true, 1.0), (0.0, 60.0, false));
        assert_eq!(Timeline::default().sample(now, true, 1.0), (0.0, 0.0, false));
        assert_eq!(t.sample(now + 200.0, true, 1.0), (60.0, 60.0, false));
    }

    #[test]
    fn seek_restores_the_origin_and_obeys_the_players_bounds() {
        let t = timeline();
        let target = |seconds| seek_target(t.start, t.end, 0, 0, seconds);
        assert_eq!(target(5.5), Some(t.position));
        assert_eq!(target(-1.0), Some(t.start));
        assert_eq!(target(100.0), Some(t.end));
        assert_eq!(target(f64::NAN), None);
        assert_eq!(seek_target(t.start, t.end, 120_000_000, 660_000_000, 0.0), Some(120_000_000));
        assert_eq!(seek_target(t.start, t.end, 120_000_000, 660_000_000, 60.0), Some(660_000_000));
        assert_eq!(seek_target(t.start, t.start, 0, 0, 0.0), None);
    }
}
