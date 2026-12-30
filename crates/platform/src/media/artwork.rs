//! Match album artwork locally first. The workers drop superseded
//! requests, and the UI checks the song again before displaying a result.
use super::Track;
use crate::{
    image::{self, Pixels},
    sqlite::Db,
    web, Post,
};
use serde_json::Value;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{channel, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    app: String,
    title: String,
    artist: String,
    online: bool,
}
impl Request {
    pub fn for_track(t: &Track, online: bool) -> Option<Self> {
        if t.cover.is_some() || t.artist.trim().is_empty() || t.title.trim().is_empty() {
            return None;
        }
        let id = t.app.to_lowercase();
        if t.desktop.is_none() && !["cloudmusic", "netease", "qqmusic", "kugou", "kuwo", "kwmusic", "spotify", "foobar2000", "applemusic", "zunemusic"].iter().any(|s| id.contains(s)) {
            return None;
        }
        Some(Self { app: id, title: t.title.clone(), artist: t.artist.clone(), online })
    }
    fn netease(&self) -> bool {
        self.app.contains("cloudmusic") || self.app.contains("netease")
    }
}

fn fold(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
fn credits(credit: &str) -> impl Iterator<Item = &str> {
    credit.split(['/', ',', '、', '&', ';']).map(str::trim).filter(|s| !s.is_empty())
}
fn artist_matches(actual: &str, credit: &str) -> bool {
    let a = fold(actual);
    !a.is_empty() && (fold(credit) == a || credits(credit).any(|x| fold(x) == a))
}
fn image_id(url: &str) -> Option<i64> {
    let url = url.strip_prefix("orpheus://cache/?").unwrap_or(url);
    let file = url.split(['?', '#']).next()?.rsplit('/').next()?;
    file.split_once('.')?.0.parse::<i64>().ok().filter(|id| *id > 0)
}

fn same_track(obj: &Value, req: &Request) -> bool {
    let Some(name) = obj["name"].as_str() else { return false };
    if name.trim() != req.title.trim() && (fold(name).is_empty() || fold(name) != fold(&req.title)) {
        return false;
    }
    let Some(artists) = obj["artists"].as_array().or_else(|| obj["ar"].as_array()) else { return false };
    let mut names = artists.iter().filter_map(|v| v["name"].as_str()).filter(|s| !s.trim().is_empty());
    // Some sources list just the lead artist. When both list multiple
    // artists, a shared lead alone cannot identify the right recording.

    if names.clone().nth(1).is_some() && credits(&req.artist).nth(1).is_some() {
        names.all(|name| artist_matches(name, &req.artist))
    } else {
        names.any(|name| artist_matches(name, &req.artist))
    }
}
#[cfg(test)]
pub(super) fn duration(t: &Track) -> Option<f64> {
    let req = Request { app: t.app.clone(), title: t.title.clone(), artist: t.artist.clone(), online: false };
    if req.artist.is_empty() || req.title.is_empty() {
        return None;
    }
    let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("NetEase/CloudMusic");
    for file in ["playingList", "fmPlay"] {
        let path = root.join("webdata/file").join(file);
        if !path.metadata().is_ok_and(|m| m.len() <= 16 * 1024 * 1024) {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let Ok(doc) = serde_json::from_slice::<Value>(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes)) else { continue };
        if let Some(queue) = doc["list"].as_array().or_else(|| doc["queue"].as_array()) {
            if let Some(d) = unique_duration(queue.iter().flat_map(|x| [Some(x.get("track").unwrap_or(x)), x.pointer("/localTrack/onlineTrack")]).flatten(), &req) {
                return Some(d);
            }
        }
    }
    let title = serde_json::to_string(req.title.trim()).ok()?;
    let rows = Db::open(&root.join("Library/webdb.dat"))?
        .rows_text(c"SELECT jsonStr FROM dbTrack WHERE instr(CAST(jsonStr AS BLOB), CAST(?1 AS BLOB))>0 AND length(CAST(jsonStr AS BLOB))<131072 LIMIT 64", &title)?;
    let songs = rows.iter().filter_map(|row| serde_json::from_str::<Value>(row.first()?).ok()).collect::<Vec<_>>();
    unique_duration(songs.iter(), &req)
}
#[cfg(test)]
fn unique_duration<'a>(songs: impl Iterator<Item = &'a Value>, req: &Request) -> Option<f64> {
    let mut times = songs.filter(|v| same_track(v, req)).filter_map(|v| v["duration"].as_u64().or_else(|| v["dt"].as_u64())).filter(|v| (1000..=86400000).contains(v));
    let first = times.next()?;
    times.all(|v| v == first).then_some(first as f64 / 1000.)
}
fn collect_ids(obj: &Value, req: &Request, ids: &mut Vec<i64>) {
    if !same_track(obj, req) {
        return;
    }
    let album = obj.get("album").unwrap_or(&obj["al"]);
    let url = |key: &str| album[key].as_str().and_then(image_id);
    let number = |key: &str| album[key].as_i64().or_else(|| album[key].as_str()?.parse().ok());
    for id in [url("picUrl"), url("cover"), number("picId_str"), number("picId")].into_iter().flatten() {
        if id > 0 && ids.len() < 12 && !ids.contains(&id) {
            ids.push(id);
        }
    }
}

