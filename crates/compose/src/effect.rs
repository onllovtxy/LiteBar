//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED, D2D1_COMPOSITE_MODE, D2D1_COMPOSITE_MODE_DESTINATION_IN, D2D1_COMPOSITE_MODE_DESTINATION_OUT, D2D1_COMPOSITE_MODE_PLUS, D2D1_COMPOSITE_MODE_SOURCE_OVER,
};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::CompositionEffectSourceParameter;

const NAME: &str = "fx";
const WEIGHT: &str = "Weight";
const SHARED: f32 = 0.75;
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
pub const MIXED: &HSTRING = h!("fx.Weight");

pub enum Value {
    F32(f32),
    U32(u32),
    Bool(bool),
    Many(Vec<f32>),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    values: Vec<Value>,
    sources: Vec<IGraphicsEffectSource>,
}

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        let mut m = vec![0.0; 20];
        for (i, weight) in LUMA.iter().enumerate() {
            (0..3).for_each(|o| m[i * 4 + o] = weight * (1.0 - amount));
            m[i * 5] += amount;
        }
        m[15] = 1.0;
        Effect::matrix(source, m, true)
    }
    fn matrix(source: IGraphicsEffectSource, m: Vec<f32>, clamp: bool) -> IGraphicsEffect {
        let alpha = D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32;
        Effect { id: CLSID_D2D1ColorMatrix, values: vec![Value::Many(m), Value::U32(alpha), Value::Bool(clamp)], sources: vec![source] }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { id: CLSID_D2D1GaussianBlur, values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], sources: vec![source] }.into()
    }
    pub fn tone(source: IGraphicsEffectSource, (amplitude, exponent, offset): (f32, f32, f32)) -> IGraphicsEffect {
        let colour = || [Value::F32(amplitude), Value::F32(exponent), Value::F32(offset), Value::Bool(false)];
        let alpha = [Value::F32(1.0), Value::F32(1.0), Value::F32(0.0), Value::Bool(true)];
        let values = colour().into_iter().chain(colour()).chain(colour()).chain(alpha).chain([Value::Bool(true)]).collect();
        Effect { id: CLSID_D2D1GammaTransfer, values, sources: vec![source] }.into()
    }
    pub fn mirror(source: IGraphicsEffectSource) -> IGraphicsEffect {
        let edge = D2D1_BORDER_EDGE_MODE_MIRROR.0 as u32;
        Effect { id: CLSID_D2D1Border, values: vec![Value::U32(edge), Value::U32(edge)], sources: vec![source] }.into()
    }
    pub fn only(source: IGraphicsEffectSource, part: [f32; 3], shares: usize) -> IGraphicsEffect {
        let shares = shares as f32;
        let mut m = vec![0.0; 20];
        part.iter().enumerate().for_each(|(i, p)| m[i * 5] = p * shares);
        m[15] = 1.0 / shares;
        Effect::matrix(source, m, false)
    }
    fn composite(mode: D2D1_COMPOSITE_MODE, sources: Vec<IGraphicsEffectSource>) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Composite, values: vec![Value::U32(mode.0 as u32)], sources }.into()
    }
    pub fn sum(sources: Vec<IGraphicsEffectSource>) -> IGraphicsEffect {
        Effect::composite(D2D1_COMPOSITE_MODE_PLUS, sources)
    }
    pub fn weight(source: IGraphicsEffectSource, weight: f32) -> IGraphicsEffect {
        let mut m = vec![0.0; 20];
        // D2D unpremultiplies before the matrix, then premultiplies
        // again. Scaling RGB as well would darken each pass by 4x.
        for i in [0, 5, 10] {
            m[i] = 1.;
        }
        m[15] = weight;
        Self::matrix(source, m, false)
    }
    pub fn over(below: IGraphicsEffectSource, above: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect::composite(D2D1_COMPOSITE_MODE_SOURCE_OVER, vec![below, above])
    }
    pub fn fill(colour: [f32; 4]) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Flood, values: vec![Value::Many(colour.to_vec())], sources: vec![] }.into()
    }
    pub fn without(from: IGraphicsEffectSource, what: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect::composite(D2D1_COMPOSITE_MODE_DESTINATION_OUT, vec![from, what])
    }
    pub fn within(what: IGraphicsEffectSource, mask: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect::composite(D2D1_COMPOSITE_MODE_DESTINATION_IN, vec![what, mask])
    }
    pub fn brighter(source: IGraphicsEffectSource, than: f32, steep: f32) -> IGraphicsEffect {
        let mut m = vec![0.0; 20];
        LUMA.iter().enumerate().for_each(|(i, weight)| m[i * 4 + 3] = weight * steep);
        m[19] = SHARED - steep * than;
        Effect::matrix(source, m, true)
    }
    pub fn mix(from: IGraphicsEffectSource, to: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1CrossFade, values: vec![Value::F32(0.0)], sources: vec![from, to] }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(if self.id == CLSID_D2D1CrossFade { NAME.into() } else { HSTRING::new() })
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        let known = self.id == CLSID_D2D1CrossFade && unsafe { name.to_string() }.is_ok_and(|n| n == WEIGHT);
        if !known || index.is_null() || mapping.is_null() {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            Some(Value::Bool(v)) => PropertyValue::CreateBoolean(*v)?.cast(),
            Some(Value::Many(v)) => PropertyValue::CreateSingleArray(v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        self.sources.get(i as usize).cloned().ok_or_else(|| E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}

pub(crate) fn source(name: &HSTRING) -> Result<IGraphicsEffectSource> {
    CompositionEffectSourceParameter::Create(name)?.cast()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_chain_has_no_name_twice() {
        let source = || source(h!("s")).unwrap();
        let soft = Effect::blur(source(), 2.0);
        let rich = Effect::saturation(soft.cast().unwrap(), 1.5);
        let toned = Effect::tone(rich.cast().unwrap(), (1.0, 1.0, 0.0));
        for e in [&soft, &rich, &toned] {
            assert!(e.Name().unwrap().is_empty());
        }
        assert_eq!(Effect::mix(source(), source()).Name().unwrap(), NAME);
    }
}
