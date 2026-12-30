//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::{take, thread};
use crate::Post;
use windows::core::*;
use windows::Win32::Foundation::{RECT, WAIT_OBJECT_0};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETDESKWALLPAPER};

fn cached() -> Option<String> {
    let file = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    file.is_file().then(|| file.to_string_lossy().into_owned())
}

fn system_picture() -> Option<String> {
    let mut path = vec![0u16; 32768];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, path.len() as u32, Some(path.as_mut_ptr().cast()), Default::default()) }.ok()?;
    let path = crate::util::text(&path);
    (!path.is_empty()).then_some(path)
}

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The screen at a point of the desktop, by the name this interface has for it.
fn monitor(d: &IDesktopWallpaper, x: i32, y: i32) -> Option<HSTRING> {
    unsafe {
        let all: Vec<HSTRING> = (0..d.GetMonitorDevicePathCount().ok()?).filter_map(|i| Some(HSTRING::from(take(d.GetMonitorDevicePathAt(i).ok()?)))).collect();
        let rects: Vec<RECT> = all.iter().map(|m| d.GetMonitorRECT(m).unwrap_or_default()).collect();
        rects.iter().position(|r| holds(r, x, y)).map(|i| all[i].clone())
    }
}
fn holds(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = monitor(&d, x, y).and_then(|m| d.GetWallpaper(&m).ok()).map(take).unwrap_or_default();
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            // Explorer can return an empty monitor path while loading a theme.
            // Don't reuse a previous picture when a solid colour was selected.
            if let Some(file) = (!path.is_empty()).then_some(path).or_else(system_picture) {
                return Ok(Picture::File(file));
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or_else(|_| system_picture().or_else(cached).map_or(Picture::Colour(20, 22, 30), Picture::File))
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => {
            let load = |path: &str| image::load(path, w.max(h) * 2).ok().filter(|i| i.w > 0 && i.h > 0 && i.bgra.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
            // A wallpaper can still exist but be locked or use a missing codec.
            let picture = load(f).or_else(|| cached().filter(|p| p != f).and_then(|p| load(&p)));
            picture.map_or_else(|| plain(47, 61, 78), |i| crop(&i, w, h))
        }
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

/// Reports possible wallpaper changes. Slideshow changes are not broadcast reliably, but Windows writes
/// them to this registry key.
pub fn watch(post: Post<()>) {
    thread("desktop", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\Desktop"), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else { return };
        let arm = || RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_ok();
        if !arm() {
            return;
        }
        while WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
            // One change is written in several steps, so wait for it to settle.
            loop {
                if !arm() {
                    return;
                }
                if WaitForSingleObject(e, 500) != WAIT_OBJECT_0 {
                    break;
                }
            }
            post(());
        }
    });
}

/// Change the picture of the screen at that point only.
pub fn set(path: &str, x: i32, y: i32) -> bool {
    let change = |d: IDesktopWallpaper| match monitor(&d, x, y) {
        Some(m) => unsafe { d.SetWallpaper(&m, &HSTRING::from(path)) },
        None => unsafe { d.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)) },
    };
    desktop().and_then(change).is_ok()
}

