use super::family::{By, Family, Field, Pattern, Place, Port, Question, Reading, Scale, Test, Way};
use super::{pads, Kind};
use std::time::Duration;
use Field::{Charging, Level, Off, Unknown};
use Kind::{Gamepad, Headphones, Keyboard, Mouse, Other};
use Scale::{Fives, Masked, Percent, Steps, Tenths, Volts};
use Test::{Bits, Is, Most, Not};

const SOON: Duration = Duration::from_secs(60);
const RARELY: Duration = Duration::from_secs(5 * 60);

const HP: u16 = 0x03f0;
const SONY: u16 = 0x054c;
const LOGITECH: u16 = 0x046d;
const STEELSERIES: u16 = 0x1038;
const CORSAIR: u16 = 0x1b1c;
const JABRA: u16 = 0x0b0e;
const AUDEZE: u16 = 0x3329;
const NINTENDO: u16 = 0x057e;
const EIGHT_BIT_DO: u16 = 0x2dc8;
const COMPX_VENDOR: u16 = 0x3554;
const ATK_VENDOR: u16 = 0x373b;
const SONIX_VENDOR: u16 = 0x0c45;
const RAZER: u16 = 0x1532;
const DESKTOP: u16 = 0x01;
const STICK_OR_PAD: &[u16] = &[0x04, 0x05];

macro_rules! starts {
    ($($at:literal: $b:literal),+) => { &[$(($at, Is(&[$b]))),+] };
}
fn anything(_: &[u8]) -> bool {
    true
}
const PLAIN: Question = Question { ask: &[], by: By::Output, reply: &[], refused: &[], check: anything, fields: &[], if_unknown: false };
const fn ask(ask: &'static [u8], reply: Pattern, fields: &'static [Field]) -> Question {
    Question { ask, reply, fields, ..PLAIN }
}
const fn headset(name: &'static str, vendor: u16, products: &'static [u16], page: u16, usages: &'static [u16], interface: Option<u8>, questions: &'static [Question]) -> Family {
    Family { name, kind: Headphones, vendor, products, place: Place::Usage { page, usages, interface }, cable: false, only_bluetooth: false, rest: SOON, way: Way::Ask(questions) }
}
const fn pad(name: &'static str, vendor: u16, products: &'static [u16], listen: fn(&[u8]) -> Option<Reading>) -> Family {
    Family {
        name,
        kind: Gamepad,
        vendor,
        products,
        place: Place::Usage { page: DESKTOP, usages: STICK_OR_PAD, interface: None },
        cable: false,
        only_bluetooth: false,
        rest: Duration::ZERO,
        way: Way::Listen(listen),
    }
}

macro_rules! logitech {
    ($a:literal, $b:literal, $volts:expr) => {
        &[Question {
            ask: &[0x11, 0xff, $a, $b],
            reply: starts!(0: 0x11, 1: 0xff, 2: $a, 3: $b),
            refused: &[(0, Is(&[0x11])), (2, Is(&[0x8f, 0xff])), (3, Is(&[$a])), (4, Is(&[$b]))],
            fields: &[Level(4, Volts($volts)), Charging(6, Is(&[0x03]))],
            ..PLAIN
        }]
    };
}
macro_rules! virtuoso {
    ($target:literal) => {
        &[
            ask(&[0x02, $target, 0x02, 0x0f], starts!(0: 0x01, 2: 0x02, 3: 0x00), &[Level(4, Tenths)]),
            ask(&[0x02, $target, 0x02, 0x10], starts!(0: 0x01, 2: 0x02, 3: 0x00), &[Charging(4, Is(&[0x01]))]),
        ]
    };
}
macro_rules! jabra {
    ($target:literal) => {
        &[Question {
            ask: &[0x05, $target, 0x00, JABRA_TURN, 0x46, 0x12, 0x02],
            reply: &[(0, Is(&[0x05])), (3, Is(&[JABRA_TURN])), (4, JABRA_ANSWER), (5, Not(&[0xfe]))],
            refused: &[(0, Is(&[0x05])), (3, Is(&[JABRA_TURN])), (4, JABRA_ANSWER), (5, Is(&[0xfe]))],
            fields: &[Level(8, Percent), Charging(7, Bits { mask: 0x01, value: 0x01 })],
            ..PLAIN
        }]
    };
}
const JABRA_TURN: u8 = 0x5a;
const JABRA_ANSWER: Test = Bits { mask: 0xc0, value: 0xc0 };

const HYPERX_66: &[Question] = &[
    ask(&[0x66, 0x82], starts!(0: 0x66, 1: 0x82), &[Off(2, Is(&[0x00]))]),
    ask(&[0x66, 0x89], starts!(0: 0x66, 1: 0x89), &[Off(2, Is(&[0x00])), Level(4, Percent)]),
    ask(&[0x66, 0x8a], starts!(0: 0x66, 1: 0x8a), &[Charging(2, Is(&[0x01]))]),
];
const HYPERX_III_S: &[Question] = &[
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x02], starts!(0: 0x0c, 3: 0x01, 5: 0x02), &[Off(6, Not(&[0x02]))]),
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x06], starts!(0: 0x0c, 3: 0x01, 5: 0x06), &[Off(6, Is(&[0xff])), Level(6, Percent)]),
    ask(&[0x0c, 0x02, 0x03, 0x01, 0x00, 0x48], starts!(0: 0x0c, 3: 0x01, 5: 0x48), &[Charging(6, Is(&[0x01]))]),
];
const HYPERX_II: &[Question] = &[
    ask(&[0x06, 0xff, 0xbb, 0x02], starts!(0: 0x06, 1: 0xff, 2: 0xbb, 3: 0x02), &[Off(7, Is(&[0x00])), Level(7, Percent)]),
    ask(&[0x06, 0xff, 0xbb, 0x03], starts!(0: 0x06, 1: 0xff, 2: 0xbb, 3: 0x03), &[Charging(4, Is(&[0x01]))]),
];
const HYPERX_ALPHA_2: &[Question] =
    &[ask(&[0x52, 0x01], starts!(0: 0x53, 1: 0x01), &[Off(2, Is(&[0x00]))]), ask(&[0x50, 0x02], starts!(0: 0x51, 1: 0x02), &[Level(2, Percent), Charging(3, Is(&[0x01]))])];

