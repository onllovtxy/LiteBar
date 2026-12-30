use super::*;

#[derive(Default)]
pub(super) struct Charging {
    warner: Warner,
    need: Need,
}

impl App {
    pub(super) fn charged(&mut self, mut v: Vec<Charge>) {
        v.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
        if v == self.st.charges {
            return;
        }
        self.st.charges = v;
        self.dirty |= topic::CHARGE;
        let news = low_charge(&mut self.charging.warner, &self.st.charges);
        if let Some((title, body)) = news.filter(|_| self.st.cfg.alerts.low_charge && !self.quiet()) {
            self.say(&title, &body);
        }
    }
    pub(super) fn ask_charge(&mut self, bar: bool) {
        let need = charge_need(self.shown.panel.as_ref().map(|p| &p.what), bar && self.st.cfg.bar.zone(Island::Charge).is_some(), self.st.cfg.alerts.low_charge);
        if std::mem::replace(&mut self.charging.need, need) != need {
            let _ = self.to.charge.send(charge::Cmd::Need(need));
        }
    }
}

fn charge_need(panel: Option<&What>, island: bool, warn: bool) -> Need {
    if matches!(panel, Some(What::Widget(Island::Charge) | What::Quick(Quick::Main | Quick::Bluetooth))) {
        Need::Opened
    } else if island {
        Need::OnScreen
    } else if warn {
        Need::Warnings
    } else {
        Need::Nothing
    }
}

fn low_charge(warner: &mut Warner, all: &[Charge]) -> Option<(String, String)> {
    let mut low = warner.news(all);
    low.sort_by_key(|(_, percent)| *percent);
    let mut lines = low.iter().map(|(d, percent)| format!("{}: {}", d.name, tr("{} left").replace("{}", &smooth_core::i18n::percent(*percent))));
    Some((lines.next()?, lines.collect::<Vec<_>>().join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charge_is_asked_for_only_as_much_as_needed() {
        for panel in [What::Widget(Island::Charge), What::Quick(Quick::Main), What::Quick(Quick::Bluetooth)] {
            assert_eq!(charge_need(Some(&panel), false, false), Need::Opened);
            assert_eq!(charge_need(Some(&panel), true, true), Need::Opened);
        }
        assert_eq!(charge_need(None, true, false), Need::OnScreen);
        for panel in [None, Some(&What::Home), Some(&What::Quick(Quick::Wifi))] {
            assert_eq!(charge_need(panel, false, true), Need::Warnings);
            assert_eq!(charge_need(panel, false, false), Need::Nothing);
        }
    }
    #[test]
    fn a_low_charge_is_told_once_and_the_lowest_first() {
        let device = |name: &str, percent| Charge { id: name.into(), name: name.into(), percent: Some(percent), ..Default::default() };
        let mut warner = Warner::default();
        let all = [device("Gamepad", 20), device("Mouse", 60), device("Keyboard", 9)];
        assert_eq!(low_charge(&mut warner, &all), Some(("Keyboard: 9% left".into(), "Gamepad: 20% left".into())));
        assert_eq!(low_charge(&mut warner, &all), None);
        assert_eq!(low_charge(&mut warner, &[device("Gamepad", 10)]), Some(("Gamepad: 10% left".into(), String::new())));
    }
}