/// Pictures to choose from: next to the current one, in Pictures\Wallpapers, and the ones that come with Windows.
pub fn choices(max: usize) -> Vec<String> {
    let mut dirs = vec![];
    if let Picture::File(f) = current(0, 0) {
        dirs.extend(std::path::Path::new(&f).parent().filter(|p| !p.ends_with("Themes")).map(|p| p.to_path_buf()));
    }
    if let Some(h) = std::env::var_os("USERPROFILE") {
        dirs.push(std::path::Path::new(&h).join(r"Pictures\Wallpapers"));
    }
    if let Some(w) = std::env::var_os("WINDIR") {
        let web = std::path::Path::new(&w).join(r"Web\Wallpaper");
        dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
    }
    let mut out: Vec<String> = vec![];
    for d in dirs {
        let mut v: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.path())
            .filter(|p| p.extension().is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp", "jxl"].contains(&e.to_string_lossy().to_lowercase().as_str())))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        v.sort();
        for p in v {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.truncate(max);
    out
}

/// Captures the live screen (including open apps, browsers, videos, and Wallpaper Engine)
/// through the Windows Magnification API using `MW_FILTERMODE_EXCLUDE` so Smooth's own
/// overlay windows are omitted from Smooth's capture *without* setting `WDA_EXCLUDEFROMCAPTURE`.
/// That keeps Smooth completely visible in screenshots (`Win+Shift+S`, PrintScreen, OBS, etc.).
/// A number that tells two pictures apart, from one in a hundred of their pixels.
fn glance(bgra: &[u8]) -> u64 {
    bgra.as_chunks::<4>().0.iter().step_by(101).fold(bgra.len() as u64, |n, p| (n ^ u32::from_le_bytes(*p) as u64).wrapping_mul(0x0100_0000_01b3))
}

/// So many black pictures are not believed after a change of size. Then it is really dark there.
const DOUBT: u32 = 4;

pub struct MagCapture {
    /// The first picture of a new size is often black, whatever there is to see, and the first of another place
    /// still shows the one before.
    doubt: std::cell::Cell<u32>,
    /// Where it looked last, and a few of the pixels it saw there.
    place: std::cell::Cell<(i32, i32)>,
    seen: std::cell::Cell<u64>,
    w: i32,
    h: i32,
    host: windows::Win32::Foundation::HWND,
    mag: windows::Win32::Foundation::HWND,
    exclude: Vec<isize>,
}

const MW_FILTERMODE_EXCLUDE: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct MagImageHeader {
    width: u32,
    height: u32,
    format: [u8; 16],
    stride: u32,
    offset: u32,
    cb_size: usize,
}

type MagImageScalingCallback = Option<
    unsafe extern "system" fn(
        hwnd: windows::Win32::Foundation::HWND,
        srcdata: *mut std::ffi::c_void,
        srcheader: MagImageHeader,
        destdata: *mut std::ffi::c_void,
        destheader: MagImageHeader,
        unclipped: RECT,
        clipped: RECT,
        dirty: windows::Win32::Graphics::Gdi::HRGN,
    ) -> windows::core::BOOL,
>;

#[link(name = "magnification", kind = "raw-dylib")]
extern "system" {
    fn MagInitialize() -> windows::core::BOOL;
    fn MagUninitialize() -> windows::core::BOOL;
    fn MagSetWindowSource(hwnd: windows::Win32::Foundation::HWND, rect: RECT) -> windows::core::BOOL;
    fn MagSetWindowFilterList(hwnd: windows::Win32::Foundation::HWND, dw_filter_mode: u32, count: i32, phwnd: *const windows::Win32::Foundation::HWND) -> windows::core::BOOL;
    fn MagSetImageScalingCallback(hwnd: windows::Win32::Foundation::HWND, callback: MagImageScalingCallback) -> windows::core::BOOL;
}

thread_local! {
    static MAG_INIT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static MAG_BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static MAG_WANT: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
    static MAG_GOT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe extern "system" fn mag_scaling_cb(
    _hwnd: windows::Win32::Foundation::HWND,
    srcdata: *mut std::ffi::c_void,
    srcheader: MagImageHeader,
    _destdata: *mut std::ffi::c_void,
    _destheader: MagImageHeader,
    _unclipped: RECT,
    _clipped: RECT,
    _dirty: windows::Win32::Graphics::Gdi::HRGN,
) -> windows::core::BOOL {
    use windows::core::BOOL;
    if srcdata.is_null() || srcheader.width == 0 || srcheader.height == 0 {
        return BOOL(1);
    }
    // During a resize Magnification can deliver the previous crop. Never
    // overwrite a valid desktop texture with that frame or zero-padded strips.
    let (ww, wh) = MAG_WANT.get();
    if srcheader.width != ww as u32 || srcheader.height != wh as u32 {
        return BOOL(1);
    }
    let row_bytes = (srcheader.width as usize) * 4;
    let stride = srcheader.stride as usize;
    let offset = srcheader.offset as usize;
    let need = offset.saturating_add(stride.saturating_mul(srcheader.height as usize));
    if stride < row_bytes || need > srcheader.cb_size {
        return BOOL(1);
    }
    let dst_len = row_bytes * wh as usize;
    MAG_BUF.with_borrow_mut(|buf| {
        buf.resize(dst_len, 0);
        let base = (srcdata as *const u8).add(offset);
        if stride == row_bytes {
            std::ptr::copy_nonoverlapping(base, buf.as_mut_ptr(), dst_len);
        } else {
            for (r, row) in buf.chunks_exact_mut(row_bytes).enumerate() {
                std::ptr::copy_nonoverlapping(base.add(r * stride), row.as_mut_ptr(), row_bytes);
            }
        }
        // Alpha channel is never read by Liquid Glass (GPU or CPU fallback), so skip the
        // ~1.9M-iteration per-frame CPU loop setting `px[3] = 255`.
    });
    MAG_GOT.set(true);
    BOOL(1)
}

impl MagCapture {
    pub fn new(w: i32, h: i32, exclude: &[isize]) -> Option<Self> {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::*;
        if w <= 0 || h <= 0 {
            return None;
        }
        unsafe {
            let count = MAG_INIT.get();
            if count == 0 && !MagInitialize().as_bool() {
                return None;
            }
            MAG_INIT.set(count + 1);
            let hinst = GetModuleHandleW(None).ok().map(Into::into);
            let host = match CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("Static"), w!("SmoothMagHost"), WS_POPUP, 0, 0, w, h, None, None, hinst, None)
            {
                Ok(hwnd) => hwnd,
                Err(_) => {
                    let c = MAG_INIT.get().saturating_sub(1);
                    MAG_INIT.set(c);
                    if c == 0 {
                        let _ = MagUninitialize();
                    }
                    return None;
                }
            };
            let _ = SetLayeredWindowAttributes(host, COLORREF(0), 0, LWA_ALPHA);
            let mag = match CreateWindowExW(WINDOW_EX_STYLE(0), w!("Magnifier"), w!("SmoothMag"), WS_CHILD | WS_VISIBLE, 0, 0, w, h, Some(host), None, hinst, None) {
                Ok(hwnd) => hwnd,
                Err(_) => {
                    let _ = DestroyWindow(host);
                    let c = MAG_INIT.get().saturating_sub(1);
                    MAG_INIT.set(c);
                    if c == 0 {
                        let _ = MagUninitialize();
                    }
                    return None;
                }
            };
            if !MagSetImageScalingCallback(mag, Some(mag_scaling_cb)).as_bool() {
                let _ = DestroyWindow(host);
                let c = MAG_INIT.get().saturating_sub(1);
                MAG_INIT.set(c);
                if c == 0 {
                    let _ = MagUninitialize();
                }
                return None;
            }
            let mut cap = Self { w, h, host, mag, exclude: Vec::new(), doubt: std::cell::Cell::new(DOUBT), place: Default::default(), seen: Default::default() };
            cap.set_excluded(exclude);
            Some(cap)
        }
    }

    pub fn set_excluded(&mut self, exclude: &[isize]) {
        use windows::Win32::Foundation::HWND;
        if self.exclude == exclude {
            return;
        }
        self.exclude = exclude.to_vec();
        let mut list: Vec<HWND> = Vec::with_capacity(exclude.len() + 1);
        list.push(self.host);
        for &h in exclude {
            if h != 0 {
                list.push(HWND(h as _));
            }
        }
        unsafe {
            let _ = MagSetWindowFilterList(self.mag, MW_FILTERMODE_EXCLUDE, list.len() as i32, list.as_ptr());
        }
    }

    pub fn capture_into(&self, x: i32, y: i32, bgra: &mut Vec<u8>) -> bool {
        let needed = self.w as usize * self.h as usize * 4;
        bgra.resize(needed, 0);
        // Swap the caller's recycled buffer directly into MAG_BUF so the callback writes
        // straight into it with zero heap allocation and zero redundant memset(0).
        MAG_BUF.with_borrow_mut(|buf| std::mem::swap(buf, bgra));
        MAG_WANT.set((self.w, self.h));
        MAG_GOT.set(false);
        if self.place.replace((x, y)) != (x, y) {
            self.doubt.set(DOUBT);
        }
        let src = RECT { left: x, top: y, right: x + self.w, bottom: y + self.h };
        let ok = unsafe { MagSetWindowSource(self.mag, src).as_bool() } && MAG_GOT.get();
        MAG_BUF.with_borrow_mut(|buf| std::mem::swap(buf, bgra));
        MAG_WANT.set((0, 0));
        if !ok || self.doubt.get() == DOUBT {
            self.doubt.set(self.doubt.get().saturating_sub(1));
            return false;
        }
        let seen = glance(bgra);
        if self.doubt.get() > 0 {
            if seen == self.seen.get() || bgra.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]) {
                self.doubt.set(self.doubt.get() - 1);
                return false;
            }
            self.doubt.set(0);
        }
        self.seen.set(seen);
        true
    }
    /// The last picture was not believed, and the next may be good.
    pub fn in_doubt(&self) -> bool {
        self.doubt.get() > 0
    }

    pub fn dims(&self) -> (i32, i32) {
        (self.w, self.h)
    }

    /// Look at a part of another size from now on. Windows keeps a good deal of memory for every magnifier
    /// there ever was, so one that changes its size is better than a new one.
    pub fn resize(&mut self, w: i32, h: i32) {
        use windows::Win32::UI::WindowsAndMessaging::*;
        if (self.w, self.h) == (w, h) || w <= 0 || h <= 0 {
            return;
        }
        (self.w, self.h) = (w, h);
        self.doubt.set(DOUBT);
        unsafe {
            for win in [self.host, self.mag] {
                let _ = SetWindowPos(win, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW);
            }
        }
    }

    /// Its windows get messages like all others, and somebody has to take them.
    pub fn listen() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut m = MSG::default();
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }
}

