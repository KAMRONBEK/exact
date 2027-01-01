//! A gradient declaration, shared by every mount of its node (LLP 1066).
use super::Declaration;
use crate::StyleLink;
use alloc::boxed::Box;
use exact_plan::{BindingsRow, Plan};
use exact_schema::gradient::{Length, Radial, StopUnit};

/// Whether this build holds more than one linear gradient with stops in percent.
pub const LAYERS: bool = cfg!(gradient_layers);

/// The light and dark stops: binary32 positions and RGBA colours.
pub type Ramps = [Box<[[u32; 2]]>; 2];

/// The binary32 position and the unit of each authored stop.
pub type Stops = Box<[(u32, StopUnit)]>;

/// One linear gradient: baked direction components as binary32 and the resolved stops.
/// With [`LAYERS`], the bottom layer of a background, which can have another form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinearFill {
    pub axis: [u32; 2],
    pub corner: bool,
    pub ramps: Ramps,
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    pub platform: Box<str>,
    #[cfg(gradient_layers)]
    radial: Option<Radial>,
    /// The centre of a conic gradient, whose turn starts along `axis`.
    #[cfg(gradient_layers)]
    conic: Option<[Length; 2]>,
    #[cfg(gradient_layers)]
    repeating: bool,
    #[cfg(gradient_layers)]
    stops: Stops,
    #[cfg(gradient_layers)]
    stop_source: u32,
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
            #[cfg(any(not(exact_core_product), exact_platform_paint))]
            platform: Box::default(),
            #[cfg(gradient_layers)]
            radial: None,
            #[cfg(gradient_layers)]
            conic: None,
            #[cfg(gradient_layers)]
            repeating: false,
            #[cfg(gradient_layers)]
            stops: Box::new([]),
            #[cfg(gradient_layers)]
            stop_source: 0,
            #[cfg(gradient_layers)]
            above: Box::new([]),
        }
    }

    /// A named layer keeps its authored stops until the host resolves them.
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    pub fn platform_stops(mut self, names: &str) -> Self {
        self.platform = names.into();
        self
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

    /// A conic gradient around `centre`, in a build with [`LAYERS`].
    #[cfg_attr(not(gradient_layers), allow(unused_variables))]
    pub fn conic(centre: [Length; 2], axis: [u32; 2], ramps: Ramps, source: u32) -> Option<Self> {
        #[cfg(gradient_layers)]
        return Some(Self {
            conic: Some(centre),
            stop_source: source,
            ..Self::linear(axis, false, ramps)
        });
        #[cfg(not(gradient_layers))]
        None
    }

    /// This layer with ramps of evenly spaced stops, whose places in `stops` need the box, in a
    /// build with [`LAYERS`].
    #[cfg_attr(not(gradient_layers), allow(unused_variables))]
    pub fn placed_by(self, stops: Stops, repeating: bool, source: u32) -> Option<Self> {
        #[cfg(gradient_layers)]
        return Some(Self {
            stops,
            repeating,
            stop_source: source,
            ..self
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

    /// The ending shape of a radial gradient.
    #[inline]
    pub fn shape(&self) -> Option<Radial> {
        #[cfg(gradient_layers)]
        return self.radial;
        #[cfg(not(gradient_layers))]
        None
    }

    /// The centre of a conic gradient.
    #[inline]
    pub fn centre(&self) -> Option<[Length; 2]> {
        #[cfg(gradient_layers)]
        return self.conic;
        #[cfg(not(gradient_layers))]
        None
    }

    /// The authored stops, where their places need the box.
    #[inline]
    pub fn stops(&self) -> &[(u32, StopUnit)] {
        #[cfg(gradient_layers)]
        return &self.stops;
        #[cfg(not(gradient_layers))]
        &[]
    }

    /// One plus the plan string index for stops or origins that move with the box. Zero when the
    /// host cannot attribute a change to resizing the same declaration.
    #[inline]
    pub fn stop_source(&self) -> u32 {
        #[cfg(gradient_layers)]
        return self.stop_source;
        #[cfg(not(gradient_layers))]
        0
    }

    /// Whether the ramp repeats from its first stop to its last.
    #[inline]
    pub fn repeats(&self) -> bool {
        #[cfg(gradient_layers)]
        return self.repeating;
        #[cfg(not(gradient_layers))]
        false
    }

    /// The layers painted over this one, in paint order.
    #[inline]
    pub fn above(&self) -> &[LinearFill] {
        #[cfg(gradient_layers)]
        return &self.above;
        #[cfg(not(gradient_layers))]
        &[]
    }

    /// This layer at zero, then those above it.
    #[cfg(exact_dials)]
    pub(crate) fn layer_mut(&mut self, index: usize) -> Option<&mut Self> {
        #[cfg(gradient_layers)]
        if let Some(above) = index.checked_sub(1) {
            return self.above.get_mut(above);
        }
        (index == 0).then_some(self)
    }

    /// Whether only the Apple hosts paint this background.
    pub fn apple_only(&self) -> bool {
        self.centre().is_some()
            || !self.stops().is_empty()
            || self.above().iter().any(Self::apple_only)
    }

    /// Whether one linear gradient with stops in percent cannot paint this background.
    pub fn layered(&self) -> bool {
        self.apple_only() || self.shape().is_some() || !self.above().is_empty()
    }
}

/// Whether a value of this `background-image` is one that `test` finds. Admission and linking
/// take a slot's authored values even where the host can supply another, so this does too.
pub fn paints(
    p: &Plan,
    b: &BindingsRow,
    parse: StyleLink,
    test: impl Fn(&LinearFill) -> bool,
) -> bool {
    let mut found = false;
    let _ = crate::code::binding_values::<{ crate::GUARD_CALLS }>(p, b, None, true, false, |v| {
        let declared = parse(p, b, &v);
        found |= (declared.iter().flat_map(Declaration::in_modes))
            .any(|d| matches!(d, Declaration::Gradient(Some(fill)) if test(fill)));
        Some(())
    });
    found
}
