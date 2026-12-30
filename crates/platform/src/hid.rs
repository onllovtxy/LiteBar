use smooth_core::charge::family::{By, Question, Reading};
use smooth_core::charge::hidpp::{Answer, Call};
use smooth_core::charge::list::scaled;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

const IOCTL_HID_SET_FEATURE: u32 = 0xb0191;
const IOCTL_HID_GET_FEATURE: u32 = 0xb0192;
const IOCTL_HID_GET_INPUT_REPORT: u32 = 0xb01a2;
const LONGEST_NAME: usize = 127;
const LIST_TRIES: usize = 4;
const EXCHANGE_WAITS: u32 = 4;
const TURN: Duration = Duration::from_millis(10);
const PAUSE: Duration = Duration::from_millis(1);

pub fn interfaces() -> Vec<String> {
    for _ in 0..LIST_TRIES {
        let mut len = 0;
        let mut list;
        let answer = unsafe {
            if CM_Get_Device_Interface_List_SizeW(&mut len, &GUID_DEVINTERFACE_HID, None, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                return vec![];
            }
            list = vec![0u16; len as usize];
            CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, None, &mut list, CM_GET_DEVICE_INTERFACE_LIST_PRESENT)
        };
        match answer {
            CR_SUCCESS => return list.split(|c| *c == 0).filter(|p| !p.is_empty()).map(String::from_utf16_lossy).collect(),
            CR_BUFFER_SMALL => {}
            _ => break,
        }
    }
    vec![]
}

type Told = Box<dyn Fn() + Send + Sync>;
pub struct Watch {
    handle: HCMNOTIFICATION,
    _told: Box<Told>,
}
impl Watch {
    pub fn start(told: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        unsafe extern "system" fn call(_: HCMNOTIFICATION, told: *const core::ffi::c_void, action: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
            if action == CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL || action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL {
                unsafe { (*told.cast::<Told>())() };
            }
            ERROR_SUCCESS.0
        }
        let told: Box<Told> = Box::new(Box::new(told));
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 { DeviceInterface: CM_NOTIFY_FILTER_0_0 { ClassGuid: GUID_DEVINTERFACE_HID } },
            ..Default::default()
        };
        let mut handle = HCMNOTIFICATION::default();
        let answer = unsafe { CM_Register_Notification(&filter, Some((&raw const *told).cast()), Some(call), &mut handle) };
        if answer == CR_SUCCESS {
            Some(Self { handle, _told: told })
        } else {
            None
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe { CM_Unregister_Notification(self.handle) };
    }
}

struct Layout(std::num::NonZeroIsize);
impl Layout {
    // Only take ownership on success. then_some would eagerly drop a
    // temporary even on failure, calling hid.dll with an invalid pointer.
    fn checked(ok: bool, p: PHIDP_PREPARSED_DATA) -> Option<Self> {
        if !ok {
            return None;
        }
        std::num::NonZeroIsize::new(p.0).map(Self)
    }
    fn raw(&self) -> PHIDP_PREPARSED_DATA {
        PHIDP_PREPARSED_DATA(self.0.get())
    }
}
#[test]
fn invalid_hid_layouts_are_never_owned() {
    assert!(Layout::checked(false, PHIDP_PREPARSED_DATA::default()).is_none());
    assert!(Layout::checked(true, PHIDP_PREPARSED_DATA::default()).is_none());
    assert!(Layout::checked(false, PHIDP_PREPARSED_DATA(1)).is_none());
}

