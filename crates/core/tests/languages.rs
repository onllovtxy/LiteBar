//! Run the language switch in its own process so other tests always start in English.
use smooth_core::date::{clock, Date};
use smooth_core::i18n::*;

#[test]
fn switch_languages() {
    let d = Date::new(2026, 12, 24);
    let f = |n| plural(n, "window", "windows");
    assert_eq!((f(1), f(2)), ("1 window".into(), "2 windows".into()));
    set_language("pl");
    assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
    assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 okno", "3 okna", "5 okien", "12 okien", "22 okna"].map(String::from));
    assert_eq!(long_date(d), "czwartek, 24 grudnia");
    assert_eq!(month_year(d), "Grudzień 2026");
    assert_eq!(tr("Language"), "Język");
    set_language("zh-tw");
    assert_eq!(span(7200), "2小時");
    assert_eq!(tr("Compact status bar"), "精簡狀態列");
    set_language("zh");
    assert_eq!(language_code(), "zh-cn");
    assert_eq!(tr("Compact status bar"), "精简状态栏");
    set_language("zh-cn");
    assert_eq!(tr("Language"), "语言");
    assert_eq!(tr("Uninstall {}?").replace("{}", "Smooth"), "要卸载 Smooth 吗？");
    assert_eq!(tr("untranslated text"), "untranslated text");
    assert_eq!(f(1), "1 个窗口");
    assert_eq!(f(12), "12 个窗口");
    assert_eq!(month_year(d), "2026年12月");
    assert_eq!(long_date(d), "12月24日 星期四");
    assert_eq!(short_date(d), "24日 周四");
    assert_eq!(weekday_short(6), "周日");
    assert_eq!(clock(0, false), "上午12:00");
    assert_eq!(clock(785, false), "下午1:05");
    assert_eq!(clock(785, true), "13:05");
    assert_eq!(span(4 * 3600 + 13 * 60), "4小时13分");
    assert_eq!(span(7200), "2小时");
    assert_eq!(span(4 * 86400), "4天");
    assert_eq!(exact(90), "1分30秒");
    assert_eq!(exact(600), "10分钟");
    set_language("en");
    assert_eq!(tr("Language"), "Language");
    assert_eq!(long_date(d), "Thursday, December 24");
    assert_eq!(short_date(d), "Thu 24");
    assert_eq!(exact(600), "10m");
}
