//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    /// As style sheets write it: `rgb(47, 124, 246)`.
    pub fn css_rgb(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("rgb({}, {}, {})", q(self.r), q(self.g), q(self.b))
    }
    /// As style sheets write it: `hsl(217, 92%, 57%)`.
    pub fn css_hsl(self) -> String {
        let (h, s, l) = self.hsl();
        // A hue of 359.6 is a red again.
        format!("hsl({}, {}%, {}%)", h.round() as u32 % 360, (s * 100.0).round() as u32, (l * 100.0).round() as u32)
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    tones(rgba).first().map(|c| vivid(*c))
}

const TONES: usize = 3;
const APART: usize = 3;
const SHARE: f32 = 0.12;

pub fn tones(rgba: &[u8]) -> Vec<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let apart = |a: usize, b: usize| a.abs_diff(b).min(36 - a.abs_diff(b)) >= APART;
    let mut found: Vec<usize> = vec![];
    while found.len() < TONES {
        let left = (0..36).filter(|i| found.iter().all(|f| apart(*f, *i)));
        let Some(i) = left.max_by(|&a, &b| smooth(a).total_cmp(&smooth(b))) else { break };
        let least = found.first().map_or(0.0, |f| smooth(*f) * SHARE);
        if w[i] < n * 0.004 || w[i] == 0.0 || smooth(i) < least {
            break;
        }
        found.push(i);
    }
    found.into_iter().map(|i| Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 }).collect()
}

