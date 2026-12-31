//! Volume, outputs, per-app volume, and the live levels behind the music animation.
#![allow(non_snake_case)] // for `IPolicyConfig`, whose names are not ours
use crate::util::{process_path, take};
use crate::Post;
use smooth_core::hush::{out, Hush};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::{E_ACCESSDENIED, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub headphones: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Program path, or empty for system sounds.
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Sound {
    pub volume: f32,
    pub muted: bool,
    /// Whether all microphones are muted; `None` when there is none, or nobody has asked yet.
    pub quiet: Option<bool>,
    /// Id of the output in use; empty when there is none.
    pub device: String,
    pub devices: Vec<Device>,
    pub sessions: Vec<Session>,
    /// The program that `SessionStep` was just for, and how loud it is now.
    pub stepped: Option<(String, f32)>,
}
impl Sound {
    /// The mixer groups by executable on the default output. A paused session is
    /// usable, but neither system sounds nor another active player is a fallback.
    pub fn player_session(&self, source: &str, windows: &[crate::wins::Win]) -> Option<&Session> {
        if source.trim().is_empty() {
            return None;
        }
        let mut owners = windows.iter().filter(|w| w.aumid.eq_ignore_ascii_case(source));
        let path = if source.contains(['\\', '/']) {
            Some(source)
        } else if let Some(first) = owners.next() {
            if first.exe.is_empty() || owners.any(|w| !w.exe.eq_ignore_ascii_case(&first.exe)) {
                return None;
            }
            Some(first.exe.as_str())
        } else {
            None
        };
        // Without an owning window, accept only a complete executable name,
        // stem or known media id. Partial brand matches are unsafe for writes.
        let aliases = [("NetEase.CloudMusic", "cloudmusic.exe"), ("GoogleChrome", "chrome.exe"), ("MicrosoftEdge", "msedge.exe"), ("Mozilla.Firefox", "firefox.exe")];
        let name = aliases.iter().find(|(id, _)| source.eq_ignore_ascii_case(id)).map_or(source, |(_, exe)| *exe);
        let mut matches = self.sessions.iter().filter(|s| {
            if s.exe.is_empty() {
                return false;
            }
            if let Some(path) = path {
                return s.exe.eq_ignore_ascii_case(path);
            }
            let file = s.exe.rsplit(['\\', '/']).next().unwrap_or_default();
            file.eq_ignore_ascii_case(name) || file.rsplit_once('.').is_some_and(|(stem, ext)| ext.eq_ignore_ascii_case("exe") && stem.eq_ignore_ascii_case(name))
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    }
}
#[derive(Clone, Debug)]
pub enum Cmd {
    Refresh,
    Volume(f32),
    /// Change by hundredths.
    Step(i32),
    /// Let hear how loud it is now.
    Chime,
    ToggleMute,
    Device(String),
    Session(String, f32),
    /// Change the volume of one app by hundredths.
    SessionStep(String, i32),
    SessionMute(String, bool),
    /// Keep the per-app list fresh; only while someone is looking at it.
    Watch(bool),
    /// The same for the microphones.
    WatchMicrophones(bool),
    /// Mute every microphone, or let them hear again.
    MuteMicrophones(bool),
}

#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn a(&self) -> HRESULT;
    fn b(&self) -> HRESULT;
    fn c(&self) -> HRESULT;
    fn d(&self) -> HRESULT;
    fn e(&self) -> HRESULT;
    fn f(&self) -> HRESULT;
    fn g(&self) -> HRESULT;
    fn h(&self) -> HRESULT;
    fn i(&self) -> HRESULT;
    fn j(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
}
const POLICY: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

#[implement(IAudioEndpointVolumeCallback, IMMNotificationClient, IAudioSessionNotification, IAudioSessionEvents)]
struct Listener(Box<dyn Fn()>);
impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        self.0();
        Ok(())
    }
}
impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}
impl IAudioSessionNotification_Impl for Listener_Impl {
    fn OnSessionCreated(&self, _: Ref<IAudioSessionControl>) -> Result<()> {
        self.0();
        Ok(())
    }
}
impl IAudioSessionEvents_Impl for Listener_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0();
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}
fn devices(e: &IMMDeviceEnumerator) -> Result<Vec<Device>> {
    unsafe {
        let c = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut out = vec![];
        for i in 0..c.GetCount()? {
            let d = c.Item(i)?;
            let p = d.OpenPropertyStore(STGM_READ)?;
            let key = PROPERTYKEY { fmtid: DEVPKEY_Device_FriendlyName.fmtid, pid: DEVPKEY_Device_FriendlyName.pid };
            let form = p.GetValue(&PKEY_AudioEndpoint_FormFactor).ok().and_then(|v| u32::try_from(&v).ok()).unwrap_or(1);
            out.push(Device { id: take(d.GetId()?), name: p.GetValue(&key)?.to_string(), headphones: matches!(form as i32, 3 | 5) });
        }
        Ok(out)
    }
}

