use crate::config::{Feel, Reach, Scroll};
use std::time::Instant;

const LINES: f64 = 3.0;
const FULL_NOTCH: i32 = 60;
const PERCENT: f64 = 100.0;
const TENTHS: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dial {
    Speed,
    Glide,
    Boost,
    Soft,
}
impl Dial {
    pub const ALL: [Dial; 4] = [Dial::Speed, Dial::Glide, Dial::Boost, Dial::Soft];

    fn range(self) -> (f64, f64) {
        match self {
            Dial::Speed => (20.0, 300.0),
            Dial::Glide => (25.0, 300.0),
            Dial::Boost => (10.0, 50.0),
            Dial::Soft => (0.0, 100.0),
        }
    }
    fn value(self, f: &Feel) -> f64 {
        let usual = Feel::default();
        match self {
            Dial::Speed => f.step / usual.step * PERCENT,
            Dial::Glide => usual.friction / f.friction * PERCENT,
            Dial::Boost => f.boost * TENTHS,
            Dial::Soft => f.soften_ms,
        }
        .round()
    }
    pub fn place(self, f: &Feel) -> f32 {
        let (low, high) = self.range();
        ((self.value(f) - low) / (high - low)).clamp(0.0, 1.0) as f32
    }
    pub fn turn(self, f: &mut Feel, place: f32) {
        let (low, high) = self.range();
        let v = (low + (high - low) * place.clamp(0.0, 1.0) as f64).round();
        let usual = Feel::default();
        match self {
            Dial::Speed => {
                let step = usual.step * v / PERCENT;
                f.step_sideways *= step / f.step;
                f.step = step;
            }
            Dial::Glide => f.friction = usual.friction * PERCENT / v,
            Dial::Boost => f.boost = v / TENTHS,
            Dial::Soft => f.soften_ms = v,
        }
    }
    pub fn text(self, f: &Feel) -> Option<String> {
        let v = self.value(f);
        match self {
            Dial::Speed | Dial::Glide => Some(format!("{v}%")),
            Dial::Boost => (v > self.range().0).then(|| format!("{:.1}x", v / TENTHS)),
            Dial::Soft => (v > 0.0).then(|| format!("{v} ms")),
        }
    }
}

fn plain(path: &str) -> String {
    path.trim().replace('/', "\\").to_lowercase()
}
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
pub fn is(name: &str, path: &str) -> bool {
    let (name, path) = (plain(name), plain(path));
    name == path || name == file_name(&path)
}

impl Scroll {
    pub fn listed(&self) -> &Vec<String> {
        match self.reach {
            Reach::Listed => &self.apps,
            Reach::Others => &self.except,
        }
    }
    pub fn listed_mut(&mut self) -> &mut Vec<String> {
        match self.reach {
            Reach::Listed => &mut self.apps,
            Reach::Others => &mut self.except,
        }
    }
    pub fn list(&mut self, app: &str) {
        let app = app.trim().trim_matches('"');
        if !app.is_empty() && !self.listed().iter().any(|a| plain(a) == plain(app)) {
            self.listed_mut().push(app.to_string());
        }
    }
    pub fn covers(&self, path: &str) -> bool {
        self.listed().iter().any(|a| is(a, path)) == (self.reach == Reach::Listed)
    }
    pub fn feel_in(&self, path: &str) -> Option<&Feel> {
        self.covers(path).then(|| self.feel_of(Some(path)))
    }
    pub fn own_name(&self, app: &str) -> Option<&String> {
        let exact = self.own.keys().find(|k| plain(k) == plain(app));
        exact.or_else(|| self.own.keys().find(|k| is(k, app)))
    }
    pub fn feel_of(&self, app: Option<&str>) -> &Feel {
        app.and_then(|a| self.own_name(a)).and_then(|k| self.own.get(k)).unwrap_or(&self.feel)
    }
    pub fn change(&mut self, app: Option<&str>, f: impl FnOnce(&mut Feel)) {
        let Some(app) = app else { return f(&mut self.feel) };
        let was = self.feel_of(Some(app)).clone();
        let mut now = was.clone();
        f(&mut now);
        if now != was {
            let key = self.own_name(app).cloned().unwrap_or_else(|| app.to_string());
            self.own.insert(key, now);
        }
    }
    pub fn share(&mut self, app: &str) {
        if let Some(k) = self.own_name(app).cloned() {
            self.own.remove(&k);
        }
    }
    pub fn repair(&mut self) {
        let usual = Scroll::default();
        fn keep(v: &mut f64, usual: f64, low: f64, high: f64) {
            *v = if v.is_finite() { v.clamp(low, high) } else { usual };
        }
        for f in self.own.values_mut().chain([&mut self.feel]) {
            keep(&mut f.step, usual.feel.step, 0.1, 20.0);
            keep(&mut f.step_sideways, usual.feel.step_sideways, 0.1, 20.0);
            keep(&mut f.friction, usual.feel.friction, 0.5, 50.0);
            keep(&mut f.boost, usual.feel.boost, 1.0, 20.0);
            keep(&mut f.soften_ms, usual.feel.soften_ms, 0.0, 150.0);
        }
        keep(&mut self.boost_window_ms, usual.boost_window_ms, 0.0, 2000.0);
        keep(&mut self.boost_curve, usual.boost_curve, 0.1, 10.0);
        keep(&mut self.max_speed, usual.max_speed, 100.0, 200_000.0);
        keep(&mut self.stop_speed, usual.stop_speed, 0.1, 1000.0);
        keep(&mut self.at_once, usual.at_once, 0.0, 1.0);
        self.own.retain(|k, _| !k.trim().is_empty());
        for l in [&mut self.apps, &mut self.except] {
            l.retain(|a| !a.trim().is_empty());
        }
    }
}