fn collect_rows(rows: Vec<Vec<String>>, req: &Request, ids: &mut Vec<i64>) {
    for row in rows {
        if let Some(track) = row.first().and_then(|s| serde_json::from_str(s).ok()) {
            collect_ids(&track, req, ids);
        }
    }
}

fn collect_queue(json: &[u8], req: &Request, ids: &mut Vec<i64>) {
    let Ok(doc) = serde_json::from_slice::<Value>(json.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(json)) else { return };
    let Some(queue) = doc["list"].as_array().or_else(|| doc["queue"].as_array()) else { return };
    for entry in queue {
        let track = entry.get("track").unwrap_or(entry);
        collect_ids(track, req, ids);
        if let Some(online) = entry.pointer("/localTrack/onlineTrack") {
            collect_ids(online, req, ids);
        }
    }
}

fn cached(dir: &Path, ids: &[i64]) -> Option<Pixels> {
    if ids.is_empty() {
        return None;
    }
    // Drop the read lock before opening any images. The player may be
    // writing another size of the same picture at the same time.
    let index = Db::open(&dir.join("index.dat"))?;
    let mut files = Vec::new();
    for &id in ids {
        let rows = index.rows(c"SELECT path FROM cache WHERE url LIKE '%/' || ?1 || '.%' AND size BETWEEN 256 AND 4194304 ORDER BY size DESC LIMIT 32", id)?;
        files.extend(rows.into_iter().filter_map(|row| row.into_iter().next()));
    }
    drop(index);
    for name in files {
        if name.len() != 36 || !name.strip_suffix(".dat").is_some_and(|s| s.bytes().all(|c| c.is_ascii_hexdigit())) {
            continue;
        }
        let path = dir.join(name);
        if !path.metadata().is_ok_and(|m| (256..=4194304).contains(&m.len())) {
            continue;
        }
        if let Ok(pic) = image::load(&path.to_string_lossy(), 400) {
            if pic.w >= 32 && pic.w.abs_diff(pic.h) < 5 {
                return Some(pic);
            }
        }
    }
    None
}

