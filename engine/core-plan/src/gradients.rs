//! A gradient declaration, shared by every mount of its node (LLP 1066).
use super::Declaration;
use crate::StyleLink;
use alloc::boxed::Box;
use exact_plan::{BindingsRow, Plan};
use exact_schema::gradient::Radial;

/// Whether this build holds radial gradients and more than one layer.
pub const LAYERS: bool = cfg!(gradient_layers);

/// The light and dark stops: binary32 positions and RGBA colours.
pub type Ramps = [Box<[[u32; 2]]>; 2];

/// One linear gradient: baked direction components as binary32 and the resolved stops.
/// With [`LAYERS`], the bottom layer of a background, which can be radial.
#[derive(Debug, PartialEq, Eq)]
pub struct LinearFill {
    pub axis: [u32; 2],
    pub corner: bool,
    pub ramps: Ramps,
    #[cfg(gradient_layers)]
    radial: Option<Radial>,
    #[cfg(gradient_layers)]
    above: Box<[LinearFill]>,
}

pub type Gradient = alloc::sync::Arc<LinearFill>;

impl LinearFill {
    #[inline]
    pub fn linear(axis: [u32; 2], corner: bool, ramps: Ramps) -> Self {
        Self {
            axis,
            corner,
            ramps,
            #[cfg(gradient_layers)]
            radial: None,
            #[cfg(gradient_layers)]
            above: Box::new([]),
        }
    }

    /// A radial gradient, in a build with [`LAYERS`].
    #[cfg_attr(not(gradient_layers), allow(unused_variables))]
    pub fn radial(shape: Radial, ramps: Ramps) -> Option<Self> {
        #[cfg(gradient_layers)]
        return Some(Self {
            radial: Some(shape),
            ..Self::linear([0; 2], false, ramps)
        });
        #[cfg(not(gradient_layers))]
        None
    }

    /// This layer below `above`, in a build with [`LAYERS`].
    #[cfg_attr(not(gradient_layers), allow(unused_variables))]
    pub fn below(self, above: Box<[LinearFill]>) -> Option<Self> {
        #[cfg(gradient_layers)]
        return Some(Self { above, ..self });
        #[cfg(not(gradient_layers))]
        None
    }

    /// The ending shape, unless the gradient is linear.
    #[inline]
    pub fn shape(&self) -> Option<Radial> {
        #[cfg(gradient_layers)]
        return self.radial;
        #[cfg(not(gradient_layers))]
        None
    }

    /// The layers painted over this one, in paint order.
    #[inline]
    pub fn above(&self) -> &[LinearFill] {
        #[cfg(gradient_layers)]
        return &self.above;
        #[cfg(not(gradient_layers))]
        &[]
    }

    /// Whether one linear gradient cannot paint this background.
    pub fn layered(&self) -> bool {
        self.shape().is_some() || !self.above().is_empty()
    }
}

/// Whether a value of this `background-image` needs [`LAYERS`]. Admission and linking take a
/// slot's authored values even where the host can supply another, so this does too.
pub fn paints_layers(p: &Plan, b: &BindingsRow, parse: StyleLink) -> bool {
    let mut layered = false;
    let _ = crate::code::binding_values::<{ crate::GUARD_CALLS }>(p, b, None, true, false, |v| {
        if let Some(Declaration::Gradient(Some(fill))) = parse(p, b, &v) {
            layered |= fill.layered();
        }
        Some(())
    });
    layered
}