#[test]
#[ignore = "enumerates local HID descriptors without sending reports"]
fn local_hid_descriptors() {
    let mut seen = 0;
    let mut skipped = 0;
    for path in interfaces() {
        if let Some(d) = Device::open(&path, Access::Look) {
            seen += 1;
            if d.shape().is_none() {
                skipped += 1;
            }
        }
    }
    println!("opened={seen} skipped={skipped}");
    assert!(seen > 0);
}
impl Drop for Layout {
    fn drop(&mut self) {
        unsafe { HidD_FreePreparsedData(self.raw()) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Look,
    Listen,
    Talk,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub page: u16,
    pub usage: u16,
    pub input: usize,
    pub output: usize,
    pub feature: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Gauge {
    page: u16,
    usage: u16,
    report: u8,
    feature: bool,
    min: i32,
    max: i32,
}
const GAUGES: [(u16, u16); 2] = [(0x06, 0x20), (0x85, 0x66)];

pub struct Device {
    file: Owned<HANDLE>,
    done: Owned<HANDLE>,
}
impl Device {
    pub fn open(path: &str, access: Access) -> Option<Self> {
        let rights = match access {
            Access::Look => 0,
            Access::Listen => GENERIC_READ.0,
            Access::Talk => GENERIC_READ.0 | GENERIC_WRITE.0,
        };
        unsafe {
            let file = CreateFileW(&HSTRING::from(path), rights, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            let file = Owned::new(file);
            let done = Owned::new(CreateEventW(None, true, false, None).ok()?);
            Some(Self { file, done })
        }
    }

    fn finish(&self, until: Instant, start: impl FnOnce(*mut OVERLAPPED) -> Result<()>) -> Option<usize> {
        let mut job = OVERLAPPED { hEvent: *self.done, ..Default::default() };
        let job: *mut OVERLAPPED = &mut job;
        let mut n = 0;
        unsafe {
            ResetEvent(*self.done).ok()?;
            if let Err(e) = start(job) {
                if e.code() != ERROR_IO_PENDING.to_hresult() {
                    return None;
                }
            }
            let left = until.saturating_duration_since(Instant::now()).as_millis() as u32;
            if WaitForSingleObject(*self.done, left) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(*self.file, Some(job));
            }
            GetOverlappedResult(*self.file, job, &mut n, true).ok()?;
        }
        Some(n as usize)
    }
    fn control(&self, code: u32, report: &mut [u8], sends: bool, until: Instant) -> Option<usize> {
        let (at, len) = (report.as_mut_ptr(), report.len() as u32);
        let (sent, got) = if sends { ((Some(at as _), len), (None, 0)) } else { ((None, 0), (Some(at as _), len)) };
        self.finish(until, |job| unsafe { DeviceIoControl(*self.file, code, sent.0, sent.1, got.0, got.1, None, Some(job)) })
    }

    fn hear<T>(&self, len: usize, until: Instant, read: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        let mut b = vec![0; len];
        while len > 0 && Instant::now() < until {
            let n = self.finish(until, |job| unsafe { ReadFile(*self.file, Some(&mut b), None, Some(job)) })?;
            let told = b.get(..n).and_then(&read);
            if told.is_some() {
                return told;
            }
        }
        None
    }
    pub fn listen(&self, shape: &Shape, time: Duration, read: fn(&[u8]) -> Option<Reading>) -> Option<Reading> {
        self.hear(shape.input, Instant::now() + time, read)
    }
    pub fn ask(&self, shape: &Shape, time: Duration, q: &Question) -> Option<Reading> {
        let until = Instant::now() + time;
        match q.by {
            By::Exchange(wait) => return self.exchange(shape, wait, q),
            By::Output => {
                let b = q.packet(shape.output)?;
                self.finish(until, |job| unsafe { WriteFile(*self.file, Some(&b), None, Some(job)) })?;
            }
            By::Feature => {
                self.control(IOCTL_HID_SET_FEATURE, &mut q.packet(shape.feature)?, true, until)?;
            }
        }
        self.hear(shape.input, until, |b| q.read(b))
    }

    fn exchange(&self, shape: &Shape, wait: Duration, q: &Question) -> Option<Reading> {
        let until = Instant::now() + wait * EXCHANGE_WAITS;
        self.control(IOCTL_HID_SET_FEATURE, &mut q.packet(shape.feature)?, true, until)?;
        while Instant::now() < until {
            std::thread::sleep(wait);
            let mut b = vec![0; shape.feature];
            *b.first_mut()? = *q.ask.first()?;
            let n = self.control(IOCTL_HID_GET_FEATURE, &mut b, false, until + wait)?;
            let told = b.get(..n).and_then(|b| q.read(b));
            if told.is_some() {
                return told;
            }
        }
        None
    }

    pub fn product(&self) -> String {
        let mut b = [0u16; LONGEST_NAME];
        let told = unsafe { HidD_GetProductString(*self.file, b.as_mut_ptr().cast(), size_of_val(&b) as u32) };
        if told {
            crate::util::text(&b)
        } else {
            String::new()
        }
    }
    fn layout(&self) -> Option<Layout> {
        let mut p = PHIDP_PREPARSED_DATA::default();
        let ok = unsafe { HidD_GetPreparsedData(*self.file, &mut p) };
        Layout::checked(ok, p)
    }
    pub fn shape(&self) -> Option<(Shape, Vec<Gauge>)> {
        let layout = self.layout()?;
        let mut c = HIDP_CAPS::default();
        if unsafe { HidP_GetCaps(layout.raw(), &mut c) } != HIDP_STATUS_SUCCESS {
            return None;
        }
        let shape = Shape { page: c.UsagePage, usage: c.Usage, input: c.InputReportByteLength.into(), output: c.OutputReportByteLength.into(), feature: c.FeatureReportByteLength.into() };
        let mut found = gauges(&layout, HidP_Input, c.NumberInputValueCaps);
        found.extend(gauges(&layout, HidP_Feature, c.NumberFeatureValueCaps));
        Some((shape, found))
    }
    pub fn gauge(&self, shape: &Shape, g: &Gauge, time: Duration, listen: bool) -> Option<u8> {
        let until = Instant::now() + time;
        let layout = self.layout()?;
        let (kind, code, len) = if g.feature { (HidP_Feature, IOCTL_HID_GET_FEATURE, shape.feature) } else { (HidP_Input, IOCTL_HID_GET_INPUT_REPORT, shape.input) };
        let read = |b: &[u8]| {
            let mut v = 0;
            let ok = b.len() == len && b.first() == Some(&g.report) && unsafe { HidP_GetUsageValue(kind, g.page, None, g.usage, &mut v, layout.raw(), b) } == HIDP_STATUS_SUCCESS;
            ok.then(|| scaled(v, g.min, g.max)).flatten()
        };
        if listen {
            return if g.feature { None } else { self.hear(len, until, read) };
        }
        let mut b = vec![0; len];
        *b.first_mut()? = g.report;
        self.control(code, &mut b, false, until)?;
        read(&b)
    }
}

fn gauges(layout: &Layout, kind: HIDP_REPORT_TYPE, mut count: u16) -> Vec<Gauge> {
    let mut all = vec![HIDP_VALUE_CAPS::default(); count.into()];
    if count == 0 || unsafe { HidP_GetValueCaps(kind, all.as_mut_ptr(), &mut count, layout.raw()) } != HIDP_STATUS_SUCCESS {
        return vec![];
    }
    all.truncate(count.into());
    all.iter()
        .filter_map(|c| {
            let (from, to) = unsafe {
                if c.IsRange {
                    (c.Anonymous.Range.UsageMin, c.Anonymous.Range.UsageMax)
                } else {
                    (c.Anonymous.NotRange.Usage, c.Anonymous.NotRange.Usage)
                }
            };
            let (page, usage) = *GAUGES.iter().find(|(page, usage)| *page == c.UsagePage && (from..=to).contains(usage))?;
            Some(Gauge { page, usage, report: c.ReportID, feature: kind == HidP_Feature, min: c.LogicalMin, max: c.LogicalMax })
        })
        .collect()
}

pub struct Line {
    pub short: Option<(Device, Shape)>,
    pub long: Option<(Device, Shape)>,
}
impl Line {
    pub fn call(&self, call: &Call, time: Duration) -> Option<Answer> {
        let until = Instant::now() + time;
        let by_long = !call.needs_short() && self.long.is_some();
        let (device, shape) = if by_long { self.long.as_ref()? } else { self.short.as_ref()? };
        let mut b = call.packet(by_long);
        if b.len() > shape.output {
            return None;
        }
        b.resize(shape.output, 0);
        device.finish(until, |job| unsafe { WriteFile(*device.file, Some(&b), None, Some(job)) })?;
        while Instant::now() < until {
            for (device, shape) in self.long.iter().chain(&self.short) {
                let told = device.hear(shape.input, Instant::now() + TURN, |b| call.read(b));
                if told.is_some() {
                    return told;
                }
            }
            std::thread::sleep(PAUSE);
        }
        None
    }
}
