use crate::hid::{interfaces, Access, Device, Gauge, Line, Shape, Watch};
use crate::{bluetooth, Post};
use smooth_core::charge::family::{ask, By, Family, Level, Port, Way};
use smooth_core::charge::hidpp::{self, Slot};
use smooth_core::charge::list::{address, after_rise, belongs, kind_of_usage, name, once, Address, Found, Source, IN_BACKGROUND, ON_SCREEN, REMEMBERED};
use smooth_core::charge::{pads, table, Charge, Kind};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::Foundation::EventHandler;
use windows::Gaming::Input::RawGameController;
use windows::System::Power::BatteryStatus;

const ANSWER: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_millis(1500);
const BETWEEN_CHANGES: Duration = Duration::from_secs(10);
const STANDARD_REST: Duration = Duration::from_secs(60);
const POWER_DEVICE: u16 = 0x84;
const ONLY_SLOT: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Need {
    #[default]
    Nothing,
    Warnings,
    OnScreen,
    Opened,
}
impl Need {
    fn every(self) -> Option<Duration> {
        match self {
            Need::Nothing => None,
            Need::Warnings => Some(IN_BACKGROUND),
            Need::OnScreen | Need::Opened => Some(ON_SCREEN),
        }
    }
    fn due(self, before: Need, last: Option<Instant>, now: Instant) -> Option<Instant> {
        self.every().map(|every| match last {
            Some(last) if self < before => last + every,
            _ => now + after_rise(last.map(|l| now.duration_since(l)), every),
        })
    }
}

pub enum Cmd {
    Need(Need),
    Changed,
}

enum How {
    Family(&'static Family),
    Standard(Vec<Gauge>),
    Unknown,
}
struct Held {
    slot: u8,
    name: String,
    kind: Kind,
    level: Level,
    since: Instant,
    asleep: bool,
}
struct Seen {
    path: String,
    at: Address,
    shape: Shape,
    how: How,
    name: String,
    asked: Option<Instant>,
    held: Vec<Held>,
}
impl Seen {
    fn look(path: String) -> Option<Self> {
        let at = address(&path);
        let device = Device::open(&path, Access::Look)?;
        let (shape, gauges) = device.shape()?;
        let port = Port { vendor: at.vendor, product: at.product, page: shape.page, usage: shape.usage, interface: at.interface, output: shape.output, feature: shape.feature };
        let how = match table::family(&port) {
            Some(f) => How::Family(f),
            None if gauges.is_empty() || shape.page == POWER_DEVICE || table::known(at.vendor, at.product) => How::Unknown,
            None => How::Standard(gauges),
        };
        let name = match &how {
            How::Family(f) => name(&device.product(), f.name),
            How::Standard(_) => name(&device.product(), ""),
            How::Unknown => String::new(),
        };
        Some(Self { path, at, shape, how, name, asked: None, held: vec![] })
    }
    fn is_pad(&self) -> bool {
        kind_of_usage(self.shape.page, self.shape.usage) == Kind::Gamepad
    }
    fn family(&self) -> Option<&'static Family> {
        match self.how {
            How::Family(f) => Some(f),
            _ => None,
        }
    }
    fn speaks_hidpp(&self) -> bool {
        self.family().is_some_and(|f| matches!(f.way, Way::Hidpp))
    }
    fn is_long(&self) -> bool {
        self.shape.output >= hidpp::LONG_REPORT
    }
    fn is_beside(&self, o: &Seen) -> bool {
        let stem = |s: &Seen| s.at.instance.rsplit_once('&').map(|(stem, _)| stem.to_owned());
        self.path != o.path && (self.at.vendor, self.at.product, self.at.interface) == (o.at.vendor, o.at.product, o.at.interface) && stem(self) == stem(o)
    }
    fn open(&self) -> Option<(Device, Shape)> {
        Some((Device::open(&self.path, Access::Talk)?, self.shape))
    }

