use super::family::Level;
use super::Kind;

const OURS: u8 = 0x0b;
const DIRECT: u8 = 0xff;
const PAIRED: std::ops::RangeInclusive<u8> = 1..=6;
const RECEIVERS: [u16; 23] =
    [0xc548, 0xc52b, 0xc532, 0xc539, 0xc53a, 0xc53d, 0xc53f, 0xc541, 0xc545, 0xc547, 0xc54d, 0xc52f, 0xc518, 0xc51a, 0xc51b, 0xc521, 0xc525, 0xc526, 0xc52e, 0xc531, 0xc534, 0xc535, 0xc537];

const SHORT: (u8, usize) = (0x10, 7);
pub const LONG_REPORT: usize = 20;
const LONG: (u8, usize) = (0x11, LONG_REPORT);
const REGISTER: u8 = 0x81;
const ROOT: u8 = 0x00;
const ERRORS: [u8; 2] = [0x8f, 0xff];

const OLD_PROTOCOL: u8 = 0x01;
const NO_SUCH_DEVICE: u8 = 0x08;

const NAME: u16 = 0x0005;
const UNIFIED: u16 = 0x1004;
const STATUS: u16 = 0x1000;
const VOLTAGE: u16 = 0x1001;
const REGISTER_PERCENT: u8 = 0x0d;
const REGISTER_LEVEL: u8 = 0x07;

const LONGEST_NAME: usize = 64;

pub type Answer = Result<Vec<u8>, u8>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    slot: u8,
    feature: u8,
    function: u8,
    params: [u8; 3],
}
impl Call {
    fn feature(slot: u8, feature: u8, function: u8, params: [u8; 3]) -> Self {
        Self { slot, feature, function: function << 4 | OURS, params }
    }
    pub fn needs_short(&self) -> bool {
        self.feature == REGISTER
    }
    pub fn packet(&self, long: bool) -> Vec<u8> {
        let (id, len) = if long { LONG } else { SHORT };
        let mut b = vec![id, self.slot, self.feature, self.function];
        b.extend(self.params);
        b.resize(len, 0);
        b
    }
    pub fn read(&self, b: &[u8]) -> Option<Answer> {
        let (&[id, slot, feature, function], rest) = b.split_first_chunk::<4>()?;
        if ![SHORT.0, LONG.0].contains(&id) || slot != self.slot {
            return None;
        }
        if (feature, function) == (self.feature, self.function) {
            return Some(Ok(rest.to_vec()));
        }
        let about_this = ERRORS.contains(&feature) && function == self.feature && rest.first() == Some(&self.function);
        about_this.then(|| rest.get(1).map(|e| Err(*e)))?
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Here { name: String, kind: Kind, level: Level },
    Asleep,
    Gone,
}

struct Talk<F>(F, u8);
impl<F: FnMut(&Call) -> Option<Answer>> Talk<F> {
    fn call<const N: usize>(&mut self, feature: u8, function: u8, params: [u8; 3]) -> Option<[u8; N]> {
        self.0(&Call::feature(self.1, feature, function, params))?.ok()?.first_chunk().copied()
    }
    fn register<const N: usize>(&mut self, register: u8) -> Option<[u8; N]> {
        self.0(&Call { slot: self.1, feature: REGISTER, function: register, params: [0; 3] })?.ok()?.first_chunk().copied()
    }
    fn index(&mut self, feature: u16) -> Option<u8> {
        let [high, low] = feature.to_be_bytes();
        let [index] = self.call(ROOT, 0, [high, low, 0])?;
        (index != 0).then_some(index)
    }

