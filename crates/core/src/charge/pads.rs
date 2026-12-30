use super::family::Reading;

const BLUETOOTH_REPORT: usize = 78;
const USB_REPORT: usize = 64;
const STEP: u8 = 10;
const HALF_STEP: u8 = 5;

fn level(percent: u8, charging: bool) -> Option<Reading> {
    Some(Reading { percent: Some(percent.min(100)), charging, ..Reading::default() })
}
fn tenths(n: u8) -> u8 {
    (n * STEP + HALF_STEP).min(100)
}

pub fn dualsense(b: &[u8]) -> Option<Reading> {
    let at = match (*b.first()?, b.len()) {
        (0x01, USB_REPORT) => 53,
        (0x31, BLUETOOTH_REPORT..) => 54,
        _ => return None,
    };
    let state = *b.get(at)?;
    match state >> 4 {
        0 => level(tenths(state & 0x0f), false),
        1 => level(tenths(state & 0x0f), true),
        2 => level(100, false),
        _ => None,
    }
}

fn dualshock_state(state: u8) -> Option<Reading> {
    let (cable, n) = (state & 0x10 != 0, state & 0x0f);
    match (cable, n) {
        (cable, 0..=10) => level(tenths(n), cable),
        (true, 11) => level(100, false),
        _ => None,
    }
}
pub fn dualshock(b: &[u8]) -> Option<Reading> {
    match (*b.first()?, b.len()) {
        (0x01, USB_REPORT) => dualshock_state(*b.get(30)?),
        (0x11, BLUETOOTH_REPORT..) => dualshock_state(*b.get(32)?),
        _ => None,
    }
}
pub fn dualshock_dongle(b: &[u8]) -> Option<Reading> {
    let missing = b.get(31)? & 0x04 != 0;
    if missing {
        return Some(Reading { off: true, ..Reading::default() });
    }
    dualshock(b)
}

pub fn eight_bit_do(b: &[u8]) -> Option<Reading> {
    const WITH_BATTERY: usize = 34;
    if !matches!(b.first()?, 0x01 | 0x04) || b.len() < WITH_BATTERY {
        return None;
    }
    let state = *b.get(14)?;
    match state & 0x7f {
        n @ 1..=100 => level(n, state & 0x80 != 0),
        _ => None,
    }
}

pub fn switch(b: &[u8]) -> Option<Reading> {
    const LEVELS: [u8; 5] = [5, 10, 25, 70, 100];
    const WITH_BATTERY: usize = 12;
    if !matches!(b.first()?, 0x21 | 0x30 | 0x31) || b.len() < WITH_BATTERY {
        return None;
    }
    let state = *b.get(2)?;
    level(*LEVELS.get(usize::from(state >> 5))?, state & 0x10 != 0)
}

const MICROSOFT: u16 = 0x045e;
const XBOX_360: [u16; 4] = [0x028e, 0x028f, 0x0291, 0x0719];

pub fn reported(vendor: u16, product: u16, left: i32, full: i32, charging: bool) -> Option<Reading> {
    if full <= 0 || left < 0 {
        return None;
    }
    let trusted = vendor == MICROSOFT && !XBOX_360.contains(&product);
    if left >= full && !trusted {
        return None;
    }
    level((i64::from(left) * 100 / i64::from(full)).min(100) as u8, charging)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(len: usize, set: &[(usize, u8)]) -> Vec<u8> {
        let mut b = vec![0; len];
        for (at, v) in set {
            b[*at] = *v;
        }
        b
    }
    fn is(r: Option<Reading>, percent: u8, charging: bool) -> bool {
        r == Some(Reading { percent: Some(percent), charging, ..Reading::default() })
    }
    #[test]
    fn a_real_dualsense_on_bluetooth() {
        let hex = "31 01 82 80 80 7e 00 00 01 08 00 00 00 11 81 c1 a5 04 00 06 00 f5 ff 07 00 7c 1f 3e 05 e2 bd 5b 64 0e 81 17 b3 30 80 00 00 00 5f 09 09 00 00 00 00 00 7f c1 5b 64 02 00 00 65 f2 b3 d4 75 4e df 56 00";
        let mut b: Vec<u8> = hex.split(' ').map(|h| u8::from_str_radix(h, 16).unwrap()).collect();
        assert_eq!(dualsense(&b), None);
        b.resize(BLUETOOTH_REPORT, 0);
        assert!(is(dualsense(&b), 25, false));
    }
    #[test]
    fn dualsense_elsewhere() {
        assert!(is(dualsense(&of(64, &[(0, 1), (53, 0x18)])), 85, true));
        assert!(is(dualsense(&of(64, &[(0, 1), (53, 0x2a)])), 100, false));
        assert_eq!(dualsense(&of(64, &[(0, 1), (53, 0xf0)])), None);
        assert_eq!(dualsense(&of(78, &[(0, 1)])), None);
        assert_eq!(dualsense(&of(10, &[(0, 1)])), None);
        assert_eq!(dualsense(&[]), None);
    }
    #[test]
    fn dualshock_and_its_dongle() {
        assert!(is(dualshock(&of(64, &[(0, 1), (30, 0x07)])), 75, false));
        assert!(is(dualshock(&of(64, &[(0, 1), (30, 0x1b)])), 100, false));
        assert!(is(dualshock(&of(547, &[(0, 0x11), (32, 0x14)])), 45, true));
        assert_eq!(dualshock(&of(547, &[(0, 1)])), None);
        assert_eq!(dualshock(&of(64, &[(0, 1), (30, 0x1f)])), None);
        assert!(dualshock_dongle(&of(64, &[(0, 1), (31, 4)])).unwrap().off);
        assert!(is(dualshock_dongle(&of(64, &[(0, 1), (30, 5)])), 55, false));
    }
    #[test]
    fn others() {
        assert!(is(eight_bit_do(&of(34, &[(0, 4), (14, 0x80 | 60)])), 60, true));
        assert_eq!(eight_bit_do(&of(33, &[(0, 4), (14, 60)])), None);
        assert_eq!(eight_bit_do(&of(34, &[(0, 4)])), None);
        assert!(is(switch(&of(64, &[(0, 0x30), (2, 0x90)])), 100, true));
        assert!(is(switch(&of(64, &[(0, 0x21), (2, 0x20)])), 10, false));
        assert_eq!(switch(&of(64, &[(0, 0x3f), (2, 0x80)])), None);
        assert_eq!(switch(&of(64, &[(0, 0x30), (2, 0xe0)])), None);
    }
    #[test]
    fn a_constant_full_level_says_nothing() {
        assert!(is(reported(MICROSOFT, 0x0b12, 100, 100, false), 100, false));
        assert!(is(reported(0x1234, 1, 55, 100, true), 55, true));
        assert_eq!(reported(0x1234, 1, 100, 100, false), None);
        assert_eq!(reported(MICROSOFT, 0x028e, 100, 100, false), None);
        assert_eq!(reported(MICROSOFT, 0x0b12, 0, 0, false), None);
    }
}
