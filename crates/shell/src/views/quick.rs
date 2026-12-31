//! Quick settings: what the status island grows into.
use super::bar::{battery_color, battery_glyph, device_color, device_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Theme, Tile};
use smooth_core::i18n::{pair, tr};
use smooth_core::{rect, Rect};
use smooth_platform::drives::Drive;
use smooth_platform::net::{Bluetooth, Wifi};
use smooth_platform::power::Mode;
use smooth_platform::vpn;
use std::rc::Rc;

const W: f32 = 328.0;
const PAD: f32 = 14.0;
const PER_PAGE: usize = 6;
const TRAY_PAD: f32 = 12.0;
const TRAY_CELL: f32 = 42.0;
const TRAY_GAP: f32 = 8.0;
/// Where Windows has its Bluetooth devices, and pairs new ones.
const DEVICES: &str = "ms-settings:bluetooth";

/// All that can be pinned, and last those that are hidden.
fn every_tray(st: &State) -> Vec<usize> {
    let hidden = |i: &usize| st.tray[*i].available() && st.cfg.bar.tray_hidden.contains(&st.tray[*i].pin_key);
    st.tray_icons().into_iter().chain((0..st.tray.len()).filter(hidden)).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn toggle_hidden(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_hidden(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    tray_tile(ui, i, q, false);
}
fn tray_tile(ui: &mut Ui, i: usize, q: Rect, card: bool) {
    let (tip, key) = (tray_label(ui.st, i), ui.st.tray[i].pin_key.clone());
    if card {
        ui.plate(q, 12.0, ui.c.card);
    }
    if ui.st.tray_drag.as_ref().is_some_and(|d| d.key == key) {
        // It hangs on the pointer, and this is where it would go.
        ui.p.fill(q.center(26.0, 26.0), 9.0, ui.c.track);
    } else {
        let icon = if card { 18.0 } else { 16.0 };
        ui.picture(&IconRef::File(format!("tray:{i}")), q.center(icon, icon));
    }
    let s = ui.spot(q, &tip, if card { 12.0 } else { 6.0 }, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    s.drag = Some(key);
}
/// How many of `n` stand next to each other behind the arrow: up to 5 per row like Windows 11.
fn across(n: usize) -> usize {
    n.clamp(1, 5)
}
#[test]
fn icons_behind_the_arrow_take_no_more_room_than_they_need() {
    let shape = |n: usize| (across(n), n.div_ceil(across(n)));
    assert_eq!([0, 1, 3, 5, 6, 10, 12].map(shape), [(1, 0), (1, 1), (3, 1), (5, 1), (5, 2), (5, 2), (5, 3)]);
}
pub fn tray_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = super::bar::other_tray(st, ctx).len();
    if n == 0 {
        return (176.0, 62.0);
    }
    let cols = across(n);
    let rows = n.div_ceil(cols);
    (
        TRAY_PAD * 2.0 + cols as f32 * TRAY_CELL + cols.saturating_sub(1) as f32 * TRAY_GAP,
        TRAY_PAD * 2.0 + rows as f32 * TRAY_CELL + rows.saturating_sub(1) as f32 * TRAY_GAP,
    )
}
pub fn tray_panel(ui: &mut Ui) {
    let icons = super::bar::other_tray(ui.st, ui.ctx);
    if icons.is_empty() {
        ui.center(tr("No tray icons"), ui.p.area(), 12.5, 400, ui.c.dim);
        return;
    }
    let mut a = ui.p.area().inset(TRAY_PAD, TRAY_PAD);
    let cols = across(icons.len());
    for (idx, row) in icons.chunks(cols).enumerate() {
        if idx > 0 {
            a.cut_top(TRAY_GAP);
        }
        for (i, r) in row.iter().zip(a.cut_top(TRAY_CELL).columns(cols, TRAY_GAP)) {
            tray_tile(ui, *i, r, true);
        }
    }
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    let all = || st.screens.first().filter(|_| st.cfg.quick.all_screens);
    st.screens.iter().find(|s| s.monitor == ctx.monitor).or_else(all)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
    // Unless it is there for all of them.
    st.screens.pop();
    st.cfg.quick.all_screens = true;
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.5);
}

#[test]
fn one_click_does_not_cut_the_connection() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let net = |ssid: &str, connected| Wifi { ssid: ssid.into(), secure: true, known: connected, connected, ..Default::default() };
    let (home, other) = (net("home", true), net("other", false));
    assert!(matches!(click(&st, &home), Some(Act::Network(s)) if s == "home"));
    assert!(matches!(click(&st, &other), Some(Act::Connect(s, true)) if s == "other"));
    st.wifi_open = Some("home".into());
    assert!(opened(&st, &home) && !opened(&st, &other));
    st.net.joining = Some("other".into());
    assert!(click(&st, &other).is_none());

    // A password is hidden until somebody wants to see it, and nothing else ever is.
    assert!(st.masked(Field::WifiPassword) && st.masked(Field::AmapKey) && st.masked(Field::QWeatherKey) && !st.masked(Field::Search));
    st.wifi_show = true;
    st.amap_show = true;
    st.qweather_show = true;
    assert!(!st.masked(Field::WifiPassword) && !st.masked(Field::AmapKey) && !st.masked(Field::QWeatherKey));

    // One that could not be joined can be forgotten, if there is something to forget.
    (st.net.joining, st.net.failed) = (None, Some("other".into()));
    assert!(!opened(&st, &other));
    let saved = Wifi { known: true, ..other };
    assert!(opened(&st, &saved));
    st.net.joining = Some("other".into());
    assert!(!opened(&st, &saved));
}