fn netease(root: &Path, req: &Request, ids: &mut Vec<i64>) -> Option<Pixels> {
    let dir = root.join("Statics");
    if !ids.is_empty() {
        return cached(&dir, ids);
    }

    // Playback history may not include the current song until it finishes.
    // Look up the literal, JSON-escaped title in the local catalog as well.
    let library = root.join("Library/webdb.dat");
    if let Some(rows) = Db::open(&library).and_then(|db| db.rows(c"SELECT jsonStr FROM historyTracks WHERE length(jsonStr)<131072 ORDER BY playtime DESC LIMIT 48", 0)) {
        collect_rows(rows, req, ids);
        if let Some(pic) = cached(&dir, ids) {
            return Some(pic);
        }
    }
    let start = ids.len();
    let title = serde_json::to_string(req.title.trim()).ok()?;
    if let Some(rows) =
        Db::open(&library).and_then(|db| db.rows_text(c"SELECT jsonStr FROM dbTrack WHERE instr(CAST(jsonStr AS BLOB), CAST(?1 AS BLOB))>0 AND length(CAST(jsonStr AS BLOB))<131072 LIMIT 64", &title))
    {
        collect_rows(rows, req, ids);
        if let Some(pic) = cached(&dir, &ids[start..]) {
            return Some(pic);
        }
    }
    // These two queue snapshots can be present even when SQLite is busy.
    for file in ["fmPlay", "playingList"] {
        let path = root.join("webdata/file").join(file);
        if !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= 16 * 1024 * 1024) {
            continue;
        }
        let Ok(bytes) = std::fs::read(path) else { continue };
        let start = ids.len();
        collect_queue(&bytes, req, ids);
        if let Some(pic) = cached(&dir, &ids[start..]) {
            return Some(pic);
        }
    }
    None
}
fn online(req: &Request, fresh: impl Fn() -> bool) -> Option<Pixels> {
    if !req.online || !fresh() {
        return None;
    }
    let escape = |s: &str| s.replace(['"', '\\'], " ");
    let q = smooth_core::search::encode(&format!("recording:\"{}\" AND artist:\"{}\"", escape(&req.title), escape(&req.artist)));
    let body = web::fetch(&format!("https://musicbrainz.org/ws/2/recording?fmt=json&limit=5&query={q}"), 1024 * 1024, |_| {}).ok()?;
    let data: Value = serde_json::from_slice(&body).ok()?;
    for song in data["recordings"].as_array()? {
        if song["title"].as_str().is_none_or(|s| fold(s) != fold(&req.title)) {
            continue;
        }
        if !song["artist-credit"].as_array().is_some_and(|a| a.iter().any(|v| v["name"].as_str().is_some_and(|s| artist_matches(s, &req.artist)))) {
            continue;
        }
        let Some(id) = song["releases"][0]["id"].as_str() else { continue };
        if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
            continue;
        }
        if !fresh() {
            return None;
        }
        let bytes = web::fetch(&format!("https://coverartarchive.org/release/{id}/front-250"), 4 * 1024 * 1024, |_| {}).ok()?;
        return image::decode(&bytes, 400).ok();
    }
    None
}
fn local(req: &Request, ids: &mut Vec<i64>) -> Option<Pixels> {
    if !req.netease() {
        return None;
    }
    let base = std::env::var_os("LOCALAPPDATA")?;
    netease(&Path::new(&base).join("NetEase/CloudMusic"), req, ids)
}

pub type Response = (Request, Arc<Pixels>);

// The times are relative to the track change, not cumulative delays.
const LOCAL_MS: &[u64] = &[0, 400, 1500, 3500, 7500, 15000, 30000];