/// The microphones that are there. This does not listen to any of them.
fn microphones(e: &IMMDeviceEnumerator) -> Result<Vec<(String, IMMDevice)>> {
    unsafe {
        let c = e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        (0..c.GetCount()?).map(|i| c.Item(i).and_then(|d| Ok((take(d.GetId()?), d)))).collect()
    }
}

type Control = (IAudioSessionControl2, ISimpleAudioVolume, String);
fn controls(d: &IMMDevice) -> Result<Vec<Control>> {
    controls_of(&unsafe { d.Activate(CLSCTX_ALL, None)? })
}
fn controls_of(m: &IAudioSessionManager2) -> Result<Vec<Control>> {
    unsafe {
        let l = m.GetSessionEnumerator()?;
        let mut out = vec![];
        for i in 0..l.GetCount()? {
            let c: IAudioSessionControl2 = l.GetSession(i)?.cast()?;
            if c.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let exe = if c.IsSystemSoundsSession().0 == 0 { String::new() } else { c.GetProcessId().ok().and_then(process_path).unwrap_or_default() };
            if exe.is_empty() && c.IsSystemSoundsSession().0 != 0 {
                continue;
            }
            let v = c.cast()?;
            out.push((c, v, exe));
        }
        Ok(out)
    }
}
pub(crate) struct MusicOutput {
    pub pid: u32,
    pub exe: String,
    pub active: bool,
    pub signal: Option<bool>,
}

/// Read one level from this session's mixer meter. Mute and zero app volume
/// make a low reading ambiguous; neither is a pause command.
fn signal(c: &IAudioSessionControl2, v: &ISimpleAudioVolume) -> Option<bool> {
    unsafe {
        if v.GetMute().ok()?.as_bool() || v.GetMasterVolume().ok()? <= 0.0 {
            return None;
        }
        Some(c.cast::<IAudioMeterInformation>().ok()?.GetPeakValue().ok()? > 0.0)
    }
}

/// Scan all playback endpoints: a music player can use a non-default device.
pub(crate) fn music_outputs(accept: impl Fn(&str) -> bool, meter: impl Fn(&str) -> bool) -> Result<Vec<MusicOutput>> {
    let mut out = Vec::new();
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let Ok(d) = devices.Item(i) else { continue };
            for (c, v, exe) in controls(&d).unwrap_or_default() {
                if !accept(&exe) {
                    continue;
                }
                let Ok(pid) = c.GetProcessId() else { continue };
                let active = c.GetState().is_ok_and(|x| x == AudioSessionStateActive);
                let signal = if active && meter(&exe) { signal(&c, &v) } else { None };
                out.push(MusicOutput { pid, exe, active, signal });
            }
        }
    }
    Ok(out)
}
fn sessions(d: &IMMDevice) -> Vec<Session> {
    let mut out: Vec<Session> = vec![];
    for (c, v, exe) in controls(d).unwrap_or_default() {
        unsafe {
            let s = Session { exe, volume: v.GetMasterVolume().unwrap_or(1.0), muted: v.GetMute().is_ok_and(|m| m.as_bool()), playing: c.GetState().is_ok_and(|s| s == AudioSessionStateActive) };
            match out.iter_mut().find(|o| o.exe == s.exe) {
                Some(o) => o.playing |= s.playing,
                None => out.push(s),
            }
        }
    }
    out.sort_by_key(|s| (s.exe.is_empty(), !s.playing, s.exe.to_lowercase()));
    out
}