/// How tiles look and what they are called.
pub fn tile(t: Tile) -> (char, &'static str) {
    match t {
        Tile::Network => (g::WIFI[4], tr("Network")),
        Tile::Bluetooth => (g::BLUETOOTH, tr("Bluetooth")),
        Tile::Sound => (g::SPEAKER, tr("Sound")),
        Tile::Power => (g::SPEED, tr("Power")),
        Tile::Vpn => (g::VPN, "VPN"),
        Tile::Quiet => (g::BELL, tr("Do not disturb")),
        Tile::Focus => (g::FOCUS, tr("Focus")),
        Tile::Theme => (g::BRUSH, tr("Theme")),
        Tile::Screenshot => (g::PICTURE, tr("Screenshot")),
        Tile::ColourPicker => (g::PICKER, tr("Colour picker")),
        Tile::NightLight => (g::NIGHT, tr("Night light")),
        Tile::DarkMode => (g::CONTRAST, tr("Dark mode")),
        Tile::Airplane => (g::AIRPLANE, tr("Airplane mode")),
        Tile::Hotspot => (g::HOTSPOT, tr("Hotspot")),
        Tile::BatterySaver => (g::LEAF, tr("Battery saver")),
        Tile::Microphones => (g::MIC_OFF, tr("Mute microphones")),
        Tile::Cast => (g::CAST, tr("Cast")),
        Tile::Project => (g::SCREEN, tr("Project")),
        Tile::Accessibility => (g::ACCESS, tr("Accessibility")),
        Tile::LiveCaptions => (g::CAPTIONS, tr("Live captions")),
        Tile::NearbyShare => (g::SHARE, tr("Nearby sharing")),
    }
}
/// Where a right click leads: to the page Windows has for it, or else to the list of tiles.
fn page(t: Tile) -> Act {
    let page = match t {
        Tile::Network => "ms-settings:network",
        Tile::Bluetooth => DEVICES,
        Tile::Sound | Tile::Microphones => "ms-settings:sound",
        Tile::Power => "ms-settings:powersleep",
        Tile::Vpn => vpn::PAGE,
        Tile::NightLight => "ms-settings:nightlight",
        Tile::DarkMode => "ms-settings:personalization-colors",
        Tile::Airplane => "ms-settings:network-airplanemode",
        Tile::Hotspot => smooth_platform::hotspot::PAGE,
        Tile::BatterySaver => "ms-settings:batterysaver",
        Tile::Project => "ms-settings:display",
        Tile::Accessibility => "ms-settings:easeofaccess",
        Tile::LiveCaptions => "ms-settings:easeofaccess-closedcaptioning",
        Tile::NearbyShare => "ms-settings:crossdevice",
        _ => return Act::Open(What::Settings(Page::Quick)),
    };
    Act::Url(page.into())
}
/// Whether this computer has any use for it.
pub fn useful(_st: &State, _t: Tile) -> bool {
    true
}
/// All enabled quick-settings tiles in their configured order.
fn shown_tiles(st: &State) -> Vec<Tile> {
    st.cfg.quick.tiles.iter().copied().filter(|t| useful(st, *t)).collect()
}
/// How many 6-tile pages quick settings currently has.
pub fn pages(st: &State) -> usize {
    shown_tiles(st).len().div_ceil(PER_PAGE).max(1)
}
/// The tiles shown on the active page.
fn page_tiles(st: &State) -> Vec<Tile> {
    let all = shown_tiles(st);
    if all.is_empty() {
        return all;
    }
    let count = all.len().div_ceil(PER_PAGE);
    let cur = st.quick_page.min(count - 1);
    let start = cur * PER_PAGE;
    let end = (start + PER_PAGE).min(all.len());
    all[start..end].to_vec()
}
const GRID: (usize, f32) = (3, 66.0);
const TILE_BTN: f32 = 44.0;
const GRID_GAP: f32 = 8.0;
const DIVIDER: f32 = 18.0;
const SLIDER_H: f32 = 36.0;
const SLIDER_GAP: f32 = 8.0;
const SLIDER_STEP: f32 = SLIDER_H + SLIDER_GAP;
/// What so many tiles take up, with the gap below them.
fn tiles_height(n: usize) -> f32 {
    match n.div_ceil(GRID.0) {
        0 => 0.0,
        rows => rows as f32 * (GRID.1 + GRID_GAP) - GRID_GAP,
    }
}
fn grid_height(st: &State) -> f32 {
    let h = tiles_height(shown_tiles(st).len().min(PER_PAGE));
    if st.mixer {
        h.max(tiles_height(PER_PAGE))
    } else {
        h
    }
}