const ARCTIS_1: &[Question] = &[ask(&[0x06, 0x12], starts!(0: 0x06, 1: 0x12), &[Off(2, Is(&[0x01])), Level(3, Percent)])];
const ARCTIS_7: &[Question] = &[ask(&[0x06, 0x18], starts!(0: 0x06, 1: 0x18), &[Off(2, Is(&[0x00])), Level(2, Percent)])];
const ARCTIS_7_PLUS: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(1, Is(&[0x01])), Level(2, Steps(4)), Charging(3, Is(&[0x01]))])];
const NOVA_7_STEPS: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(3, Is(&[0x00])), Level(2, Steps(4)), Charging(3, Is(&[0x01, 0x02]))])];
const NOVA_7: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(3, Is(&[0x00])), Level(2, Percent), Charging(3, Is(&[0x01, 0x02]))])];
const NOVA_5: &[Question] = &[ask(&[0x00, 0xb0], starts!(0: 0xb0), &[Off(1, Is(&[0x02])), Level(3, Percent), Charging(4, Is(&[0x01]))])];
const NOVA_OMNI: &[Question] = &[ask(&[0x01, 0xb0], starts!(0: 0x01, 1: 0xb0), &[Off(15, Is(&[0x01])), Level(6, Percent), Charging(15, Is(&[0x02]))])];

const CORSAIR_VOID: &[Question] = &[ask(&[0xc9, 0x64], starts!(0: 0x64), &[Off(4, Is(&[0x00])), Level(2, Masked(0x7f)), Charging(4, Is(&[0x04, 0x05]))])];

const ASTRO_GEN_5: &[Question] = &[ask(&[0x02, 0x0c, 0x03, 0x00, 0x06, 0x0c], starts!(0: 0x02, 1: 0x0c, 4: 0x06), &[Level(6, Percent), Charging(8, Not(&[0x00]))])];
const ASTRO_GEN_4: &[Question] = &[
    ask(&[0x02, 0x54], starts!(0: 0x02, 1: 0x02), &[Off(3, Bits { mask: 0x02, value: 0x00 })]),
    ask(&[0x02, 0x7c], starts!(0: 0x02, 1: 0x02), &[Level(3, Masked(0x7f)), Charging(3, Bits { mask: 0x80, value: 0x80 })]),
];

const MAXWELL: &[Question] = &[ask(&[0x06, 0x07, 0x80, 0x05, 0x5a, 0x03, 0x00, 0xd6, 0x0c, 0x00], starts!(0: 0x07, 3: 0x05, 4: 0x5d, 7: 0xd6, 8: 0x0c), &[Level(11, Percent)])];

const FIFINE: &[Question] = &[ask(&[0x55, 0x65, 0x01, 0x00], &[(0, Is(&[0x55])), (1, Is(&[0x65, 0x0a]))], &[Off(1, Is(&[0x0a])), Off(3, Is(&[0x1a])), Level(2, Percent), Charging(3, Is(&[0x03]))])];
const MCHOSE: &[Question] = &[ask(&[0x55, 0x65, 0x01], starts!(0: 0x55, 1: 0x65, 3: 0x02), &[Level(2, Percent)])];
const ATK: &[Question] = &[ask(&[0x55, 0x65, 0x01], &[(0, Is(&[0x55])), (1, Is(&[0x65])), (3, Is(&[0x02, 0x03]))], &[Level(2, Percent), Charging(3, Is(&[0x03]))])];

const LENOVO: &[Question] = &[Question { ask: &[0x24, 0x01], by: By::Feature, reply: starts!(0: 0x27, 1: 0x01), fields: &[Off(2, Not(&[0x00])), Level(7, Percent)], ..PLAIN }];

const COMPX_ONLINE: Question =
    Question { ask: &[0x08, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x4a], reply: starts!(0: 0x08, 1: 0x03), check: compx_sum, fields: &[Off(6, Is(&[0x00]))], ..PLAIN };
const COMPX_LEVEL: Question = Question {
    ask: &[0x08, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x49],
    reply: starts!(0: 0x08, 1: 0x04),
    check: compx_sum,
    fields: &[Off(2, Not(&[0x00])), Off(5, Is(&[0x00])), Level(6, Percent), Charging(7, Is(&[0x01]))],
    ..PLAIN
};
const COMPX: &[Question] = &[COMPX_ONLINE, COMPX_LEVEL];
const COMPX_CABLE: &[Question] = &[COMPX_LEVEL];
fn compx_sum(b: &[u8]) -> bool {
    const START: u8 = 0x55;
    const AT: usize = 16;
    b.get(AT).is_some_and(|sum| *sum == b[..AT].iter().fold(START, |left, b| left.wrapping_sub(*b)))
}
const ATK_MOUSE: &[Question] = &[ask(&[0x08, 0x7d, 0x72, 0x02, 0x00, 0x01, 0x07, 0x01], starts!(0: 0x08, 1: 0x72, 5: 0x07), &[Off(2, Not(&[0x00])), Off(7, Is(&[0x00])), Level(7, Percent)])];