impl Drop for MagCapture {
    fn drop(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        unsafe {
            let _ = DestroyWindow(self.host);
            let c = MAG_INIT.get().saturating_sub(1);
            MAG_INIT.set(c);
            if c == 0 {
                let _ = MagUninitialize();
            }
        }
    }
}

#[test]
#[ignore = "requires an interactive desktop, only dimensions are checked"]
fn liquid_capture_resize() {
    let mut cap = MagCapture::new(64, 64, &[]).unwrap();
    let mut buf = vec![];
    for (x, y, w, h) in [(8, 8, 64, 64), (192, 100, 584, 792), (88, 104, 592, 824), (0, 0, 96, 48)] {
        cap.resize(w, h);
        let start = std::time::Instant::now();
        loop {
            MagCapture::listen();
            if cap.capture_into(x, y, &mut buf) {
                break;
            }
            assert!(start.elapsed() < std::time::Duration::from_secs(2), "no capture for {w}x{h}");
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        assert_eq!(buf.len(), (w * h * 4) as usize);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_belongs_to_one_screen() {
        // A main screen above two others, as Windows numbers the desktop.
        let screens = [(0, 0, 2560, 1440), (-640, 1440, 1280, 2520), (1280, 1440, 3200, 2520)].map(|(left, top, right, bottom)| RECT { left, top, right, bottom });
        let at = |x, y| screens.iter().enumerate().filter(|(_, r)| holds(r, x, y)).map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!([at(1280, 720), at(320, 1980), at(2240, 1980)], [[0], [1], [2]]);
        assert_eq!((at(1279, 1440), at(1280, 1440)), (vec![1], vec![2]), "the edge between two screens");
        assert!(at(-700, 0).is_empty());
    }
}