    fn question(&self, partner: Option<&Seen>) -> Vec<(u8, Slot)> {
        if self.speaks_hidpp() {
            let (long, short) = if self.is_long() { (self.open(), partner.and_then(Self::open)) } else { (partner.and_then(Self::open), self.open()) };
            let line = Line { short, long };
            return hidpp::look(self.at.product, |call| line.call(call, ANSWER));
        }
        let told = self.level().map_or(Slot::Asleep, |level| Slot::Here { name: String::new(), kind: Kind::Other, level });
        vec![(ONLY_SLOT, told)]
    }
    fn level(&self) -> Option<Level> {
        match &self.how {
            How::Unknown => None,
            How::Family(f) => match f.way {
                Way::Hidpp => None,
                Way::Ask(all) => {
                    let only_features = all.iter().all(|q| matches!(q.by, By::Exchange(_)));
                    let device = Device::open(&self.path, if only_features { Access::Look } else { Access::Talk })?;
                    ask(all, |q| device.ask(&self.shape, ANSWER, q))
                }
                Way::Listen(read) => {
                    let r = Device::open(&self.path, Access::Listen)?.listen(&self.shape, ANSWER, read)?;
                    r.percent.map(|percent| Level { percent: Some(percent), charging: r.charging })
                }
            },
            How::Standard(gauges) => {
                let listen = self.is_pad();
                let device = Device::open(&self.path, if listen { Access::Listen } else { Access::Look })?;
                let percent = gauges.iter().find_map(|g| device.gauge(&self.shape, g, ANSWER, listen))?;
                Some(Level { percent: Some(percent), charging: false })
            }
        }
    }
    fn is_due(&self, now: Instant) -> bool {
        let rest = self.family().map_or(STANDARD_REST, |f| f.rest);
        !matches!(self.how, How::Unknown) && self.asked.is_none_or(|a| now.duration_since(a) >= rest)
    }
    fn hold(&mut self, now: Instant, told: Vec<(u8, Slot)>) {
        self.asked = Some(now);
        for (slot, told) in told {
            let before = self.held.iter().position(|h| h.slot == slot);
            match told {
                Slot::Here { name, kind, level } => {
                    let new = Held { slot, name, kind, level, since: now, asleep: false };
                    match before {
                        Some(i) => self.held[i] = new,
                        None => self.held.push(new),
                    }
                }
                Slot::Asleep => {
                    if let Some(i) = before {
                        self.held[i].asleep = true;
                    }
                }
                Slot::Gone => self.held.retain(|h| h.slot != slot),
            }
        }
        self.held.retain(|h| now.duration_since(h.since) <= REMEMBERED);
    }
}

#[derive(Default)]
struct Controllers {
    added: Option<i64>,
}
impl Controllers {
    fn list(&mut self, own: &Sender<Cmd>) -> windows::core::Result<Vec<Found>> {
        if self.added.is_none() {
            let own = own.clone();
            self.added = Some(RawGameController::RawGameControllerAdded(&EventHandler::new(move |_, _| {
                let _ = own.send(Cmd::Changed);
                Ok(())
            }))?);
        }
        Ok(RawGameController::RawGameControllers()?.into_iter().filter_map(|c| Self::read(&c).ok().flatten()).collect())
    }
    fn read(c: &RawGameController) -> windows::core::Result<Option<Found>> {
        let (vendor, product) = (c.HardwareVendorId()?, c.HardwareProductId()?);
        if table::known(vendor, product) {
            return Ok(None);
        }
        let report = c.TryGetBatteryReport()?;
        let status = report.Status()?;
        if status == BatteryStatus::NotPresent {
            return Ok(None);
        }
        let (left, full) = (report.RemainingCapacityInMilliwattHours()?.Value()?, report.FullChargeCapacityInMilliwattHours()?.Value()?);
        let reading = pads::reported(vendor, product, left, full, status == BatteryStatus::Charging);
        let Some((percent, charging)) = reading.and_then(|r| Some((r.percent?, r.charging))) else { return Ok(None) };
        let charge = Charge {
            id: format!("{vendor:04x}:{product:04x}:{}", c.NonRoamableId()?),
            name: name(&c.DisplayName()?.to_string(), ""),
            kind: Kind::Gamepad,
            percent: Some(percent),
            charging,
            ..Charge::default()
        };
        Ok(Some(Found { charge, vendor, product, source: Source::Controller, bluetooth: false, asleep: false, family: None }))
    }
}
impl Drop for Controllers {
    fn drop(&mut self) {
        if let Some(token) = self.added {
            let _ = RawGameController::RemoveRawGameControllerAdded(token);
        }
    }
}

