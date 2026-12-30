//! Civil dates in China. The table is generated offline; painting needs no network or clock conversion.
use crate::date::Date;
mod data;
const MONTHS: [&str; 12] = ["正", "二", "三", "四", "五", "六", "七", "八", "九", "十", "冬", "腊"];
const DAYS: [&str; 30] = [
    "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十", "廿一", "廿二", "廿三", "廿四",
    "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];
const TERMS: [&str; 24] =
    ["小寒", "大寒", "立春", "雨水", "惊蛰", "春分", "清明节", "谷雨", "立夏", "小满", "芒种", "夏至", "小暑", "大暑", "立秋", "处暑", "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至"];
#[derive(Clone, Copy, Debug)]
pub struct Lunar {
    year: i32,
    month: usize,
    pub day: &'static str,
    leap: bool,
    events: [Option<&'static str>; 3],
}
impl Lunar {
    pub fn festivals(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.events.iter().flatten().copied()
    }
    pub fn detail(&self) -> String {
        let i = (self.year - 4) as usize;
        let stem = "甲乙丙丁戊己庚辛壬癸".chars().nth(i % 10).unwrap();
        let branch = "子丑寅卯辰巳午未申酉戌亥".chars().nth(i % 12).unwrap();
        let animal = "鼠牛虎兔龙蛇马羊猴鸡狗猪".chars().nth(i % 12).unwrap();
        format!("农历 {stem}{branch}{animal}年 {}{}月{}", if self.leap { "闰" } else { "" }, MONTHS[self.month - 1], self.day)
    }
}

pub fn lookup(date: Date) -> Option<Lunar> {
    if !(1901..=2100).contains(&date.y) {
        return None;
    }
    let idx = (date.y - 1900) as usize;
    let (first, _, _, terms) = &data::YEARS[idx];
    let year = date.y - i32::from(date.days() - Date::new(date.y, 1, 1).days() + 1 < i64::from(*first));
    let (start, leap, mask, _) = data::YEARS[(year - 1900) as usize];
    let mut days = date.days() - Date::new(year, 1, 1).days() + 1 - i64::from(start);
    let slots = if leap > 0 { 13 } else { 12 };
    for slot in 1..=slots {
        let len = 29 + i64::from((mask >> (slot - 1)) & 1);
        if days >= len {
            days -= len;
            continue;
        }
        let month = usize::from(slot - u8::from(leap != 0 && slot >= leap));
        let holiday = if slot == slots && days == len - 1 {
            Some("除夕")
        } else if slot == leap {
            None
        } else {
            match (month, days + 1) {
                (1, 1) => Some("春节"),
                (1, 15) => Some("元宵节"),
                (2, 2) => Some("龙抬头"),
                (5, 5) => Some("端午节"),
                (7, 7) => Some("七夕"),
                (7, 15) => Some("中元节"),
                (8, 15) => Some("中秋节"),
                (9, 9) => Some("重阳节"),
                (12, 8) => Some("腊八节"),
                _ => None,
            }
        };
        let solar = match (date.m, date.d) {
            (1, 1) => Some("元旦"),
            (2, 14) => Some("情人节"),
            (3, 8) => Some("妇女节"),
            (3, 12) => Some("植树节"),
            (5, 1) => Some("劳动节"),
            (5, 4) => Some("青年节"),
            (6, 1) => Some("儿童节"),
            (7, 1) => Some("建党节"),
            (8, 1) => Some("建军节"),
            (9, 10) => Some("教师节"),
            (10, 1) => Some("国庆节"),
            (12, 25) => Some("圣诞节"),
            (5, 8..=14) if date.weekday() == 6 => Some("母亲节"),
            (6, 15..=21) if date.weekday() == 6 => Some("父亲节"),
            _ => None,
        };
        let k = (usize::from(date.m) - 1) * 2;
        let term = (k..k + 2).find(|&i| terms[i] == date.d).map(|i| TERMS[i]);
        return Some(Lunar { year, month, day: DAYS.get(days as usize)?, leap: slot == leap, events: [holiday, solar, term] });
    }
    None
}
#[test]
fn festivals_and_leap_months() {
    let day = |y, m, d| lookup(Date::new(y, m, d)).unwrap();
    assert_eq!(day(2026, 12, 29).day, "廿一");
    assert!(day(2025, 7, 25).detail().ends_with("闰六月初一"));
    assert!(day(2026, 2, 16).festivals().any(|s| s == "除夕"));
    assert!(day(2026, 2, 17).festivals().any(|s| s == "春节"));
    assert!(day(2026, 4, 5).festivals().any(|s| s == "清明节"));
    assert_eq!(day(2020, 10, 1).festivals().collect::<Vec<_>>(), ["中秋节", "国庆节"]);
    for i in Date::new(1901, 1, 1).days()..Date::new(2101, 1, 1).days() {
        assert!(lookup(Date::from_days(i)).is_some());
    }
}