const SONIX_ASK: [u8; 33] = {
    let mut b = [0; 33];
    b[1] = 0x20;
    b[2] = 0x01;
    b[32] = 0x21;
    b
};
const SONIX_LEVEL: Question = ask(&SONIX_ASK, starts!(0: 0x20, 1: 0x01, 2: 0x00), &[Unknown(3, Is(&[0x00])), Level(3, Percent)]);
const SONIX: &[Question] = &[SONIX_LEVEL];
const SONIX_WITH_INFO: &[Question] = &[
    SONIX_LEVEL,
    Question {
        if_unknown: true,
        ..ask(
            &[0x00, 0xaa, 0x10, 0x18],
            &[(0, Is(&[0x55])), (1, Is(&[0x10])), (2, Is(&[0x18])), (3, Is(&[0x00])), (4, Is(&[0x00])), (24, Most(3))],
            &[Unknown(25, Is(&[0x00])), Level(25, Percent), Charging(26, Not(&[0x00]))],
        )
    },
];

const RAZER_REPORT: usize = 91;
const fn razer_packet(turn: u8, command: u8) -> [u8; RAZER_REPORT] {
    let mut b = [0; RAZER_REPORT];
    b[2] = turn;
    b[6] = 0x02;
    b[7] = 0x07;
    b[8] = command;
    b[89] = b[6] ^ b[7] ^ b[8];
    b
}
fn razer_sum(b: &[u8]) -> bool {
    b.get(88).is_some_and(|sum| *sum == b[2..88].iter().fold(0, |all, b| all ^ b))
}
macro_rules! razer {
    ($turn:literal, $wait:expr) => {
        &[
            Question {
                ask: &razer_packet($turn, 0x80),
                by: By::Exchange($wait),
                reply: starts!(0: 0x02, 1: $turn, 6: 0x07, 7: 0x80),
                refused: starts!(0: 0x05, 6: 0x07, 7: 0x80),
                check: razer_sum,
                fields: &[Off(9, Is(&[0x00])), Level(9, Steps(0xff))],
                ..PLAIN
            },
            Question {
                ask: &razer_packet($turn, 0x84),
                by: By::Exchange($wait),
                reply: starts!(0: 0x02, 1: $turn, 6: 0x07, 7: 0x84),
                check: razer_sum,
                fields: &[Charging(9, Is(&[0x01]))],
                ..PLAIN
            },
        ]
    };
}
const RAZER_WAIT: Duration = Duration::from_millis(60);
const RAZER_LONG_WAIT: Duration = Duration::from_millis(400);

macro_rules! aerox {
    ($command:literal) => {
        &[Question {
            ask: &[0x00, $command],
            reply: starts!(0: $command),
            refused: starts!(0: 0x40, 1: 0xff),
            fields: &[Off(1, Bits { mask: 0x7f, value: 0x00 }), Level(1, Fives), Charging(1, Bits { mask: 0x80, value: 0x80 })],
            ..PLAIN
        }]
    };
}
macro_rules! aerox_gen_2 {
    ($command:literal) => {
        &[Question {
            ask: &[0x00, $command],
            reply: &[(0, Is(&[$command])), (1, Most(2))],
            refused: starts!(0: 0x40, 1: 0xff),
            fields: &[Off(2, Is(&[0x00])), Unknown(2, Is(&[0xff])), Level(2, Percent), Charging(1, Is(&[0x01]))],
            ..PLAIN
        }]
    };
}
const RIVAL: &[Question] = &[ask(&[0x00, 0xaa, 0x01], &[(0, Most(100)), (1, Not(&[0xff]))], &[Off(0, Is(&[0x00])), Level(0, Percent), Charging(2, Not(&[0x00]))])];
const NOVA_PRO: &[Question] = &[ask(&[0x06, 0xb0], starts!(0: 0x06, 1: 0xb0), &[Off(15, Is(&[0x01])), Level(6, Steps(8)), Charging(15, Is(&[0x02]))])];

const HASTE_2: &[Question] = &[ask(&[0x00, 0x50, 0x02], starts!(0: 0x51, 1: 0x02), &[Off(2, Is(&[0x00])), Level(2, Percent)])];
const DART: &[Question] = &[ask(&[0x00, 0x51], starts!(0: 0x51, 1: 0x00, 2: 0x00, 3: 0x03), &[Level(4, Percent), Charging(5, Is(&[0x01]))])];
const GLORIOUS: &[Question] = &[Question {
    ask: &[0x00, 0x00, 0x00, 0x02, 0x02, 0x00, 0x83],
    by: By::Exchange(Duration::from_millis(50)),
    reply: starts!(0: 0xa1, 5: 0x83),
    refused: starts!(0: 0xa4, 5: 0x83),
    fields: &[Off(7, Is(&[0x00])), Level(7, Percent), Charging(6, Is(&[0x01]))],
    ..PLAIN
}];
const ENDGAME: &[Question] = &[Question {
    ask: &[0xa1, 0xb4],
    by: By::Exchange(Duration::from_millis(150)),
    reply: starts!(0: 0xa1, 1: 0x01),
    refused: &[(0, Is(&[0xa1])), (1, Is(&[0x08, 0x11]))],
    fields: &[Off(16, Is(&[0x00])), Level(16, Percent)],
    ..PLAIN
}];

