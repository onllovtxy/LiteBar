pub mod family;
pub mod hidpp;
pub mod list;
pub mod pads;
pub mod table;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Kind {
    Headphones,
    Gamepad,
    Mouse,
    Keyboard,
    #[default]
    Other,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Charge {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub percent: Option<u8>,
    pub charging: bool,
    pub only_bluetooth: bool,
}
impl Charge {
    pub fn level(&self) -> Option<(&Self, u8)> {
        self.percent.map(|p| (self, p))
    }
}
pub const LOW: [u8; 2] = [20, 10];
#[derive(Default)]
pub struct Warner(std::collections::HashMap<String, u8>);

impl Warner {
    pub fn news<'a>(&mut self, all: &'a [Charge]) -> Vec<(&'a Charge, u8)> {
        let mut out = vec![];
        for (c, percent) in all.iter().filter_map(Charge::level) {
            let said = self.0.get(&c.id).copied().unwrap_or(u8::MAX);
            if c.charging || percent > LOW[0] + 5 {
                self.0.remove(&c.id);
            } else if let Some(at) = LOW.iter().rev().find(|at| percent <= **at).filter(|at| **at < said) {
                self.0.insert(c.id.clone(), *at);
                out.push((c, percent));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(percent: u8, charging: bool) -> [Charge; 1] {
        [Charge { id: "a".into(), percent: Some(percent), charging, ..Charge::default() }]
    }
    #[test]
    fn low_is_told_once_for_each_line() {
        let mut w = Warner::default();
        let told: Vec<_> = [60, 21, 20, 19, 21, 20, 10, 9, 3].map(|p| w.news(&at(p, false)).len()).into();
        assert_eq!(told, [0, 0, 1, 0, 0, 0, 1, 0, 0]);
        assert_eq!(w.news(&at(9, true)).len(), 0);
        assert_eq!(w.news(&at(9, false)).len(), 1);
        assert_eq!(w.news(&at(4, false)).len(), 0);
        assert_eq!(w.news(&[Charge::default()]).len(), 0);
    }
}
