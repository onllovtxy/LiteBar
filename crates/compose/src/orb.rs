use crate::gfx::{Gfx, Layer};
use crate::glass::drive;
use crate::painter::{Painter, Step};
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::Rect;
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::rc::Rc;
use std::time::Instant;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

pub const BOX: f32 = 22.0;
const HALF: f32 = BOX / 2.0;
const FULL: f32 = 7.5;
const SUN: f32 = 4.3;
const MOON: f32 = 7.4;
const SMALL_MOON: f32 = 4.9;
const BITE: f32 = 0.84;
const INTO: (f32, f32) = (0.50, -0.40);
const AWAY: (f32, f32) = (13.0, -10.0);
const FINE: f32 = 1.25;
const RAYS: usize = 8;
const RAY: (f32, f32, f32) = (6.9, 9.3, 1.5);
const STARS: [(f32, f32, f32); 2] = [(4.6, -4.4, 2.9), (8.0, 0.4, 1.9)];
const PARTS: [&HSTRING; 3] = [h!("moon"), h!("rays"), h!("stars")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sky {
    pub moon: bool,
    pub rays: bool,
    pub stars: bool,
}
pub type Turn = [Animated; 3];

impl Sky {
    fn parts(self) -> [f32; 3] {
        [self.moon, self.rays, self.stars].map(|on| on as u8 as f32)
    }
}

fn rays(p: &Painter, (x, y): (f32, f32), col: Color) {
    let (near, far, w) = RAY;
    for i in 0..RAYS {
        let (s, c) = (i as f32 / RAYS as f32 * TAU).sin_cos();
        let at = |d: f32, side: f32| (x + c * d - s * side, y + s * d + c * side);
        let q = w / 2.0;
        let round = |d: f32, out: f32| (at(d + out * q * 1.33, q * out), at(d + out * q * 1.33, -q * out), at(d, -q * out));
        let (a, b, end) = round(far, 1.0);
        let (e, f, start) = round(near, -1.0);
        let line = at(near, -q);
        p.shape(at(near, q), &[Step::Line(at(far, q).0, at(far, q).1), Step::Curve(a, b, end), Step::Line(line.0, line.1), Step::Curve(e, f, start)], col);
    }
}
fn stars(p: &Painter, (x, y): (f32, f32), col: Color) {
    for (dx, dy, r) in STARS {
        let (x, y) = (x + dx, y + dy);
        let tip = [(x, y - r), (x + r, y), (x, y + r), (x - r, y)];
        let k = 0.18;
        let near = |t: (f32, f32)| (x + (t.0 - x) * k, y + (t.1 - y) * k);
        let steps: Vec<Step> = (0..4).map(|i| Step::Curve(near(tip[i]), near(tip[(i + 1) % 4]), tip[(i + 1) % 4])).collect();
        p.shape(tip[0], &steps, col);
    }
}

pub fn still(p: &Painter, r: Rect, sky: Sky, col: Color) {
    let at = (r.cx(), r.cy());
    let size = if !sky.moon {
        SUN
    } else if sky.rays {
        SMALL_MOON
    } else {
        MOON
    };
    if sky.moon {
        let bite = (at.0 + INTO.0 * size, at.1 + INTO.1 * size);
        const N: usize = 96;
        let turn = |i: usize| (i as f32 / N as f32 * TAU).sin_cos();
        let edge = |i: usize| {
            let (s, c) = turn(i);
            let (x, y) = (at.0 + c * size, at.1 + s * size);
            let (dx, dy, q) = (x - bite.0, y - bite.1, size * BITE);
            if dx.hypot(dy) >= q {
                return (x, y);
            }
            let (ax, ay) = (at.0 - bite.0, at.1 - bite.1);
            let along = ax * c + ay * s;
            let far = -along - (along * along - ax * ax - ay * ay + q * q).max(0.0).sqrt();
            (at.0 + c * far, at.1 + s * far)
        };
        let steps: Vec<Step> = (1..N).map(edge).map(|(x, y)| Step::Line(x, y)).collect();
        p.shape(edge(0), &steps, col);
    } else {
        p.circle(at.0, at.1, size, col);
    }
    if sky.rays {
        rays(p, at, col);
    }
    if sky.stars {
        stars(p, at, col);
    }
}

pub struct Orb {
    pub visual: ContainerVisual,
    gfx: Rc<Gfx>,
    props: CompositionPropertySet,
    turn: RefCell<Turn>,
    scale: f32,
    layers: [Layer; 4],
}

impl Orb {
    pub fn new(gfx: &Rc<Gfx>, (x, y): (f32, f32), scale: f32, col: Color, sky: Sky, from: Option<Turn>) -> Result<Orb> {
        let c = &gfx.compositor;
        let now = Instant::now();
        let turn = from.unwrap_or(sky.parts().map(Animated::new));
        let props = c.CreatePropertySet()?;
        for (n, v) in PARTS.iter().zip(&turn) {
            props.InsertScalar(n, v.value(now))?;
        }
        let expr = |e: String| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
            x.SetReferenceParameter(h!("p"), &props)?;
            Ok(x)
        };
        let side = Vector2 { X: BOX * scale, Y: BOX * scale };
        let middle = Vector2 { X: HALF * scale, Y: HALF * scale };
        let deep = Vector3 { X: middle.X, Y: middle.Y, Z: 0.0 };
        let visual = c.CreateContainerVisual()?;
        visual.SetSize(side)?;
        visual.SetOffset(Vector3 { X: x - middle.X, Y: y - middle.Y, Z: 0.0 })?;

        let layers = [gfx.layer()?, gfx.layer()?, gfx.layer()?, gfx.layer()?];
        let [disc, bite, ray, star] = &layers;
        let size = format!("(({SUN} + (({MOON} + ({SMALL_MOON} - {MOON}) * p.rays) - {SUN}) * p.moon) / {FULL})");
        for (l, scaled) in [(disc, size.clone()), (bite, format!("({size} * {BITE})"))] {
            l.brush().SetCenterPoint(middle)?;
            l.brush().StartAnimation(h!("Scale"), &expr(format!("Vector2({scaled}, {scaled})"))?)?;
        }
        let there = |into: f32, away: f32| format!("({into} * {size} * {} * p.moon + {} * (1 - p.moon))", FULL * scale, away * scale);
        bite.brush().StartAnimation(h!("Offset"), &expr(format!("Vector2({}, {})", there(INTO.0, AWAY.0), there(INTO.1, AWAY.1)))?)?;

        let cut = gfx.cutter(h!("disc"), h!("bite"))?.CreateBrush()?;
        cut.SetSourceParameter(h!("disc"), disc.brush())?;
        cut.SetSourceParameter(h!("bite"), bite.brush())?;
        let body = c.CreateSpriteVisual()?;
        body.SetSize(side)?;
        body.SetCenterPoint(deep)?;
        body.SetBrush(&cut)?;
        body.StartAnimation(h!("RotationAngleInDegrees"), &expr("(p.moon - 1) * 60".into())?)?;
        visual.Children()?.InsertAtTop(&body)?;
        for (l, part, turned) in [(ray, "p.rays", "(1 - p.rays) * 90"), (star, "p.stars", "(p.stars - 1) * 70")] {
            l.visual.SetCenterPoint(deep)?;
            let k = format!("Max(0.3 + 0.7 * {part}, 0)");
            l.visual.StartAnimation(h!("Scale"), &expr(format!("Vector3({k}, {k}, 1)"))?)?;
            l.visual.StartAnimation(h!("RotationAngleInDegrees"), &expr(turned.into())?)?;
            l.visual.StartAnimation(h!("Opacity"), &expr(format!("Clamp({part} * 1.4 - 0.4, 0, 1)"))?)?;
            visual.Children()?.InsertAtTop(&l.visual)?;
        }
        let o = Orb { visual, gfx: gfx.clone(), props, turn: RefCell::new(turn), scale, layers };
        o.color(col)?;
        Ok(o)
    }

    pub fn color(&self, col: Color) -> Result<()> {
        let at = (HALF, HALF);
        let side = Vector2 { X: BOX * self.scale, Y: BOX * self.scale };
        for (i, l) in self.layers.iter().enumerate() {
            l.paint(BOX, BOX, self.scale * if i < 2 { FINE } else { 1.0 }, |p| match i {
                0 | 1 => p.circle(HALF, HALF, FULL, col.alpha(if i == 0 { col.a } else { 1.0 })),
                2 => rays(p, at, col),
                _ => stars(p, at, col),
            })?;
            l.stretch()?;
            l.visual.SetSize(side)?;
        }
        Ok(())
    }
    pub fn stale(&self) -> bool {
        self.layers.iter().any(|l| l.stale())
    }
    pub fn turn(&self) -> Turn {
        *self.turn.borrow()
    }
    pub fn go(&self, sky: Sky, on: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let mut turn = self.turn.borrow_mut();
        for ((n, a), to) in PARTS.iter().zip(turn.iter_mut()).zip(sky.parts()) {
            if a.target() != to || !a.settled(now) {
                drive(&self.gfx.compositor, &self.props, n, a, to, on, now)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_shapes::rect;
    #[test]
    fn a_sun_is_never_bitten() {
        let near = AWAY.0.hypot(AWAY.1) - SUN * BITE;
        assert!(near > SUN);
        assert!(MOON < FULL && RAY.1 + RAY.2 / 2.0 < HALF);
        assert_eq!(Sky { moon: true, rays: false, stars: true }.parts(), [1.0, 0.0, 1.0]);
        let r = rect(0.0, 0.0, BOX, BOX);
        assert_eq!((r.cx(), r.cy()), (HALF, HALF));
    }
}