/// The drives that can be pulled out. With more of them there would be no room for the rest.
fn drives(st: &State) -> &[Drive] {
    let n = if st.cfg.quick.drives { st.drives.len().min(4) } else { 0 };
    &st.drives[..n]
}
fn drives_height(st: &State) -> f32 {
    if drives(st).is_empty() {
        0.
    } else if st.drives_open {
        38. + drives(st).len() as f32 * 54.
    } else {
        38.
    }
}
/// The divider and the footer row (battery on left, settings on right).
fn foot_height(_st: &State) -> f32 {
    12.0 + 34.0
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let top = grid_height(st);
            let div = if top > 0.0 { DIVIDER } else { 0.0 };
            PAD * 2.0 + top + div + sliders * SLIDER_STEP + drives_height(st) + foot_height(st)
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Vpn => (PAD * 2.0 + 48.0 + (st.net.vpns.len() as f32 * 48.0).max(150.0) + 46.0).min(440.0),
        Quick::Tray => (PAD * 2.0 + 48.0 + every_tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)).min(620.0),
        Quick::Power => {
            let above = if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 };
            PAD * 2.0 + 48.0 + above + 28.0 + (st.plans.len() as f32 * 42.0).min(260.0) + 44.0
        }
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = every_tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Vpn => {
            let mut a = a;
            head(ui, &mut a, "VPN", None);
            ui.button(a.cut_bottom(36.0), Some(g::SETTINGS), tr("Windows settings"), Kind::Normal, page(Tile::Vpn));
            a.cut_bottom(10.0);
            let n = ui.st.net.vpns.len();
            if n == 0 {
                ui.empty(a, g::VPN, tr("No VPN is set up"), "");
            } else {
                ui.out.body = Some((a, n as f32 * 48.0));
            }
        }
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// A Windows 11-style quick tile rendered with Smooth's glass card/accent styling.
#[allow(clippy::too_many_arguments)]
fn win_tile(ui: &mut Ui, r: Rect, t: Tile, glyph: char, label: &str, detail: &str, on: Option<bool>, act: Act, more: Option<Act>, inline_chevron: bool) {
    let c = ui.c;
    let lit = on == Some(true);
    let btn = rect(r.x, r.y, r.w, TILE_BTN);
    if lit {
        ui.p.fill(btn, 11.0, c.accent);
    } else {
        ui.plate(btn, 11.0, c.card);
    }
    let ink = if lit { c.on_accent } else { c.text };
    if let Some(m) = more {
        let cut = (btn.w * 0.56).round();
        let left = rect(btn.x, btn.y, cut, btn.h);
        let right = rect(btn.x + cut, btn.y, btn.w - cut, btn.h);
        ui.p.icon(glyph, left, 15.5, ink);
        ui.p.fill(rect(btn.x + cut, btn.cy() - 10.0, 1.0, 20.0), 0.5, if lit { c.on_accent.alpha(0.28) } else { c.line });
        ui.p.icon(g::RIGHT, right, 10.5, if lit { c.on_accent } else { c.dim });
        let s = ui.spot(left, label, 11.0, act);
        s.alt = page(t);
        if !detail.is_empty() {
            s.detail = detail.into();
            s.tip = Some(detail.into());
        }
        if let Some(v) = on {
            s.role = Role::Toggle(v);
        }
        let ms = ui.spot(right, &pair(label, tr("more")), 11.0, m);
        ms.alt = page(t);
    } else {
        if inline_chevron {
            let group = btn.center(32.0, 22.0);
            ui.p.icon(glyph, rect(group.x, group.y, 18.0, group.h), 15.5, ink);
            ui.p.icon(g::RIGHT, rect(group.x + 20.0, group.y, 12.0, group.h), 10.0, if lit { c.on_accent } else { c.dim });
        } else {
            ui.p.icon(glyph, btn, 15.5, ink);
        }
        let s = ui.spot(btn, label, 11.0, act);
        s.alt = page(t);
        if !detail.is_empty() {
            s.detail = detail.into();
            s.tip = Some(detail.into());
        }
        if let Some(v) = on {
            s.role = Role::Toggle(v);
        }
    }
    let name = rect(r.x + 2.0, btn.bottom() + 4.0, r.w - 4.0, 17.0);
    let short = if label == tr("Do not disturb") && ui.p.measure(label, 11.0, 400) > name.w { tr("Quiet") } else { label };
    let size = (11.0 * (name.w - 2.0) / ui.p.measure(short, 11.0, 400).max(1.0)).clamp(9.2, 11.0);
    ui.center(short, name, size, 400, c.text);
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn grid_tile(ui: &mut Ui, r: Rect, t: Tile) {
    let (st, dark) = (ui.st, ui.c.dark);
    let n = &st.net;
    let open = |q: Quick| Act::Open(What::Quick(q));
    match t {
        Tile::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    let label = if on && !n.name.is_empty() { name } else { "Wi-Fi" };
                    win_tile(ui, r, t, if on { net_glyph(st) } else { g::WIFI[0] }, label, name, Some(on), Act::Wifi(!on), Some(open(Quick::Wifi)), false);
                }
                w => {
                    let label = if n.online && !n.name.is_empty() { name } else { tr("Network") };
                    let act = if w.is_some() { open(Quick::Wifi) } else { page(t) };
                    win_tile(ui, r, t, net_glyph(st), label, name, Some(n.online), act, w.map(|_| open(Quick::Wifi)), false);
                }
            }
        }
        Tile::Bluetooth => {
            let on = n.bluetooth.unwrap_or(false);
            let device = n.devices.iter().filter(|d| d.connected).min_by_key(|d| d.battery.unwrap_or(u8::MAX));
            let detail = device.map(|d| d.battery.map_or(d.name.clone(), |v| format!("{} · {}", smooth_core::i18n::percent(v), d.name))).unwrap_or_default();
            win_tile(ui, r, t, g::BLUETOOTH, tr("Bluetooth"), &detail, Some(on), Act::Bluetooth(!on), n.bluetooth.map(|_| open(Quick::Bluetooth)), false);
        }
        Tile::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            let glyph = if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER };
            win_tile(ui, r, t, glyph, tr("Sound"), out.map_or(tr("No output"), |d| &d.name), Some(!st.sound.muted && out.is_some()), Act::Mute, Some(open(Quick::Sound)), false);
        }
        Tile::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            win_tile(ui, r, t, if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, Some(saver), open(Quick::Power), Some(open(Quick::Power)), false);
        }
        Tile::Vpn => {
            let on = n.vpns.iter().find(|v| v.connected);
            let sub = match &n.dialing {
                Some((_, connect)) => under_way(*connect),
                None => on.map_or(tr("Not connected"), |v| &v.name),
            };
            win_tile(ui, r, t, g::VPN, "VPN", sub, Some(on.is_some()), dial(st), Some(open(Quick::Vpn)), false);
        }
        Tile::Accessibility => {
            win_tile(ui, r, t, g::ACCESS, tr("Accessibility"), "", None, page(t), None, true);
        }
        Tile::BatterySaver => {
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            let act = if st.mode.is_some() {
                Act::Mode(if saver { Mode::Balanced } else { Mode::Efficiency })
            } else {
                page(t)
            };
            win_tile(ui, r, t, g::LEAF, tr("Battery saver"), "", Some(saver), act, None, false);
        }
        Tile::LiveCaptions => {
            win_tile(ui, r, t, g::CAPTIONS, tr("Live captions"), "", None, Act::Url(smooth_platform::util::system("LiveCaptions.exe")), None, false);
        }
        Tile::NearbyShare => {
            win_tile(ui, r, t, g::SHARE, tr("Nearby sharing"), "", None, page(t), None, false);
        }
        _ => {
            let (mut glyph, mut name) = tile(t);
            let (on, act) = match t {
                Tile::Quiet => (Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true))),
                Tile::Focus => {
                    let on = st.timer.as_ref().is_some_and(|t| t.focus);
                    (Some(on), if on { Act::TimerStop } else { Act::Focus })
                }
                Tile::Theme => {
                    name = if dark { tr("Dark") } else { tr("Light") };
                    (Some(dark), Act::Set(Rc::new(move |c| c.look.theme = if dark { Theme::Light } else { Theme::Dark })))
                }
                Tile::Screenshot => (None, Act::Url("ms-screenclip:".into())),
                Tile::ColourPicker => (None, Act::ColorPicker),
                Tile::NightLight => (st.night, st.night.map_or(page(t), |on| Act::Night(!on))),
                Tile::DarkMode => (Some(st.all_dark), Act::AllDark(!st.all_dark)),
                Tile::Airplane => (st.net.airplane, st.net.airplane.map_or(page(t), |on| Act::Airplane(!on))),
                Tile::Hotspot => (st.net.hotspot, st.net.hotspot.map_or(page(t), |on| Act::Hotspot(!on))),
                Tile::Microphones => {
                    let quiet = st.sound.quiet == Some(true);
                    (glyph, name) = if quiet { (g::MIC_OFF, tr("Muted")) } else { (g::MIC, tr("Microphone")) };
                    (st.sound.quiet, st.sound.quiet.map_or(page(t), |on| Act::Quiet(!on)))
                }
                Tile::Cast => (None, Act::Url("ms-settings-connectabledevices:devicediscovery".into())),
                Tile::Project => (None, Act::Url(smooth_platform::util::system("DisplaySwitch.exe"))),
                _ => return,
            };
            win_tile(ui, r, t, glyph, name, "", on, act, None, false);
        }
    }
}

