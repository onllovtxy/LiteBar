use super::Kind;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub enum Test {
    Is(&'static [u8]),
    Not(&'static [u8]),
    Bits { mask: u8, value: u8 },
    Most(u8),
}
impl Test {
    pub fn holds(self, b: u8) -> bool {
        match self {
            Test::Is(any) => any.contains(&b),
            Test::Not(any) => !any.contains(&b),
            Test::Bits { mask, value } => b & mask == value,
            Test::Most(top) => b <= top,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Scale {
    Percent,
    Masked(u8),
    Steps(u8),
    Tenths,
    Fives,
    Volts(&'static [(u16, u8)]),
}
impl Scale {
    fn percent(self, b: &[u8], at: usize) -> Option<Option<u8>> {
        let first = *b.get(at)?;
        let valid = |p: u16| (p <= 100).then_some(p as u8);
        Some(match self {
            Scale::Percent => valid(first.into()),
            Scale::Masked(mask) => valid((first & mask).into()),
            Scale::Steps(full) => valid(u16::from(first) * 100 / u16::from(full)),
            Scale::Tenths => valid(u16::from_le_bytes([first, *b.get(at + 1)?]) / 10),
            Scale::Fives => valid((u16::from(first & 0x7f) * 5).saturating_sub(5)),
            Scale::Volts(curve) => on_curve(curve, u16::from_be_bytes([first, *b.get(at + 1)?])),
        })
    }
}
fn on_curve(curve: &[(u16, u8)], mv: u16) -> Option<u8> {
    let (top, full) = *curve.first()?;
    if mv >= top {
        return Some(full);
    }
    curve.windows(2).find(|w| mv >= w[1].0).map(|w| {
        let ((high, more), (low, less)) = (w[0], w[1]);
        less + (u32::from(mv - low) * u32::from(more - less) / u32::from(high - low)) as u8
    })
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    Level(usize, Scale),
    Charging(usize, Test),
    Off(usize, Test),
    Unknown(usize, Test),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Output,
    Feature,
    Exchange(Duration),
}

pub type Pattern = &'static [(usize, Test)];

#[derive(Clone, Copy, Debug)]
pub struct Question {
    pub ask: &'static [u8],
    pub by: By,
    pub reply: Pattern,
    pub refused: Pattern,
    pub check: fn(&[u8]) -> bool,
    pub fields: &'static [Field],
    pub if_unknown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Reading {
    pub percent: Option<u8>,
    pub charging: bool,
    pub off: bool,
    pub unknown: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub percent: Option<u8>,
    pub charging: bool,
}

fn fits(pattern: Pattern, b: &[u8]) -> bool {
    !pattern.is_empty() && pattern.iter().all(|(at, test)| b.get(*at).is_some_and(|b| test.holds(*b)))
}

impl Question {
    pub fn packet(&self, len: usize) -> Option<Vec<u8>> {
        (self.ask.len() <= len).then(|| {
            let mut out = self.ask.to_vec();
            out.resize(len, 0);
            out
        })
    }
    pub fn read(&self, raw: &[u8]) -> Option<Reading> {
        let b = raw.strip_prefix(&[0]).unwrap_or(raw);
        if fits(self.refused, b) {
            return Some(Reading { off: true, ..Reading::default() });
        }
        if !fits(self.reply, b) || !(self.check)(b) {
            return None;
        }
        let mut out = Reading::default();
        for f in self.fields {
            match *f {
                Field::Level(at, scale) => out.percent = scale.percent(b, at)?,
                Field::Charging(at, test) => out.charging |= test.holds(*b.get(at)?),
                Field::Off(at, test) => out.off |= test.holds(*b.get(at)?),
                Field::Unknown(at, test) => out.unknown |= test.holds(*b.get(at)?),
            }
        }
        if out.unknown {
            out.percent = None;
        }
        Some(out)
    }
}

pub fn ask(all: &[Question], mut send: impl FnMut(&Question) -> Option<Reading>) -> Option<Level> {
    let mut out = Reading::default();
    for q in all {
        if q.if_unknown && out.percent.is_some() {
            continue;
        }
        match send(q) {
            Some(r) if r.off => return None,
            Some(r) => {
                out.percent = r.percent.or(out.percent);
                out.charging |= r.charging;
                out.unknown |= r.unknown;
            }
            None if out.percent.is_none() && !out.unknown => return None,
            None => {}
        }
    }
    (out.percent.is_some() || out.unknown).then_some(Level { percent: out.percent, charging: out.charging })
}

#[derive(Clone, Copy, Debug)]
pub enum Way {
    Ask(&'static [Question]),
    Listen(fn(&[u8]) -> Option<Reading>),
    Hidpp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Port {
    pub vendor: u16,
    pub product: u16,
    pub page: u16,
    pub usage: u16,
    pub interface: u8,
    pub output: usize,
    pub feature: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum Place {
    Usage { page: u16, usages: &'static [u16], interface: Option<u8> },
    Output { interface: u8 },
    Feature { len: usize, interface: Option<u8> },
}
impl Place {
    fn holds(self, p: &Port) -> bool {
        const VENDORS_OWN: u16 = 0xff00;
        match self {
            Place::Usage { page, usages, interface } => page == p.page && usages.contains(&p.usage) && interface.is_none_or(|i| i == p.interface),
            Place::Output { interface } => interface == p.interface && p.output > 0 && p.page >= VENDORS_OWN,
            Place::Feature { len, interface } => len == p.feature && interface.is_none_or(|i| i == p.interface),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Family {
    pub name: &'static str,
    pub kind: Kind,
    pub vendor: u16,
    pub products: &'static [u16],
    pub place: Place,
    pub cable: bool,
    pub only_bluetooth: bool,
    pub rest: Duration,
    pub way: Way,
}
impl Family {
    pub fn knows(&self, vendor: u16, product: u16) -> bool {
        self.vendor == vendor && self.products.contains(&product)
    }
    pub fn owns(&self, p: &Port) -> bool {
        let any = self.products.is_empty() && self.vendor == p.vendor;
        (any || self.knows(p.vendor, p.product)) && self.place.holds(p)
    }
}
