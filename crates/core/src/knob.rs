use crate::config::{Config, Look};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knob {
    Bend,
    Depth,
    Fringe,
    Blur,
    Angle,
    Intensity,
    Splay,
    Border,
}
impl Knob {
    pub const ALL: [Self; 8] = [Self::Bend, Self::Depth, Self::Fringe, Self::Blur, Self::Angle, Self::Intensity, Self::Splay, Self::Border];
    fn range(self) -> (f32, f32) {
        match self {
            Self::Bend => (0., 100.),
            Self::Depth => (4., 60.),
            Self::Fringe => (0., 100.),
            Self::Blur => (0., 24.),
            Self::Angle => (-180., 180.),
            Self::Intensity => (0., 100.),
            Self::Splay => (0., 100.),
            Self::Border => (0., 100.),
        }
    }
    fn value(self, l: &Look) -> f32 {
        match self {
            Self::Bend => l.glass_refraction,
            Self::Depth => l.glass_depth,
            Self::Fringe => l.glass_dispersion,
            Self::Blur => l.glass_frost,
            Self::Angle => l.glass_light_angle,
            Self::Intensity => l.glass_light_intensity,
            Self::Splay => l.glass_splay,
            Self::Border => l.glass_border,
        }
    }
    fn set(self, l: &mut Look, v: f32) {
        match self {
            Self::Bend => l.glass_refraction = v,
            Self::Depth => l.glass_depth = v,
            Self::Fringe => l.glass_dispersion = v,
            Self::Blur => l.glass_frost = v,
            Self::Angle => l.glass_light_angle = v,
            Self::Intensity => l.glass_light_intensity = v,
            Self::Splay => l.glass_splay = v,
            Self::Border => l.glass_border = v,
        }
    }
    pub fn place(self, l: &Look) -> f32 {
        let (a, b) = self.range();
        (self.value(l) - a) / (b - a)
    }
    pub fn turn(self, c: &mut Config, place: f32) {
        let (a, b) = self.range();
        self.set(&mut c.look, a + (b - a) * place.clamp(0., 1.));
    }
    pub fn repair(self, l: &mut Look) {
        let (a, b) = self.range();
        let v = self.value(l);
        self.set(l, if v.is_finite() { v.clamp(a, b) } else { self.value(&Look::default()) });
    }
}
#[test]
fn optics_bounds() {
    let mut c = Config::parse("[look]\nglass_frost=nan\nglass_border=300.0\nglass_depth=-2.0");
    assert_eq!((c.look.glass_frost, c.look.glass_border, c.look.glass_depth), (0., 100., 4.));
    for k in Knob::ALL {
        for t in [0., 0.5, 1.] {
            k.turn(&mut c, t);
            assert_eq!(k.place(&c.look), t);
        }
    }
}

#[test]
fn old_liquid_profile() {
    let c = Config::parse("[look]\nglass = \"liquid\"\nglass_resolution = \"economy\"\ntint = 0.41\nstyle = \"fluid\"\nblur = 0.9");
    assert_eq!(c.look.glass, crate::config::Glass::Liquid);
    assert_eq!(c.look.style, crate::config::MotionStyle::Fluid);
    assert_eq!(c.look.tint, 0.41);
    assert_eq!(c.look.glass_refraction, 70.);
}
