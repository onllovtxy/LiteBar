//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::agents::{Agent, Maker};
use smooth_core::color::Color;
use smooth_core::config::Tool;
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::lyrics::{self, Song};
use smooth_core::removal::Remove;
use smooth_core::stash::{is_shot, read_text, Picture, StashKind};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Which of several answers to the same question counts. A slow one may arrive after a newer one, or after what it is
/// about was removed from the settings. Each answer carries the number of its question.
pub struct Turn(AtomicU64);
impl Turn {
    /// Another question: answers to the ones before no longer count.
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, SeqCst) + 1
    }
    pub fn counts(&self, turn: u64) -> bool {
        self.0.load(SeqCst) == turn
    }
}
pub static WEATHER: Turn = Turn(AtomicU64::new(0));
pub static TOWNS: Turn = Turn(AtomicU64::new(0));
pub static CALENDARS: Turn = Turn(AtomicU64::new(0));
pub static GITHUB: Turn = Turn(AtomicU64::new(0));
pub static DOCUMENTS: Turn = Turn(AtomicU64::new(0));

/// Everything that arrives from other threads. A number in front is the turn it belongs to.
pub enum Msg {
    GlassFrame(Vec<GlassPiece>),
    /// What is pinned in the Start menu of Windows, if it tells.
    StartPins(Option<Vec<smooth_core::tasks::Shortcut>>),
    Key(os::keys::Key),
    PlaybackFailed,
    Track(Option<os::media::Track>),
    Artwork(os::media::artwork::Response),
    Players(Vec<os::media::Player>),
    /// Recordings of the song with that key; `None` if nobody answered.
    Songs(String, Option<Vec<Song>>),
    Levels((u32, [f32; os::audio::BANDS])),
    Sound(os::audio::Sound),
    /// A key has changed the brightness, or could do no more.
    Brightness(u8),
    Net(os::net::Net),
    /// A Bluetooth device has connected or left.
    Device,
    Screens(Vec<os::power::Screen>),
    Charges(Vec<smooth_core::charge::Charge>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    /// Windows is in Xbox mode, or no longer.
    Xbox(bool),
    Keyboard(os::keyboard::Now),
    Language(os::language::Event),
    Desks(os::desks::Desks),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Numbers(os::badges::Numbers),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// Pictures dropped on the bar that were no files, and the text that came with them.
    Brought(Vec<Copied>, Option<String>),
    Downloaded(os::downloads::Download),
    /// Can Windows read words in pictures?
    Reads(bool),
    /// The words in a picture, or what went wrong.
    Words(Result<String, String>),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    /// Nobody was there to hear of the click on a notification of that app.
    Unheard(String),
    /// An app with that name could not open what was dropped on it.
    NotOpened(String),
    /// To be pinned to the bar behind that app, or first of all.
    Dropped(Vec<smooth_core::tasks::Shortcut>, Option<String>),
    /// A file that could not be written.
    NotSaved(PathBuf),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),

    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// Something was written in our own folder, by us or by somebody else.
    DataChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    /// The last files of the app whose menu was opened.
    Documents(u64, Vec<String>),
    Files(String, Vec<os::files::Hit>),
    Weather(u64, Result<Weather, String>),
    Towns(u64, Result<Vec<Town>, String>),
    /// Resolved city (or raw location) of this computer, if Windows tells.
    Here(u64, Option<Town>),
    Events(u64, Vec<Event>),
    Github(u64, Vec<(Date, u8, u32)>),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The agents of a program, if they could be read, and the files that tell about them where they are not always the same.
    Agents(Maker, Option<Vec<Agent>>, Vec<PathBuf>),
    /// The desktop picture of every screen, the accent colour of the main one, and blurred pictures for the glass.
    Wallpaper(Vec<(isize, Pixels)>, Option<Color>, Vec<(isize, Pixels)>),
    /// The wallpaper may have changed.
    DesktopChanged,
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// The drives that can be pulled out.
    Drives(Vec<os::drives::Drive>),
    /// Whether that one may be pulled out now.
    Ejected(os::drives::Drive, bool),
    /// What is in the recycle bin now.
    Recycled(String),
    ChosenTool(Tool, String),
    Failed(String),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<(String, Option<isize>)>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<(String, Option<isize>)>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok((key, window)) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key, window);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String, window: Option<isize>) {
        let _ = self.0.send((key, window));
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let (reader, mut sequence) = (os::clipboard::reader(), 0);
        while rx.recv().is_ok() {
            // Some programs clear it first and open it again to fill it, and would find us in the way.
            std::thread::sleep(Duration::from_millis(20));
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let shot = || is_shot(&from, os::keys::since_snip());
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(reader, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, shot()),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), shot()),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// Keep pictures that came as the bytes of a file. Whatever cannot be read is left out.
pub fn bring(link: &Link, pictures: Vec<Vec<u8>>, text: Option<String>) {
    let link = link.clone();
    thread("bring", move || {
        let one = |b: &Vec<u8>| {
            let png = b.starts_with(b"\x89PNG").then_some(&b[..]);
            // Never a screenshot, whatever was pressed a moment ago.
            keep_picture(&os::image::decode(b, 0).ok()?, png, false)
        };
        link.send(Msg::Brought(pictures.iter().filter_map(one).collect(), text));
    });
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, shot: bool) -> Option<Copied> {
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = Some(old).filter(|o| o.exists()).or_else(there).unwrap_or_else(|| {
        let what = if shot { tr("Screenshot") } else { tr("Picture") };
        own.join(format!("{what} {}.png", date::stamp(os::util::local_now())))
    });
    let bytes = match os::vault::read(&path) {
        Ok(b) => b.len(),
        // Not there yet, or sealed with a key that is gone.
        Err(_) => {
            let b = png.map_or_else(|| os::image::png(p), |b| Ok(b.to_vec())).ok()?;
            let n = b.len();
            smooth_core::store::write_atomic(&path, &os::vault::seal(b)).ok()?;
            n
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: bytes as u64, shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

pub fn reads(link: &Link) {
    let link = link.clone();
    thread("reads", move || link.send(Msg::Reads(os::ocr::ready())));
}
pub fn words(link: &Link, path: String) {
    let link = link.clone();
    thread("words", move || link.send(Msg::Words(os::ocr::read(&path).map(|l| read_text(&l)).map_err(|e| e.message()))));
}

/// Measures the computer when asked. `None`: nobody looks any more.
pub fn stats(link: &Link) -> Sender<Option<os::stats::Ask>> {
    let (tx, rx) = channel::<Option<os::stats::Ask>>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let Some(ask) = ask else {
                s.rest();
                continue;
            };
            let now = s.sample(&ask);
            let list = match &ask.top {
                Some((by, windows)) => Some(s.top(6, *by, windows)),
                None => {
                    s.clear_top();
                    None
                }
            };
            link.send(Msg::Stats(now, list));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
/// `folders`: also those of the Start menu.
pub fn apps(link: &Link, folders: bool) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        if folders {
            os::apps::sort_into_folders(&mut v);
        }
        let games = os::apps::steam();
        fn key(a: &os::apps::App) -> (&str, &str) {
            (&a.id, &a.name)
        }
        let shortcuts = smooth_core::tasks::steam_shortcuts(v.iter().map(key), games.iter().map(key));
        for (g, shortcut) in games.into_iter().zip(shortcuts) {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(i) = shortcut {
                let a = &mut v[i];
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_cached_key(|a| smooth_core::search::plain(&a.name));
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
pub fn drives(link: &Link) {
    let link = link.clone();
    thread("drives", move || link.send(Msg::Drives(os::drives::list())));
}
pub fn eject(link: &Link, d: os::drives::Drive) {
    let link = link.clone();
    thread("eject", move || {
        let done = os::drives::eject(&d);
        link.send(Msg::Ejected(d, done));
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
/// Ask Windows what is pinned in its Start menu.
pub fn start_pins(link: &Link) {
    let link = link.clone();
    thread("start-pins", move || link.send(Msg::StartPins(os::apps::start_pins())));
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn documents(link: &Link, id: String) {
    let (link, turn) = (link.clone(), DOCUMENTS.next());
    thread("documents", move || link.send(Msg::Documents(turn, os::jumps::recent(&id))));
}
/// Without this one, and with the next in its place.
pub fn forget_recent(link: &Link, path: String) {
    let link = link.clone();
    thread("recent", move || {
        os::apps::forget_recent(&path);
        link.send(Msg::Recent(os::apps::recent(6)))
    });
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
/// `everything`: ask the program of that name first, if it runs.
pub fn files(link: &Link, query: String, everything: bool) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        if let Some(hits) = everything.then(|| os::files::everything(&query, MAX)).flatten() {
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town, cfg: &smooth_core::config::WeatherCfg) {
    let town = t.clone();
    let cfg = cfg.clone();
    let (link, turn) = (link.clone(), WEATHER.next());
    thread("weather", move || {
        let res = match cfg.provider {
            smooth_core::config::WeatherProvider::Amap => fetch_amap_weather(&town, &cfg.amap_key),
            smooth_core::config::WeatherProvider::QWeather => fetch_qweather_weather(&town, &cfg),
        };
        link.send(Msg::Weather(turn, res))
    });
}

fn fetch_amap_weather(town: &Town, amap_key: &str) -> Result<Weather, String> {
    let key = amap_key.trim();
    if key.is_empty() {
        return Err(smooth_core::i18n::tr("Enter an Amap API key in settings first").into());
    }
    let ek = smooth_core::search::encode(key);
    let code = if !town.adcode.is_empty() {
        town.adcode.clone()
    } else {
        let mut found = None;
        let mut err = None;
        if !town.name.is_empty() && town.name != smooth_core::i18n::tr("Where I am") {
            let url = format!("https://restapi.amap.com/v3/config/district?key={ek}&keywords={}&subdistrict=0&extensions=base&output=json", smooth_core::search::encode(&town.name));
            match os::web::get(&url).ok().map(|j| feeds::amap_towns(&j)) {
                Some(Ok(list)) => found = list.into_iter().next().map(|x| x.adcode),
                Some(Err(e)) => err = Some(e),
                None => {}
            }
        }
        if found.is_none() && (town.lat != 0.0 || town.lon != 0.0) {
            let url = format!("https://restapi.amap.com/v3/geocode/regeo?key={ek}&location={:.6},{:.6}&extensions=base&output=json", town.lon, town.lat);
            match os::web::get(&url).ok().map(|j| feeds::amap_regeo(&j, town.lat, town.lon)) {
                Some(Ok(Some(x))) => found = Some(x.adcode),
                Some(Err(e)) if err.is_none() => err = Some(e),
                _ => {}
            }
        }
        found.ok_or_else(|| err.unwrap_or_else(|| "City not found".into()))?
    };
    let ec = smooth_core::search::encode(&code);
    let base_url = format!("https://restapi.amap.com/v3/weather/weatherInfo?key={ek}&city={ec}&extensions=base&output=json");
    let all_url = format!("https://restapi.amap.com/v3/weather/weatherInfo?key={ek}&city={ec}&extensions=all&output=json");
    let base_json = os::web::get(&base_url).map_err(|e| e.message())?;
    let forecast_json = os::web::get(&all_url).ok();
    feeds::amap_weather(&base_json, forecast_json.as_deref())
}

fn qweather_lang() -> &'static str {
    match smooth_core::i18n::language_code() {
        "zh-tw" => "zh-hant",
        c if c.starts_with("zh") => "zh",
        _ => "en",
    }
}

fn fetch_qweather_weather(town: &Town, cfg: &smooth_core::config::WeatherCfg) -> Result<Weather, String> {
    let key = cfg.qweather_key.trim();
    let host = cfg.qweather_host_clean();
    if key.is_empty() || host.is_empty() {
        return Err(smooth_core::i18n::tr("Enter an Amap API key in settings first").into());
    }
    let headers = [("X-QW-Api-Key", key), ("Accept-Encoding", "gzip")];
    let lang = qweather_lang();
    let mut lat = town.lat;
    let mut lon = town.lon;
    let loc = if !town.qweather_id.is_empty() {
        town.qweather_id.clone()
    } else if lat != 0.0 || lon != 0.0 {
        format!("{lon:.2},{lat:.2}")
    } else if !town.name.is_empty() {
        let lookup = format!("https://{host}/geo/v2/city/lookup?location={}&lang={lang}", smooth_core::search::encode(&town.name));
        let j = os::web::get_with_headers(&lookup, &headers).map_err(|e| e.message())?;
        let found = feeds::qweather_towns(&j)?.into_iter().next().ok_or_else(|| "City not found".to_string())?;
        lat = found.lat;
        lon = found.lon;
        found.qweather_id
    } else {
        return Err("City not found".into());
    };
    let eloc = smooth_core::search::encode(&loc);
    let now_url = format!("https://{host}/v7/weather/now?location={eloc}&lang={lang}");
    let h24_url = format!("https://{host}/v7/weather/24h?location={eloc}&lang={lang}");
    let d7_url = format!("https://{host}/v7/weather/7d?location={eloc}&lang={lang}");
    let now_json = os::web::get_with_headers(&now_url, &headers).map_err(|e| e.message())?;
    let hours_json = os::web::get_with_headers(&h24_url, &headers).ok();
    let days_json = os::web::get_with_headers(&d7_url, &headers).ok();
    let air_json = if lat != 0.0 || lon != 0.0 {
        let air_v1 = format!("https://{host}/airquality/v1/current/{lat:.2}/{lon:.2}?lang={lang}");
        os::web::get_with_headers(&air_v1, &headers).ok().or_else(|| {
            let air_v7 = format!("https://{host}/v7/air/now?location={eloc}&lang={lang}");
            os::web::get_with_headers(&air_v7, &headers).ok()
        })
    } else {
        let air_v7 = format!("https://{host}/v7/air/now?location={eloc}&lang={lang}");
        os::web::get_with_headers(&air_v7, &headers).ok()
    };
    feeds::qweather_weather(&now_json, hours_json.as_deref(), days_json.as_deref(), air_json.as_deref())
}

pub fn songs(link: &Link, key: String, url: String) {
    let link = link.clone();
    thread("lyrics", move || {
        let found = match os::web::get(&url) {
            Ok(j) => Some(lyrics::songs(&j)),
            Err(e) if os::web::missing(&e) => Some(vec![]),
            Err(_) => None,
        };
        link.send(Msg::Songs(key, found))
    });
}
pub fn towns(link: &Link, name: &str, cfg: &smooth_core::config::WeatherCfg) {
    let cfg = cfg.clone();
    let q = name.trim().to_string();
    let (link, turn) = (link.clone(), TOWNS.next());
    thread("towns", move || {
        if q.is_empty() || !cfg.has_credentials() {
            link.send(Msg::Towns(turn, Ok(vec![])));
            return;
        }
        let res = match cfg.provider {
            smooth_core::config::WeatherProvider::Amap => {
                let url = format!(
                    "https://restapi.amap.com/v3/config/district?key={}&keywords={}&subdistrict=1&extensions=base&output=json",
                    smooth_core::search::encode(cfg.amap_key.trim()),
                    smooth_core::search::encode(&q)
                );
                match os::web::get(&url) {
                    Ok(j) => feeds::amap_towns(&j),
                    Err(e) => Err(e.message()),
                }
            }
            smooth_core::config::WeatherProvider::QWeather => {
                let host = cfg.qweather_host_clean();
                let key = cfg.qweather_key.trim();
                let headers = [("X-QW-Api-Key", key), ("Accept-Encoding", "gzip")];
                let url = format!("https://{host}/geo/v2/city/lookup?location={}&lang={}", smooth_core::search::encode(&q), qweather_lang());
                match os::web::get_with_headers(&url, &headers) {
                    Ok(j) => feeds::qweather_towns(&j),
                    Err(e) => Err(e.message()),
                }
            }
        };
        link.send(Msg::Towns(turn, res));
    });
}
pub fn here(link: &Link, cfg: &smooth_core::config::WeatherCfg) {
    let cfg = cfg.clone();
    let (link, turn) = (link.clone(), TOWNS.next());
    thread("here", move || {
        let town = os::place::here().ok().map(|(lat, lon)| {
            match cfg.provider {
                smooth_core::config::WeatherProvider::Amap if !cfg.amap_key.trim().is_empty() => {
                    let url = format!(
                        "https://restapi.amap.com/v3/geocode/regeo?key={}&location={:.6},{:.6}&extensions=base&output=json",
                        smooth_core::search::encode(cfg.amap_key.trim()),
                        lon,
                        lat
                    );
                    if let Ok(j) = os::web::get(&url) {
                        if let Ok(Some(t)) = feeds::amap_regeo(&j, lat, lon) {
                            return t;
                        }
                    }
                }
                smooth_core::config::WeatherProvider::QWeather if cfg.has_credentials() => {
                    let host = cfg.qweather_host_clean();
                    let key = cfg.qweather_key.trim();
                    let headers = [("X-QW-Api-Key", key), ("Accept-Encoding", "gzip")];
                    let url = format!("https://{host}/geo/v2/city/lookup?location={lon:.2},{lat:.2}&lang={}", qweather_lang());
                    if let Ok(j) = os::web::get_with_headers(&url, &headers) {
                        if let Ok(list) = feeds::qweather_towns(&j) {
                            if let Some(t) = list.into_iter().next() {
                                return t;
                            }
                        }
                    }
                }
                _ => {}
            }
            Town { name: smooth_core::i18n::tr("Where I am").into(), region: String::new(), lat, lon, adcode: String::new(), qweather_id: String::new() }
        });
        link.send(Msg::Here(turn, town));
    });
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    // Many years of appointments can be longer than other documents.
    const LARGEST: usize = 32 << 20;
    let (link, turn) = (link.clone(), CALENDARS.next());
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let local = std::path::Path::new(u).is_file();
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = if local {
                ics::read_file(std::path::Path::new(u), LARGEST).unwrap_or_default()
            } else {
                match os::web::get_up_to(u, LARGEST) {
                    Ok(t) if ics::whole(&t) => {
                        let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                        t
                    }
                    _ => std::fs::read_to_string(&copy).unwrap_or_default(),
                }
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(turn, all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let (link, turn) = (link.clone(), GITHUB.next());
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(turn, feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it about an account; the usual one has no name.
/// Whether GitHub Copilot has been used on this computer.
pub fn copilot_found() -> bool {
    os::copilot::root().is_some()
}

pub fn agents(link: &Link, by: Maker) {
    let link = link.clone();
    thread("agents", move || {
        let (all, files) = match by {
            Maker::Copilot => os::copilot::root().map(|r| os::copilot::read(&r)).map_or((None, vec![]), |(all, files)| (Some(all), files)),
        };
        link.send(Msg::Agents(by, all, files));
    });
}

static LOOK: AtomicU64 = AtomicU64::new(0);
/// The longer side of the small picture of a desktop.
const SMALL: f32 = 480.0;
/// `screens`: all with a bar, the main one first, as id, x, y, width, height. `blur`: whether the glass needs pictures too.
pub fn wallpaper(link: &Link, screens: Vec<(isize, i32, i32, i32, i32)>, blur: bool, clear: bool) {
    let link = link.clone();
    let turn = LOOK.fetch_add(1, SeqCst) + 1;
    thread("wallpaper", move || {
        let (mut small, mut accent, mut blurred) = (vec![], None, vec![]);
        for (id, x, y, w, h) in screens {
            let now = os::wallpaper::current(x + w / 2, y + h / 2);
            let k = SMALL / w.max(h).max(1) as f32;
            let p = os::wallpaper::pixels(&now, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            if small.is_empty() {
                accent = smooth_core::color::accent(&p.rgba());
            }
            small.push((id, p));
            if clear {
                blurred.push((id, os::wallpaper::pixels(&now, w.max(1) as u32, h.max(1) as u32)));
            } else if blur {
                let mut p = os::wallpaper::pixels(&now, (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                blurred.push((id, p));
            }
        }
        // Drop the result if a newer check has started.
        if LOOK.load(SeqCst) == turn {
            link.send(Msg::Wallpaper(small, accent, blurred));
        }
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::picture() {
            link.send(os::image::load(&p, 16).map_or_else(|e| Msg::Failed(e.message()), |_| Msg::ChosenIcon(id, p)));
        }
    });
}

/// Let the user choose a program that stands in for one of Windows.
pub fn choose_tool(link: &Link, t: Tool) {
    let link = link.clone();
    thread("tool", move || {
        if let Some(p) = crate::pick::program() {
            link.send(Msg::ChosenTool(t, p));
        }
    });
}

use smooth_core::live::{self, Area, Pace, Rush};
pub fn glass_epoch() -> u64 {
    GLASS_EPOCH.load(SeqCst)
}
/// What was seen behind the glass of one screen: all of it, or the part that is different now.
pub struct GlassPiece {
    pub screen: isize,
    pub at: Area,
    pub epoch: u64,
    pub p: Pixels,
}
pub type GlassAreas = [Option<Area>; 2];
#[derive(Clone, Default)]
struct GlassTarget {
    run: bool,

    screens: Vec<(isize, i32, i32, i32, i32)>,
    exclude: Vec<isize>,
}
static GLASS_PENDING: AtomicBool = AtomicBool::new(false);
static GLASS_RUNNING: AtomicBool = AtomicBool::new(false);
static GLASS_TARGET: Mutex<Option<GlassTarget>> = Mutex::new(None);
static GLASS_AREAS: Mutex<Vec<(isize, GlassAreas)>> = Mutex::new(Vec::new());
/// When the pointer was last on the bar.
static GLASS_SOON: Mutex<Option<Instant>> = Mutex::new(None);
const PANEL_LINGER: Duration = Duration::from_secs(30);
static GLASS_STIR: AtomicU64 = AtomicU64::new(0);
static GLASS_THREAD: Mutex<Option<std::thread::Thread>> = Mutex::new(None);
/// Goes up when the pictures that pieces are put into have been thrown away.
static GLASS_EPOCH: AtomicU64 = AtomicU64::new(1);

fn glass_look() {
    if let Some(t) = GLASS_THREAD.lock().unwrap().as_ref() {
        t.unpark();
    }
}
/// Called by the UI thread right after handling `Msg::GlassFrame` to release backpressure.
pub fn glass_frame_done() {
    GLASS_PENDING.store(false, SeqCst);
    glass_look();
}
/// A window appeared, went or came to the front, so there may soon be something to see.
pub fn glass_stir() {
    GLASS_STIR.fetch_add(1, SeqCst);
    glass_look();
}
/// Refill visible regions when a new wallpaper texture replaces the last one.
pub fn glass_from_scratch() {
    GLASS_EPOCH.fetch_add(1, SeqCst);
    glass_look();
}
/// The pointer is on the bar, so something may open soon.
pub fn glass_soon() {
    let before = GLASS_SOON.lock().unwrap().replace(Instant::now());
    if before.is_none_or(|t| t.elapsed() > PANEL_LINGER) {
        glass_look();
    }
}
/// Tell the loop where glass is. When that is news it looks there at once. True if something opened that needs
/// a picture of what is behind it.
pub fn set_glass_areas(areas: Vec<(isize, GlassAreas)>) -> bool {
    let mut now = GLASS_AREAS.lock().unwrap();
    if *now == areas {
        return false;
    }
    *now = areas;
    drop(now);
    glass_look();
    true
}
/// One place that is being watched.
struct Eye {
    area: Area,
    caps: Magnifiers,
    last: Vec<u8>,
    spare: Vec<u8>,
    pace: Pace,
    rush: Rush,
    due: Instant,
    /// Since when a smaller area would do. Glass on the move changes its mind too often to follow at once.
    roomy: Option<Instant>,
}

/// Starts, updates, or stops the capture loop for Liquid Glass.
pub fn set_glass_target(link: &Link, active: bool, screens: Vec<(isize, i32, i32, i32, i32)>, exclude: Vec<isize>) {
    let run = active && !screens.is_empty();
    *GLASS_TARGET.lock().unwrap() = run.then_some(GlassTarget { run, screens, exclude });
    if !run {
        interrupt_capture();
        *GLASS_AREAS.lock().unwrap() = Vec::new();
        *GLASS_SOON.lock().unwrap() = None;
    }
    glass_look();
    if !run || GLASS_RUNNING.swap(true, SeqCst) {
        return;
    }
    let link = link.clone();
    thread("glass-loop", move || {
        *GLASS_THREAD.lock().unwrap() = Some(std::thread::current());
        loop {
            if glass_loop(&link).is_err() && GLASS_TARGET.lock().unwrap().is_some() {
                // Avoid a tight respawn loop if the helper cannot start.
                std::thread::park_timeout(Duration::from_secs(1));
            }
            let target = GLASS_TARGET.lock().unwrap();
            if target.as_ref().is_some_and(|t| t.run) {
                continue;
            }
            *GLASS_THREAD.lock().unwrap() = None;
            GLASS_RUNNING.store(false, SeqCst);
            break;
        }
    });
}

/// End the loop and wait for it. It owns windows and a capture of the screen, and the program must not end under its feet.
pub fn stop_glass() {
    *GLASS_TARGET.lock().unwrap() = None;
    interrupt_capture();
    glass_look();
    let since = Instant::now();
    while GLASS_RUNNING.load(SeqCst) && since.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A magnifier has a new picture only at every third frame of the monitor, so three of them take turns while
/// something moves behind the bar. Not two: they would show the older picture after the newer one.
/// Each takes some 33 MB, so the others are only there when they are needed.
#[derive(Default)]
struct Magnifiers {
    all: Vec<os::wallpaper::MagCapture>,
    turn: usize,
    /// Looks since the last one was made. Making one takes 40 ms, so not all at once.
    looks: u32,
    needed: Option<Instant>,
}
impl Magnifiers {
    const LINGER: Duration = Duration::from_secs(20);
    /// They start small and get their size when it is their turn: Windows keeps memory for the largest they ever had.
    fn new(exclude: &[isize]) -> Self {
        Self { all: os::wallpaper::MagCapture::new(64, 64, exclude).into_iter().collect(), ..Default::default() }
    }
    fn next(&mut self, fast: bool, exclude: &[isize]) -> Option<&mut os::wallpaper::MagCapture> {
        self.looks = self.looks.saturating_add(1);
        if fast {
            self.needed = Some(Instant::now());
            if self.all.len() < 3 && self.looks > 6 {
                self.all.extend(os::wallpaper::MagCapture::new(64, 64, exclude));
                self.looks = 0;
            }
        } else if self.all.len() > 1 && self.needed.is_none_or(|t| t.elapsed() > Self::LINGER) {
            self.all.truncate(1);
        }
        self.turn = if self.all.len() == 3 { (self.turn + 1) % 3 } else { 0 };
        self.all.get_mut(self.turn)
    }
}

// Magnification retains allocations after MagUninitialize, proportional to the
// capture area. Keep it out of the shell and end its process with the mode.
// One request in flight. Only changed rectangles cross the anonymous pipes.
static CAPTURE_CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);
#[cfg(test)]
pub fn capture_released() -> bool {
    !GLASS_RUNNING.load(SeqCst) && CAPTURE_CHILD.lock().unwrap().is_none()
}

struct CaptureSession;
fn interrupt_capture() {
    if let Some(child) = CAPTURE_CHILD.lock().unwrap().as_mut() {
        let _ = child.kill();
    }
}
impl Drop for CaptureSession {
    fn drop(&mut self) {
        let child = CAPTURE_CHILD.lock().unwrap().take();
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

type Request = (Vec<(isize, i32, i32, i32, i32)>, Vec<isize>, Vec<(isize, GlassAreas)>, u64, u64, bool);
type Reply = (u64, Vec<(isize, Area)>);
fn byte_count((x, y, w, h): Area) -> std::io::Result<usize> {
    if x < 0 || y < 0 || !(1..=32768).contains(&w) || !(1..=32768).contains(&h) || w * h > 64 * 1024 * 1024 {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(w as usize * h as usize * 4)
}
fn read_header<R: std::io::Read>(r: &mut R) -> std::io::Result<Vec<u8>> {
    let mut len = [0; 2];
    r.read_exact(&mut len)?;
    let mut bytes = vec![0; u16::from_le_bytes(len) as usize];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn write_header<W: std::io::Write>(w: &mut W, data: Vec<u8>) -> std::io::Result<()> {
    let len = u16::try_from(data.len()).map_err(|_| std::io::ErrorKind::InvalidData)?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(&data)
}
#[test]
#[ignore = "child process for glass integration tests"]
fn worker_fixture() {
    if std::env::var_os("SMOOTH_CAPTURE_FIXTURE").is_none() {
        return;
    }
    println!("READY");
    let _ = glass_worker();
}
pub fn glass_worker() -> std::io::Result<()> {
    use std::io::Write;
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    const MOVING: Duration = Duration::from_micros(16_600);
    let began = Instant::now();
    let mut eyes: std::collections::HashMap<(isize, usize), Eye> = Default::default();
    let mut epoch = 0;
    let mut stirred = 0;
    // When a panel was last open.
    let mut used: Option<Instant> = None;
    loop {
        let (screens, exclude, areas, e, news, soon): Request = serde_json::from_slice(&read_header(&mut input)?)?;
        if screens.len() > 64 || areas.len() > 64 || exclude.len() > 256 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        for &(_, x, y, w, h) in &screens {
            if x.unsigned_abs() > 1_000_000 || y.unsigned_abs() > 1_000_000 || !(1..=65536).contains(&w) || !(1..=65536).contains(&h) {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        for (_, pair) in &areas {
            for &area in pair.iter().flatten() {
                byte_count(area)?;
            }
        }
        os::wallpaper::MagCapture::listen();
        if e != epoch {
            epoch = e;

            eyes.values_mut().for_each(|e| {
                e.last.clear();
                e.due = Instant::now();
            });
        }
        eyes.retain(|k, _| screens.iter().any(|s| s.0 == k.0));

        let start = Instant::now();
        if std::mem::replace(&mut stirred, news) != news {
            for e in eyes.values_mut() {
                e.pace.wake();
                e.due = e.due.min(start);
            }
        }
        let mut next = start + Duration::from_millis(250);
        let mut out = vec![];
        for (id, x, y, w, h) in screens {
            let places = areas.iter().find(|a| a.0 == id).map_or([None; 2], |a| a.1);
            for (slot, place) in places.into_iter().enumerate() {
                let Some(area) = place.filter(|a| a.0.saturating_add(a.2) <= w && a.1.saturating_add(a.3) <= h) else {
                    if let Some(e) = eyes.get_mut(&(id, slot)) {
                        if !e.last.is_empty() {
                            used = Some(start);
                        }
                        (e.last, e.spare, e.due) = (vec![], vec![], start);
                        e.caps.all.truncate(1);
                    }
                    if slot == 1 {
                        // The first look of a magnifier takes long, and a panel should not have to wait for it.
                        let soon = soon || used.is_some_and(|t| start.saturating_duration_since(t) < PANEL_LINGER);
                        let ready = eyes.contains_key(&(id, 1));
                        if soon && !ready {
                            let caps = Magnifiers::new(&exclude);
                            for c in &caps.all {
                                c.capture_into(x, y, &mut vec![]);
                            }
                            eyes.insert((id, 1), Eye { area: (0, 0, w, h), caps, last: vec![], spare: vec![], pace: Pace::new(MOVING, MOVING), rush: Rush::default(), due: start, roomy: None });
                        } else if !soon && ready {
                            eyes.remove(&(id, 1));
                        }
                    }
                    continue;
                };
                // Long enough to cost next to nothing, short enough that nobody sees the glass start late.
                // The bar is always there, and is told when windows move. A panel lies over things that change by themselves.
                let pace = Pace::new(MOVING, Duration::from_millis(if slot == 0 { 100 } else { 40 }));
                let eye = eyes.entry((id, slot)).or_insert_with(|| Eye { area, caps: Default::default(), last: vec![], spare: vec![], pace, rush: Rush::default(), due: start, roomy: None });
                let smaller = eye.area != area && live::holds(eye.area, area);
                let since = *eye.roomy.get_or_insert(start);
                if !smaller {
                    eye.roomy = None;
                }
                if eye.area != area && (!smaller || eye.last.is_empty() || start - since > Duration::from_millis(400)) {
                    (eye.area, eye.pace, eye.due, eye.roomy) = (area, pace, start, None);
                    eye.last.clear();
                }
                let area = eye.area;
                if eye.due <= start {
                    let (ax, ay, aw, ah) = area;
                    if eye.caps.all.is_empty() {
                        eye.caps = Magnifiers::new(&exclude);
                    }
                    let (mut news, mut again) = (None, false);
                    if let Some(c) = eye.caps.next(slot == 0 && eye.rush.fast(began.elapsed()), &exclude) {
                        c.resize(aw, ah);
                        c.set_excluded(&exclude);
                        if c.capture_into(x.saturating_add(ax), y.saturating_add(ay), &mut eye.spare) {
                            news = if eye.last.len() == eye.spare.len() { live::changed(&eye.last, &eye.spare, aw as usize) } else { Some((0, 0, aw, ah)) };
                            std::mem::swap(&mut eye.last, &mut eye.spare);
                        } else {
                            again = c.in_doubt();
                        }
                    }
                    if let Some(n) = news {
                        let p = Pixels { w: n.2 as u32, h: n.3 as u32, bgra: live::cut(&eye.last, aw as usize, n) };
                        out.push(GlassPiece { screen: id, epoch, at: (ax + n.0, ay + n.1, n.2, n.3), p });
                    }
                    if news.is_some() {
                        eye.rush.changed(began.elapsed());
                    }
                    eye.due = if again { start } else { start + eye.pace.next(news.is_some()) };
                }
                next = next.min(eye.due);
            }
        }
        let reply: Reply = (next.saturating_duration_since(start).as_micros() as u64, out.iter().map(|p| (p.screen, p.at)).collect());
        write_header(&mut output, serde_json::to_vec(&reply)?)?;
        for piece in out {
            output.write_all(&piece.p.bgra)?;
        }
        output.flush()?;
    }
}

fn glass_loop(link: &Link) -> std::io::Result<()> {
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(uperiod: u32) -> u32;
        fn timeEndPeriod(uperiod: u32) -> u32;
    }

    use std::io::{BufReader, Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    command.arg("--glass-worker");
    #[cfg(test)]
    command.env("SMOOTH_CAPTURE_FIXTURE", "1").args(["--ignored", "--exact", "jobs::worker_fixture", "--nocapture"]);
    let mut child = command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut input = BufReader::new(child.stdout.take().unwrap());
    let mut output = child.stdin.take().unwrap();
    *CAPTURE_CHILD.lock().unwrap() = Some(child);
    let _session = CaptureSession;
    #[cfg(test)]
    {
        use std::io::BufRead;
        let mut line = String::new();
        while input.read_line(&mut line)? != 0 && !line.ends_with("READY\n") {
            line.clear();
        }
    }
    let mut exact = false;
    let result = (|| -> std::io::Result<()> {
        loop {
            let t = GLASS_TARGET.lock().unwrap().clone().unwrap_or_default();
            if !t.run {
                break;
            }
            // Something that just opened waits for its picture, and nobody takes the one before until it has it.
            if GLASS_PENDING.load(SeqCst) {
                std::thread::park_timeout(Duration::from_millis(4));
                continue;
            }
            let start = Instant::now();
            let epoch = glass_epoch();
            let areas = GLASS_AREAS.lock().unwrap().clone();
            let soon = GLASS_SOON.lock().unwrap().is_some_and(|t| t.elapsed() < PANEL_LINGER);
            write_header(&mut output, serde_json::to_vec(&(t.screens, t.exclude, areas, epoch, GLASS_STIR.load(SeqCst), soon))?)?;
            output.flush()?;
            let (delay, pieces): Reply = serde_json::from_slice(&read_header(&mut input)?)?;
            let next = start + Duration::from_micros(delay.min(250_000));
            let mut out = Vec::new();
            for (screen, at) in pieces {
                let mut p = Pixels { w: at.2 as u32, h: at.3 as u32, bgra: vec![0; byte_count(at)?] };
                input.read_exact(&mut p.bgra)?;
                out.push(GlassPiece { screen, epoch, at, p });
            }
            if !out.is_empty() {
                GLASS_PENDING.store(true, SeqCst);
                link.send(Msg::GlassFrame(out));
            }
            let wait = next.saturating_duration_since(Instant::now());
            let fast = wait < Duration::from_millis(20);
            if fast != exact {
                unsafe {
                    if fast {
                        timeBeginPeriod(1);
                    } else {
                        timeEndPeriod(1);
                    }
                }
                exact = fast;
            }
            if !wait.is_zero() {
                std::thread::park_timeout(wait);
            } else if start.elapsed() > Duration::from_millis(3) {
                // A look takes until the next frame by itself.
            } else if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(7));
            }
        }
        Ok(())
    })();
    if exact {
        unsafe {
            timeEndPeriod(1);
        }
    }
    result
}

#[test]
#[ignore = "requires the Windows desktop, no pixels saved"]
fn liquid_capture_regions() {
    let (link, rx) = Link::new(0);
    set_glass_areas(vec![(1, [Some((8, 8, 64, 64)), None])]);
    set_glass_target(&link, true, vec![(1, 0, 0, 320, 180)], vec![]);
    let received = rx.recv_timeout(Duration::from_secs(4));
    glass_frame_done();
    stop_glass();
    assert!(!GLASS_RUNNING.load(SeqCst));
    let Ok(Msg::GlassFrame(frames)) = received else { panic!("no frame") };
    assert_eq!(frames[0].at, (8, 8, 64, 64));
    assert_eq!(frames[0].p.bgra.len(), 64 * 64 * 4);
}