    fn name(&mut self) -> (String, Kind) {
        let Some(index) = self.index(NAME) else { return Default::default() };
        let len = self.call::<1>(index, 0, [0; 3]).map_or(0, |[n]| usize::from(n)).min(LONGEST_NAME);
        let mut name = vec![];
        while name.len() < len {
            let Some(Ok(part)) = self.0(&Call::feature(self.1, index, 1, [name.len() as u8, 0, 0])) else { break };
            let before = name.len();
            name.extend(part.into_iter().take_while(|c| *c != 0).take(len - before));
            if name.len() == before {
                break;
            }
        }
        let kind = self.call::<1>(index, 2, [0; 3]).map_or(Kind::Other, |[k]| kind(k));
        (String::from_utf8_lossy(&name).into_owned(), kind)
    }
    fn level(&mut self) -> Option<Level> {
        if let Some(i) = self.index(UNIFIED) {
            return self.call(i, 1, [0; 3]).and_then(unified);
        }
        if let Some(i) = self.index(STATUS) {
            return self.call(i, 0, [0; 3]).map(status);
        }
        let i = self.index(VOLTAGE)?;
        self.call(i, 0, [0; 3]).and_then(voltage)
    }
    fn old_level(&mut self) -> Option<Level> {
        self.register(REGISTER_PERCENT).and_then(register_percent).or_else(|| self.register(REGISTER_LEVEL).and_then(register_level))
    }