fn grid_tiles(ui: &mut Ui, mut a: Rect) {
    let all = page_tiles(ui.st);
    for (idx, row) in all.chunks(GRID.0).enumerate() {
        if idx > 0 {
            a.cut_top(GRID_GAP);
        }
        for (t, r) in row.iter().zip(a.cut_top(GRID.1).columns(GRID.0, GRID_GAP)) {
            grid_tile(ui, r, *t);
        }
    }
}

/// Vertical page indicator (dots + up/down triangles) on the right side of the Quick Settings tile grid.
fn pager(ui: &mut Ui, r: Rect, page: usize, total: usize) {
    let c = ui.c;
    let dot_h = 12.0;
    let dots_h = total as f32 * dot_h;
    let dots_top = (r.cy() - dots_h / 2.0).round();
    if page > 0 {
        let up = rect(r.x, (dots_top - 22.0).max(r.y), r.w, 18.0);
        ui.p.icon(g::CARET_UP, up, 8.5, c.dim);
        let s = ui.spot(up, tr("Previous page"), 6.0, Act::QuickPage(page - 1));
        s.tip = Some(tr("Previous page").into());
    }
    for p in 0..total {
        let dot = rect(r.x, dots_top + p as f32 * dot_h, r.w, dot_h);
        let active = p == page;
        ui.p.circle(dot.cx(), dot.cy(), if active { 3.2 } else { 2.2 }, if active { c.text.alpha(0.62) } else { c.faint });
        let s = ui.spot(dot, &format!("{}/{}", p + 1, total), 6.0, Act::QuickPage(p));
        s.role = Role::Radio(active);
    }
    if page + 1 < total {
        let down = rect(r.x, (dots_top + dots_h + 4.0).min(r.bottom() - 18.0), r.w, 18.0);
        ui.p.icon(g::CARET_DOWN, down, 8.5, c.dim);
        let s = ui.spot(down, tr("Next page"), 6.0, Act::QuickPage(page + 1));
        s.tip = Some(tr("Next page").into());
    }
}