/// Tracks which programs use a microphone.
pub struct Ears {
    e: IMMDeviceEnumerator,
    listener: ComObject<Listener>,
    /// Our event subscriptions. Must be kept alive, and renewed on each call to `recording`.
    held: Vec<(IAudioSessionManager2, Vec<Control>)>,
    /// Microphones Windows or a security program keeps from us. Some ask the user every time, so they are left alone
    /// until they are plugged in anew.
    refused: Vec<String>,
}
impl Ears {
    /// `changed` is called on other threads and must return at once. After it, ask `recording` again.
    pub fn new(changed: impl Fn() + 'static) -> Result<Ears> {
        let ears = Ears { e: enumerator()?, listener: ComObject::new(Listener(Box::new(changed))), held: vec![], refused: vec![] };
        unsafe { ears.e.RegisterEndpointNotificationCallback(&ears.listener.to_interface::<IMMNotificationClient>())? };
        Ok(ears)
    }
    /// Register before reading so we don't miss any events.
    pub fn recording(&mut self) -> Vec<String> {
        let (on_new, on_state): (IAudioSessionNotification, IAudioSessionEvents) = (self.listener.to_interface(), self.listener.to_interface());
        let mut out = vec![];
        unsafe {
            for (m, list) in self.held.drain(..) {
                let _ = m.UnregisterSessionNotification(&on_new);
                list.iter().for_each(|c| drop(c.0.UnregisterAudioSessionNotification(&on_state)));
            }
            let Ok(all) = self.e.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return out };
            let all: Vec<_> = (0..all.GetCount().unwrap_or(0)).filter_map(|i| all.Item(i).ok()).filter_map(|d| Some((d.GetId().map(take).ok()?, d))).collect();
            self.refused.retain(|r| all.iter().any(|d| d.0 == *r));
            for (id, d) in all {
                if self.refused.contains(&id) {
                    continue;
                }
                let m = match d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                    Ok(m) => m,
                    Err(e) => {
                        if e.code() == E_ACCESSDENIED {
                            self.refused.push(id);
                        }
                        continue;
                    }
                };
                let _ = m.RegisterSessionNotification(&on_new);
                // Windows only reports new sessions after the existing ones have been counted, which this does.
                let list = controls_of(&m).unwrap_or_default();
                for (c, _, exe) in &list {
                    let _ = c.RegisterAudioSessionNotification(&on_state);
                    if !exe.is_empty() && c.GetState().is_ok_and(|s| s == AudioSessionStateActive) {
                        out.push(exe.clone());
                    }
                }
                self.held.push((m, list));
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// The sound Windows plays for a new volume. Whoever has chosen none there hears none.
fn chime() {
    let _ = unsafe { PlaySoundW(w!("SystemDefault"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM) };
}
/// Ring like the alarm clock of Windows, for a few seconds or until told to stop.
pub fn ring(on: bool) {
    let file = HSTRING::from(crate::util::system("..\\Media\\Alarm01.wav"));
    let _ = unsafe {
        if on {
            PlaySoundW(&file, None, SND_FILENAME | SND_ASYNC)
        } else {
            PlaySoundW(None, None, SND_PURGE)
        }
    };
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Sound>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("sound", move || unsafe {
        let Ok(e) = enumerator() else { return };
        let refresh = || {
            let own = own.clone();
            Listener(Box::new(move || drop(own.send(Cmd::Refresh))))
        };
        let on_volume: IAudioEndpointVolumeCallback = refresh().into();
        let on_device: IMMNotificationClient = refresh().into();
        let _ = e.RegisterEndpointNotificationCallback(&on_device);
        let mut open: Option<(IMMDevice, IAudioEndpointVolume, String)> = None;
        let mut last = Sound::default();
        let mut watch = false;
        let mut listen = false;
        let mut inputs: Vec<(String, IAudioEndpointVolume)> = vec![];
        let mut hush = Hush::default();
        let mut next = Cmd::Refresh;
        // Taken from the queue, but not yet its turn.
        let mut kept = None;
        loop {
            let current = e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok();
            let id = current.as_ref().and_then(|d| d.GetId().ok()).map(take).unwrap_or_default();
            if open.as_ref().map_or("", |o| o.2.as_str()) != id {
                if let Some(o) = open.take() {
                    let _ = o.1.UnregisterControlChangeNotify(&on_volume);
                }
                if let Some(d) = current {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_volume);
                        open = Some((d, v, id.clone()));
                    }
                }
            }
            let mut stepped = None;
            if let Some((d, v, _)) = &open {
                match &next {
                    Cmd::Volume(x) => {
                        let x = x.clamp(0.0, 1.0);
                        let mute = x <= 0.005;
                        let _ = v.SetMasterVolumeLevelScalar(if mute { 0.0 } else { x }, std::ptr::null());
                        let _ = v.SetMute(mute, std::ptr::null());
                    }
                    Cmd::Step(n) => {
                        let now = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                        let x = ((now * 100.0).round() + *n as f32).clamp(0.0, 100.0) / 100.0;
                        let mute = x <= 0.005;
                        let _ = v.SetMasterVolumeLevelScalar(if mute { 0.0 } else { x }, std::ptr::null());
                        let _ = v.SetMute(mute, std::ptr::null());
                    }
                    Cmd::Chime => {
                        if v.GetMute().is_ok_and(|m| !m.as_bool()) {
                            chime();
                        }
                    }
                    Cmd::ToggleMute => {
                        let m = v.GetMute().is_ok_and(|m| m.as_bool());
                        let _ = v.SetMute(!m, std::ptr::null());
                    }
                    Cmd::Session(exe, x) => {
                        let x = x.clamp(0.0, 1.0);
                        let mute = x <= 0.005;
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMasterVolume(if mute { 0.0 } else { x }, std::ptr::null());
                            let _ = s.SetMute(mute, std::ptr::null());
                        }
                    }
                    Cmd::SessionStep(exe, n) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2 == *exe) {
                            let x = ((s.GetMasterVolume().unwrap_or(1.0) * 100.0).round() + *n as f32).clamp(0.0, 100.0) / 100.0;
                            let mute = x <= 0.005;
                            let _ = s.SetMasterVolume(if mute { 0.0 } else { x }, std::ptr::null());
                            let _ = s.SetMute(mute, std::ptr::null());
                            stepped = Some((exe.clone(), x));
                        }
                    }
                    Cmd::SessionMute(exe, m) => {
                        for (_, s, _) in controls(d).unwrap_or_default().iter().filter(|c| c.2 == *exe) {
                            let _ = s.SetMute(*m, std::ptr::null());
                        }
                    }
                    _ => {}
                }
            }
            match &next {
                Cmd::Device(id) => {
                    if let Ok(p) = CoCreateInstance::<_, IPolicyConfig>(&POLICY, None, CLSCTX_ALL) {
                        let id = HSTRING::from(id);
                        for role in [eConsole, eMultimedia, eCommunications] {
                            let _ = p.SetDefaultEndpoint(PCWSTR(id.as_ptr()), role).ok();
                        }
                    }
                }
                Cmd::Watch(w) => watch = *w,
                Cmd::WatchMicrophones(w) => listen = *w,
                _ => {}
            }
            let there = if listen { microphones(&e).unwrap_or_default() } else { vec![] };
            if !there.iter().map(|m| &m.0).eq(inputs.iter().map(|m| &m.0)) {
                for (_, v) in inputs.drain(..) {
                    let _ = v.UnregisterControlChangeNotify(&on_volume);
                }
                for (id, d) in there {
                    if let Ok(v) = d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let _ = v.RegisterControlChangeNotify(&on_volume);
                        inputs.push((id, v));
                    }
                }
            }
            let muted = || -> Vec<(String, bool)> { inputs.iter().map(|(id, v)| (id.clone(), v.GetMute().is_ok_and(|m| m.as_bool()))).collect() };
            if let Cmd::MuteMicrophones(mute) = &next {
                let list = hush.set(&muted(), *mute);
                for (_, v) in inputs.iter().filter(|m| list.contains(&m.0)) {
                    let _ = v.SetMute(*mute, std::ptr::null());
                }
            }
            let quiet = if listen { out(&muted()) } else { last.quiet };
            let mut now = Sound { device: id, devices: devices(&e).unwrap_or_default(), quiet, stepped, ..Default::default() };
            if let Some((d, v, _)) = &open {
                now.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                now.muted = v.GetMute().is_ok_and(|m| m.as_bool());
                if watch {
                    now.sessions = sessions(d);
                }
            }
            if now != last {
                last = now.clone();
                post(now);
            }
            next = match kept.take() {
                Some(c) => c,
                None => match if watch { rx.recv_timeout(Duration::from_millis(900)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } {
                    Ok(c) => c,
                    Err(RecvTimeoutError::Timeout) => Cmd::Refresh,
                    Err(_) => break,
                },
            };
            // A dragged slider sends many values; only the latest matters.
            while let Ok(c) = rx.try_recv() {
                match (&next, &c) {
                    (_, Cmd::Refresh) => {}
                    (Cmd::Refresh, _) | (Cmd::Volume(_), Cmd::Volume(_)) => next = c,
                    (Cmd::Session(a, _), Cmd::Session(b, _)) if a == b => next = c,
                    (Cmd::Step(a), Cmd::Step(b)) => next = Cmd::Step(a + b),
                    (Cmd::SessionStep(a, m), Cmd::SessionStep(b, n)) if a == b => next = Cmd::SessionStep(b.clone(), m + n),
                    _ => {
                        kept = Some(c);
                        break;
                    }
                }
            }
        }
        let _ = e.UnregisterEndpointNotificationCallback(&on_device);
    });
    tx
}
pub const BANDS: usize = 5;
static LISTENING: AtomicU32 = AtomicU32::new(0);