#[derive(Default)]
struct Devices {
    seen: Vec<Seen>,
    controllers: Controllers,
}
impl Devices {
    fn scan(&mut self) {
        let paths = interfaces();
        self.seen.retain(|s| paths.contains(&s.path));
        for path in paths {
            if !self.seen.iter().any(|s| s.path == path) {
                self.seen.extend(Seen::look(path));
            }
        }
    }
    fn kind(&self, s: &Seen) -> Kind {
        if let Some(f) = s.family().filter(|f| f.kind != Kind::Other) {
            return f.kind;
        }
        let known = |o: &&Seen| (o.at.vendor, o.at.product) == (s.at.vendor, s.at.product) && kind_of_usage(o.shape.page, o.shape.usage) != Kind::Other;
        self.seen.iter().filter(known).min_by_key(|o| o.at.interface).map_or(Kind::Other, |o| kind_of_usage(o.shape.page, o.shape.usage))
    }
    fn kind_on_bluetooth(&self, d: &bluetooth::Paired) -> Kind {
        if d.kind != Kind::Other {
            return d.kind;
        }
        let parts = self.seen.iter().filter(|s| s.at.bluetooth && belongs(&s.path, &d.id));
        parts.map(|s| (&s.path, kind_of_usage(s.shape.page, s.shape.usage))).filter(|(_, kind)| *kind != Kind::Other).min_by_key(|(path, _)| *path).map_or(Kind::Other, |(_, kind)| kind)
    }
    fn refresh(&mut self, now: Instant) {
        for i in 0..self.seen.len() {
            let s = &self.seen[i];
            if !s.is_due(now) {
                continue;
            }
            let partner = self.seen.iter().find(|o| s.speaks_hidpp() && o.speaks_hidpp() && o.is_beside(s) && o.is_long() != s.is_long());
            if s.is_long() && partner.is_some() {
                continue;
            }
            let told = s.question(partner);
            self.seen[i].hold(now, told);
        }
    }
    fn found<'a>(&'a self, s: &'a Seen) -> impl Iterator<Item = Found> + 'a {
        s.held.iter().map(move |h| {
            let Address { vendor, product, ref instance, bluetooth, .. } = s.at;
            let slot = if h.slot == ONLY_SLOT { String::new() } else { format!(":{}", h.slot) };
            let charge = Charge {
                id: format!("{vendor:04x}:{product:04x}:{instance}{slot}"),
                name: if h.name.is_empty() { s.name.clone() } else { h.name.clone() },
                kind: if h.kind == Kind::Other { self.kind(s) } else { h.kind },
                percent: h.level.percent,
                charging: h.level.charging,
                only_bluetooth: s.family().is_some_and(|f| f.only_bluetooth),
            };
            let source = if s.family().is_some() { Source::Family } else { Source::Standard };
            Found { charge, vendor, product, source, bluetooth, asleep: h.asleep, family: s.family() }
        })
    }
    fn round(&mut self, now: Instant, own: &Sender<Cmd>) -> Vec<Charge> {
        self.scan();
        self.refresh(now);
        let mut all: Vec<Found> = self.seen.iter().flat_map(|s| self.found(s)).collect();
        all.extend(bluetooth::paired().into_iter().filter(|d| d.connected).filter_map(|d| {
            let charge = Charge { kind: self.kind_on_bluetooth(&d), name: name(&d.name, &d.name), id: d.id, percent: Some(d.battery?), ..Charge::default() };
            Some(Found { charge, vendor: d.vendor, product: d.product, source: Source::Windows, bluetooth: true, asleep: false, family: None })
        }));
        if self.seen.iter().any(|s| s.is_pad() && !table::known(s.at.vendor, s.at.product)) {
            all.extend(self.controllers.list(own).unwrap_or_default());
        }
        once(all)
    }
}

fn next(rx: &Receiver<Cmd>, due: Option<Instant>) -> Result<Cmd, RecvTimeoutError> {
    match due {
        Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
        None => rx.recv().map_err(RecvTimeoutError::from),
    }
}

fn run(rx: &Receiver<Cmd>, own: &Sender<Cmd>, post: &Post<Vec<Charge>>) {
    let mut need = Need::Nothing;
    let mut watch = None;
    let mut devices = Devices::default();
    let mut told = vec![];
    let mut last: Option<Instant> = None;
    let mut due: Option<Instant> = None;
    loop {
        match next(rx, due) {
            Ok(Cmd::Need(new)) if new == need => {}
            Ok(Cmd::Need(new)) => {
                due = new.due(need, last, Instant::now());
                need = new;
                if need == Need::Nothing {
                    watch = None;
                } else if watch.is_none() {
                    let own = own.clone();
                    watch = Watch::start(move || {
                        let _ = own.send(Cmd::Changed);
                    });
                }
            }
            Ok(Cmd::Changed) => {
                let now = Instant::now();
                let soon = last.map_or(now, |l| l + BETWEEN_CHANGES).max(now + SETTLE);
                due = due.map(|d| d.min(soon));
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                let list = devices.round(now, own);
                last = Some(now);
                due = need.every().map(|every| now + every);
                if list != told {
                    told.clone_from(&list);
                    post(list);
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub fn start(post: Post<Vec<Charge>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("charge", move || run(&rx, &own, &post));
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_opened_panel_asks_at_once_and_a_closed_one_waits() {
        let last = Instant::now();
        let later = last + Duration::from_secs(120);
        assert_eq!(Need::Opened.due(Need::OnScreen, Some(last), later), Some(later));
        assert_eq!(Need::OnScreen.due(Need::Opened, Some(last), later), Some(last + ON_SCREEN));
        assert_eq!(Need::Warnings.due(Need::OnScreen, Some(last), later), Some(last + IN_BACKGROUND));
        assert_eq!(Need::Warnings.due(Need::Nothing, None, later), Some(later));
        assert_eq!(Need::Nothing.due(Need::Opened, Some(last), later), None);
    }
}