/// What a slider is set to, at its end. The filled part may reach into the text, which changes its colour there.
fn level(ui: &mut Ui, r: Rect, v: f32, text: &str) {
    if !ui.st.cfg.quick.percent {
        return;
    }
    let (mut rest, c) = (r, ui.c);
    let full = rest.cut_left(r.h + (r.w - r.h) * v.clamp(0.0, 1.0));
    for (part, ink) in [(full, c.on_accent), (rest, c.text)] {
        ui.p.clip(part);
        ui.right(text, r.inset(14.0, 0.0), 12.5, 600, ink);
        ui.p.unclip();
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let sliders_h = (1 + brightness(st, ui.ctx).is_some() as usize) as f32 * SLIDER_STEP;
    let total_tiles = grid_height(st);
    let div_h = if total_tiles > 0.0 { DIVIDER } else { 0.0 };
    let avail_tiles = (a.h - div_h - sliders_h - drives_height(st) - foot_height(st)).max(0.0);
    let area_h = total_tiles.min(avail_tiles);
    if area_h > 0.0 {
        let mut area = a.cut_top(area_h);
        if st.mixer {
            ui.text(tr("Volume mixer"), area.cut_top(26.0).inset(4.0, 0.0), 12.0, 600, c.dim);
            area.cut_bottom(6.0);
            ui.out.body = Some((area, session_height(st)));
        } else {
            ui.out.quick_grid = Some(area);
            let total_pages = pages(st);
            let cur = st.quick_page.min(total_pages - 1);
            if total_pages > 1 {
                let strip = area.cut_right(14.0);
                area.cut_right(5.0);
                pager(ui, strip, cur, total_pages);
            }
            let page_h = tiles_height(page_tiles(st).len());
            ui.out.body = Some((area, page_h.max(area.h)));
        }
        let d = a.cut_top(DIVIDER);
        ui.p.fill(rect(d.x, d.cy(), d.w, 1.0), 0.0, c.line);
    }
    if let Some(s) = brightness(st, ui.ctx) {
        let r = a.cut_top(SLIDER_H);
        ui.slider(r, s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        level(ui, r, s.level, &percent(s.level));
        a.cut_top(SLIDER_GAP);
    }
    let mut volume = a.cut_top(SLIDER_H);
    let button = volume.cut_right(SLIDER_H);
    volume.cut_right(6.0);
    let loud = if st.sound.muted { 0.0 } else { st.sound.volume };
    ui.slider(volume, loud, Some(volume_glyph(st)), tr("Volume"), Slide::Volume).alt = Act::Open(What::Quick(Quick::Sound));
    level(ui, volume, loud, &if st.sound.muted { tr("Muted").to_string() } else { percent(loud) });
    a.cut_top(SLIDER_GAP);

    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::SLIDERS }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.alt = Act::Open(What::Quick(Quick::Sound));
    toggle.tip = Some(label.into());

    if !drives(st).is_empty() {
        let mut head = a.cut_top(38.).inset(0., 3.);
        let title = format!("{} · {}", tr("Sticks and disks to eject"), drives(st).len());
        let spot = ui.spot(head, &title, 12., Act::Drives);
        spot.role = Role::Toggle(st.drives_open);
        ui.p.icon(if st.drives_open { g::UP } else { g::DOWN }, head.cut_right(38.), 11., c.dim);
        ui.text(&title, head.inset(6., 0.), 12.5, 600, c.dim);
    }
    if st.drives_open {
        for d in drives(st) {
            drive(ui, a.cut_top(46.0), d);
            a.cut_top(8.0);
        }
    }
    let sep = a.cut_top(12.0);
    ui.p.fill(rect(sep.x, sep.y + 3.0, sep.w, 1.0), 0.0, c.line);
    let mut foot = a.cut_top(34.0);
    ui.icon_button(foot.cut_right(34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(22.0), 16.5, battery_color(b, &c, c.text));
        foot.cut_left(6.0);
        let left = b.minutes.filter(|_| super::charge::lowest(st).is_empty()).map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        let text = smooth_core::i18n::percent(b.percent) + &left;
        let w = ui.p.measure(&text, 12.0, 400) + 2.0;
        ui.text(&text, foot.cut_left(w), 12.0, 400, c.text);
        foot.cut_left(12.0);
    }
    if !super::charge::lowest(st).is_empty() {
        super::charge::wireless(ui, foot);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(18.0), 13.5, c.warn);
        foot.cut_left(6.0);
        let name = st.app_name(m);
        let whole = tr("{} is listening").replace("{}", &name);
        ui.text(if ui.p.measure(&whole, 12.0, 400) <= foot.w { &whole } else { &name }, foot, 12.0, 400, c.dim);
    }
}