/// Match the media identity to the process that actually owns the audio
/// session, which may be a browser's audio service rather than its UI.
fn matches_player(source: &str, exe: &str) -> bool {
    if source.is_empty() || exe.is_empty() {
        return false;
    }
    if source.eq_ignore_ascii_case(exe) {
        return true;
    }
    if source.contains(['\\', '/']) {
        return false;
    }
    let stem = crate::util::file_stem(exe).to_ascii_lowercase();
    let id = source.to_ascii_lowercase();
    if id == stem || id == format!("{stem}.exe") {
        return true;
    }
    match stem.as_str() {
        "chrome" => id == "googlechrome" || id.starts_with("chrome."),
        "msedge" => id == "microsoftedge" || id.starts_with("msedge.") || id.starts_with("microsoft.microsoftedge_"),
        "firefox" => id.starts_with("mozilla.firefox"),
        "cloudmusic" => id.contains("cloudmusic"),
        "spotify" => id.starts_with("spotify"),
        "qqmusic" => id.contains("qqmusic"),
        _ => false,
    }
}
fn player_pid(source: &str) -> Option<u32> {
    let mut matches = Vec::new();
    for MusicOutput { pid, exe, active, .. } in music_outputs(|_| true, |_| false).ok()? {
        if pid != 0 && active && (matches_player(source, &exe) || crate::wins::process_aumid(pid).is_some_and(|s| !s.is_empty() && source.eq_ignore_ascii_case(&s))) {
            matches.push(pid);
        }
    }
    matches.sort_unstable();
    matches.dedup();
    // Do not guess between unrelated profiles, or fall back to the system mix.
    if matches.len() == 1 {
        matches.pop()
    } else {
        None
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
fn process_client(pid: u32) -> Result<IAudioClient> {
    use std::mem::ManuallyDrop;
    use windows::Win32::System::Com::StructuredStorage::*;
    use windows::Win32::System::Variant::VT_BLOB;
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
        },
    };
    let blob = BLOB { cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&mut params as *mut AUDIOCLIENT_ACTIVATION_PARAMS).cast() };
    // The BLOB borrows our stack, so it must not be freed by PropVariantClear.
    let args =
        ManuallyDrop::new(PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, Anonymous: PROPVARIANT_0_0_0 { blob }, ..Default::default() }) } });
    let (tx, rx) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    unsafe {
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*args), &handler)?;
        rx.recv_timeout(Duration::from_secs(4)).map_err(|_| Error::from(windows::Win32::Foundation::E_FAIL))?;
        let (mut status, mut it) = (HRESULT(0), None);
        op.GetActivateResult(&mut status, &mut it)?;
        status.ok()?;
        it.ok_or_else(|| Error::from(windows::Win32::Foundation::E_FAIL))?.cast()
    }
}

