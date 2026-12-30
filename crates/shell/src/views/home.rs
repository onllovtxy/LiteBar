//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{greeting, music_color};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::date::{countdown, minutes, part, Part};
use smooth_core::i18n::{capital, pair, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

const W: f32 = 304.0;
const PLAYER_W: f32 = 420.0;
const PAD: f32 = 16.0;
/// The list under the header, with three notifications in it, and with six.
const LIST: f32 = 176.0;
const LIST_MOST: f32 = 360.0;
/// Shorter than this a list is of no use.
const SHORT: f32 = 120.0;
/// A row in the list of the day.
const EVENT: f32 = 40.0;

fn tabs(st: &State) -> Vec<Tab> {
    if st.cfg.home.notifications {
        vec![Tab::Notes]
    } else {
        vec![]
    }
}
fn has_lyrics(st: &State) -> bool {
    st.cfg.pill.lyrics && st.music().is_some()
}
/// The tab on show; Home only keeps notifications (plus lyrics while playing music).
fn tab(st: &State) -> Option<Tab> {
    // The words have their button where the song is.
    if st.tab == Tab::Lyrics && has_lyrics(st) {
        return Some(Tab::Lyrics);
    }
    tabs(st).into_iter().next()
}

/// What there is room for.
struct Parts {
    media: bool,
    /// How tall the notification list is.
    list: Option<f32>,
}
impl Parts {
    fn height(&self) -> f32 {
        let mut y = PAD + 48.0 + 10.0;
        if self.media {
            y += 104.0 + 10.0;
        }
        if let Some(list) = self.list {
            y += list + PAD;
        } else {
            y += PAD - 10.0;
        }
        y
    }
}
fn parts(st: &State, ctx: Ctx) -> Parts {
    let (h, room) = (&st.cfg.home, crate::layout::room(st, ctx));
    let mut p = Parts { media: h.media && st.track.is_some(), list: tab(st).map(|_| SHORT) };
    let most = (SHORT + room - p.height()).max(SHORT);
    let roomy = needs(st).min(LIST_MOST).min((most - crate::layout::strip(st) - 16.0).max(LIST));
    p.list = p.list.map(|_| most.min(LIST).max(roomy).max(SHORT));
    p
}
/// How tall the notification list has to be for all that waits there.
fn needs(st: &State) -> f32 {
    if st.cfg.home.notifications {
        rows(st, Tab::Notes) as f32 * row_height(Tab::Notes) + 34.0
    } else {
        0.0
    }
}
/// Whether the whole month leaves no room for the lists.
pub fn crowded_out(_st: &State, _ctx: Ctx) -> bool {
    false
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, parts(st, ctx).height().min(crate::layout::room(st, ctx)))
}