fn fastest(c: &Scroll, f: &Feel) -> f64 {
    let usual = Feel::default();
    [(f.step, usual.step), (f.friction, usual.friction), (f.boost, usual.boost)].iter().fold(c.max_speed, |v, (now, usual)| v * (now / usual).max(1.0))
}

#[derive(Clone, Debug, Default)]
struct Axis {
    speed: f64,
    bank: f64,
    rest: f64,
    last: Option<(Instant, i32)>,
}
impl Axis {
    fn moving(&self) -> bool {
        self.speed != 0.0 || self.bank != 0.0
    }
    fn push(&mut self, delta: i32, step: f64, scale: f64, now: Instant, c: &Scroll, f: &Feel) {
        let way = delta.signum();
        if self.speed * (way as f64) < 0.0 || self.bank * (way as f64) < 0.0 {
            *self = Axis::default();
        }
        let boost = match self.last {
            Some((at, before)) if before == way && delta.abs() >= FULL_NOTCH && c.boost_window_ms > 0.0 => {
                let ms = now.saturating_duration_since(at).as_secs_f64() * 1000.0;
                1.0 + (f.boost - 1.0) * (1.0 - ms / c.boost_window_ms).max(0.0).powf(c.boost_curve)
            }
            _ => 1.0,
        };
        self.last = Some((now, way));
        let more = delta as f64 * step * scale * boost * f.friction;
        let most = fastest(c, f) * scale;
        let at_once = if f.soften_ms > 0.0 { c.at_once } else { 1.0 };
        self.speed = (self.speed + more * at_once).clamp(-most, most);
        self.bank = (self.speed + self.bank + more * (1.0 - at_once)).clamp(-most, most) - self.speed;
    }
    fn step(&mut self, dt: f64, scale: f64, c: &Scroll, f: &Feel) -> i32 {
        if dt <= 0.0 || !self.moving() {
            return 0;
        }
        let most = fastest(c, f) * scale;
        let slow = f.friction;
        if f.soften_ms <= 0.0 {
            self.speed = (self.speed + self.bank).clamp(-most, most);
            self.bank = 0.0;
        }
        let (speed, bank) = (self.speed, self.bank);
        let left = (-slow * dt).exp();
        let mut way = speed * (1.0 - left) / slow;
        self.speed = speed * left;
        if bank != 0.0 {
            let rise = 1000.0 / f.soften_ms;
            if (rise - slow).abs() < 1e-4 {
                self.speed += bank * slow * dt * left;
                self.bank = bank * left;
                way += bank * (1.0 - left - slow * dt * left) / slow;
            } else {
                let due = (-rise * dt).exp();
                let share = rise / (rise - slow);
                self.speed += bank * share * (left - due);
                self.bank = bank * due;
                way += bank * share * ((1.0 - left) / slow - (1.0 - due) / rise);
            }
        }
        self.speed = self.speed.clamp(-most, most);
        self.rest += way;
        let mut out = self.rest.round();
        if out * way < 0.0 {
            out = 0.0;
        }
        self.rest -= out;
        let still = c.stop_speed * scale;
        if self.speed.abs() < still && self.bank.abs() < still {
            (self.speed, self.bank, self.rest) = (0.0, 0.0, 0.0);
        }
        out as i32
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Turn {
    pub delta: i32,
    pub sideways: bool,
    pub shift: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Wheel {
    up: Axis,
    side: Axis,
}
impl Wheel {
    pub fn turn(&mut self, t: Turn, lines: u32, now: Instant, c: &Scroll, f: &Feel) {
        if t.delta == 0 {
            return;
        }
        let scale = LINES / lines as f64;
        let turned = |back: bool| if back { t.delta.saturating_neg() } else { t.delta };
        if t.sideways {
            self.side.push(turned(f.reverse_sideways), f.step_sideways, scale, now, c, f);
        } else if t.shift && f.shift_sideways {
            self.side.push(turned(true), f.step_sideways, scale, now, c, f);
        } else {
            self.up.push(turned(f.reverse), f.step, scale, now, c, f);
        }
    }
    pub fn step(&mut self, dt: f64, shift: bool, lines: u32, c: &Scroll, f: &Feel) -> (i32, i32) {
        if shift {
            self.up = Axis::default();
        }
        let scale = LINES / lines as f64;
        (self.up.step(dt, scale, c, f), self.side.step(dt, scale, c, f))
    }
    pub fn stop(&mut self) {
        *self = Wheel::default();
    }
    pub fn moving(&self) -> bool {
        self.up.moving() || self.side.moving()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const UP: Turn = Turn { delta: 120, sideways: false, shift: false };

    fn run(w: &mut Wheel, hz: f64, lines: u32, c: &Scroll) -> Vec<(i32, i32)> {
        let mut v = vec![];
        while w.moving() && v.len() < 5000 {
            v.push(w.step(1.0 / hz, false, lines, c, &c.feel));
        }
        v
    }
    fn way(hz: f64, lines: u32, c: &Scroll) -> i32 {
        let mut w = Wheel::default();
        w.turn(UP, lines, Instant::now(), c, &c.feel);
        run(&mut w, hz, lines, c).iter().map(|s| s.0).sum()
    }

    #[test]
    fn every_screen_scrolls_as_far() {
        let mut c = Scroll { stop_speed: 0.5, ..Scroll::default() };
        for soft in [0.0, 20.0, 1000.0 / c.feel.friction] {
            c.feel.soften_ms = soft;
            for hz in [60.0, 120.0, 165.0, 240.0] {
                assert!((way(hz, 3, &c) - 150).abs() <= 2, "{hz} {soft}");
            }
        }
        assert!((way(165.0, 1, &c) - 450).abs() <= 3 && (way(165.0, 6, &c) - 75).abs() <= 2, "however many lines a notch is");
    }
    #[test]
    fn a_turn_starts_gently() {
        let c = Scroll::default();
        let mut w = Wheel::default();
        w.turn(UP, 3, Instant::now(), &c, &c.feel);
        let s: Vec<i32> = run(&mut w, 180.0, 3, &c).iter().map(|s| s.0).collect();
        assert!(s[0] < s[2] && s.windows(2).all(|p| (p[0] - p[1]).abs() <= 1), "{s:?}");
    }
    #[test]
    fn turning_back_stops_first() {
        let c = Scroll::default();
        let (mut w, now) = (Wheel::default(), Instant::now());
        w.turn(UP, 3, now, &c, &c.feel);
        w.step(0.02, false, 3, &c, &c.feel);
        w.turn(Turn { delta: -120, ..UP }, 3, now, &c, &c.feel);
        assert!(run(&mut w, 165.0, 3, &c).iter().all(|s| s.0 <= 0));
    }
    #[test]
    fn quick_turns_go_further() {
        let c = Scroll::default();
        let far = |ms: u64, delta: i32| {
            let (mut w, now) = (Wheel::default(), Instant::now());
            for n in 0..3 {
                w.turn(Turn { delta, ..UP }, 3, now + Duration::from_millis(n * ms), &c, &c.feel);
            }
            run(&mut w, 165.0, 3, &c).iter().map(|s| s.0).sum::<i32>()
        };
        assert!(far(20, 120) > far(300, 120) + 50);
        assert_eq!(far(20, 30), far(300, 30), "small steps of a fine wheel are not a flick");
    }
    #[test]
    fn every_dial_can_be_felt() {
        let far = |f: &Feel, notches: u64| {
            let c = Scroll { feel: f.clone(), ..Scroll::default() };
            let (mut w, now) = (Wheel::default(), Instant::now());
            for n in 0..notches {
                w.turn(UP, 3, now + Duration::from_millis(n * 50), &c, f);
            }
            let s = run(&mut w, 165.0, 3, &c);
            (s.iter().map(|s| s.0).sum::<i32>() as f64, s.len() as f64)
        };
        let usual = Feel::default();
        let with = |g: fn(&mut Feel)| {
            let mut f = usual.clone();
            g(&mut f);
            f
        };
        for glide in [25.0, 100.0, 300.0] {
            let slow = Feel { friction: usual.friction * PERCENT / glide, ..usual.clone() };
            let fast = Feel { step: usual.step * 3.0, ..slow.clone() };
            for notches in [1, 6] {
                let times = far(&fast, notches).0 / far(&slow, notches).0;
                assert!((2.5..3.6).contains(&times), "three times the speed goes {times} times as far, glide {glide}, notches {notches}");
            }
        }
        assert!(far(&with(|f| f.boost = 5.0), 6).0 > 1.5 * far(&usual, 6).0);
        assert!(far(&with(|f| f.friction *= 4.0), 1).1 < 0.5 * far(&usual, 1).1);
    }
    #[test]
    fn directions() {
        let mut c = Scroll::default();
        let first = |t: Turn, c: &Scroll| {
            let mut w = Wheel::default();
            w.turn(t, 3, Instant::now(), c, &c.feel);
            let s = w.step(0.02, false, 3, c, &c.feel);
            (s.0.signum(), s.1.signum())
        };
        let (side, shift) = (Turn { sideways: true, ..UP }, Turn { shift: true, ..UP });
        assert_eq!([first(UP, &c), first(side, &c), first(shift, &c)], [(1, 0), (0, 1), (0, -1)]);
        (c.feel.reverse, c.feel.reverse_sideways, c.feel.shift_sideways) = (true, true, false);
        assert_eq!([first(UP, &c), first(side, &c), first(shift, &c)], [(-1, 0), (0, -1), (-1, 0)]);
        let mut w = Wheel::default();
        w.turn(UP, 3, Instant::now(), &c, &c.feel);
        assert_eq!((w.step(0.02, true, 3, &c, &c.feel), w.moving()), ((0, 0), false), "Shift ends what goes up and down");
    }
    #[test]
    fn where_it_works() {
        let mut c = Scroll { apps: vec!["Chrome.exe".into(), "C:/Tools/a.exe".into()], except: vec!["blender.exe".into()], ..Scroll::default() };
        assert!(c.covers(r"D:\x\chrome.exe") && c.covers(r"c:\tools\A.exe"));
        assert!(!c.covers(r"D:\a.exe") && !c.covers(r"D:\notchrome.exe"));
        c.reach = Reach::Others;
        assert!(!c.covers(r"D:\Blender.exe") && c.covers(r"D:\a.exe"));
        c.list(" \"BLENDER.exe\" ");
        c.list("game.exe");
        c.list("  ");
        assert_eq!(c.except, ["blender.exe", "game.exe"]);
        assert_eq!(c.apps.len(), 2);
    }
    #[test]
    fn an_app_can_feel_different() {
        let mut c = Scroll { reach: Reach::Others, ..Scroll::default() };
        c.change(Some("code.exe"), |_| {});
        assert!(c.own.is_empty(), "nothing was changed");
        c.change(Some("code.exe"), |f| f.reverse = true);
        c.change(Some(r"C:\b\code.exe"), |f| f.boost = 3.0);
        c.change(None, |f| f.boost = 4.0);
        let f = c.feel_in(r"C:\b\Code.exe").unwrap();
        assert_eq!((c.own.len(), f.reverse, f.boost), (1, true, 3.0));
        assert_eq!(c.feel_in(r"C:\b\other.exe").unwrap().boost, 4.0);
        c.share(r"C:\b\code.exe");
        assert!(c.own.is_empty());
    }
    #[test]
    fn dials_stay_where_they_are_put() {
        for d in Dial::ALL {
            let (low, high) = d.range();
            for v in low as i32..=high as i32 {
                let at = (v as f64 - low) / (high - low);
                let mut f = Feel::default();
                d.turn(&mut f, at as f32);
                assert_eq!(d.value(&f), v as f64, "{d:?}");
                let mut c = Scroll { feel: f.clone(), ..Scroll::default() };
                c.repair();
                assert_eq!(c.feel, f, "{d:?} {v}");
            }
        }
        let texts = Dial::ALL.map(|d| d.text(&Feel::default()).unwrap());
        assert_eq!(texts, ["100%", "100%", "2.0x", "20 ms"]);
    }
    #[test]
    fn nonsense_is_repaired() {
        let mut c = Scroll { max_speed: f64::NAN, apps: vec![" ".into()], ..Scroll::default() };
        (c.feel.friction, c.feel.step) = (0.0, f64::INFINITY);
        c.repair();
        assert_eq!((c.max_speed, c.feel.friction, c.feel.step, c.apps.len()), (4000.0, 0.5, 1.25, 0));
    }
}