pub fn listen(source: String, post: Post<(u32, [f32; BANDS])>) -> u32 {
    let me = LISTENING.fetch_add(1, Relaxed) + 1;
    crate::util::thread("levels", move || {
        while LISTENING.load(Relaxed) == me {
            if let Some(pid) = player_pid(&source) {
                let _ = capture(me, &source, pid, &post);
            }
            post((me, [0.; BANDS]));
            std::thread::sleep(Duration::from_millis(1100));
        }
    });
    me
}
pub fn stop_listening() {
    LISTENING.fetch_add(1, Relaxed);
}

/// All channels as one. Headphones that pretend to have eight get music on two of them. The silent ones do not count, or it would
/// be four times too quiet to dance to.
fn together(frame: &[f32]) -> f32 {
    let (sum, loud) = frame.iter().filter(|s| **s != 0.0).fold((0.0, 0), |(sum, n), s| (sum + s, n + 1));
    sum / loud.max(frame.len().min(2)) as f32
}

const N: usize = 1024;
fn start_capture(pid: u32) -> Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let c = process_client(pid)?;
        let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 2, nSamplesPerSec: 44100, nAvgBytesPerSec: 176400, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, 2_000_000, 0, &f, None)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        Ok((c, cap))
    }
}
fn capture(me: u32, source: &str, pid: u32, post: &Post<(u32, [f32; BANDS])>) -> Result<()> {
    unsafe {
        let (c, cap) = start_capture(pid)?;
        let mut check = std::time::Instant::now();
        let channels = 2;
        let rate = 44100.;
        let mut ring = vec![0f32; N];
        let mut at = 0;
        let mut dance = Dance::default();
        while LISTENING.load(Relaxed) == me {
            std::thread::sleep(Duration::from_millis(33));
            if check.elapsed() >= Duration::from_secs(2) {
                if player_pid(source) != Some(pid) {
                    break;
                }
                check = std::time::Instant::now();
            }
            let mut any = false;
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null();
                for i in 0..n as usize {
                    let s = if silent { 0.0 } else { together(&[0, 1].map(|k| *(p as *const i16).add(i * channels + k) as f32 / 32768.)) };
                    ring[at] = s;
                    at = (at + 1) % N;
                }
                any |= n > 0 && !silent;
                cap.ReleaseBuffer(n)?;
            }
            if let Some(levels) = dance.step(if any { bands(&ring, at, rate) } else { [SILENCE; BANDS] }) {
                if LISTENING.load(Relaxed) == me {
                    post((me, levels));
                }
            }
        }
        c.Stop()
    }
}

