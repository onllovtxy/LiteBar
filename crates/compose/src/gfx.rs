//! Devices shared by the whole process, and surfaces to paint on.
use crate::effect::{source, Effect, MIXED};
use crate::painter::{Painter, Shared};
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};

use windows::Win32::Foundation::{E_FAIL, HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionDesktopDevice;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::{IActivationFactory, RoGetActivationFactory};
use windows::UI::Composition::*;

use windows_numerics::{Matrix3x2, Vector2};

#[interface("22118adf-23f1-4801-bcfa-66cbf48cc51b")]
unsafe trait ICompositorPartner: IUnknown {
    unsafe fn iids(&self) -> HRESULT;
    unsafe fn class_name(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn create(&self, device: *mut c_void, callback: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
}

fn open_compositor() -> Result<Compositor> {
    unsafe {
        let f: IActivationFactory = RoGetActivationFactory(h!("Windows.UI.Composition.Compositor"))?;
        let mut out = std::ptr::null_mut();
        f.cast::<ICompositorPartner>()?.create(std::ptr::null_mut(), std::ptr::null_mut(), &Compositor::IID, &mut out).ok()?;
        Type::from_abi(out)
    }
}

pub struct Gfx {
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    device: RefCell<ID2D1Device>,
    d3d: RefCell<ID3D11Device>,
    surfaces: CompositionGraphicsDevice,
    pub shared: Rc<Shared>,
    /// Bumped when the graphics device is replaced; every surface must be painted again.
    generation: Cell<u64>,
    mixer: OnceCell<CompositionEffectFactory>,
    cutter: OnceCell<CompositionEffectFactory>,
}

// DWM animates the composed visuals. Use the default hardware adapter for
// Direct2D page drawing as well, falling back if any interop step fails.
fn graphics_device<T>(factory: &ID2D1Factory1, bind: impl Fn(&ID2D1Device) -> Result<T>) -> Result<(ID3D11Device, ID2D1Device, T)> {
    let create = |kind| unsafe {
        let mut dev = None;
        D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None)?;
        let d3d = dev.ok_or_else(|| Error::from(E_FAIL))?;
        let d2d = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
        let linked = bind(&d2d)?;
        Ok::<_, Error>((d3d, d2d, linked))
    };
    create(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create(D3D_DRIVER_TYPE_WARP))
}

impl Gfx {
    /// The calling thread needs a dispatcher queue.
    pub fn new() -> Result<Rc<Gfx>> {
        unsafe {
            let compositor = open_compositor().or_else(|_| Compositor::new())?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let bridge = compositor.cast::<ICompositorInterop>()?;
            let (d3d, device, surfaces) = graphics_device(&factory, |d| bridge.CreateGraphicsDevice(d))?;
            Ok(Rc::new(Gfx {
                compositor,
                shared: Rc::new(Shared::new(&factory)?),
                factory,
                device: RefCell::new(device),
                d3d: RefCell::new(d3d),
                surfaces,
                generation: Cell::new(1),
                mixer: OnceCell::new(),
                cutter: OnceCell::new(),
            }))
        }
    }
    /// Only what is needed to measure text.
    pub fn fonts() -> Result<Shared> {
        unsafe { Shared::new(&D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?) }
    }
    pub fn device(&self) -> Option<IDCompositionDesktopDevice> {
        self.compositor.cast().ok()
    }
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
    /// Call when the display changes or painting fails. Returns true when everything must be repainted.
    pub fn recover(&self) -> bool {
        unsafe {
            if self.d3d.borrow().GetDeviceRemovedReason().is_ok() {
                return false;
            }
            let made = (|| -> Result<()> {
                let bridge = self.surfaces.cast::<ICompositionGraphicsDeviceInterop>()?;
                let (d3d, device, ()) = graphics_device(&self.factory, |d| bridge.SetRenderingDevice(d))?;
                *self.d3d.borrow_mut() = d3d;
                *self.device.borrow_mut() = device;
                Ok(())
            })();
            if made.is_ok() {
                self.generation.set(self.generation.get() + 1);
            }
            made.is_ok()
        }
    }
    /// Give back memory kept for speed; called when nothing is open.
    pub fn trim(&self) {
        unsafe {
            self.device.borrow().ClearResources(0);
            if let Ok(d) = self.d3d.borrow().cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
    pub(crate) fn cutter(&self, from: &HSTRING, what: &HSTRING) -> Result<&CompositionEffectFactory> {
        if self.cutter.get().is_none() {
            let _ = self.cutter.set(self.compositor.CreateEffectFactory(&Effect::without(source(from)?, source(what)?))?);
        }
        self.cutter.get().ok_or_else(|| E_FAIL.into())
    }
    fn mixer(&self) -> Result<&CompositionEffectFactory> {
        if self.mixer.get().is_none() {
            let names: windows_collections::IIterable<HSTRING> = vec![MIXED.clone()].into();
            let _ = self.mixer.set(self.compositor.CreateEffectFactoryWithProperties(&Effect::mix(source(FROM)?, source(TO)?), &names)?);
        }
        self.mixer.get().ok_or_else(|| E_FAIL.into())
    }
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: Cell::new((0, 0)),
            painted: Cell::new(0),
        })
    }
    /// Paint into memory instead of on screen. Pixels are premultiplied BGRA.
    pub fn offscreen(&self, w: u32, h: u32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<u8>> {
        unsafe {
            let dc = self.device.borrow().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let mut props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
            let size = D2D_SIZE_U { width: w, height: h };
            let target = dc.CreateBitmap(size, None, 0, &props)?;
            props.bitmapOptions = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let read = dc.CreateBitmap(size, None, 0, &props)?;
            dc.SetTarget(&target);
            dc.BeginDraw();
            dc.Clear(None);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: 0.0, M32: 0.0 };
            draw(&mut Painter::new(&dc, self, base, scale, (w as f32 / scale, h as f32 / scale)));
            dc.EndDraw(None, None)?;
            read.CopyFromBitmap(None, &target, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as usize {
                out.extend_from_slice(std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4));
            }
            read.Unmap()?;
            Ok(out)
        }
    }
}

const FROM: &HSTRING = h!("from");
const TO: &HSTRING = h!("to");

pub(crate) fn lay(b: &CompositionSurfaceBrush) -> Result<()> {
    b.SetStretch(CompositionStretch::None)?;
    b.SetHorizontalAlignmentRatio(0.0)?;
    b.SetVerticalAlignmentRatio(0.0)
}

pub struct Held {
    brush: CompositionSurfaceBrush,
    size: (i32, i32),
}

/// A piece of painted content: one visual, one surface.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: Cell<(i32, i32)>,
    painted: Cell<u64>,
}

