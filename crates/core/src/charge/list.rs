use super::family::Family;
use super::{Charge, Kind};
use std::time::Duration;

const MINUTE: Duration = Duration::from_secs(60);
pub const ON_SCREEN: Duration = Duration::from_secs(5 * 60);
pub const IN_BACKGROUND: Duration = Duration::from_secs(15 * 60);
pub const REMEMBERED: Duration = Duration::from_secs(24 * 60 * 60);

pub fn after_rise(age: Option<Duration>, every: Duration) -> Duration {
    match age {
        Some(age) if age < MINUTE => every.saturating_sub(age),
        _ => Duration::ZERO,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Family,
    Standard,
    Controller,
    Windows,
}
#[derive(Clone, Debug)]
pub struct Found {
    pub charge: Charge,
    pub vendor: u16,
    pub product: u16,
    pub source: Source,
    pub bluetooth: bool,
    pub asleep: bool,
    pub family: Option<&'static Family>,
}
impl Found {
    fn is_also(&self, o: &Found) -> bool {
        let elsewhere = self.source != o.source || self.bluetooth != o.bluetooth;
        let other = self.product != o.product;
        let ids = self.vendor != 0 && (self.vendor, self.product) == (o.vendor, o.product);
        let names = !self.charge.name.is_empty() && self.charge.name.eq_ignore_ascii_case(&o.charge.name);
        let cable = matches!((self.family, o.family), (Some(a), Some(b)) if a.name == b.name && a.cable != b.cable);
        elsewhere && ids || (elsewhere || other) && names || cable
    }
}

pub fn once(mut all: Vec<Found>) -> Vec<Charge> {
    let moved: Vec<Kind> = all.iter().filter(|f| f.bluetooth && f.charge.percent.is_some()).map(|f| f.charge.kind).collect();
    all.retain(|f| !(f.asleep && f.charge.only_bluetooth && f.charge.percent.is_none() && moved.contains(&f.charge.kind)));
    all.sort_by_key(|f| (f.charge.percent.is_none(), f.asleep, f.source, f.bluetooth, !f.family.is_some_and(|f| f.cable)));
    let mut kept: Vec<Found> = vec![];
    for f in all {
        if !kept.iter().any(|k| k.is_also(&f)) {
            kept.push(f);
        }
    }
    let mut out: Vec<Charge> = kept.into_iter().map(|f| f.charge).collect();
    out.sort_by(|a, b| (a.kind, &a.name, &a.id).cmp(&(b.kind, &b.name, &b.id)));
    out
}

const TAILS: [&str; 15] = ["dongle", "receiver", "transceiver", "adapter", "usb", "1k", "2k", "4k", "8k", "2.4g", "2.4ghz", "hid", "device", "interface", "-"];
const NAMELESS: [&str; 5] = ["", "wireless controller", "wireless", "gaming headset", "composite"];

pub fn name(product: &str, otherwise: &str) -> String {
    let mut words: Vec<&str> = product.split(|c: char| c.is_whitespace() || c == '\0').filter(|w| !w.is_empty()).collect();
    while words.last().is_some_and(|w| TAILS.contains(&w.trim_matches(['(', ')', ',']).to_lowercase().as_str())) {
        words.pop();
    }
    let tidy = words.join(" ");
    if NAMELESS.contains(&tidy.to_lowercase().as_str()) {
        otherwise.into()
    } else {
        tidy
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Address {
    pub vendor: u16,
    pub product: u16,
    pub interface: u8,
    pub instance: String,
    pub bluetooth: bool,
}
fn number(path: &str, key: &str) -> Option<u16> {
    let rest = &path[path.find(key)? + key.len()..];
    let digits = &rest[..rest.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(rest.len())];
    u16::from_str_radix(&digits[digits.len().saturating_sub(4)..], 16).ok()
}
pub fn address(path: &str) -> Address {
    const OVER_BLUETOOTH: [&str; 4] = ["{00001124", "{00001812", "bthenum", "bthle"];
    let p = path.to_ascii_lowercase();
    let of = |name: &str| number(&p, &format!("{name}_")).or_else(|| number(&p, &format!("{name}&"))).unwrap_or(0);
    Address {
        vendor: of("vid"),
        product: of("pid"),
        interface: number(&p, "&mi_").unwrap_or(0) as u8,
        instance: p.split('#').nth(2).unwrap_or_default().into(),
        bluetooth: OVER_BLUETOOTH.iter().any(|b| p.contains(b)),
    }
}

pub fn belongs(path: &str, bluetooth_id: &str) -> bool {
    const ADDRESS: usize = 12;
    let own = bluetooth_id.rsplit('-').next().unwrap_or_default().replace(':', "").to_ascii_lowercase();
    own.len() == ADDRESS && own.bytes().all(|b| b.is_ascii_hexdigit()) && path.to_ascii_lowercase().contains(&own)
}

pub fn kind_of_usage(page: u16, usage: u16) -> Kind {
    match (page, usage) {
        (0x01, 0x02) => Kind::Mouse,
        (0x01, 0x04 | 0x05) => Kind::Gamepad,
        (0x01, 0x06) => Kind::Keyboard,
        (0x0b, 0x05) => Kind::Headphones,
        _ => Kind::Other,
    }
}
pub fn kind_of_class(major: u16, minor: u16) -> Kind {
    const AUDIO: u16 = 4;
    const PERIPHERAL: u16 = 5;
    match (major, minor) {
        (AUDIO, 1 | 2 | 6) => Kind::Headphones,
        (PERIPHERAL, m) => match (m >> 4, m & 0x0f) {
            (_, 1 | 2) => Kind::Gamepad,
            (1 | 3, _) => Kind::Keyboard,
            (2, _) => Kind::Mouse,
            _ => Kind::Other,
        },
        _ => Kind::Other,
    }
}
pub fn kind_of_appearance(appearance: u16) -> Kind {
    match appearance {
        0x03c1 => Kind::Keyboard,
        0x03c2 => Kind::Mouse,
        0x03c3 | 0x03c4 => Kind::Gamepad,
        0x0941..=0x0943 => Kind::Headphones,
        _ => Kind::Other,
    }
}

pub fn scaled(value: u32, min: i32, max: i32) -> Option<u8> {
    let (value, min, max) = (i64::from(value), i64::from(min), i64::from(max));
    let percent = if max > min { (value - min) * 100 / (max - min) } else { value };
    (1..=100).contains(&percent).then_some(percent as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn found(name: &str, ids: (u16, u16), source: Source, bluetooth: bool, id: &str) -> Found {
        Found { charge: Charge { id: id.into(), name: name.into(), ..Charge::default() }, vendor: ids.0, product: ids.1, source, bluetooth, asleep: false, family: None }
    }
    fn ids(all: Vec<Found>) -> Vec<String> {
        once(all).into_iter().map(|c| c.id).collect()
    }
    #[test]
    fn one_device_is_shown_once() {
        let pad = (0x054c, 0x0ce6);
        assert_eq!(ids(vec![found("Pad", pad, Source::Family, true, "air"), found("DualSense", pad, Source::Family, false, "cable")]), ["cable"]);
        assert_eq!(ids(vec![found("WH", (0, 0), Source::Windows, true, "w"), found("wh", (1, 2), Source::Family, false, "f")]), ["f"]);
        assert_eq!(ids(vec![found("Pad", pad, Source::Family, true, "a"), found("Pad", pad, Source::Family, true, "b")]), ["a", "b"]);
        assert_eq!(ids(vec![found("", (0, 0), Source::Windows, true, "a"), found("", (0, 0), Source::Controller, false, "b")]).len(), 2);
    }
    #[test]
    fn a_mouse_on_its_cable_is_shown_once() {
        let family = |vendor, product| super::super::table::FAMILIES.iter().find(|f| f.knows(vendor, product));
        let air = Found { family: family(0x373b, 0x1085), asleep: true, ..found("a", (0x373b, 0x1085), Source::Family, false, "air") };
        let cable = Found { family: family(0x3554, 0xf58f), ..found("b", (0x3554, 0xf58f), Source::Family, false, "cable") };
        assert_eq!(ids(vec![air.clone(), cable]), ["cable"]);
        assert_eq!(ids(vec![air.clone(), Found { charge: Charge { id: "second".into(), ..air.charge.clone() }, ..air }]).len(), 2);
    }
    #[test]
    fn a_keyboard_that_moved_to_bluetooth_is_shown_once() {
        let mut receiver = Found { asleep: true, ..found("AJAZZ AK820 Pro", (0x0c45, 0xfdfd), Source::Family, false, "receiver") };
        (receiver.charge.kind, receiver.charge.only_bluetooth) = (Kind::Keyboard, true);
        let mut air = found("AK820 Pro 5.0", (0, 0), Source::Windows, true, "air");
        (air.charge.kind, air.charge.percent) = (Kind::Keyboard, Some(52));
        assert_eq!(ids(vec![receiver.clone(), air.clone()]), ["air"]);
        assert_eq!(ids(vec![receiver.clone()]), ["receiver"]);
        receiver.asleep = false;
        assert_eq!(ids(vec![receiver, air]).len(), 2);
    }
    #[test]
    fn names_lose_their_receiver() {
        assert_eq!(name("HyperX Cloud III Wireless Dongle", "x"), "HyperX Cloud III Wireless");
        assert_eq!(name("Mouse 2.4G  Receiver", "x"), "Mouse");
        assert_eq!(name("Aerox 3 (1K) Dongle\0", "x"), "Aerox 3");
        assert_eq!(name("USB Receiver", "Headset"), "Headset");
        assert_eq!(name("Wireless Controller", "DualShock 4"), "DualShock 4");
    }
    #[test]
    fn addresses() {
        let a = address(r"\\?\HID#VID_03F0&PID_05B7&MI_03&Col01#8&1a2b&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}");
        assert_eq!(a, Address { vendor: 0x03f0, product: 0x05b7, interface: 3, instance: "8&1a2b&0&0000".into(), bluetooth: false });
        let b = address(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002054c_pid&0ce6#9&2&0&0000#{4d1e55b2}");
        assert_eq!((b.vendor, b.product, b.interface, b.bluetooth), (0x054c, 0x0ce6, 0, true));
        let c = address(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d_pid&b034_rev&0007_ab#a&1#{4d}");
        assert_eq!((c.vendor, c.product, c.bluetooth), (0x046d, 0xb034, true));
        assert_eq!(address("nonsense vid_"), Address::default());
        assert_eq!(address(""), Address::default());
    }
    #[test]
    fn a_bluetooth_device_knows_its_parts() {
        let part = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&010c45_PID&fefe_REV&0138_a0b1c2d3e4f5&Col01#c&1&0&0000#{4d}";
        assert!(belongs(part, "BluetoothLE#BluetoothLE00:11:22:33:44:55-A0:b1:c2:d3:e4:f5"));
        assert!(!belongs(part, "BluetoothLE#BluetoothLE00:11:22:33:44:55-a0:b1:c2:d3:e4:f6"));
        assert!(!belongs(part, ""));
        assert!(!belongs(part, "BluetoothLE#x-hid"));
    }
    #[test]
    fn kinds() {
        assert_eq!(kind_of_class(4, 6), Kind::Headphones);
        assert_eq!(kind_of_class(5, 0x20), Kind::Mouse);
        assert_eq!(kind_of_class(5, 0x10), Kind::Keyboard);
        assert_eq!(kind_of_class(5, 0x02), Kind::Gamepad);
        assert_eq!(kind_of_class(2, 3), Kind::Other);
        assert_eq!(kind_of_appearance(0x03c2), Kind::Mouse);
        assert_eq!(kind_of_usage(1, 5), Kind::Gamepad);
    }
    #[test]
    fn standard_values() {
        assert_eq!(scaled(43, 0, 100), Some(43));
        assert_eq!(scaled(255, 0, 255), Some(100));
        assert_eq!(scaled(50, 0, -1), Some(50));
        assert_eq!(scaled(0, 0, 100), None);
        assert_eq!(scaled(u32::MAX, 0, 100), None);
    }
    #[test]
    fn a_fresh_round_is_not_repeated() {
        assert_eq!(after_rise(None, ON_SCREEN), Duration::ZERO);
        assert_eq!(after_rise(Some(MINUTE), ON_SCREEN), Duration::ZERO);
        assert_eq!(after_rise(Some(MINUTE / 2), ON_SCREEN), ON_SCREEN - MINUTE / 2);
    }
}