const SILENCE: f32 = -120.0;
/// How far below its loudest moments a band can drop before its bar lies flat, in dB. Music as it is sold today stays
/// within a few dB, so measured against full scale the bars would hardly move.
const SPAN: f32 = 22.0;
/// Anything whose peaks are lower than this is shown as quiet, not blown up.
const FAINT: f32 = -38.0;

/// Turns loudness into the height of the bars.
struct Dance {
    /// The loudest each band has been lately.
    top: [f32; BANDS],
    out: [f32; BANDS],
    quiet: u32,
}
impl Default for Dance {
    fn default() -> Dance {
        Dance { top: [FAINT; BANDS], out: [0.0; BANDS], quiet: 0 }
    }
}
impl Dance {
    /// Called about 30 times a second. `None`: still flat, nothing new to show.
    fn step(&mut self, db: [f32; BANDS]) -> Option<[f32; BANDS]> {
        for (t, db) in self.top.iter_mut().zip(db) {
            // It takes some ten seconds to get used to a quieter song.
            *t = (*t - 0.1).max(db).max(FAINT);
        }
        let loudest = self.top.iter().copied().fold(FAINT, f32::max);
        for ((o, db), t) in self.out.iter_mut().zip(db).zip(self.top) {
            // Mostly against its own peaks, and a little against the loudest band, so that a deep voice still looks deep.
            let top = t * 0.8 + loudest * 0.2;
            let now = ((db - top) / SPAN + 1.0).clamp(0.0, 1.0);
            // Up at once, down gently.
            *o = if now > *o { *o + (now - *o) * 0.65 } else { *o * 0.7 + now * 0.3 };
        }
        if self.out.iter().all(|v| *v < 0.01) {
            self.out = [0.0; BANDS];
            self.quiet = self.quiet.saturating_add(1);
        } else {
            self.quiet = 0;
        }
        (self.quiet <= 1).then_some(self.out)
    }
}