const G533: &[(u16, u8)] = &[(4200, 100), (3850, 50), (3790, 30), (3750, 20), (3680, 5), (3330, 0)];
const G535: &[(u16, u8)] = &[(4175, 100), (3817, 50), (3766, 30), (3730, 20), (3664, 5), (3310, 0)];
const G633: &[(u16, u8)] = &[(4100, 100), (3950, 80), (3850, 60), (3750, 40), (3650, 20), (3500, 10), (3300, 5), (3150, 0)];
const G_PRO: &[(u16, u8)] = &[(4150, 100), (3830, 50), (3780, 30), (3740, 20), (3670, 5), (3320, 0)];

const COMPX_PLACE: Place = Place::Usage { page: 0xff02, usages: &[0x02], interface: None };
const SONIX_PLACE: Place = Place::Usage { page: 0xff60, usages: &[0x61], interface: Some(3) };
const STEELSERIES_PLACE: Place = Place::Output { interface: 3 };
const HYPERX_PLACE: Place = Place::Usage { page: 0xff00, usages: &[0x01], interface: Some(2) };
const RAZER_PLACE: Place = Place::Feature { len: RAZER_REPORT, interface: None };
const fn mouse(name: &'static str, vendor: u16, products: &'static [u16], place: Place, questions: &'static [Question]) -> Family {
    Family { name, kind: Mouse, vendor, products, place, cable: false, only_bluetooth: false, rest: SOON, way: Way::Ask(questions) }
}
const fn on_cable(f: Family) -> Family {
    Family { cable: true, ..f }
}
const fn keyboard(name: &'static str, vendor: u16, products: &'static [u16], place: Place, questions: &'static [Question]) -> Family {
    Family { kind: Keyboard, ..mouse(name, vendor, products, place, questions) }
}
const fn hidpp(page: u16, usages: &'static [u16]) -> Family {
    Family { name: "Logitech", kind: Other, vendor: LOGITECH, products: &[], place: Place::Usage { page, usages, interface: None }, cable: false, only_bluetooth: false, rest: SOON, way: Way::Hidpp }
}