impl Layer {
    /// Paint `w`×`h` DIPs at `scale`. The surface is reused while the size stays the same.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let px = (whole(w * scale), whole(h * scale));
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let s = self.gfx.surfaces.CreateDrawingSurface(Size { Width: px.0 as f32, Height: px.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
                self.brush.SetSurface(&s)?;
                lay(&self.brush)?;
                self.visual.SetBrush(&self.brush)?;
                *slot = Some(s);
                self.size.set(px);
            }
            let interop: ICompositionDrawingSurfaceInterop = slot.as_ref().unwrap().cast()?;
            if self.size.get() != px {
                interop.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                self.size.set(px);
            }
            self.visual.SetSize(Vector2 { X: px.0 as f32, Y: px.1 as f32 })?;
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = interop.BeginDraw(None, &mut at)?;
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: at.x as f32, M32: at.y as f32 };
            dc.SetTransform(&base);
            dc.Clear(None);
            draw(&mut Painter::new(&dc, &self.gfx, base, scale, (w, h)));
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            Ok(())
        }
    }
    pub fn hold(&self) -> Result<Option<Held>> {
        let Some(s) = self.surface.take() else { return Ok(None) };
        let brush = self.gfx.compositor.CreateSurfaceBrushWithSurface(&s)?;
        lay(&brush)?;
        Ok(Some(Held { brush, size: self.size.get() }))
    }
    pub fn mix(&self, from: Held, time: Duration, after: Duration) -> Result<()> {
        let both = self.gfx.mixer()?.CreateBrush()?;
        both.SetSourceParameter(FROM, &from.brush)?;
        both.SetSourceParameter(TO, &self.brush)?;
        let c = &self.gfx.compositor;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(after.as_secs_f32() / (after + time).as_secs_f32(), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &c.CreateLinearEasingFunction()?)?;
        a.SetDuration(crate::glass::span(after + time))?;
        both.Properties()?.StartAnimation(MIXED, &a)?;
        let (w, h) = self.size.get();
        self.visual.SetSize(Vector2 { X: w.max(from.size.0) as f32, Y: h.max(from.size.1) as f32 })?;
        self.visual.SetBrush(&both)
    }
    pub fn settle(&self) -> Result<()> {
        let (w, h) = self.size.get();
        self.visual.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        self.visual.SetBrush(&self.brush)
    }
    /// Pixels that scale with the visual, for things that get magnified.
    pub fn stretch(&self) -> Result<()> {
        self.brush.SetStretch(CompositionStretch::Fill)
    }
    /// The device was replaced since this was painted.
    pub fn stale(&self) -> bool {
        self.painted.get() != self.gfx.generation()
    }
    pub fn brush(&self) -> &CompositionSurfaceBrush {
        &self.brush
    }
}

const ROUNDING: f32 = 0.01;

pub fn whole(px: f32) -> i32 {
    (px - ROUNDING).ceil().max(1.0) as i32
}