/// Loudness of five bands in dB, from the last `N` samples.
fn bands(ring: &[f32], at: usize, rate: f32) -> [f32; BANDS] {
    let mut re: Vec<f32> = (0..N).map(|i| ring[(at + i) % N] * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())).collect();
    let mut im = vec![0f32; N];
    fft(&mut re, &mut im);
    const EDGES: [f32; BANDS + 1] = [50.0, 160.0, 400.0, 1000.0, 3000.0, 10000.0];
    std::array::from_fn(|b| {
        let i = |hz: f32| ((hz * N as f32 / rate) as usize).clamp(1, N / 2 - 1);
        let (lo, hi) = (i(EDGES[b]), i(EDGES[b + 1]).max(i(EDGES[b]) + 1));
        let peak = (lo..hi).map(|k| re[k].hypot(im[k])).fold(0.0, f32::max) / (N as f32 / 4.0);
        // Music gets quieter towards the treble; lift it so that all bars dance.
        20.0 * (peak * (1.0 + b as f32 * 0.9)).max(1e-6).log10()
    })
}
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let (ws, wc) = (-std::f32::consts::TAU / len as f32).sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in s..s + len / 2 {
                let m = k + len / 2;
                let (tr, ti) = (re[m] * cr - im[m] * ci, re[m] * ci + im[m] * cr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                re[k] += tr;
                im[k] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc);
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mixer(paths: &[&str]) -> Sound {
        let sessions = paths.iter().map(|&exe| Session { exe: exe.into(), volume: 0.4, muted: false, playing: true }).collect();
        Sound { device: "speakers".into(), sessions, ..Default::default() }
    }

    #[test]
    fn app_volume_uses_the_selected_path_even_when_paused() {
        let mut sound = mixer(&["", r"C:\Browser\chrome.exe", r"D:\音乐\CloudMusic.exe", r"C:\Other\cloudmusic.exe"]);
        sound.sessions[2].playing = false;
        assert_eq!(sound.player_session(r"d:\音乐\CLOUDMUSIC.EXE", &[]), Some(&sound.sessions[2]));
        assert_eq!(sound.player_session("Chrome", &[]), Some(&sound.sessions[1]));
        assert!(sound.player_session(r"E:\Missing\cloudmusic.exe", &[]).is_none());
        assert!(sound.player_session("NetEase.CloudMusic", &[]).is_none());
        assert!(sound.player_session("CloudMusic.exe", &[]).is_none());
        sound.sessions.pop();
        assert_eq!(sound.player_session("NetEase.CloudMusic", &[]), Some(&sound.sessions[2]));
        assert_eq!(sound.player_session("cloudmusic.exe", &[]), Some(&sound.sessions[2]));
    }

    #[test]
    fn app_volume_never_guesses_an_unrelated_or_system_session() {
        let sound = mixer(&["", r"C:\Music\cloudmusic.exe"]);
        for id in ["", " ", "Spotify", "NetEase", "NetEase.Mail", "Other.CloudMusic.Helper"] {
            assert!(sound.player_session(id, &[]).is_none(), "{id}");
        }
        assert!(Sound::default().player_session("NetEase.CloudMusic", &[]).is_none());
    }

    #[test]
    fn app_volume_requires_an_unambiguous_owner_for_a_native_media_id() {
        let sound = mixer(&[r"D:\Music\CloudMusic.exe", r"E:\Music\CloudMusic.exe"]);
        let window = |exe: &str| crate::wins::Win { hwnd: 1, title: String::new(), aumid: "NetEase.CloudMusic".into(), exe: exe.into(), pid: 1, minimized: false, monitor: 0 };
        let mut windows = [window(&sound.sessions[0].exe), window(&sound.sessions[0].exe)];
        assert_eq!(sound.player_session("netease.cloudmusic", &windows), Some(&sound.sessions[0]));
        windows[1] = window(&sound.sessions[1].exe);
        assert!(sound.player_session("NetEase.CloudMusic", &windows).is_none());
        let missing = window(r"C:\Missing\CloudMusic.exe");
        assert!(mixer(&[&sound.sessions[0].exe]).player_session("NetEase.CloudMusic", &[missing]).is_none());
    }

    #[test]
    fn player_routing() {
        assert!(matches_player("Chrome", r"C:\Browser\chrome.exe"));
        assert!(matches_player("NetEase.CloudMusic", r"D:\Music\cloudmusic.exe"));
        assert!(!matches_player("Chrome", r"C:\Browser\msedge.exe"));
        assert!(!matches_player(r"D:\App\music.exe", r"C:\Other\music.exe"));
    }
    #[test]
    #[ignore = "needs Windows process loopback"]
    fn isolated_client() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let (c, cap) = start_capture(std::process::id()).unwrap();
        std::thread::sleep(Duration::from_millis(105));
        unsafe {
            let _ = cap.GetNextPacketSize().unwrap();
            c.Stop().unwrap();
        }
    }
    #[test]
    #[ignore = "Windows with a render endpoint; emits a brief low-level test signal"]
    fn process_isolation() {
        // Use a second copy of this test as the silent process. Do not sample other apps.
        if std::env::var_os("SMOOTH_SILENT_CHILD").is_some() {
            std::thread::sleep(Duration::from_millis(1200));
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "audio::tests::process_isolation", "--ignored"]).env("SMOOTH_SILENT_CHILD", "1").spawn().unwrap();
        #[link(name = "winmm")]
        unsafe extern "system" {
            fn PlaySoundW(sound: *const u8, module: isize, flags: u32) -> i32;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (a, audio) = start_capture(std::process::id()).unwrap();
            let (b, other) = start_capture(child.id()).unwrap();
            let size = 22050u32;
            let mut wave = b"RIFF".to_vec();
            wave.extend((size + 36).to_le_bytes());
            wave.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            wave.extend(44100u32.to_le_bytes());
            wave.extend(88200u32.to_le_bytes());
            wave.extend(b"\x02\0\x10\0data");
            wave.extend(size.to_le_bytes());
            for i in 0..size / 2 {
                wave.extend(((6. * (i as f32 * std::f32::consts::TAU / 63.).sin()) as i16).to_le_bytes());
            }
            let t = std::thread::spawn(move || PlaySoundW(wave.as_ptr(), 0, 6));
            let mut amplitude = [0.0f32; 2];
            for _ in 0..18 {
                std::thread::sleep(Duration::from_millis(30));
                for (idx, cap) in [&audio, &other].into_iter().enumerate() {
                    while cap.GetNextPacketSize().unwrap() > 0 {
                        let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                        cap.GetBuffer(&mut p, &mut n, &mut flags, None, None).unwrap();
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 == 0 && !p.is_null() {
                            // PCM conversion can dither digital silence by one bit.
                            // Compare the amplitude at 700 Hz over full cycles.
                            for chunk in std::slice::from_raw_parts(p.cast::<i16>(), n as usize * 2).as_chunks::<126>().0 {
                                let mut x = 0.;
                                let mut y = 0.;
                                for (i, pair) in chunk.as_chunks::<2>().0.iter().enumerate() {
                                    let (sin, cos) = (i as f32 * std::f32::consts::TAU / 63.).sin_cos();
                                    x += sin * pair[0] as f32;
                                    y += cos * pair[0] as f32;
                                }
                                amplitude[idx] = amplitude[idx].max(2. * x.hypot(y) / 63.);
                            }
                        }
                        cap.ReleaseBuffer(n).unwrap();
                    }
                }
            }
            assert_ne!(t.join().unwrap(), 0);
            a.Stop().unwrap();
            b.Stop().unwrap();
            eprintln!("700 Hz signal / silent sibling = {amplitude:?}");
            assert!(amplitude[0] > 3. && amplitude[1] < 0.75);
        }
        assert!(child.wait().unwrap().success());
    }
    #[test]
    fn a_tone_lights_up_its_band() {
        for (hz, band) in [(90.0, 0), (250.0, 1), (700.0, 2), (2000.0, 3), (6000.0, 4)] {
            let ring: Vec<f32> = (0..N).map(|i| (std::f32::consts::TAU * hz * i as f32 / 48000.0).sin() * 0.5).collect();
            let b = bands(&ring, 0, 48000.0);
            let top = (0..BANDS).max_by(|x, y| b[*x].total_cmp(&b[*y])).unwrap();
            assert_eq!(top, band, "{hz} Hz: {b:?}");
        }
        assert!(bands(&vec![0.0; N], 0, 48000.0).iter().all(|db| *db < SILENCE + 1.0));
    }
    #[test]
    fn music_is_as_loud_on_eight_channels_as_on_two() {
        assert_eq!(together(&[0.5, 0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]), together(&[0.5, 0.3]));
        // One side of two stays half as loud, and a film on all of them is their average.
        assert_eq!((together(&[0.5, 0.0]), together(&[0.4]), together(&[0.0; 6])), (0.25, 0.4, 0.0));
        assert!((together(&[0.4; 8]) - 0.4).abs() < 1e-6);
    }
    #[test]
    fn silence_settles_to_exact_zero_and_goes_idle() {
        let mut d = Dance { out: [0.8, 0.6, 0.9, 0.4, 0.5], ..Default::default() };
        let sent: Vec<_> = (0..40).filter_map(|_| d.step([SILENCE; BANDS])).collect();
        assert_eq!(sent.last().copied(), Some([0.0; BANDS]));
        assert_eq!(d.step([SILENCE; BANDS]), None);
    }
    #[test]
    fn the_bars_move_as_much_in_a_quiet_song_as_in_a_loud_one() {
        // A beat twice a second that falls by 12 dB in between, after the bars got used to a loud one.
        let swing = |level: f32| {
            let mut d = Dance { top: [0.0; BANDS], ..Default::default() };
            let heights: Vec<f32> = (0..900).filter_map(|i| d.step([level - (i % 15) as f32 * 0.8; BANDS])).skip(600).map(|v| v[0]).collect();
            heights.iter().copied().fold(0.0, f32::max) - heights.iter().copied().fold(1.0, f32::min)
        };
        let (loud, quiet) = (swing(-6.0), swing(-26.0));
        assert!(loud > 0.25 && (loud - quiet).abs() < 0.05, "{loud} {quiet}");
        // But a whisper stays a whisper.
        let mut d = Dance::default();
        let v = (0..90).filter_map(|_| d.step([-55.0; BANDS])).last().unwrap();
        assert!(v[0] < 0.3, "{v:?}");
    }
}