pub const FAMILIES: &[Family] = &[
    Family { rest: RARELY, ..headset("HyperX Cloud Wireless", HP, &[0x05b7, 0x0c9d, 0x0fcc, 0x069f, 0x0995, 0x0795], 0xff13, &[0x01], Some(3), HYPERX_66) },
    headset("HyperX Cloud III S", HP, &[0x02cc, 0x06be], 0x01c0, &[0x01], Some(3), HYPERX_III_S),
    headset("HyperX Cloud II", HP, &[0x0696, 0x018b], 0xff90, &[0x0303], Some(0), HYPERX_II),
    headset("HyperX Cloud Alpha 2", HP, &[0x08be], 0xff13, &[0xff00], Some(2), HYPERX_ALPHA_2),
    headset("Arctis 1", STEELSERIES, &[0x12b3, 0x12b6, 0x12d7, 0x12d5], 0xff43, &[0x0202], Some(3), ARCTIS_1),
    headset("Arctis 7", STEELSERIES, &[0x1260, 0x12ad, 0x1252, 0x1280], 0xff43, &[0x0202], Some(5), ARCTIS_7),
    headset("Arctis 7+", STEELSERIES, &[0x220e, 0x2212, 0x2216, 0x2236], 0xffc0, &[0x01], Some(3), ARCTIS_7_PLUS),
    headset("Arctis Nova 7", STEELSERIES, &[0x2202, 0x2206, 0x220a, 0x223a, 0x227a, 0x22a4], 0xffc0, &[0x01], Some(3), NOVA_7_STEPS),
    headset("Arctis Nova 7", STEELSERIES, &[0x22a1, 0x227e, 0x2258, 0x229e, 0x22ad, 0x22a9, 0x22a5, 0x22a7, 0x2298], 0xffc0, &[0x01], Some(3), NOVA_7),
    headset("Arctis Nova 5", STEELSERIES, &[0x2232, 0x2253], 0xffc0, &[0x01], Some(3), NOVA_5),
    headset("Arctis Nova 3", STEELSERIES, &[0x2269, 0x226d], 0xffc0, &[0x01], Some(3), NOVA_5),
    headset("Arctis Nova Pro Omni", STEELSERIES, &[0x2290], 0xffc0, &[0x01], Some(3), NOVA_OMNI),
    headset(
        "Corsair Void",
        CORSAIR,
        &[0x1b1c, 0x1b27, 0x0a14, 0x0a16, 0x0a17, 0x0a1d, 0x0a1a, 0x1b2a, 0x1b23, 0x1b29, 0x0a55, 0x0a51, 0x0a52, 0x0a38, 0x0a4f, 0x0a2b, 0x0a75, 0x0a56],
        0xffc5,
        &[0x01],
        Some(3),
        CORSAIR_VOID,
    ),
    headset("Corsair Virtuoso", CORSAIR, &[0x0a64, 0x0a3e, 0x0a3d], 0xff42, &[0x01], Some(3), virtuoso!(0x09)),
    headset("Corsair Virtuoso XT", CORSAIR, &[0x0a62], 0xff42, &[0x01], Some(3), virtuoso!(0x08)),
    headset("Logitech G533", LOGITECH, &[0x0a66], 0xff43, &[0x0202], Some(3), logitech!(0x07, 0x01, G533)),
    headset("Logitech G535", LOGITECH, &[0x0ac4], 0x000c, &[0x01], Some(3), logitech!(0x05, 0x0d, G535)),
    headset("Logitech G Headset", LOGITECH, &[0x0a5c, 0x0a89, 0x0a5b, 0x0a87, 0x0ab5, 0x0afe, 0x0b1f], 0xff43, &[0x0202], None, logitech!(0x08, 0x0a, G633)),
    headset("Logitech G PRO", LOGITECH, &[0x0aa7, 0x0aaa, 0x0aba, 0x0afb, 0x0afc], 0xff43, &[0x0202], None, logitech!(0x06, 0x0d, G_PRO)),
    headset("Astro A50", LOGITECH, &[0x0b1c], 0xff32, &[0x74], Some(8), ASTRO_GEN_5),
    headset("Astro A50", 0x9886, &[0x002c], 0xff32, &[0x74], Some(6), ASTRO_GEN_4),
    headset("Audeze Maxwell", AUDEZE, &[0x4b19, 0x4b18, 0x4b1e], 0xff13, &[0x01], Some(0), MAXWELL),
    headset("Audeze Maxwell 2", AUDEZE, &[0x4b29, 0x4b28, 0x4ba9], 0xff13, &[0x01], Some(5), MAXWELL),
    headset("Jabra", JABRA, &[0x24c7, 0x24c8, 0x24c9, 0x24ca], 0xff00, &[0x01], Some(3), jabra!(0x04)),
    headset("Jabra Evolve2 65 Flex", JABRA, &[0x2517, 0x2518, 0x2519], 0xff00, &[0x01], Some(3), jabra!(0x08)),
    headset("Jabra", JABRA, &[0x2e50, 0x2e51, 0x2e56, 0x2e57], 0xff00, &[0x05], Some(3), jabra!(0x04)),
    headset("Jabra Evolve3 75", JABRA, &[0x2546, 0x2547, 0x2548], 0xff00, &[0x05], Some(3), jabra!(0x08)),
    headset("FIFINE HT6", 0x3142, &[0x00c3], 0xff90, &[0x01], Some(0), FIFINE),
    headset("MCHOSE X9", 0x3837, &[0x6045], 0xff90, &[0x01], Some(0), MCHOSE),
    headset("MCHOSE V9 Pro", 0x291d, &[0x385d], 0xff90, &[0x01], Some(0), MCHOSE),
    headset("ATK Neptune N9", ATK_VENDOR, &[0x12d6], 0xff90, &[0x01], Some(0), ATK),
    headset("Lenovo Wireless VoIP", 0x17ef, &[0xa07d], 0xff07, &[0x0222], Some(3), LENOVO),
    Family { place: Place::Output { interface: 4 }, ..headset("Arctis Nova Pro Wireless", STEELSERIES, &[0x12e0, 0x12e5], 0, &[], None, NOVA_PRO) },
    mouse("VXE Dragonfly R1", COMPX_VENDOR, &[0xf58a, 0xf58e, 0xf505], COMPX_PLACE, COMPX),
    on_cable(mouse("VXE Dragonfly R1", COMPX_VENDOR, &[0xf58c, 0xf506], COMPX_PLACE, COMPX_CABLE)),
    on_cable(mouse("VXE Dragonfly R1", ATK_VENDOR, &[0x1272], COMPX_PLACE, COMPX_CABLE)),
    mouse("VXE Dragonfly R1 SE", ATK_VENDOR, &[0x1085], COMPX_PLACE, COMPX),
    on_cable(mouse("VXE Dragonfly R1 SE", COMPX_VENDOR, &[0xf58f], COMPX_PLACE, COMPX_CABLE)),
    mouse("ATK Mouse", ATK_VENDOR, &[0x10c9], COMPX_PLACE, COMPX),
    on_cable(mouse("VXE Mad R", ATK_VENDOR, &[0x103f], COMPX_PLACE, COMPX_CABLE)),
    mouse("ATK Mouse", ATK_VENDOR, &[0x11dc], Place::Usage { page: 0xff05, usages: &[0x01], interface: None }, ATK_MOUSE),
    mouse("Redragon Mouse", COMPX_VENDOR, &[0xf55d, 0xf5d5], COMPX_PLACE, COMPX),
    on_cable(mouse("Redragon Mouse", COMPX_VENDOR, &[0xf55e], COMPX_PLACE, COMPX_CABLE)),
    mouse("Corsair Mouse", CORSAIR, &[0x2b2a], COMPX_PLACE, COMPX),
    mouse("Pulsar Mouse", COMPX_VENDOR, &[0xf507, 0xf508, 0xf509], COMPX_PLACE, COMPX),
    mouse("Pulsar Mouse", 0x3710, &[0x5406], COMPX_PLACE, COMPX),
    mouse("Lamzu Mouse", COMPX_VENDOR, &[0xf50d, 0xf50f, 0xf510], COMPX_PLACE, COMPX),
    Family { only_bluetooth: true, ..keyboard("AJAZZ AK820 Pro", SONIX_VENDOR, &[0xfdfd], SONIX_PLACE, SONIX) },
    keyboard("AJAZZ Keyboard", SONIX_VENDOR, &[0xfefe, 0xfefd], SONIX_PLACE, SONIX_WITH_INFO),
    mouse("Razer Mouse", RAZER, &[0x0062, 0x0094, 0x0095], RAZER_PLACE, razer!(0x1f, RAZER_LONG_WAIT)),
    mouse(
        "Razer Mouse",
        RAZER,
        &[
            0x006f, 0x0077, 0x0088, 0x0090, 0x009a, 0x009c, 0x009f, 0x00a6, 0x00a8, 0x00ab, 0x00b0, 0x00b3, 0x00b4, 0x00b7, 0x00b8, 0x00b9, 0x00bf, 0x00c1, 0x00c3, 0x00c5, 0x00c8, 0x00cd, 0x00d1,
            0x00d4, 0x00d7, 0x00db, 0x00df, 0x00e0, 0x00e6,
        ],
        RAZER_PLACE,
        razer!(0x1f, RAZER_WAIT),
    ),
    mouse("Razer Mouse", RAZER, &[0x0059, 0x005a, 0x0072, 0x0073, 0x007c, 0x007d], RAZER_PLACE, razer!(0x3f, RAZER_WAIT)),
    mouse("Razer Mouse", RAZER, &[0x001f, 0x0024, 0x0025, 0x0032, 0x003e, 0x003f, 0x0044, 0x0045, 0x007a, 0x007b, 0x0083], RAZER_PLACE, razer!(0xff, RAZER_WAIT)),
    keyboard("Razer Keyboard", RAZER, &[0x025c, 0x0271, 0x02ba, 0x0290, 0x0296, 0x02d5, 0x02d2], RAZER_PLACE, razer!(0x9f, RAZER_WAIT)),
    mouse("SteelSeries Aerox 3", STEELSERIES, &[0x1838, 0x1878], STEELSERIES_PLACE, aerox!(0xd2)),
    on_cable(mouse("SteelSeries Aerox 3", STEELSERIES, &[0x183a, 0x187a], STEELSERIES_PLACE, aerox!(0x92))),
    mouse("SteelSeries Aerox 3 Gen 2", STEELSERIES, &[0x1890], STEELSERIES_PLACE, aerox_gen_2!(0xd2)),
    on_cable(mouse("SteelSeries Aerox 3 Gen 2", STEELSERIES, &[0x1892], STEELSERIES_PLACE, aerox_gen_2!(0x92))),
    mouse("SteelSeries Aerox 5", STEELSERIES, &[0x1852, 0x185c, 0x1860], STEELSERIES_PLACE, aerox!(0xd2)),
    on_cable(mouse("SteelSeries Aerox 5", STEELSERIES, &[0x1854, 0x185e, 0x1862], STEELSERIES_PLACE, aerox!(0x92))),
    mouse("SteelSeries Aerox 9", STEELSERIES, &[0x1858, 0x1874], STEELSERIES_PLACE, aerox!(0xd2)),
    on_cable(mouse("SteelSeries Aerox 9", STEELSERIES, &[0x185a, 0x1876], STEELSERIES_PLACE, aerox!(0x92))),
    mouse("SteelSeries Prime", STEELSERIES, &[0x1840, 0x1848], STEELSERIES_PLACE, aerox!(0xd2)),
    on_cable(mouse("SteelSeries Prime", STEELSERIES, &[0x1842, 0x184a], STEELSERIES_PLACE, aerox!(0x92))),
    mouse("SteelSeries Rival 3", STEELSERIES, &[0x1830, 0x1872], STEELSERIES_PLACE, RIVAL),
    mouse("SteelSeries Rival 650", STEELSERIES, &[0x1726], Place::Output { interface: 0 }, RIVAL),
    on_cable(mouse("SteelSeries Rival 650", STEELSERIES, &[0x172b], Place::Output { interface: 0 }, RIVAL)),
    mouse("HyperX Pulsefire Haste 2", HP, &[0x0f98, 0x0ab5, 0x0da0], HYPERX_PLACE, HASTE_2),
    on_cable(mouse("HyperX Pulsefire Haste 2", HP, &[0x0d97], HYPERX_PLACE, HASTE_2)),
    mouse("HyperX Pulsefire Dart", 0x0951, &[0x16e1], HYPERX_PLACE, DART),
    mouse("Glorious Mouse", 0x258a, &[0x2011, 0x2022, 0x2027, 0x2034], Place::Feature { len: 65, interface: Some(2) }, GLORIOUS),
    mouse("Endgame Gear Mouse", 0x3367, &[0x1970], Place::Usage { page: 0xff01, usages: &[0x02], interface: None }, ENDGAME),
    hidpp(0xff00, &[0x01, 0x02]),
    hidpp(0xff43, &[0x0202]),
    pad("DualSense", SONY, &[0x0ce6, 0x0df2], pads::dualsense),
    pad("DualShock 4", SONY, &[0x05c4, 0x09cc], pads::dualshock),
    pad("DualShock 4", SONY, &[0x0ba0], pads::dualshock_dongle),
    pad("8BitDo Ultimate", EIGHT_BIT_DO, &[0x6011, 0x6012, 0x202f, 0x2067], pads::eight_bit_do),
    pad("Switch Pro Controller", NINTENDO, &[0x2009], pads::switch),
    pad("Joy-Con", NINTENDO, &[0x2006, 0x2007], pads::switch),
];