    fn look(&mut self) -> Slot {
        const ECHO: u8 = 0x5a;
        let ping = Call::feature(self.1, ROOT, 1, [0, 0, ECHO]);
        let told = match self.0(&ping) {
            Some(Ok(_)) => self.level().map(|level| (self.name(), level)),
            Some(Err(OLD_PROTOCOL)) => self.old_level().map(|level| (Default::default(), level)),
            Some(Err(NO_SUCH_DEVICE)) => return Slot::Gone,
            _ => return Slot::Asleep,
        };
        told.map_or(Slot::Asleep, |((name, kind), level)| Slot::Here { name, kind, level })
    }
}

pub fn look(product: u16, mut send: impl FnMut(&Call) -> Option<Answer>) -> Vec<(u8, Slot)> {
    let slots = if RECEIVERS.contains(&product) { PAIRED } else { DIRECT..=DIRECT };
    slots.map(|slot| (slot, Talk(&mut send, slot).look())).collect()
}

fn kind(told: u8) -> Kind {
    match told {
        0 | 2 => Kind::Keyboard,
        3..=5 => Kind::Mouse,
        8 => Kind::Headphones,
        _ => Kind::Other,
    }
}
fn full(percent: u8) -> Option<u8> {
    (1..=100).contains(&percent).then_some(percent)
}
fn unified([percent, level, state]: [u8; 3]) -> Option<Level> {
    const STEPS: [(u8, u8); 4] = [(8, 90), (4, 50), (2, 20), (1, 5)];
    let percent = full(percent).or_else(|| STEPS.iter().find(|(bit, _)| level & bit != 0).map(|s| s.1));
    (state <= 3).then_some(Level { percent, charging: matches!(state, 1 | 2) })
}
fn status([percent, _, state]: [u8; 3]) -> Level {
    Level { percent: full(percent).or((state == 3).then_some(100)), charging: matches!(state, 1 | 2 | 4) }
}
fn voltage([high, low, state]: [u8; 3]) -> Option<Level> {
    let mv = u16::from_be_bytes([high, low]);
    let below = CURVE.iter().position(|v| *v <= mv).unwrap_or(CURVE.len() - 1);
    (mv > 0).then_some(Level { percent: Some(100 - below as u8), charging: state & 0x87 == 0x80 })
}
fn register_percent([percent, _, state]: [u8; 3]) -> Option<Level> {
    full(percent).map(|p| Level { percent: Some(p), charging: state >> 6 == 1 })
}
fn register_level([level, state]: [u8; 2]) -> Option<Level> {
    let percent = match level {
        7 => 90,
        5 | 6 => 50,
        3 | 4 => 20,
        1 | 2 => 5,
        _ => return None,
    };
    Some(Level { percent: Some(percent), charging: matches!(state, 0x21 | 0x24 | 0x25) })
}

const CURVE: [u16; 100] = [
    4186, 4156, 4143, 4133, 4122, 4113, 4103, 4094, 4086, 4075, 4067, 4059, 4051, 4043, 4035, 4027, 4019, 4011, 4003, 3997, 3989, 3983, 3976, 3969, 3961, 3955, 3949, 3942, 3935, 3929, 3922, 3916,
    3909, 3902, 3896, 3890, 3883, 3877, 3870, 3865, 3859, 3853, 3848, 3842, 3837, 3833, 3828, 3824, 3819, 3815, 3811, 3808, 3804, 3800, 3797, 3793, 3790, 3787, 3784, 3781, 3778, 3775, 3772, 3770,
    3767, 3764, 3762, 3759, 3757, 3754, 3751, 3748, 3744, 3741, 3737, 3734, 3730, 3726, 3724, 3720, 3717, 3714, 3710, 3706, 3702, 3697, 3693, 3688, 3683, 3677, 3671, 3666, 3662, 3658, 3654, 3646,
    3633, 3612, 3579, 3537,
];

#[cfg(test)]
mod tests {
    use super::*;
    fn mouse(call: &Call) -> Option<Answer> {
        let mut out = vec![LONG.0, call.slot, call.feature, call.function];
        let params: &[u8] = match (call.slot, call.feature, call.function >> 4, call.params) {
            (1, 0, 1, _) => &[4, 2, 0x5a],
            (1, 0, 0, [0, 5, _]) => &[3],
            (1, 0, 0, [0x10, 4, _]) => &[6],
            (1, 0, 0, _) => &[0],
            (1, 3, 0, _) => &[18],
            (1, 3, 1, [0, ..]) => b"MX Master 3S for",
            (1, 3, 1, [16, ..]) => b" M",
            (1, 3, 2, _) => &[3],
            (1, 6, 1, _) => &[55, 4, 1],
            (2, 0x81, _, _) if call.function == 0x07 => &[5, 0x21],
            (2, ..) => return call.read(&[0x10, 2, 0x8f, call.feature, call.function, OLD_PROTOCOL, 0]),
            (3, ..) => return None,
            _ => return call.read(&[0x10, call.slot, 0x8f, call.feature, call.function, NO_SUCH_DEVICE, 0]),
        };
        out.extend(params);
        out.resize(LONG.1, 0);
        call.read(&out)
    }
    #[test]
    fn a_receiver_tells_of_its_devices() {
        let all = look(0xc548, mouse);
        assert_eq!(all.len(), 6);
        assert_eq!(all[0].1, Slot::Here { name: "MX Master 3S for M".into(), kind: Kind::Mouse, level: Level { percent: Some(55), charging: true } });
        assert_eq!(all[1].1, Slot::Here { name: String::new(), kind: Kind::Other, level: Level { percent: Some(50), charging: true } });
        assert_eq!((&all[2].1, &all[3].1), (&Slot::Asleep, &Slot::Gone));
        assert_eq!(look(0xb034, |_| None), [(DIRECT, Slot::Asleep)]);
    }
    #[test]
    fn levels() {
        assert_eq!(unified([0, 2, 0]), Some(Level { percent: Some(20), charging: false }));
        assert_eq!(unified([0, 0, 0]), Some(Level { percent: None, charging: false }));
        assert_eq!(status([0, 0, 1]), Level { percent: None, charging: true });
        assert_eq!(status([0, 0, 3]), Level { percent: Some(100), charging: false });
        assert_eq!(voltage([0x10, 0x68, 0]).unwrap().percent, Some(100));
        assert_eq!(voltage([0x0e, 0x67, 0x80]), Some(Level { percent: Some(12), charging: true }));
        assert_eq!(voltage([0x0b, 0, 0]).unwrap().percent, Some(1));
        assert_eq!(voltage([0, 0, 0]), None);
        assert_eq!(register_percent([70, 0, 0x40]), Some(Level { percent: Some(70), charging: true }));
    }
    #[test]
    fn only_our_answers_count() {
        let call = Call::feature(1, 6, 1, [0; 3]);
        assert_eq!(call.packet(false), [0x10, 1, 6, 0x1b, 0, 0, 0]);
        assert_eq!(call.packet(true).len(), LONG.1);
        assert_eq!(call.read(&[0x11, 1, 6, 0x10, 50, 0, 0]), None);
        assert_eq!(call.read(&[0x11, 2, 6, 0x1b, 50]), None);
        assert_eq!(call.read(&[0x11, 1, 0xff, 6, 0x1b, 5]), Some(Err(5)));
        for len in 0..6 {
            let _ = call.read(&[0x11, 1, 0xff, 6, 0x1b, 5][..len]);
        }
    }
}