pub fn player_size(st: &State) -> (f32, f32) {
    (PLAYER_W, PAD * 2.0 + 116.0 + if tab(st) == Some(Tab::Lyrics) { 10.0 + LIST } else { 0.0 })
}
pub fn draw_player(ui: &mut Ui) {
    let mut a = ui.p.area().inset(PAD, PAD);
    media(ui, a.cut_top(116.0));
    a.cut_top(10.0);
    if tab(ui.st) == Some(Tab::Lyrics) {
        match rows(ui.st, Tab::Lyrics) {
            0 => no_words(ui, a),
            n => ui.out.body = Some((a, n as f32 * row_height(Tab::Lyrics))),
        }
    }
}
fn no_words(ui: &mut Ui, list: Rect) {
    let st = ui.st;
    // Until there is an answer it only says whose words they are going to be.
    let title = if st.lyrics.is_some() { tr("No lyrics for this song") } else { st.track.as_ref().map_or("", |t| &t.title) };
    ui.empty(list, g::TEXT, title, tr("They come from lrclib.net"));
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let parts = parts(st, ui.ctx);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(48.0);
    a.cut_top(10.0);
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(32.0).center(28.0, 28.0);
        ui.chosen(b, 14.0, 0.18);
        ui.p.icon(g::DOWNLOAD, b, 13.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 14.0, Act::Open(What::Update));
        head.cut_right(6.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 24.0, 600) + 4.0;
    ui.right(&time, head.cut_right(w), 24.0, 600, c.text);
    head.cut_right(8.0);
    ui.text(&greeting(st), rect(head.x, head.y + 3.0, head.w, 23.0), 16.5, 600, c.text);
    let mut date = capital(&st.long_date(st.today()));
    if let Some(d) = st.second(st.today()) {
        date += &format!(" · {}", d.full);
    }
    ui.text(&date, rect(head.x, head.y + 27.0, head.w, 17.0), 12.0, 400, c.dim);

    if parts.media {
        media(ui, a.cut_top(104.0));
        a.cut_top(10.0);
    }
    if let (Some(on), Some(height)) = (tab(st), parts.list) {
        let mut list = a.cut_top(height.min(a.h));
        let rows = rows(st, on);
        if on == Tab::Notes && rows > 0 {
            ui.button(list.cut_bottom(28.0).center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
            list.cut_bottom(6.0);
        }
        if rows == 0 {
            match on {
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => {}
                Tab::Lyrics => no_words(ui, list),
                _ => {}
            }
        } else {
            ui.out.body = Some((list, rows as f32 * row_height(on)));
        }
    }
}

/// How many weeks the calendar of the clock shows: always as many as the longest month has, so that it stays as it is while
/// one turns its leaves.
const WEEKS: usize = 6;
const CAL_W: f32 = 308.0;
const CAL_PAD: f32 = 14.0;
const CAL_HEAD: f32 = 30.0;
const CAL_WEEK: f32 = 20.0;
const CAL_ROW: f32 = 34.0;
const CAL_LUNAR: f32 = 20.0;
pub fn month_size(st: &State, _ctx: Ctx) -> (f32, f32) {
    (CAL_W, CAL_PAD * 2.0 + calendar_height(st, WEEKS))
}
/// The month on its own, for the clock (without the agenda list or input).
pub fn month(ui: &mut Ui) {
    let a = ui.p.area().inset(CAL_PAD, CAL_PAD);
    calendar(ui, a, 0, Some(WEEKS));
}

fn player_target(st: &State, source: &str) -> Option<Act> {
    if source.is_empty() {
        return None;
    }
    let windows = st.wins.iter().filter_map(|w| Some((st.owner.get(&w.hwnd)?.as_str(), w.aumid.as_str(), w.exe.as_str())));
    if let Some(id) = smooth_core::tasks::media_owner(source, windows) {
        return Some(Act::App(id.to_owned()));
    }
    let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
    let idx = smooth_core::tasks::media_app(source, &apps)?;
    Some(Act::Launch(st.apps[idx].id.clone()))
}

/// The name of a program that plays. Some go by a file, others by a number.
pub fn player_name(st: &State, source: &str) -> String {
    match player_target(st, source) {
        Some(Act::App(id) | Act::Launch(id)) => st.app_name(&id),
        _ => st.app_name(source),
    }
}

fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    let open = player_target(st, &t.app).map(|act| match act {
        Act::App(id) => Act::Playing(id),
        other => other,
    });
    ui.wash(r, 18.0, tint, 0.07);
    let mut a = r.inset(12.0, 12.0);
    let side = a.h.min(92.0);
    let cover = a.cut_left(side);
    match &st.cover {
        Some(k) => ui.p.image(&k.1, cover, cover.w / 2., 1.0),
        None => {
            ui.plate(cover, cover.w / 2., c.track);
            let icon_s = (side * 0.48).round();
            ui.picture(&IconRef::App(t.app.clone()), cover.center(icon_s, icon_s));
        }
    }
    if let Some(act) = &open {
        let s = ui.spot(cover, tr("Open"), 13.0, act.clone());
        s.detail = t.title.clone();
    }
    a.cut_left(12.0);
    let mut top = a.cut_top(40.0);
    use smooth_platform::media::{Cmd, Mode};
    if let Some(mode) = t.details.mode {
        let (glyph, label) = match mode {
            Mode::Order => ('\u{E8FD}', tr("In order")),
            Mode::List => ('\u{E8EE}', tr("Repeat all")),
            Mode::One => ('\u{E8ED}', tr("Repeat one")),
            Mode::Shuffle => ('\u{E8B1}', tr("Shuffle")),
            Mode::Smart => ('\u{EB51}', tr("Heartbeat mode")),
        };
        let b = top.cut_right(36.).center(32., 32.);
        ui.p.fill(b, 16., c.track);
        ui.icon_button(b, glyph, label, Act::Media(t.desktop_target.map_or(Cmd::Mode, Cmd::DesktopMode))).tip = Some(label.into());
    }
    if let Some(active) = t.details.shuffle {
        let b = top.cut_right(36.).center(32., 32.);
        if active {
            ui.p.fill(b, 16., c.accent.alpha(0.3));
        }
        ui.icon_button(b, '\u{E8B1}', tr("Shuffle"), Act::Media(Cmd::Shuffle)).tip = Some(tr("Shuffle").into());
    }
    if t.sources > 1 {
        // With a dot for each, one goes straight to the right one. A long row of them says nothing.
        let dots = if t.sources <= 5 { t.sources } else { 0 };
        let b = top.cut_right((dots as f32 * 13.0).max(30.0));
        ui.icon_button(rect(b.cx() - 14.0, b.y - 3.0, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(Cmd::Source(t.source.map_or(0, |i| (i + 1) % t.sources))));
        for i in 0..dots {
            let r = rect(b.cx() + (i as f32 - dots as f32 / 2.0) * 13.0, b.y + 25.0, 13.0, 15.0);
            let on = t.source == Some(i);
            ui.p.circle(r.cx(), r.cy(), if on { 3.0 } else { 2.5 }, if on { c.text } else { c.faint });
            let who = st.players.get(i).filter(|_| st.players.len() == t.sources).map(|p| player_name(st, &p.app));
            let s = ui.spot(r, who.as_deref().unwrap_or(tr("Another player")), 6.5, Act::Media(Cmd::Source(i)));
            s.role = Role::Toggle(on);
            s.tip = who;
        }
        top.cut_right(6.0);
    }
    if has_lyrics(st) {
        let on = tab(st) == Some(Tab::Lyrics);
        let b = top.cut_right(34.0);
        let b = rect(b.x, b.y - 3.0, 28.0, 28.0);
        if on {
            ui.p.fill(b, 14.0, tint.alpha(0.3));
        }
        let back = tabs(st).first().copied().unwrap_or_default();
        ui.icon_button(b, g::TEXT, tr("Lyrics"), Act::Tab(if on { back } else { Tab::Lyrics })).role = Role::Toggle(on);
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(artist, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    if let Some(act) = open {
        let tw = ui.p.measure(&t.title, 14.5, 600).max(ui.p.measure(artist, 12.5, 400));
        let hit = rect(top.x - 4.0, top.y, (tw + 8.0).min(top.w + 4.0), top.h);
        let s = ui.spot(hit, tr("Open"), 8.0, act);
        s.detail = t.title.clone();
    }
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.has_timeline() && st.cfg.pill.progress {
        // A song runs from left to right in every language.
        let mut ends = [now, t.duration].map(|s| countdown(s as i64));
        let w = ui.p.measure(&ends[1], 11.5, 400) + 10.0;
        if st.rtl {
            ends.reverse();
        }
        let mut row = rect(a.x, a.y + 3.0, a.w, 14.0);
        ui.text(&ends[0], row.cut_left(w), 11.5, 400, c.dim);
        ui.right(&ends[1], row.cut_right(w), 11.5, 400, c.dim);
        let line = row;
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(ui.fixed(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), bar), 2.0, tint);
        if t.can_seek {
            ui.p.circle(ui.fixed(rect(bar.x + bar.w * v, bar.y, 0.0, 4.0), bar).x, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
    }
    let [prev, toggle, next] = t.buttons();
    let kw = keys.w.min(128.0);
    transport_keys(ui, keys.cut_left(kw), t.playing, prev, toggle, next);
    if keys.w >= 72.0 {
        keys.cut_left(14.0);
        loudness(ui, keys, &t.app);
    }
}

/// The volume of the program that plays, not of the computer.
fn loudness(ui: &mut Ui, mut r: Rect, source: &str) {
    let (st, c) = (ui.st, ui.c);
    let app = st.apps.iter().find(|a| a.id.eq_ignore_ascii_case(source));
    let windows = st.wins.iter().flat_map(|w| [w.aumid.as_str(), st.owner.get(&w.hwnd).map_or("", String::as_str)].map(|id| (id, w.exe.as_str())));
    let programs = windows.chain(app.map(|a| (a.id.as_str(), a.target.as_str())));
    let mixer = &st.sound.sessions;
    let found = smooth_core::tasks::media_audio(source, mixer.iter().map(|s| s.exe.as_str()), programs, app.map_or("", |a| a.place.trim_end_matches('\\')));
    let Some(s) = found.and_then(|exe| mixer.iter().find(|s| s.exe == exe)).or_else(|| st.sound.player_session(source, &st.wins)) else { return };
    let (name, v) = (player_name(st, source), if s.muted { 0.0 } else { s.volume.clamp(0.0, 1.0) });
    let icon = ui.icon_button(
        r.cut_left(28.0).center(28.0, 28.0),
        if s.muted { g::MUTE } else { super::bar::loud(v) },
        &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }),
        Act::MuteApp(s.exe.clone(), !s.muted),
    );
    icon.role = Role::Toggle(s.muted);
    let line = rect(r.x + 4.0, r.y, r.w - 10.0, r.h);
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    ui.p.fill(bar, 2.0, c.track);
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, c.dim);
    ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, c.text);
    let spot = ui.spot(line, &pair(tr("Volume"), &name), 0.0, Act::Slide(Slide::App(s.exe.clone())));
    (spot.role, spot.glow, spot.value) = (Role::Slider, None, v);
    spot.tip = Some(format!("{name}{}{}", smooth_core::i18n::comma(), super::bar::percent(v)));
}

