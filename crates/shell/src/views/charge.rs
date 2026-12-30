use super::bar::{ringed, Flow, GAUGE, GAUGE_GAP};
use super::widgets::title;
use crate::state::*;
use crate::ui::*;
use smooth_core::charge::{self, Charge};
use smooth_core::color::{Color, Palette};
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub(super) const DEVICE: f32 = 72.0;
const DEVICES: usize = 3;
pub(super) const DEVICE_GAP: f32 = 12.0;

pub fn charge_glyph(k: charge::Kind) -> char {
    match k {
        charge::Kind::Headphones => g::HEADPHONES,
        charge::Kind::Gamepad => g::GAMEPAD,
        charge::Kind::Mouse => g::MOUSE,
        charge::Kind::Keyboard => g::KEYBOARD,
        charge::Kind::Other => g::DEVICE,
    }
}

pub fn charge_color(c: &Palette, d: &Charge, percent: u8) -> Color {
    match percent {
        _ if d.charging => c.good,
        p if p <= charge::LOW[0] => c.bad,
        _ => c.accent,
    }
}

pub fn charges<'a>(all: impl IntoIterator<Item = (&'a Charge, u8)>) -> String {
    all.into_iter().map(|(d, percent)| format!("{} {}", d.name, smooth_core::i18n::percent(percent))).collect::<Vec<_>>().join(", ")
}

pub(super) fn summary(devices: &[Charge]) -> String {
    if devices.is_empty() {
        tr("No wireless devices").into()
    } else if devices.iter().all(|d| d.percent.is_none()) {
        tr("Level not reported").into()
    } else {
        charges(devices.iter().filter_map(Charge::level))
    }
}

pub(super) fn charge_rings(f: &mut Flow, st: &State) {
    // Measure and paint the same full-sized button while the first scan is
    // pending, after disconnects and when the driver reports no battery.
    if st.charges.iter().all(|d| d.percent.is_none()) {
        let glyph = st.charges.first().map_or(g::DEVICE, |d| charge_glyph(d.kind));
        let dim = f.c.dim;
        f.add(f.h, |ui, r| ui.p.icon(glyph, r, 17.0, dim));
        return;
    }
    let edge = (f.h - GAUGE) / 2.0;
    f.gap(edge);
    for (i, (d, percent)) in st.charges.iter().filter_map(Charge::level).enumerate() {
        f.gap(if i > 0 { GAUGE_GAP } else { 0.0 });
        let fill = charge_color(&f.c, d, percent);
        ringed(f, f32::from(percent) / 100.0, fill, charge_glyph(d.kind));
    }
    f.gap(edge);
}

pub(super) fn devices(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    title(ui, &mut a, tr("Device charge"), "");
    a.cut_top(4.0);
    if st.charges.is_empty() {
        return ui.center(tr("No wireless devices"), a, 13.0, 400, c.dim);
    }
    for d in &st.charges {
        let r = a.cut_top(DEVICE).inset(0.0, 4.0);
        ui.card(r);
        let mut q = r.inset(14.0, 9.0);
        ui.p.icon(charge_glyph(d.kind), q.cut_left(22.0), 18.0, c.text);
        q.cut_left(12.0);
        let note = match d.percent {
            _ if d.charging => Some(tr("Charging")),
            None if d.only_bluetooth => Some(tr("Level only over Bluetooth")),
            None => Some(tr("Level not reported")),
            Some(_) => None,
        };
        if let Some(percent) = d.percent {
            let bar = q.cut_bottom(8.0);
            let (bar, value, color) = (rect(bar.x, bar.y, bar.w, 6.0), f32::from(percent) / 100.0, charge_color(&c, d, percent));
            if d.charging {
                ui.charging_meter(bar, value, color);
            } else {
                ui.meter(bar, value, color);
            }
        } else {
            q = q.inset(0.0, 5.0);
        }
        let mut t = if note.is_some() { q.cut_top(18.0) } else { q };
        if let Some(percent) = d.percent {
            ui.right(&smooth_core::i18n::percent(percent), t.cut_right(48.0), 13.0, 600, c.text);
        }
        ui.text(&d.name, t, 13.0, 600, c.text);
        if let Some(note) = note {
            ui.text(note, q.cut_top(16.0), 11.5, 400, c.dim);
        }
    }
}

pub(super) fn lowest(st: &State) -> Vec<(&Charge, u8)> {
    let mut all: Vec<_> = st.charges.iter().filter_map(Charge::level).collect();
    all.sort_by_key(|(_, percent)| *percent);
    all.truncate(DEVICES);
    all
}

pub(super) fn wireless(ui: &mut Ui, foot: Rect) {
    let c = ui.c;
    let pad = DEVICE_GAP / 2.0;
    let (mut x, mut shown) = (foot.x, vec![]);
    for (d, percent) in lowest(ui.st) {
        let level = smooth_core::i18n::percent(percent);
        let w = ui.p.measure(&level, 12.5, 400).ceil() + 1.0;
        let sign = rect(x, foot.y, 16.0, foot.h);
        let text = rect(sign.right() + 5.0, foot.y, w, foot.h);
        if text.right() + pad > foot.right() {
            break;
        }
        let ink = charge_color(&c, d, percent);
        ui.p.icon(charge_glyph(d.kind), sign, 15.0, if ink == c.accent { c.text } else { ink });
        ui.text(&level, text, 12.5, 400, c.dim);
        shown.push((d, percent));
        x = text.right() + DEVICE_GAP;
    }
    if !shown.is_empty() {
        let r = rect(foot.x - pad, foot.y, x - foot.x, foot.h);
        let s = ui.spot(r, tr("Device charge"), 14.0, Act::Open(What::Widget(Island::Charge)));
        s.detail = charges(shown);
    }
}

pub(super) fn level(st: &State, d: &smooth_platform::net::Bluetooth) -> Option<u8> {
    let name = d.name.to_lowercase();
    d.battery.or_else(|| st.charges.iter().find(|x| x.name.to_lowercase() == name).and_then(|x| x.percent))
}