/// A click opens it, the button lets go of it.
fn drive(ui: &mut Ui, r: Rect, d: &Drive) {
    let c = ui.c;
    let (name, going) = (d.name(), ui.st.ejecting.contains(&d.number));
    let free = || d.free().map(|n| tr("{} free").replace("{}", &bytes(n))).unwrap_or_default();
    let sub = if going { tr("Ejecting…").into() } else { free() };
    ui.card(r);
    let mut q = r.inset(14.0, 0.0);
    ui.p.icon(g::USB, q.cut_left(20.0), 16.0, c.text);
    q.cut_left(12.0);
    let label = tr("Eject");
    let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 24.0);
    let b = b.center(b.w, 28.0);
    q.cut_right(8.0);
    ui.text(&name, if sub.is_empty() { q } else { rect(q.x, q.y + 5.0, q.w, 19.0) }, 13.0, 600, c.text);
    ui.text(&sub, rect(q.x, q.y + 23.0, q.w, 16.0), 11.5, 400, c.dim);
    if let Some(first) = d.disks.first().filter(|_| !going) {
        ui.spot(r, &name, 16.0, Act::Url(format!("{}:\\", first.letter))).detail = sub;
        ui.plate(b, 10.0, c.track);
        ui.center(label, b, 12.0, 600, c.text);
        ui.spot(b, &pair(label, name), 10.0, Act::Eject(d.number));
    }
}

/// What the battery is doing, in words.
pub fn battery(b: &smooth_platform::power::Battery) -> String {
    if b.charging {
        tr("Charging").to_string()
    } else if b.plugged {
        tr("Plugged in").to_string()
    } else {
        b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(108.0);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), "");
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let more = st.wifi_ask.is_some() as usize + st.net.networks.iter().filter(|w| opened(st, w)).count();
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + more as f32 * 46.0));
    }
}

/// What a click on a paired device does. Only headphones and speakers can be asked, and one that was asked is left alone
/// until it has answered. Windows knows more about the others.
fn device(st: &State, d: &Bluetooth) -> Option<Act> {
    match st.net.asked(d) {
        Some(a) if !a.failed => None,
        _ if d.audio => Some(Act::Device(d.container, !d.connected)),
        _ => Some(Act::Url(DEVICES.into())),
    }
}

/// Whether there are buttons under a network: when the one in use was clicked, and when a saved one could not be joined.
/// Its password may have changed, and Windows asks for the new one only after the old one is forgotten.
fn opened(st: &State, w: &Wifi) -> bool {
    let is = |n: &Option<String>| n.as_deref() == Some(&w.ssid);
    !is(&st.net.joining) && if w.connected { is(&st.wifi_open) } else { w.known && is(&st.net.failed) }
}

/// What a click on a network does. The one in use is not given up before somebody has seen what the button says,
/// and one that is being joined is left alone.
fn click(st: &State, w: &Wifi) -> Option<Act> {
    match () {
        _ if st.net.joining.as_deref() == Some(&w.ssid) => None,
        _ if w.connected => Some(Act::Network(w.ssid.clone())),
        _ => Some(Act::Connect(w.ssid.clone(), w.secure && !w.known)),
    }
}