pub(super) fn transport_keys(
    ui: &mut Ui,
    keys: Rect,
    playing: bool,
    prev: Option<smooth_platform::media::Cmd>,
    toggle: Option<smooth_platform::media::Cmd>,
    next: Option<smooth_platform::media::Cmd>,
) {
    let c = ui.c;
    let m = keys.center(128.0, 32.0);
    // They point along the song, so they stay in their order.
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| ui.fixed(rect(m.x + x, m.y, 32.0, 32.0), m));
    if let Some(cmd) = prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(cmd));
    }
    if let Some(cmd) = toggle {
        ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
        let ink = match c.edge {
            Some(_) => c.solid,
            None if c.dark => smooth_core::color::rgb(0x111114),
            None => smooth_core::color::Color::WHITE,
        };
        ui.p.icon(if playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
        ui.spot(k, if playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(cmd));
    }
    if let Some(cmd) = next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(cmd));
    }
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Lyrics => st.lyrics.as_ref().map_or(0, |l| l.len()),
        Tab::Notes => st.note_rows().len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
        Tab::Lyrics => 34.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &pair(tr("Copy"), &title), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.p.verbatim(|| ui.text(&title, r, 13.0, 400, c.text));
                } else {
                    ui.p.verbatim(|| ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text));
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            let [more, clear] = a.center(a.w.min(340.0), 28.0).columns(2, 8.0)[..] else { return };
            ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
            ui.button(clear, None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Lyrics => {
            let now = st.line();
            let seek = st.track.as_ref().is_some_and(|t| t.can_seek);
            for (i, l) in st.lyrics.iter().flat_map(|l| l.iter()).enumerate() {
                let r = a.cut_top(h);
                let words = if l.text.is_empty() { "♪" } else { &l.text };
                if i == now.unwrap_or(0) {
                    ui.out.centre = Some(r);
                }
                if seek {
                    ui.spot(r.inset(0.0, 1.0), words, 10.0, Act::Seek(l.at));
                }
                let (size, weight, color) = if now == Some(i) { (14.5, 600, c.text) } else { (13.5, 400, c.dim) };
                ui.text(words, r.inset(12.0, 0.0), size, weight, color);
            }
        }
        Tab::Notes => {
            let rows = st.note_rows();
            if let Some(first) = rows.iter().position(|r| r.open) {
                let n = rows.iter().filter(|r| r.open).count();
                ui.plate(rect(a.x, a.y + first as f32 * h + 1.0, a.w, n as f32 * h - 2.0), 12.0, c.card);
            }
            for row in rows {
                let n = &st.notes[row.i];
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &pair(n.whole_sender(), format!("{}. {}", n.title, n.body)), 12.0, Act::NoteOpen(n.id)).alt = super::note::about(st, n, false).unwrap_or(Act::None);
                r.cut_left(4.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(8.0);
                let close = r.cut_right(26.0).center(26.0, 26.0);
                if row.open || row.behind.is_empty() {
                    ui.icon_button(close, g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                } else {
                    ui.icon_button(close, g::CLOSE, tr("Dismiss all"), Act::NotesDismiss(std::iter::once(n.id).chain(row.behind.iter().copied()).collect()));
                }
                ui.right(&ago(st, n.at), rect(r.right() - 52.0, r.y + 8.0, 48.0, 16.0), 11.5, 400, c.faint);
                ui.headline(&n.title, n.source.as_deref(), rect(r.x, r.y + 6.0, (r.w - 54.0).max(20.0), 20.0), 13.0);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                let mut words = rect(r.x, r.y + 25.0, r.w, 32.0);
                if let Some(from) = row.group {
                    let b = words.cut_right(60.0);
                    let b = rect(b.x + 4.0, b.y + 3.0, 54.0, 24.0);
                    let label = if row.open { tr("Only the newest") } else { tr("Show all of them") };
                    ui.plate(b, 12.0, c.card);
                    ui.p.icon(if row.open { g::UP } else { g::DOWN }, rect(b.right() - 24.0, b.y, 20.0, b.h), 10.0, c.dim);
                    ui.right(&format!("+{}", row.behind.len()), rect(b.x, b.y, b.w - 26.0, b.h), 11.5, 600, c.dim);
                    ui.spot(b, label, 12.0, Act::Unfold(from)).detail = n.app.clone();
                }
                ui.p.text(&body, words, smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
        }
    }
}

/// `fixed`: so many weeks of the whole month, whatever is chosen for the panel of the pill.
fn lunar(st: &State) -> bool {
    use smooth_core::config::Calendar;
    st.cfg.general.second_calendar == Calendar::Chinese && st.cfg.general.calendar != Calendar::Chinese && smooth_core::i18n::language_code().starts_with("zh")
}
fn calendar_height(st: &State, weeks: usize) -> f32 {
    CAL_HEAD + CAL_WEEK + weeks as f32 * CAL_ROW + if lunar(st) { CAL_LUNAR } else { 0. }
}
fn lunar_text(info: &smooth_core::lunar::Lunar) -> String {
    std::iter::once(info.detail()).chain(info.festivals().map(str::to_owned)).collect::<Vec<_>>().join(" · ")
}
fn calendar(ui: &mut Ui, mut a: Rect, _events: usize, fixed: Option<usize>) {
    let (st, c) = (ui.st, ui.c);
    let (whole, weeks) = (true, fixed.unwrap_or(WEEKS));
    let today = st.today();
    ui.out.leaves = Some(rect(a.x, a.y, a.w, calendar_height(st, weeks)));
    let mut head = a.cut_top(CAL_HEAD);
    let step = |n: i64| Act::Day(st.leaf(n, whole));
    ui.icon_button(head.cut_right(28.0).center(26.0, 26.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(28.0).center(26.0, 26.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(58.0).inset(2.0, 2.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = st.month_year(st.day);
    let w = ui.p.measure(&title, 13.5, 600) + 28.0;
    let mut t = head.cut_left(w);
    if fixed.is_none() {
        ui.spot(t.inset(-4.0, 2.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
        ui.p.icon(if st.month { g::UP } else { g::DOWN }, t.cut_right(18.0), 10.0, c.dim);
        head.cut_left(6.0);
    }
    ui.text(&title, t, 13.5, 600, c.text);
    // What the chosen day is called in the second calendar, if that fits.
    if lunar(st) {
        let row = a.cut_top(CAL_LUNAR).inset(4., 0.);
        if let Some(info) = smooth_core::lunar::lookup(st.day) {
            let text = lunar_text(&info);
            ui.text(&text, row, 11.5, 500, c.dim);
            ui.spot(row, &text, 0., Act::None).tip = Some(text.clone());
        }
    } else if let Some(d) = st.second(st.day).filter(|d| ui.p.measure(&d.full, 11.5, 400) <= head.w) {
        ui.text(&d.full, head, 11.5, 400, c.faint);
    }

    let (from, len) = st.month_of(st.day);
    let first = if whole { from } else { st.day }.week_start(st.first_day());
    let names = a.cut_top(CAL_WEEK).columns(7, 2.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.0, 400, c.faint);
    }
    for week in 0..weeks {
        for (i, r) in a.cut_top(CAL_ROW).inset(0.0, 1.0).columns(7, 2.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(32.0, 32.0);
            if on {
                ui.p.fill(q, 10.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 10.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if whole && !(0..len).contains(&(d.days() - from.days())) {
                c.faint
            } else {
                c.text
            };
            let mut number = rect(q.x, q.y - 1.0, q.w, q.h - 2.0);
            let mut dots = q.bottom() - 5.5;
            let mut detail = String::new();
            let mut num_size = 12.5;
            // The day of the second calendar goes between the two, so that the month needs no more room.
            if let Some(info) = lunar(st).then(|| smooth_core::lunar::lookup(d)).flatten() {
                number.y -= 4.5;
                dots += 2.5;
                num_size = 12.0;
                let fest = info.festivals().find(|s| ui.p.measure(s, 9.5, 400) <= r.w);
                let color = if on || col == c.faint {
                    col
                } else if fest.is_some() {
                    c.accent
                } else {
                    c.dim
                };
                ui.center(fest.unwrap_or(info.day), rect(r.x, q.y + 14., r.w, 15.), 9.5, 400, color);
                detail = lunar_text(&info);
            } else if let Some(o) = st.second(d) {
                number.y -= 4.0;
                dots += 2.0;
                num_size = 12.0;
                let color = if on || col == c.faint {
                    col
                } else if o.marked(st.cfg.general.second_calendar) {
                    c.accent
                } else {
                    c.dim
                };
                // The first of a month says which one it is.
                let short = if o.first() && ui.p.measure(&o.title, 8.5, 400) <= r.w { &o.title } else { &o.number };
                ui.center(short, rect(r.x, q.y + 16.0, r.w, 11.0), 8.5, 400, color);
                detail = o.full.clone();
            }
            ui.center(&st.day_number(d), number, num_size, 600, col);
            let n = st.count(d, 3);
            for k in 0..n {
                ui.p.circle(q.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * 4.5, dots, 1.5, if on { c.on_accent } else { c.accent });
            }
            let spot = ui.spot(q, &st.long_date(d), 10.0, Act::Day(d));
            spot.role = Role::Radio(on);
            spot.detail = detail;
        }
    }
    if fixed.is_some() {
        return;
    }
}

/// Where a row of the list of the day is.
pub fn day_row(w: f32, i: usize) -> Rect {
    rect(0.0, i as f32 * EVENT, w, EVENT)
}
/// The list of the day, which scrolls when it is long.
pub fn day(ui: &mut Ui) {
    let (st, c, w) = (ui.st, ui.c, ui.p.area().w);
    let list = st.agenda(st.day);
    let times: Vec<(bool, String)> = list
        .iter()
        .map(|(start, end, _, _, own, _)| match part(*start, *end, st.day) {
            Part::Whole => (true, tr("All day").into()),
            // One of your own without a time is kept at midnight.
            Part::From(0) if own.is_some() => (true, tr("All day").into()),
            Part::From(m) => (false, st.clock(m)),
            Part::Until(m) => (false, format!("– {}", st.clock(m))),
        })
        .collect();
    // The titles stay in line, also behind a long time.
    let wide = times.iter().map(|t| ui.p.measure(&t.1, 12.5, 600) + 8.0).fold(62.0, f32::max);
    for (i, ((_, end, title, place, own, link), (all_day, when))) in list.iter().zip(&times).enumerate() {
        let mut r = day_row(w, i).inset(0.0, 2.0);
        ui.plate(r, 11.0, c.card);
        let past = st.day < st.today() || !all_day && *end < st.now;
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        ui.text(when, r.cut_left(wide), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if let Some(link) = link.as_ref().filter(|_| !past) {
            let w = ui.p.measure(tr("Join"), 12.5, 600) + 22.0;
            ui.button(r.cut_right(w + 5.0).center(w, 26.0), None, tr("Join"), Kind::Normal, Act::Join(link.clone())).detail = title.clone();
            r.cut_right(6.0);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};
    use smooth_platform::notify::Note;

    fn notes(n: u32) -> Vec<Note> {
        (1..=n)
            .map(|id| Note { id, app: "Mail".into(), aumid: String::new(), title: "Hi".into(), body: String::new(), at: 0, face: None, click: None, source: None, tray: None, asks: false })
            .collect()
    }

    #[test]
    fn many_notifications_do_not_push_the_button_to_clear_them_out_of_sight() {
        let easel = Easel::new();
        let mut st = state();
        st.tab = Tab::Notes;
        let clear = |out: &Out| out.spots.iter().find(|s| matches!(s.act, Act::NotesClear)).map(|s| s.r);
        let ctx = screen(1080.0);
        assert!(clear(&easel.draw(&st, ctx, size(&st, ctx), draw)).is_none(), "nothing to clear");
        st.notes = notes(5);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        let (list, total) = out.body.unwrap();
        assert!(clear(&out).unwrap().y >= list.bottom());
        assert!(clear(&easel.draw(&st, ctx, (list.w, total), body)).is_none(), "one is enough");
    }
    #[test]
    fn older_ones_of_a_sender_wait_behind_the_newest() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), state());
        st.tab = Tab::Notes;
        st.notes = notes(5);
        assert_eq!(st.note_rows().len(), 5, "one sender needs no group");
        st.notes[1].app = "Clock".into();
        let shown = |st: &State| easel.draw(st, ctx, (420.0, 400.0), body).spots.iter().filter_map(|s| if let Act::NoteOpen(id) = s.act { Some(id) } else { None }).collect::<Vec<_>>();
        assert_eq!(shown(&st), [1, 2]);
        let all = easel.draw(&st, ctx, (420.0, 400.0), body).spots.into_iter().find_map(|s| if let Act::NotesDismiss(ids) = s.act { Some(ids) } else { None });
        assert_eq!(all, Some(vec![1, 3, 4, 5]), "what cannot be seen goes as well");
        st.unfolded = st.note_rows()[0].group.clone();
        assert_eq!(shown(&st), [1, 3, 4, 5, 2]);
    }
    #[test]
    fn home_shows_only_notifications_without_settings_button() {
        let easel = Easel::new();
        let (ctx, mut st) = (screen(1080.0), state());
        // Even if legacy config flags are true, Home only renders notifications and has no Settings gear button.
        (st.cfg.home.timer, st.cfg.home.stash, st.cfg.home.todo, st.cfg.home.calendar) = (true, true, true, true);
        let out = easel.draw(&st, ctx, size(&st, ctx), draw);
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Open(What::Settings(_)))));
        assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Tab(_) | Act::Field(Field::Todo | Field::Agenda | Field::Timer) | Act::Month | Act::Focus)));
        assert!(out.day.is_none());
    }
    #[test]
    fn the_list_grows_with_what_waits_in_it() {
        let mut st = state();
        let list = |st: &State, h: f32| parts(st, screen(h)).list.unwrap();
        let few = size(&st, screen(1080.0)).1;
        assert_eq!(list(&st, 1080.0), LIST);
        st.notes = notes(5);
        let five = 5.0 * row_height(Tab::Notes) + 34.0;
        assert_eq!((list(&st, 1080.0), size(&st, screen(1080.0)).1), (five, few + five - LIST));
        st.notes = notes(40);
        assert_eq!(list(&st, 1080.0), LIST_MOST);
    }
    #[test]
    fn the_month_of_the_clock_keeps_its_height() {
        let easel = Easel::new();
        let mut st = state();
        for h in [1080.0, 617.0, 540.0] {
            let ctx = screen(h);
            // Four, five and six weeks.
            let tall: Vec<f32> = [(2027, 2), (2026, 9), (2026, 8)]
                .map(|(y, m)| {
                    st.day = smooth_core::date::Date::new(y, m, 1);
                    month_size(&st, ctx).1
                })
                .into();
            assert!(tall.iter().all(|t| *t == tall[0] && *t <= crate::layout::room(&st, ctx)), "{tall:?} on {h}");
            let out = easel.draw(&st, ctx, month_size(&st, ctx), month);
            assert_eq!(out.spots.iter().filter(|s| matches!(s.role, Role::Radio(_))).count(), 42);
            assert!(!out.spots.iter().any(|s| matches!(s.act, Act::Field(Field::Agenda))));
        }
    }
}