pub fn family(port: &Port) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.owns(port))
}
pub fn known(vendor: u16, product: u16) -> bool {
    FAMILIES.iter().any(|f| f.knows(vendor, product))
}

#[cfg(test)]
mod tests {
    use super::super::family::{ask as talk, Level as Full, Reading};
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        hex.split_whitespace().map(|h| u8::from_str_radix(h, 16).unwrap()).collect()
    }
    fn questions(vendor: u16, product: u16) -> &'static [Question] {
        match FAMILIES.iter().find(|f| f.knows(vendor, product)).unwrap().way {
            Way::Ask(q) => q,
            _ => panic!("not asked by the table"),
        }
    }
    fn told(vendor: u16, product: u16, answers: &[&str]) -> Option<Full> {
        let heard: Vec<_> = answers
            .iter()
            .map(|a| {
                let mut b = bytes(a);
                b.resize(64, 0);
                b
            })
            .collect();
        talk(questions(vendor, product), |q| heard.iter().find_map(|b| q.read(b)))
    }
    fn full(percent: u8, charging: bool) -> Option<Full> {
        Some(Full { percent: Some(percent), charging })
    }

    #[test]
    fn a_real_cloud_iii() {
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 0e bd 2b", "66 8a 00"]), full(43, false));
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 10 37 55", "66 8a 01"]), full(85, true));
        assert_eq!(told(HP, 0x05b7, &["66 82 00", "66 89 00 00 00", "66 8a 00"]), None);
        assert_eq!(told(HP, 0x05b7, &["66 0d 0f 53 49"]), None);
        assert_eq!(told(HP, 0x05b7, &["66 82 01", "66 89 0e bd 2b"]), full(43, false));
    }
    #[test]
    fn headsets() {
        assert_eq!(told(HP, 0x02cc, &["0c 02 03 01 00 02 02", "0c 02 03 01 00 06 50", "0c 02 03 01 00 48 01"]), full(80, true));
        assert_eq!(told(HP, 0x0696, &["06 ff bb 02 00 0f a0 37", "06 ff bb 03 01"]), full(55, true));
        assert_eq!(told(HP, 0x08be, &["53 01 01", "51 02 40 00"]), full(64, false));
        assert_eq!(told(STEELSERIES, 0x12b3, &["06 12 03 64"]), full(100, false));
        assert_eq!(told(STEELSERIES, 0x12b3, &["06 12 01 64"]), None);
        assert_eq!(told(STEELSERIES, 0x2202, &["00 b0 00 03 03"]), full(75, false));
        assert_eq!(told(STEELSERIES, 0x22a1, &["00 b0 00 4b 01"]), full(75, true));
        assert_eq!(told(STEELSERIES, 0x2232, &["00 b0 03 00 3c 01"]), full(60, true));
        assert_eq!(told(CORSAIR, 0x0a14, &["64 00 d0 b1 01"]), full(80, false));
        assert_eq!(told(CORSAIR, 0x0a64, &["01 01 02 00 a4 01"]), full(42, false));
        assert_eq!(told(LOGITECH, 0x0b1c, &["02 0c 06 00 06 00 5a 5a 01"]), full(90, true));
        assert_eq!(told(AUDEZE, 0x4b19, &["07 00 00 05 5b 03 00 d6 0c 00", "07 00 00 05 5d 05 00 d6 0c 00 00 46"]), full(70, false));
        assert_eq!(told(JABRA, 0x24c7, &["05 00 04 5a c8 12 02 01 32"]), full(50, true));
        assert_eq!(told(JABRA, 0x24c7, &["05 00 04 5a c7 fe f3"]), None);
        assert_eq!(told(0x3142, 0x00c3, &["55 65 32 03"]), full(50, true));
        assert_eq!(told(0x3142, 0x00c3, &["55 0a 32 03"]), None);
        assert_eq!(told(0x17ef, 0xa07d, &["27 01 00 00 00 00 00 21"]), full(33, false));
    }
    const ONLINE: &str = "08 03 00 00 00 01 01 af 0f 2b 00 00 00 00 00 00 5f";
    const OFFLINE: &str = "08 03 00 00 00 01 00 af 0f 2b 00 00 00 00 00 00 60";
    #[test]
    fn a_real_compx_mouse() {
        let level = "08 04 00 00 00 02 64 01 10 24 00 00 00 00 00 00 ae";
        assert_eq!(told(ATK_VENDOR, 0x1085, &[ONLINE, level]), full(100, true));
        assert_eq!(told(ATK_VENDOR, 0x1085, &[OFFLINE, level]), None);
        assert!(COMPX_ONLINE.read(&bytes(OFFLINE)).unwrap().off);
        assert_eq!(COMPX_LEVEL.read(&bytes("08 04 00 00 00 02 64 01 10 24 00 00 00 00 00 00 af")), None);
        assert_eq!(told(ATK_VENDOR, 0x10c9, &[ONLINE, "08 04 00 00 00 02 2d 00 0e 67 00 00 00 00 00 00 a5"]), full(45, false));
        assert!(COMPX.iter().all(|q| compx_sum(q.ask)));
    }
    #[test]
    fn a_real_keyboard_that_keeps_its_level_to_itself() {
        let silent = Some(Full { percent: None, charging: false });
        assert_eq!(told(SONIX_VENDOR, 0xfdfd, &["00 20 01 00 00"]), silent);
        let mut b = SONIX_ASK;
        assert_eq!(SONIX_LEVEL.read(&b).map(|r| r.unknown), Some(true));
        b[4] = 70;
        assert_eq!(talk(SONIX, |q| q.read(&b)), full(70, false));
        assert!(questions(SONIX_VENDOR, 0xfdfd).iter().all(|q| q.ask[1] != 0xaa));
    }
    #[test]
    fn the_second_question_only_follows_an_unknown_level() {
        let mut info = vec![0u8, 0x55, 0x10, 0x18];
        info.resize(33, 0);
        (info[25], info[26], info[27]) = (2, 55, 1);
        let q = questions(SONIX_VENDOR, 0xfefe);
        assert_eq!(talk(q, |q| q.read(&bytes("00 20 01 00 00")).or_else(|| q.read(&info))), full(55, true));
        let mut asked = 0;
        assert_eq!(
            talk(q, |q| {
                asked += 1;
                q.read(&bytes("00 20 01 00 21"))
            }),
            full(33, false)
        );
        assert_eq!(asked, 1);
        assert_eq!(talk(q, |q| q.read(&bytes("00 20 01 00 00"))), Some(Full { percent: None, charging: false }));
    }
    #[test]
    fn razer() {
        let answer = |command: u8, value: u8| {
            let mut b = razer_packet(0x1f, command);
            b[1] = 0x02;
            b[10] = value;
            b[89] ^= value;
            b
        };
        let q = questions(RAZER, 0x006f);
        assert_eq!((q[0].ask[89], q[1].ask[89]), (0x85, 0x81));
        assert_eq!(talk(q, |q| q.read(&answer(q.ask[8], if q.ask[8] == 0x80 { 128 } else { 1 }))), full(50, true));
        assert_eq!(q[0].read(&answer(0x84, 1)), None);
        let mut busy = answer(0x80, 128);
        busy[1] = 0x01;
        assert_eq!(q[0].read(&busy), None);
    }
    #[test]
    fn other_mice() {
        assert_eq!(told(STEELSERIES, 0x1838, &["00 d2 0a"]), full(45, false));
        assert_eq!(told(STEELSERIES, 0x183a, &["00 92 8b"]), full(50, true));
        assert_eq!(told(STEELSERIES, 0x1838, &["00 40 ff"]), None);
        assert_eq!(told(STEELSERIES, 0x1838, &["00 d2 00"]), None);
        assert_eq!(told(STEELSERIES, 0x1890, &["00 d2 01 ff"]), Some(Full { percent: None, charging: true }));
        assert_eq!(told(STEELSERIES, 0x1830, &["00 3c 00 01"]), full(60, true));
        assert_eq!(told(STEELSERIES, 0x12e0, &["06 b0 00 00 00 00 04 00 00 00 00 00 00 00 00 08"]), full(50, false));
        assert_eq!(told(0x0951, 0x16e1, &["00 51 00 00 03 45 00"]), full(69, false));
        assert_eq!(told(0x0951, 0x16e1, &["00 51 00 02 ec 05 00"]), None);
        assert_eq!(told(0x258a, 0x2011, &["00 a1 00 00 00 00 83 01 32"]), full(50, true));
        assert_eq!(told(ATK_VENDOR, 0x11dc, &["08 72 00 00 00 07 00 50"]), full(80, false));
    }
    #[test]
    fn an_astro_that_is_off_keeps_a_stale_level() {
        let q = questions(0x9886, 0x002c);
        let mut stale = [&[2u8, 2, 1, 0, 0][..], &[2, 2, 1, 0xd0, 0]].into_iter();
        assert_eq!(talk(q, |q| q.read(stale.next()?)), None);
        let mut on = [&[2u8, 2, 1, 2, 0][..], &[2, 2, 1, 0xd0, 0]].into_iter();
        assert_eq!(talk(q, |q| q.read(on.next()?)), full(80, true));
    }
    #[test]
    fn logitech_goes_by_voltage() {
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 0f 0a 01"]), full(50, false));
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 10 68 03"]), full(100, true));
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff 07 01 0c 00 01"]), None);
        assert_eq!(told(LOGITECH, 0x0a66, &["11 ff ff 07 01 05"]), None);
        assert!(questions(LOGITECH, 0x0a66)[0].read(&bytes("11 ff ff 07 01 05")).unwrap().off);
    }
    #[test]
    fn short_or_strange_answers_are_nothing() {
        for f in FAMILIES {
            match f.way {
                Way::Ask(all) => {
                    for q in all {
                        for len in 0..70 {
                            for b in [0, 0x55, 0xff] {
                                let _ = q.read(&vec![b; len]);
                            }
                            let mut echo = q.ask.to_vec();
                            echo.truncate(len);
                            let _ = q.read(&echo);
                        }
                    }
                }
                Way::Hidpp => {}
                Way::Listen(read) => {
                    for len in 0..80 {
                        for id in 0..=u8::MAX {
                            let mut b = vec![0xff; len];
                            if let Some(first) = b.first_mut() {
                                *first = id;
                            }
                            assert!(read(&b).and_then(|r: Reading| r.percent).is_none_or(|p| p <= 100));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn the_table_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for f in FAMILIES {
            for p in f.products {
                assert!(seen.insert((f.vendor, *p)), "{:04x}:{p:04x} is there twice", f.vendor);
            }
            if let Way::Ask(all) = f.way {
                assert!(all.iter().all(|q| !q.reply.is_empty() && !q.ask.is_empty()));
                assert!(all.iter().filter(|q| q.ask[0] == 0x66).all(|q| q.ask[1] >= 0x80 && q.ask[1] != 0x83));
            }
        }
    }
    #[test]
    fn a_family_wants_the_whole_address() {
        let port = Port { vendor: HP, product: 0x05b7, page: 0xff13, usage: 1, interface: 3, output: 62, feature: 0 };
        assert!(family(&port).is_some());
        assert!(family(&Port { usage: 2, ..port }).is_none());
        assert!(family(&Port { interface: 0, ..port }).is_none());
        assert!(family(&Port { product: 0x05b8, ..port }).is_none());
    }
    #[test]
    fn questions_are_padded_to_what_the_device_takes() {
        let q = &HYPERX_66[1];
        let b = q.packet(62).unwrap();
        assert_eq!((b.len(), &b[..3]), (62, &[0x66, 0x89, 0][..]));
        assert_eq!(q.packet(1), None);
    }
}