fn run(
    rx: std::sync::mpsc::Receiver<Option<Request>>,
    post: Post<Response>,
    fetch: impl Fn(Request, u64),
    generation: &AtomicU64,
    lookup: impl Fn(&Request, &mut Vec<i64>) -> Option<Pixels>,
    schedule: &[u64],
) {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    let mut next = rx.recv();
    'songs: while let Ok(item) = next {
        let item = rx.try_iter().last().unwrap_or(item);
        let key = generation.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(req) = item {
            let start = Instant::now();
            let mut ids = Vec::new();
            let delays = if req.netease() {
                schedule
            } else if req.online {
                &[1500][..]
            } else {
                &[]
            };
            for &at in delays {
                match rx.recv_timeout(Duration::from_millis(at).saturating_sub(start.elapsed())) {
                    Ok(v) => {
                        next = Ok(v);
                        continue 'songs;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                // Recheck metadata if the first cache entry was stale.
                if matches!(at, 3500 | 15000) || Some(&at) == schedule.last() {
                    ids.clear();
                }
                let result = lookup(&req, &mut ids);
                match rx.try_recv() {
                    Ok(v) => {
                        next = Ok(v);
                        continue 'songs;
                    }
                    Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => {}
                }
                if let Some(p) = result {
                    generation.fetch_add(1, Ordering::AcqRel);
                    post((req, Arc::new(p)));
                    break;
                }
                if req.online && at == if req.netease() { 3500 } else { 1500 } {
                    fetch(req.clone(), key);
                }
            }
        }
        next = rx.recv();
    }
}

pub fn worker(post: Post<Response>) -> Sender<Option<Request>> {
    let (tx, rx) = channel();
    let (send, jobs) = channel::<(Request, u64)>();
    let current = Arc::new(AtomicU64::new(0));
    let generation = current.clone();
    let deliver = post.clone();
    // A slow network response for an old track must never block a local hit.
    crate::util::thread("album-online", move || {
        while let Ok(job) = jobs.recv() {
            let (req, key) = jobs.try_iter().last().unwrap_or(job);
            let fresh = || generation.load(Ordering::Acquire) == key;
            if fresh() {
                if let Some(pic) = online(&req, fresh) {
                    if fresh() {
                        deliver((req, Arc::new(pic)));
                    }
                }
            }
        }
    });
    crate::util::thread("album-art", move || {
        run(
            rx,
            post,
            |req, key| {
                let _ = send.send((req, key));
            },
            &current,
            local,
            LOCAL_MS,
        );
    });
    tx
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_name_different_artist() {
        let req = Request { app: "cloudmusic.exe".into(), title: "雨".into(), artist: "甲 / 乙".into(), online: false };
        let json = r#"{"name":"雨","artists":[{"name":"甲"}],"album":{"picUrl":"https://example.org/123.jpg?x"}}"#;
        let find = |s: &str| {
            let mut ids = vec![];
            collect_ids(&serde_json::from_str(s).unwrap(), &req, &mut ids);
            ids
        };
        assert_eq!(find(json), vec![123]);
        assert_eq!(find(&json.replace(r#"{"name":"甲"}"#, r#"{"name":"甲"},{"name":"乙"}"#)), vec![123]);
        assert!(find(&json.replace(r#"{"name":"甲"}"#, r#"{"name":"甲"},{"name":"丙"}"#)).is_empty());
        assert!(find(&json.replace('甲', "丙")).is_empty());
        assert!(find(&json.replace('雨', "雪")).is_empty());
        assert!(online(&req, || true).is_none());
    }

    fn example(title: &str) -> Request {
        Request { app: "cloudmusic.exe".into(), title: title.into(), artist: "Artist".into(), online: false }
    }

    #[test]
    fn playlist_and_radio_supply_alternate_cache_keys_without_history() {
        let req = example("Song");
        let mut ids = vec![];
        collect_queue(
            br#"{"list":[
            {"track":{"name":"Song","artists":[{"name":"Unrelated"}],"album":{"picId":11}}},
            {"track":{"name":"Song","artists":[{"name":"Artist"}],"album":{"picUrl":"","cover":"https://example.org/22.jpg?size=1","picId":"33"}}},
            {"track":{"name":"Other","artists":[{"name":"Artist"}],"album":{"picId":44}}}
        ]}"#,
            &req,
            &mut ids,
        );
        assert_eq!(ids, [22, 33]);
        collect_queue(br#"{"queue":[{"name":"Song","ar":[{"name":"Artist"}],"al":{"picUrl":"orpheus://cache/?http://example.org/55.jpg?type=webp","picId_str":"55"}}]}"#, &req, &mut ids);
        assert_eq!(ids, [22, 33, 55]);
        collect_queue(b"{", &req, &mut ids);
        assert_eq!(ids, [22, 33, 55]);
    }

    #[test]
    fn later_local_hit_cancels_retries_without_an_online_request() {
        use std::sync::atomic::AtomicUsize;
        let (tx, rx) = channel();
        let (ready, result) = channel();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let job = std::thread::spawn(move || {
            run(
                rx,
                Arc::new(move |(r, _)| ready.send(r.title).unwrap()),
                |_, _| panic!("offline"),
                &AtomicU64::new(0),
                move |_, _| {
                    let n = count.fetch_add(1, Ordering::Relaxed);
                    (n == 3).then(|| Pixels { w: 1, h: 1, bgra: vec![0; 4] })
                },
                &[0, 0, 0, 0, 0],
            );
        });
        tx.send(Some(example("Late"))).unwrap();
        assert_eq!(result.recv_timeout(Duration::from_secs(3)).unwrap(), "Late");
        drop(tx);
        job.join().unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn last_retry_refreshes_a_stale_album_id() {
        let (tx, rx) = channel();
        let (ready, result) = channel();
        let initial = std::sync::atomic::AtomicBool::new(true);
        let job = std::thread::spawn(move || {
            run(
                rx,
                Arc::new(move |(r, _)| ready.send(r.title).unwrap()),
                |_, _| panic!("offline"),
                &AtomicU64::new(0),
                move |_, ids| {
                    if initial.swap(false, Ordering::Relaxed) {
                        ids.push(42);
                        return None;
                    }
                    ids.is_empty().then(|| Pixels { w: 1, h: 1, bgra: vec![0; 4] })
                },
                &[0, 1],
            );
        });
        tx.send(Some(example("Revised"))).unwrap();
        assert_eq!(result.recv_timeout(Duration::from_secs(3)).unwrap(), "Revised");
        drop(tx);
        job.join().unwrap();
    }

    #[test]
    fn superseded_lookup_does_not_publish_its_result() {
        let (tx, rx) = channel();
        let (ready, result) = channel();
        tx.send(Some(example("First"))).unwrap();
        let replace = tx.clone();
        let job = std::thread::spawn(move || {
            let next = std::sync::Mutex::new(Some(replace));
            run(
                rx,
                Arc::new(move |(r, _)| ready.send(r.title).unwrap()),
                |_, _| panic!("offline"),
                &AtomicU64::new(0),
                move |r, _| {
                    if r.title == "First" {
                        next.lock().unwrap().take().unwrap().send(Some(example("Second"))).unwrap();
                    }
                    Some(Pixels { w: 1, h: 1, bgra: vec![0; 4] })
                },
                &[0],
            );
        });
        assert_eq!(result.recv_timeout(Duration::from_secs(3)).unwrap(), "Second");
        drop(tx);
        job.join().unwrap();
    }

    #[test]
    #[ignore = "read-only check with NetEase playing a song whose image is cached"]
    fn live_artwork_without_network() {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok().unwrap();
        let players = super::super::desktop::scan(&[]);
        let track = &players.iter().find(|p| p.track.desktop == Some("网易云音乐")).expect("no NetEase track").track;
        let req = Request::for_track(track, false).unwrap();
        let picture = local(&req, &mut Vec::new());
        unsafe { CoUninitialize() };
        let p = picture.expect("no matching local artwork");
        assert!(p.w >= 32 && p.w.abs_diff(p.h) < 5);
        println!("Loaded current local artwork {}x{}", p.w, p.h);
    }
    #[test]
    #[ignore = "needs a local NetEase cache"]
    fn cached_artwork() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let root = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("NetEase/CloudMusic");
        let rows = Db::open(&root.join("Library/webdb.dat")).unwrap().rows(c"SELECT jsonStr FROM historyTracks ORDER BY playtime DESC LIMIT 1", 0).unwrap();
        let obj: Value = serde_json::from_str(&rows[0][0]).unwrap();
        let req = Request { app: "cloudmusic.exe".into(), title: obj["name"].as_str().unwrap().into(), artist: obj["artists"][0]["name"].as_str().unwrap().into(), online: false };
        let p = local(&req, &mut Vec::new()).unwrap();
        println!("local artwork {}x{}", p.w, p.h);
        assert!(p.w >= 32);
    }
}