pub fn washed(tones: &[Color], dark: bool) -> Vec<Color> {
    let (light, strong, soft) = if dark { ((0.36, 0.56), 0.5, 0.3) } else { ((0.55, 0.74), 0.55, 0.32) };
    let mut all: Vec<(f32, Color)> = tones
        .iter()
        .map(|t| {
            let (h, s, l) = t.hsl();
            let from = tones[0].hsl().0;
            ((h - from + 180.0).rem_euclid(360.0) - 180.0, Color::from_hsl(h, s.clamp(0.3, 0.8), l.clamp(light.0, light.1)))
        })
        .collect();
    if all.is_empty() {
        let grey = if dark { Color::WHITE } else { Color::BLACK };
        return vec![grey.alpha(0.14), grey.alpha(0.05)];
    }
    if all.len() == 1 {
        return vec![all[0].1.alpha(strong), all[0].1.alpha(soft * 0.5)];
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    if all.last().is_some_and(|l| l.0.abs() < all[0].0.abs()) {
        all.reverse();
    }
    let last = (all.len() - 1) as f32;
    all.into_iter().enumerate().map(|(i, (_, c))| c.alpha(strong + (soft - strong) * i as f32 / last)).collect()
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    readable(Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68)))
}
/// Same colour, only lighter where it would be lost on dark glass. A grey one stays grey.
pub fn readable(mut out: Color) -> Color {
    // Blues and violets look darker than their lightness says.
    for _ in 0..16 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

const SYSTEM_BLUE: (Color, Color) = (rgb(0x0091ff), rgb(0x0088ff));
const FORMER_BLUE: (Color, Color) = (rgb(0x0a84ff), rgb(0x007aff));

fn system_blue(accent: Color, dark: bool) -> Option<Color> {
    let own = [SYSTEM_BLUE.0, SYSTEM_BLUE.1, FORMER_BLUE.0, FORMER_BLUE.1].contains(&accent);
    own.then_some(if dark { SYSTEM_BLUE.0 } else { SYSTEM_BLUE.1 })
}

const BEHIND: (f32, f32) = (0.50, 0.50);
const BRIGHTEST: f32 = 0.92;
const WRITTEN: (f32, f32) = (0.55, 0.35);
const LIT: f32 = 0.23;
const CLEAR: (f32, f32) = (0.55, 0.40);
const CLEAR_CARD: f32 = 0.32;
const CLEAREST_CARD: f32 = 0.08;
const VIVID: (f32, f32) = (1.7, 2.0);
pub const FULL: f32 = 0.3;
const SOLID: f32 = 0.95;

fn part(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haze {
    pub dark: bool,
    pub thick: f32,
    pub turns: Option<f32>,
}

impl Haze {
    pub fn new(dark: bool, strength: f32) -> Haze {
        Haze { dark, thick: (strength / FULL).clamp(0.0, 1.0), turns: None }
    }
    pub const fn full(dark: bool) -> Haze {
        Haze { dark, thick: 1.0, turns: None }
    }
    pub fn boost(self) -> f32 {
        part(1.0, if self.dark { VIVID.0 } else { VIVID.1 }, self.thick)
    }
    pub fn tone(self) -> (f32, f32, f32) {
        let (amplitude, exponent, offset) = if self.dark { (BEHIND.0, 0.8, 0.0) } else { (BRIGHTEST - BEHIND.1, 1.0, BEHIND.1) };
        (part(1.0, amplitude, self.thick), part(1.0, exponent, self.thick), part(0.0, offset, self.thick))
    }
    fn turning(self, tint: (Color, Color)) -> Option<f32> {
        let glass = tint.0.mix(tint.1, 0.5);
        let turns = (HALFWAY - grey([glass.r, glass.g, glass.b]) * glass.a) / (1.0 - glass.a);
        let (amplitude, _, offset) = self.tone();
        let reached = if self.dark { amplitude + offset > turns } else { offset < turns };
        reached.then_some(turns)
    }
    pub fn settle(self, bgra: &mut [u8]) {
        if self.thick <= 0.0 {
            return;
        }
        for p in bgra.as_chunks_mut::<4>().0 {
            let was = [p[2], p[1], p[0]].map(|v| v as f32 / 255.0);
            let full = settled(was, self.dark);
            let [r, g, b] = [0, 1, 2].map(|i| (part(was[i], full[i], self.thick) * 255.0).round() as u8);
            p[..3].copy_from_slice(&[b, g, r]);
        }
    }
}

fn rich(p: [f32; 3], boost: f32) -> [f32; 3] {
    let grey = grey(p);
    p.map(|v| (grey + (v - grey) * boost).clamp(0.0, 1.0))
}
fn grey([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn settled(c: [f32; 3], dark: bool) -> [f32; 3] {
    if dark {
        let c = rich(c, VIVID.0);
        let k = (LIT / grey(c.map(|v| v * v)).max(LIT)).sqrt();
        c.map(|v| v * k)
    } else {
        let k = ((BEHIND.1 - grey(c)) / (1.0 - grey(c)).max(0.001)).max(0.0);
        let c = rich(c.map(|v| v + (1.0 - v) * k), VIVID.1);
        let k = (BRIGHTEST / grey(c)).min(1.0);
        c.map(|v| v * k)
    }
}

const HALFWAY: f32 = 0.5;
const INK: Color = rgb(0x1c1c1e);
const PAPER: Color = rgb(0xf2f2f7);
const CARD: (Color, Color) = (Color::WHITE.alpha(0.07), Color::WHITE);
const HAIRLINE: f32 = 0.10;

/// The colours of a contrast theme of Windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contrast {
    pub window: Color,
    pub text: Color,
    pub highlight: Color,
    pub highlight_text: Color,
    pub link: Color,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub haze: Haze,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    /// The border of the glass, top and bottom.
    pub rim: (Color, Color),
    /// Set in a contrast theme: shapes get this outline, because a faint fill does not show them there.
    pub edge: Option<Color>,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    pub fn written(&self) -> Color {
        if self.dark {
            self.accent.mix(Color::WHITE, WRITTEN.0)
        } else {
            self.accent.mix(Color::BLACK, WRITTEN.1)
        }
    }

    pub fn liquid(dark: bool, accent: Color, strength: f32) -> Self {
        let p = Self::new(dark, accent, strength);
        let accent = system_blue(accent, dark).unwrap_or(accent);
        let on_accent = if accent.contrast(Color::WHITE) >= 3.0 { Color::WHITE } else { INK };
        let strength = strength.clamp(0.0, SOLID) * if dark { CLEAR.0 } else { CLEAR.1 };
        let deep = strength + 0.06 * p.haze.thick;
        let mut own = if dark {
            Self {
                text: Color::WHITE,
                dim: Color::WHITE.alpha(0.78),
                faint: Color::WHITE.alpha(0.62),
                accent,
                on_accent,
                tint: (rgb(0x2c2c2e).alpha(strength), INK.alpha(deep)),
                solid: INK,
                rim: (Color::WHITE.alpha(0.43), Color::WHITE.alpha(0.43 * 0.3)),
                edge: None,
                good: rgb(0x30d158),
                warn: rgb(0xff9230),
                bad: rgb(0xff4245),
                ..p
            }
        } else {
            Self {
                text: INK,
                dim: Color::BLACK.alpha(0.78),
                faint: Color::BLACK.alpha(0.64),
                card: Color::WHITE.alpha(part(CLEAREST_CARD, CLEAR_CARD, p.haze.thick)),
                accent,
                on_accent,
                tint: (Color::WHITE.alpha(strength), PAPER.alpha(deep)),
                solid: PAPER,
                rim: (Color::WHITE.alpha(0.475), Color::WHITE.alpha(0.475 * 0.3)),
                edge: None,
                good: rgb(0x008932),
                warn: rgb(0xc55300),
                bad: rgb(0xe9152d),
                ..p
            }
        };
        own.haze.turns = own.haze.turning(own.tint);
        own
    }
    pub fn plain(dark: bool, accent: Color, strength: f32) -> Self {
        let (own, usual) = (Self::liquid(dark, accent, strength), Self::new(dark, accent, strength));
        let (card, rim) = if dark { (CARD.0, (Color::WHITE.alpha(HAIRLINE), Color::WHITE.alpha(HAIRLINE * 0.3))) } else { (CARD.1, usual.rim) };
        Self { card, rim, dim: usual.dim, faint: usual.faint, tint: (own.solid, own.solid), ..own }
    }
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let strength = strength.clamp(0.0, SOLID);
        let haze = Haze::new(dark, strength);
        let own = system_blue(accent, dark);
        let accent = own.unwrap_or(accent);
        let on_accent = if own.is_none() && accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            Self {
                dark,
                haze,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.51),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.065),
                raised: Color::WHITE.alpha(0.17),
                glow: Color::WHITE.alpha(0.065),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (INK.alpha(strength), INK.mix(Color::BLACK, 0.25).alpha((strength + 0.08 * haze.thick).min(0.97))),
                solid: INK,
                rim: (Color::WHITE.alpha(0.16), Color::WHITE.alpha(0.16 * 0.3)),
                edge: None,
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = (1.0 - (1.0 - strength.max(FULL)) * 0.62) * haze.thick;
            let mut accent = accent;
            while own.is_none() && accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                haze,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.68),
                faint: Color::BLACK.alpha(0.56),
                card: Color::WHITE.alpha(part(CLEAREST_CARD, 0.46, haze.thick)),
                track: Color::BLACK.alpha(0.08),
                well: Color::BLACK.alpha(0.055),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.045),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (PAPER.alpha(strength), PAPER.mix(Color::BLACK, 0.04).alpha((strength + 0.06 * haze.thick).min(0.97))),
                solid: PAPER,
                rim: (Color::WHITE.alpha(0.7), Color::WHITE.alpha(0.7 * 0.3)),
                edge: None,
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
            }
        }
    }
    /// Only the colours of the theme, and nothing that lets the desktop shine through.
    pub fn contrast(c: Contrast) -> Self {
        // People can put together themes of their own, also ones where the highlight is lost on the background.
        let (accent, on_accent) = if c.highlight.contrast(c.window) >= 3.0 { (c.highlight, c.highlight_text) } else { (c.text, c.window) };
        let warn = if c.link.contrast(c.window) >= 4.5 { c.link } else { c.text };
        Self {
            dark: c.window.luminance() < c.text.luminance(),
            text: c.text,
            dim: c.text,
            faint: c.text,
            card: c.window,
            track: c.window.mix(c.text, 0.25),
            well: c.window,
            raised: c.window,
            glow: accent.alpha(0.3),
            line: c.text,
            accent,
            on_accent,
            tint: (c.window, c.window),
            solid: c.window,
            haze: Haze::full(c.window.luminance() < 0.5),
            rim: (c.text, c.text),
            edge: Some(c.text),
            good: c.text,
            warn,
            bad: warn,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn written_for_style_sheets() {
        for (c, in_rgb, in_hsl) in [(0x2f7cf6, "rgb(47, 124, 246)", "hsl(217, 92%, 57%)"), (0xffffff, "rgb(255, 255, 255)", "hsl(0, 0%, 100%)"), (0xff0001, "rgb(255, 0, 1)", "hsl(0, 100%, 50%)")] {
            assert_eq!((rgb(c).css_rgb().as_str(), rgb(c).css_hsl().as_str()), (in_rgb, in_hsl));
        }
    }
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn a_dull_colour_becomes_readable_and_keeps_its_hue() {
        let c = readable(rgb(0x7b797d));
        assert!(c.contrast(rgb(0x131318)) >= 5.0);
        assert!(c.hsl().1 < 0.1, "grey stays grey");
        assert!(readable(Color::BLACK).contrast(rgb(0x131318)) >= 5.0);
        assert_eq!(readable(Color::WHITE), Color::WHITE);
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    /// WCAG AA for small text, on panels without glass and on what lies on them. On glass the wallpaper has a say too.
    #[test]
    fn small_grey_text_is_readable() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                let on = |c: Color, below: Color| below.mix(c.alpha(1.0), c.a);
                for below in [p.solid, on(p.card, p.solid), on(p.well, p.solid)] {
                    let (dim, faint) = (on(p.dim, below).contrast(below), on(p.faint, below).contrast(below));
                    assert!(faint >= 4.5, "hue {h} dark {dark}: {faint}");
                    assert!(dim >= faint * 1.4, "the two greys can be told apart: {dim} {faint}");
                }
            }
        }
    }
    #[test]
    fn a_contrast_theme_stays_readable() {
        let theme = |[window, text, highlight, highlight_text, link]: [u32; 5]| Contrast {
            window: rgb(window),
            text: rgb(text),
            highlight: rgb(highlight),
            highlight_text: rgb(highlight_text),
            link: rgb(link),
        };
        // The four that come with Windows 11.
        for t in [
            [0x2d3236, 0xffffff, 0xa1bfde, 0x212d3b, 0x70ebde],
            [0x000000, 0xffffff, 0xd6b4fd, 0x2b2b2b, 0x8080ff],
            [0x202020, 0xffffff, 0x8ee3f0, 0x263b50, 0x75e9fc],
            [0xfffaef, 0x3d3d3d, 0x903909, 0xfff5e3, 0x1c5e75],
        ] {
            let p = Palette::contrast(theme(t));
            assert_eq!((p.text, p.solid, p.accent), (rgb(t[1]), rgb(t[0]), rgb(t[2])), "colours of the theme, not ours");
            for ink in [p.text, p.dim, p.faint, p.good, p.warn, p.bad] {
                assert!(ink.contrast(p.solid) >= 4.5, "{t:x?}: {}", ink.contrast(p.solid));
            }
            assert!(p.text.contrast(p.track) >= 4.5 && p.on_accent.contrast(p.accent) >= 4.5, "{t:x?}");
            assert!([p.tint.0, p.tint.1, p.rim.0, p.rim.1, p.card, p.track].iter().all(|c| c.a == 1.0), "nothing shines through");
        }
        // One made by hand, with a highlight and links nobody could see.
        let p = Palette::contrast(theme([0x000000, 0xffffff, 0x101010, 0x202020, 0x000033]));
        assert_eq!((p.accent, p.on_accent, p.warn), (Color::WHITE, Color::BLACK, Color::WHITE));
    }
    #[test]
    fn liquid_rim_is_half_strength_in_both_themes() {
        for (dark, peak) in [(true, 0.43), (false, 0.475)] {
            for tint in [0.0, 0.5, 0.95] {
                assert_eq!(Palette::liquid(dark, rgb(0x0091ff), tint).rim.0.a, peak);
            }
        }
    }
    #[test]
    fn liquid_glass_knows_the_system_blue_of_each_mode() {
        for blue in [0x0091ff, 0x0088ff, 0x0a84ff, 0x007aff] {
            assert_eq!(Palette::liquid(true, rgb(blue), 0.5).accent.hex(), "#0091ff");
            assert_eq!(Palette::liquid(false, rgb(blue), 0.5).accent.hex(), "#0088ff");
        }
        assert_eq!(Palette::liquid(true, rgb(0xfacc15), 0.5).accent.hex(), "#facc15");
        for dark in [true, false] {
            assert_eq!(Palette::liquid(dark, rgb(0x0091ff), 0.5).on_accent, Color::WHITE);
        }
    }
    #[test]
    fn text_on_liquid_glass_is_readable_over_any_picture() {
        for hex in [0xffffff, 0x000000, 0xffff00, 0x0000ff, 0x808080, 0xff0000, 0x00ff00] {
            for dark in [true, false] {
                let mut px = [hex as u8, (hex >> 8) as u8, (hex >> 16) as u8, 255];
                Haze::full(dark).settle(&mut px);
                assert_eq!(px[3], 255);
                let behind = rgb((px[2] as u32) << 16 | (px[1] as u32) << 8 | px[0] as u32);
                for (strength, least) in [(0.3, 4.5), (0.45, 5.0)] {
                    let p = Palette::liquid(dark, rgb(0x0091ff), strength);
                    for t in [p.tint.0, p.tint.1] {
                        let seen = behind.mix(t.alpha(1.0), t.a);
                        assert!(p.text.contrast(seen) >= least, "{hex:06x} dark {dark} strength {strength}: {}", p.text.contrast(seen));
                    }
                }
            }
        }
    }
    #[test]
    fn text_on_liquid_glass_is_readable_over_any_window() {
        for dark in [true, false] {
            let haze = Haze::full(dark);
            let (amplitude, exponent, offset) = haze.tone();
            let toned = |c: [f32; 3]| c.map(|v| amplitude * v.powf(exponent) + offset);
            for bits in 0..8 {
                let c = [2, 1, 0].map(|n| (bits >> n & 1) as f32);
                let [r, g, b] = if dark { toned(rich(c, haze.boost())) } else { rich(toned(c), haze.boost()) };
                let behind = Color { r, g, b, a: 1.0 };
                for (strength, least) in [(0.3, 4.5), (0.45, 5.0)] {
                    let p = Palette::liquid(dark, rgb(0x0091ff), strength);
                    for t in [p.tint.0, p.tint.1] {
                        let seen = behind.mix(t.alpha(1.0), t.a);
                        assert!(p.text.contrast(seen) >= least, "{bits:03b} dark {dark} strength {strength}: {}", p.text.contrast(seen));
                    }
                }
            }
        }
    }
    #[test]
    fn light_glass_is_as_clear_as_dark_glass() {
        let through = |dark: bool, v: f32| {
            let (amplitude, exponent, offset) = Haze::full(dark).tone();
            let t = Palette::liquid(dark, rgb(0x0091ff), 0.3).tint.0;
            let v = amplitude * v.powf(exponent) + offset;
            v + (t.r - v) * t.a
        };
        let step = |dark: bool| through(dark, 1.0) - through(dark, 0.0);
        assert!(step(false) > step(true) * 0.85, "{} {}", step(false), step(true));
        let p = Palette::liquid(false, rgb(0x0091ff), 0.3);
        let pane = through(false, 1.0);
        assert!(pane < 0.94 && p.card.a * (1.0 - pane) > 0.02);
        for (dark, behind) in [(false, 0.12), (true, 1.0)] {
            let p = Palette::liquid(dark, rgb(0x0091ff), 0.3);
            let v = through(dark, behind);
            let seen = Color { r: v, g: v, b: v, a: 1.0 }.mix(Color::WHITE, p.card.a);
            assert!(p.written().contrast(seen) > p.accent.contrast(seen) * 1.3 && p.written().contrast(seen) > 2.4, "{dark} {}", p.written().contrast(seen));
        }
    }
    #[test]
    fn without_tint_the_glass_adds_nothing() {
        for dark in [true, false] {
            let bare = Haze::new(dark, 0.0);
            assert_eq!((bare.tone(), bare.boost()), ((1.0, 1.0, 0.0), 1.0));
            let mut px = [10, 90, 200, 255];
            bare.settle(&mut px);
            assert_eq!(px, [10, 90, 200, 255]);
            for make in [Palette::new, Palette::liquid] {
                let p = make(dark, rgb(0x0091ff), 0.0);
                assert_eq!((p.tint.0.a, p.tint.1.a, p.haze.tone()), (0.0, 0.0, bare.tone()));
                assert!(p.card.a <= CLEAREST_CARD);
            }
        }
    }
    #[test]
    fn text_that_turns_is_readable_over_every_grey_at_every_tint() {
        for dark in [true, false] {
            for strength in (0..=60).map(|i| i as f32 / 100.0) {
                let (own, other) = (Palette::liquid(dark, rgb(0x0091ff), strength), Palette::liquid(!dark, rgb(0x0091ff), strength));
                assert!(strength < FULL || own.haze.turns.is_none());
                let (amplitude, exponent, offset) = own.haze.tone();
                for v in 0..=255 {
                    let v = amplitude * (v as f32 / 255.0).powf(exponent) + offset;
                    let turned = own.haze.turns.is_some_and(|t| if dark { v > t } else { v < t });
                    let ink = if turned { other.text } else { own.text };
                    for t in [own.tint.0, own.tint.1] {
                        let seen = Color { r: v, g: v, b: v, a: 1.0 }.mix(t.alpha(1.0), t.a);
                        assert!(ink.contrast(seen) > 3.7, "dark {dark} strength {strength} over {v}: {}", ink.contrast(seen));
                    }
                }
            }
            assert!(Palette::liquid(dark, rgb(0x0091ff), 0.0).haze.turns == Some(HALFWAY) && Palette::liquid(dark, rgb(0x0091ff), FULL).haze.turns.is_none());
        }
    }
    #[test]
    fn less_tint_is_always_clearer_and_never_jumps() {
        const STEPS: u8 = 95;
        for dark in [true, false] {
            for make in [Palette::new, Palette::liquid] {
                let at = |i: u8| {
                    let p = make(dark, rgb(0x0091ff), i as f32 / 100.0);
                    let mut px = if dark { [255; 4] } else { [0, 0, 0, 255] };
                    p.haze.settle(&mut px);
                    [p.tint.0.a, p.tint.1.a, p.card.a, (px[0] as f32 / 255.0 - if dark { 1.0 } else { 0.0 }).abs()]
                };
                for (less, more) in (0..STEPS).map(|i| (at(i), at(i + 1))) {
                    assert!(less.iter().zip(more).all(|(a, b)| *a <= b + 1e-6 && b - a < 0.04), "{dark} {less:?} {more:?}");
                }
            }
        }
        assert_eq!(Haze::new(false, FULL), Haze::full(false));
    }
    #[test]
    fn tones_of_a_cover() {
        let paint = |parts: &[(u32, usize)]| parts.iter().flat_map(|(c, n)| [(c >> 16) as u8, (c >> 8) as u8, *c as u8, 255].repeat(*n)).collect::<Vec<u8>>();
        let hues = |v: &[Color]| v.iter().map(|c| c.hsl().0.round() as i32).collect::<Vec<_>>();
        let sunset = tones(&paint(&[(0xf0905a, 500), (0x7a4fa8, 400), (0xe0608a, 200), (0x101010, 300), (0x40c060, 10)]));
        assert_eq!(sunset.len(), 3);
        assert!((hues(&sunset)[0] - 22).abs() < 4);
        assert!(tones(&paint(&[(0x808080, 300), (0x101010, 300)])).is_empty());
        assert_eq!(tones(&paint(&[(0x2060d0, 300)])).len(), 1);
        for dark in [true, false] {
            for wash in [washed(&sunset, dark), washed(&sunset[..1], dark), washed(&[], dark)] {
                assert!(wash.len() >= 2);
                let (glass, text) = if dark { (rgb(0x1c1c1e), Color::WHITE) } else { (rgb(0xf2f2f7), Color::BLACK) };
                for c in wash {
                    let seen = glass.mix(c.alpha(1.0), c.a);
                    assert!(seen.contrast(text) > 4.5, "{} {}", seen.hex(), seen.contrast(text));
                }
            }
        }
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                for make in [Palette::new, Palette::plain] {
                    let p = make(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                    assert!(p.text.contrast(p.solid) > 7.0);
                    assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
                }
            }
        }
    }
    #[test]
    fn the_system_blue_is_the_same_on_every_background() {
        for (dark, blue) in [(true, "#0091ff"), (false, "#0088ff")] {
            for make in [Palette::new, Palette::plain, Palette::liquid] {
                let p = make(dark, rgb(0x0091ff), 0.62);
                assert_eq!((p.accent.hex().as_str(), p.on_accent), (blue, Color::WHITE));
            }
        }
    }
    #[test]
    fn no_background_takes_the_colour_of_the_accent() {
        for (dark, ground, card) in [(true, "#1c1c1e", "#2c2c2e"), (false, "#f2f2f7", "#ffffff")] {
            for make in [Palette::new, Palette::plain, Palette::liquid] {
                let (red, blue) = (make(dark, rgb(0xff4245), 0.5), make(dark, rgb(0x0091ff), 0.5));
                assert_eq!((red.tint, red.solid), (blue.tint, blue.solid));
                assert_eq!(red.solid.hex(), ground);
            }
            let p = Palette::plain(dark, rgb(0x0091ff), 0.5);
            assert_eq!(p.solid.mix(p.card.alpha(1.0), p.card.a).hex(), card);
            assert_eq!(p.tint, (p.solid, p.solid));
        }
    }
}