/// What a click on the tile does: with a single VPN there is nothing to choose.
fn dial(st: &State) -> Act {
    let all = &st.net.vpns;
    match (all.iter().find(|v| v.connected), all.as_slice()) {
        _ if st.net.dialing.is_some() => Act::Open(What::Quick(Quick::Vpn)),
        (Some(v), _) => Act::Vpn(v.name.clone(), false),
        (_, [v]) => Act::Vpn(v.name.clone(), true),
        (_, []) => page(Tile::Vpn),
        _ => Act::Open(What::Quick(Quick::Vpn)),
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url(DEVICES.into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = battery_color(b, &c, c.good);
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&smooth_core::i18n::percent(b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        ui.text(&battery(b), rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    ui.button(a.cut_bottom(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
    a.cut_bottom(8.0);
    ui.out.body = Some((a, st.plans.len() as f32 * 42.0));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    if on {
        ui.chosen(r, 12.0, 0.22);
    } else {
        ui.plate(r, 12.0, c.card);
    }
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in every_tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                let hidden = st.cfg.bar.tray_hidden.contains(&key);
                ui.plate(r, 13.0, c.card);
                let mut row = r.inset(12.0, 0.0);
                if hidden {
                    let label = tr("Show again");
                    let w = ui.p.measure(label, 13.0, 600) + 24.0;
                    ui.button(row.cut_right(w).center(w, 28.0), None, label, Kind::Normal, toggle_hidden(key));
                    row.cut_right(8.0);
                } else {
                    ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key.clone()));
                    row.cut_right(50.0);
                    ui.icon_button(row.cut_right(28.0).center(28.0, 28.0), g::HIDE, tr("Hide this icon"), toggle_hidden(key)).tip = Some(tr("Hide this icon").into());
                    row.cut_right(6.0);
                }
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                ui.text(&label, row, 13.0, 500, if hidden { c.dim } else { c.text });
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let act = click(st, w);
                let joining = act.is_none();
                if let Some(act) = act {
                    ui.spot(r, &w.ssid, 12.0, act).role = Role::Radio(w.connected);
                }
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if joining {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connecting…"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if opened(st, w) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    if st.wifi_forget.as_deref() == Some(&w.ssid) {
                        ui.button(f.cut_right(84.0), None, tr("Forget"), Kind::Primary, Act::Forget(w.ssid.clone()));
                        f.cut_right(8.0);
                        ui.button(f.cut_right(84.0), None, tr("Cancel"), Kind::Normal, Act::AskForget(None));
                        f.cut_right(8.0);
                        f.cut_left(12.0);
                        ui.text(tr("Forget this network?"), f, 13.0, 400, c.text);
                    } else {
                        if w.connected {
                            let half = if w.known { (f.w - 8.0) / 2.0 } else { f.w };
                            ui.button(f.cut_left(half), None, tr("Disconnect"), Kind::Normal, Act::Disconnect);
                            f.cut_left(8.0);
                        }
                        if w.known {
                            ui.button(f, None, tr("Forget"), Kind::Normal, Act::AskForget(Some(w.ssid.clone())));
                        }
                    }
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(4.0);
                    let eye = f.cut_right(34.0);
                    ui.icon_button(eye, if st.wifi_show { g::HIDE } else { g::SEE }, tr("Show password"), Act::ShowPassword).role = Role::Toggle(st.wifi_show);
                    f.cut_right(4.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, col) = match st.net.asked(d) {
                    Some(a) if !a.failed => (under_way(a.connect), c.dim),
                    Some(a) => (if a.connect { tr("Could not connect") } else { tr("That did not work") }, c.warn),
                    None => (if d.connected { tr("Connected") } else { tr("Paired") }, c.dim),
                };
                line(ui, r, (Tile::Bluetooth, device_glyph(d.kind)), &d.name, (sub, col), d.connected, super::charge::level(st, d), device(st, d));
            }
        }
        Quick::Vpn => {
            for v in &st.net.vpns {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let (sub, act) = match &st.net.dialing {
                    Some((name, connect)) if *name == v.name => (under_way(*connect), None),
                    _ => (if v.connected { tr("Connected") } else { tr("Not connected") }, Some(Act::Vpn(v.name.clone(), !v.connected))),
                };
                line(ui, r, (Tile::Vpn, g::VPN), &v.name, (sub, c.dim), v.connected, None, act);
            }
        }
        Quick::Sound => {
            // Windows also has spatial sound, and an output of its own for each app.
            part(ui, a.cut_top(28.0), tr("Play through"), "ms-settings:sound");
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            part(ui, a.cut_top(28.0), tr("Apps"), "ms-settings:apps-volume");
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Power => {
            for p in &st.plans {
                choice(ui, a.cut_top(42.0).inset(0.0, 2.0), &p.name, p.active, Act::Plan(p.id));
            }
        }
        Quick::Main if st.mixer => sessions(ui, a),
        Quick::Main => grid_tiles(ui, a),
    }
}

/// A heading with the way to the page of Windows that can do more.
fn part(ui: &mut Ui, r: Rect, title: &str, page: &str) {
    let mut r = r.inset(4.0, 0.0);
    let more = tr("Windows settings");
    let b = ui.icon_button(r.cut_right(28.0).center(28.0, 28.0), g::SETTINGS, &pair(title, more), Act::Url(page.into()));
    b.tip = Some(more.into());
    ui.text(title, r, 12.5, 600, ui.c.dim);
}

fn under_way(connect: bool) -> &'static str {
    if connect {
        tr("Connecting…")
    } else {
        tr("Disconnecting…")
    }
}
/// Something that can be connected, and how things stand. Without anything to do it is left alone.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut Ui, r: Rect, (t, glyph): (Tile, char), name: &str, (sub, col): (&str, smooth_core::color::Color), on: bool, battery: Option<u8>, act: Option<Act>) {
    let c = ui.c;
    let mut q = r.inset(12.0, 0.0);
    ui.p.icon(glyph, q.cut_left(20.0), 15.0, if on { c.accent } else { c.dim });
    q.cut_left(12.0);
    match &act {
        Some(Act::Device(_, connect) | Act::Vpn(_, connect)) => {
            let label = if *connect { tr("Connect") } else { tr("Disconnect") };
            let b = q.cut_right(ui.p.measure(label, 12.0, 600) + 22.0);
            let b = b.center(b.w, 28.0);
            ui.plate(b, 10.0, c.track);
            ui.center(label, b, 12.0, 600, c.text);
        }
        Some(_) => ui.p.icon(g::RIGHT, q.cut_right(12.0), 11.0, c.faint),
        None => {}
    }
    if let Some(b) = battery {
        q.cut_right(if act.is_some() { 10.0 } else { 0.0 });
        ui.right(&smooth_core::i18n::percent(b), q.cut_right(44.0), 12.5, 600, device_color(b, &c));
    }
    q.cut_right(8.0);
    ui.text(name, rect(q.x, q.y + 4.0, q.w, 20.0), 13.0, 600, c.text);
    ui.text(sub, rect(q.x, q.y + 22.0, q.w, 16.0), 11.5, 400, col);
    if let Some(act) = act {
        let s = ui.spot(r, name, 12.0, act);
        s.detail = sub.into();
        s.alt = page(t);
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &name, 9., Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let button = r.cut_right(36.0).center(34.0, 34.0);
        r.cut_right(12.0);
        ui.p.fill(button, 17.0, if s.muted { c.bad.alpha(0.2) } else { c.track });
        ui.p.icon(if s.muted { g::MUTE } else { super::bar::loud(s.volume) }, button, 15.0, if s.muted { c.bad } else { c.text });
        let label = format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") });
        let spot = ui.spot(button, &label, 17.0, Act::MuteApp(s.exe.clone(), !s.muted));
        (spot.role, spot.tip) = (Role::Toggle(s.muted), Some(label));
        let mut top = r.cut_top(24.0);
        ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
        ui.text(&name, top, 12.5, 600, c.text);
        let line = r.cut_top(18.0);
        let v = s.volume;
        let ink = if s.muted { c.faint } else { c.accent };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, ink);
        ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, ink.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_paired_device_answers_a_click() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let (phones, mouse) = (Bluetooth { container: 1, audio: true, ..Default::default() }, Bluetooth { container: 2, ..Default::default() });
        assert!(matches!(device(&st, &phones), Some(Act::Device(1, true))));
        assert!(matches!(device(&st, &Bluetooth { connected: true, ..phones.clone() }), Some(Act::Device(_, false))));
        assert!(matches!(device(&st, &mouse), Some(Act::Url(u)) if u == DEVICES));
        let asked = |failed| vec![smooth_platform::net::Asked { device: 1, connect: true, failed }];
        st.net.asked = asked(false);
        assert!(device(&st, &phones).is_none() && device(&st, &mouse).is_some());
        st.net.asked = asked(true);
        assert!(matches!(device(&st, &phones), Some(Act::Device(_, true))));
    }
    #[test]
    fn ejection_rows_wait_for_expansion() {
        let mut st = State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.cfg.quick.drives = true;
        assert_eq!(drives_height(&st), 0.);
        st.drives.push(Drive { number: 2, disks: vec![] });
        assert_eq!(drives_height(&st), 38.);
        st.drives_open = true;
        assert_eq!(drives_height(&st), 92.);
        st.cfg.quick.drives = false;
        assert_eq!(drives_height(&st), 0.);
    }
    #[test]
    fn mixer_keeps_volume_and_tray_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
    #[test]
    fn project_opens_the_windows_chooser_and_offers_display_settings() {
        use crate::ui::tests::{screen, state, Easel};
        let mut st = state();
        st.cfg.quick.tiles = vec![Tile::Project];
        let ctx = screen(1080.0);
        let out = Easel::new().draw(&st, ctx, size(&st, ctx, Quick::Main), |ui| draw(ui, Quick::Main));
        let (area, whole) = out.body.unwrap();
        let grid = Easel::new().draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
        let spot = grid.spots.iter().find(|s| s.label == tr("Project")).unwrap();
        assert!(matches!(spot.role, Role::Button));
        assert!(matches!(&spot.act, Act::Url(path) if path == &smooth_platform::util::system("DisplaySwitch.exe")));
        assert!(matches!(&spot.alt, Act::Url(url) if url == "ms-settings:display"));
    }
    #[test]
    fn every_tile_that_was_chosen_is_there_and_answers() {
        use crate::ui::tests::{screen, state, Easel};
        let easel = Easel::new();
        let mut st = state();
        st.battery = Some(smooth_platform::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: None });
        let ctx = screen(1080.0);
        for n in 0..=Tile::ALL.len() {
            st.cfg.quick.tiles = Tile::ALL[..n].to_vec();
            st.quick_page = 0;
            let (w, h) = size(&st, ctx, Quick::Main);
            let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
            // Whatever is chosen, the last row ends where the panel does, and the panel stays capped at 2 tile rows.
            assert_eq!(out.spots.iter().map(|s| s.r.bottom()).fold(0.0, f32::max), h - PAD);
            if n == 0 {
                assert!(out.body.is_none());
                continue;
            }
            let total_pages = pages(&st);
            assert_eq!(total_pages, n.div_ceil(PER_PAGE));
            assert_eq!(out.spots.iter().any(|s| matches!(s.act, Act::QuickPage(1))), total_pages > 1);
            let mut seen = 0;
            for p in 0..total_pages {
                st.quick_page = p;
                let page_out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
                let (area, whole) = page_out.body.unwrap();
                let grid = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
                let expected = (n - p * PER_PAGE).min(PER_PAGE);
                let btns = grid.spots.iter().filter(|s| s.r.h == TILE_BTN).count();
                assert!(btns >= expected, "page {p} of {n}: expected at least {expected} button spots, got {btns}");
                seen += expected;
            }
            assert_eq!(seen, n);
        }
        // On a low screen they scroll cleanly inside body, and the footer stays in reach.
        st.cfg.quick.tiles = smooth_core::config::QuickCfg::default().tiles;
        st.quick_page = 0;
        let ctx = screen(240.0);
        let (w, h) = size(&st, ctx, Quick::Main);
        let out = easel.draw(&st, ctx, (w, h), |ui| draw(ui, Quick::Main));
        assert_eq!(out.spots.last().unwrap().r.bottom(), h - PAD);
        let (area, whole) = out.body.unwrap();
        let list = easel.draw(&st, ctx, (area.w, whole), |ui| body(ui, Quick::Main));
        assert!(area.h < whole && list.spots.last().unwrap().r.bottom() <= whole);
    }
}
