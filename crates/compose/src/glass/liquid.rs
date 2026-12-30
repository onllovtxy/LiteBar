use super::*;

const THICK: Spring = Spring::new(9.0, 0.72);
pub(super) const SPREADING: [f32; 5] = [1.3, 1.0, 1.3, 0.95, 0.8];
pub(super) const GATHERING: [f32; 5] = [0.95, 1.25, 0.95, 1.25, 1.0];
pub(super) const POURED: f32 = 0.85;
pub(super) const PRESSED: f32 = 0.55;
pub(super) const BULGE: (f32, f32) = (0.2, 80.0);
pub(super) const FAR: f32 = 30.0;
const DROP: (f32, f32, f32) = (0.3, 26.0, 110.0);
pub(super) const FLEX: (f32, f32, f32) = (30.0, 0.03, 0.07);
pub(super) const FULL: f32 = 160.0;
const LIMBER: (f32, f32) = (0.62, 0.7);
pub(super) const SQUASH: f32 = 0.04;

pub(super) fn stretch([w, h]: [f32; 2], to: (f32, f32), unit: f32) -> f32 {
    let long = [to.0, to.1, to.0 - w, to.1 - h].into_iter().fold(1.0, f32::max);
    let most = if h.abs() > w.abs() { -h } else { w };
    (FLEX.0 * unit / long).clamp(FLEX.1, FLEX.2) * (most / (FULL * unit)).clamp(-1.0, 1.0)
}

impl Glass {
    pub(super) fn swell(&self, by: f32) -> Result<()> {
        if self.lens.borrow().is_none() {
            return Ok(());
        }
        launch(&self.props, h!("k"), &mut self.thick.borrow_mut(), 1.0, THICK, THICK.kick(by * self.limber.get().min(1.0)), Instant::now())
    }
    pub(super) fn bend(&self, by: f32, on: Spring) -> Result<()> {
        let (now, mut flex) = (Instant::now(), self.flex.borrow_mut());
        let s = Spring::new(on.omega, if on.zeta < 1.0 { LIMBER.0 } else { LIMBER.1 });
        let push = s.kick(by * self.limber.get()) - flex.at(now).1;
        launch(&self.props, h!("f"), &mut flex, 0.0, s, push, now)
    }
    pub(super) fn drop_at(&self, (x, y): (f32, f32)) -> Shape {
        let (r, u) = (self.target().rect, self.unit.get());
        let side = |all: f32| (all * DROP.0).clamp(DROP.1 * u, DROP.2 * u).min(all);
        let (w, h) = (side(r.w), side(r.h));
        let near = |at: f32, from: f32, all: f32, own: f32| (at - own / 2.0).clamp(from, from + all - own);
        Shape { rect: rect(near(x, r.x, r.w, w), near(y, r.y, r.h, h), w, h), radius: w.min(h) / 2.0 }
    }
}

pub(super) fn launch(props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, s: Spring, push: f32, now: Instant) -> Result<()> {
    let from = a.value(now);
    a.go(now, target, Some(s));
    let v = a.push(push);
    if a.settled(now) {
        return Ok(());
    }
    spin(&props.Compositor()?, props, name, s, (from, v, target))
}

pub(super) fn spin(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, s: Spring, (from, v, target): (f32, f32, f32)) -> Result<()> {
    let x = c.CreateSpringScalarAnimation()?;
    x.SetDampingRatio(s.zeta)?;
    x.SetPeriod(span(s.period()))?;
    x.SetInitialValue(&single(from)?)?;
    x.SetInitialVelocity(v)?;
    x.SetFinalValue(&single(target)?)?;
    props.StartAnimation(name, &x)
}
