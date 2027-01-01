//! The colours that follow a dial while the app runs (LLP 1172.020 E10). A declaration keeps
//! the formulas of its colours beside the operands parsed at the dial's default, and a step
//! of the dial computes those operands again.
use crate::modes::{self, Moded, INK};
use crate::paint::{PaintField as F, PaintRows, PaintValue as V, ShadowColour};
use crate::{baked::Operands, Declaration, Links, StyleLink};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
pub use exact_color::{
    dial::{Colour, Formula, Hue, Mix, MixSide},
    HueMethod, Interpolation, MixSpace, Space, Wide,
};
use exact_core::{
    layout_seam::{dial_set, DialPaint, DialSet, Modes},
    style_ir::StyleValue,
    CoreFault, CoreSession, Turn,
};
use exact_plan::{DerivesId, NodesId, Plan, Value};

#[cfg(any(
    exact_hover_look,
    exact_focus_look,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
mod hovers;

/// The most stops that a scene's ramp holds.
pub const MAX_RAMP: usize = 16;

/// The colours of one declaration that follow a dial.
#[derive(Clone, Debug, PartialEq)]
pub struct Dialed {
    /// The declaration, by its place in [`Moded::values`].
    pub value: u8,
    /// The place of each colour, as [`colours`] visits them.
    pub colours: Box<[(u8, Dial)]>,
    pub ramps: Box<[Ramp]>,
}
// Its numbers are finite.
impl Eq for Dialed {}

/// A formula and the dial it follows, by its row in the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dial(pub u8, pub Colour);

/// One appearance of a gradient's layer. Its samples depend on the colours at both sides of
/// each, so a step bakes the whole ramp again.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    /// Zero for the bottom layer, then those above it in paint order.
    pub layer: u8,
    pub dark: bool,
    pub how: Interpolation,
    /// The binary32 position of each stop from 0 to 1, and its colour.
    pub stops: Box<[(u32, Stop)]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    Fixed(Wide),
    Dial(Dial),
}

impl Dial {
    /// None while the session has no value for the dial.
    fn at(&self, values: &[u64]) -> Option<Wide> {
        let value = values.get(usize::from(self.0))?;
        Some(self.1.at(f64::from_bits(*value)))
    }
}

impl Dialed {
    fn dials(&self) -> impl Iterator<Item = u8> + '_ {
        let stops = self.ramps.iter().flat_map(|ramp| &ramp.stops);
        let stops = stops.filter_map(|(_, stop)| match stop {
            Stop::Dial(dial) => Some(dial.0),
            Stop::Fixed(_) => None,
        });
        self.colours.iter().map(|(_, dial)| dial.0).chain(stops)
    }

    pub(crate) fn set(&self) -> DialSet {
        self.dials().fold(0, |set, dial| set | dial_set(dial))
    }

    pub(crate) fn follows(&self, changed: &dyn Fn(u8) -> bool) -> bool {
        self.dials().any(changed)
    }

    /// `declaration` with each colour that follows a dial computed at these values.
    pub fn fill(&self, declaration: &Declaration, values: &[u64]) -> Declaration {
        let mut filled = declaration.clone();
        let mut dials = self.colours.iter().peekable();
        let mut place = 0;
        colours(&mut filled, &mut |colour| {
            if let Some((_, dial)) = dials.next_if(|(at, _)| *at == place) {
                *colour = dial.at(values).map_or(*colour, |c| c.srgb8().packed());
            }
            place += 1;
        });
        if let Declaration::Gradient(Some(fill)) = &mut filled {
            let fill = alloc::sync::Arc::make_mut(fill);
            for ramp in &self.ramps {
                let Some(layer) = fill.layer_mut(ramp.layer.into()) else {
                    continue;
                };
                let side = usize::from(ramp.dark);
                // The host mixes a named layer after replacing its platform colours.
                #[cfg(any(not(exact_core_product), exact_platform_paint))]
                if !layer.platform.is_empty() {
                    for (dest, (_, stop)) in layer.ramps[side].iter_mut().zip(&ramp.stops) {
                        if let Stop::Dial(dial) = stop {
                            if let Some(c) = dial.at(values) {
                                dest[1] = c.srgb8().packed();
                            }
                        }
                    }
                    continue;
                }
                if let Some(baked) = ramp.at(values) {
                    layer.ramps[side] = baked;
                }
            }
        }
        filled
    }
}

impl Ramp {
    fn at(&self, values: &[u64]) -> Option<Box<[[u32; 2]]>> {
        let stops = self.stops.iter().map(|(at, stop)| {
            let colour = match stop {
                Stop::Fixed(colour) => *colour,
                Stop::Dial(dial) => dial.at(values)?,
            };
            Some((f32::from_bits(*at), colour))
        });
        let stops = stops.collect::<Option<Vec<_>>>()?;
        exact_color::ramp::baked(&stops, self.how, MAX_RAMP)
    }
}

/// Whether the paint of `field` can hold a colour.
pub(crate) fn has_colour(field: F) -> bool {
    match field {
        F::Background
        | F::Border(_)
        | F::Fill
        | F::Stroke
        | F::Tint
        | F::AccentColor
        | F::CaretColor
        | F::TextStrokeColor
        | F::GlassTint
        | F::PressBackgroundColor
        | F::SymbolPalette
        | F::Shadows
        | F::Gradient
        | F::ForegroundBlur => true,
        F::ObjectFit
        | F::SymbolRendering
        | F::SymbolScale
        | F::SymbolColorRenderingMode
        | F::SymbolVariableValueMode
        | F::SymbolEffect
        | F::SymbolValue
        | F::ZIndex
        | F::Opacity
        | F::PressHaptic
        | F::PositionArea
        | F::Translate
        | F::TranslatePercent
        | F::TranslateZ
        | F::Scale
        | F::Rotate
        | F::Transition
        | F::TransformList
        | F::TransformOrigin
        | F::ColorScheme
        | F::FontSmoothing
        | F::TextStrokeWidth
        | F::ScrollEdgeEffect
        | F::ScrollEdgeHidden
        | F::PressOpacity
        | F::PressOpacityTo
        | F::PressScale
        | F::Animation
        | F::ExitAnimation
        | F::AnimationTimeline
        | F::AnimationRange
        | F::AnimationStart
        | F::TimelineScope
        | F::ScrollTimelineName
        | F::ScrollTimelineAxis
        | F::ViewTimelineName
        | F::ViewTimelineAxis
        | F::ViewTimelineInset
        | F::DragTimeline
        | F::Cursor
        | F::StrokeDasharray
        | F::Corner(_)
        | F::VectorMetric(_) => false,
    }
}

/// Visit each colour of a declaration, light before dark, in an order that depends only on its
/// shape. [`Dialed::ramps`] has the stops of a gradient, whose samples are mixed from them.
pub fn colours(declaration: &mut Declaration, visit: &mut dyn FnMut(&mut u32)) {
    match declaration {
        Declaration::Paint(op) if has_colour(op.field) => match &mut op.value {
            #[cfg(any(not(exact_core_product), exact_platform_paint))]
            V::Platform(..) => {}
            V::Pair(pair) | V::Accent(pair) => pair.iter_mut().for_each(visit),
            V::None
            | V::Current
            | V::Origin(..)
            | V::Rotation(..)
            | V::Fit(_)
            | V::Index(_)
            | V::Opacity(_)
            | V::Role(_)
            | V::AccentRole(_)
            | V::RolePair(..)
            | V::Points(_)
            | V::Em(_)
            | V::Rem(_)
            | V::Percent(_)
            | V::Concentric(_)
            | V::Math(_)
            | V::Display(_) => {}
        },
        Declaration::PlaceholderColour(pair) => pair.iter_mut().for_each(visit),
        Declaration::Palette(colours) => {
            for [light, dark, _] in alloc::sync::Arc::make_mut(colours) {
                visit(light);
                visit(dark);
            }
        }
        Declaration::Shadows(list) => {
            for layer in list.layers_mut() {
                match &mut layer.colour {
                    ShadowColour::Current => {}
                    ShadowColour::Fixed(colour) => visit(colour),
                    ShadowColour::Pair(pair) => pair.iter_mut().for_each(&mut *visit),
                }
            }
        }
        Declaration::Set(StyleValue::Color(colour)) => visit(colour),
        Declaration::Set(StyleValue::ColorPair(pair)) => pair.iter_mut().for_each(visit),
        // A keyframe is folded once, so the compiler refuses a dial's colour in one.
        Declaration::KeyframeAnims(_) => {}
        #[cfg(any(not(exact_core_product), exact_vectors))]
        Declaration::Dashes(_) => {}
        #[cfg(any(not(exact_core_product), exact_box_transforms))]
        Declaration::TransformList(_) => {}
        #[cfg(not(exact_core_no_std))]
        Declaration::Transition(_) => {}
        Declaration::Paint(_)
        | Declaration::Gradient(_)
        | Declaration::Moded(_)
        | Declaration::Set(_)
        | Declaration::Clear
        | Declaration::EmptyShadow
        | Declaration::EmptyAnim(_)
        | Declaration::Timeline(_)
        | Declaration::Invalid(_)
        | Declaration::MalformedHeight => {}
    }
}

/// What a step changes outside the paint of the boxes at rest.
#[derive(Default)]
pub(crate) struct Inks {
    /// The text colours that follow a dial: the place of each in [`Modes::inks`], and its value.
    tokens: Vec<(usize, Box<Moded>)>,
    /// The declarations whose look under a pointer reads a dial.
    hovers: BTreeMap<u32, DialSet>,
}

impl Inks {
    /// None for a design without a dial.
    pub(crate) fn of(p: &Plan, links: &Links) -> Option<Box<Self>> {
        if !p.has_dials() {
            return None;
        }
        let Some(parse) = links.styles.map(|unit| unit.parse) else {
            return Some(Box::default());
        };
        let read = || Self::read(p, links, parse);
        Some(Box::new(crate::theme::in_batch(links, p, read)))
    }

    fn read(p: &Plan, links: &Links, parse: StyleLink) -> Self {
        let each = modes::ink_texts(p).enumerate().filter_map(|(at, text)| {
            match parse(p, &INK, &Value::str(text?))? {
                Declaration::Moded(ink) => Some((at, ink)),
                _ => None,
            }
        });
        Self {
            tokens: each.collect(),
            hovers: hovers(p, links),
        }
    }

    /// Give `modes` the colours at the values of its dials, and tell which tokens changed.
    fn fill(&self, modes: &mut Modes, changed: &dyn Fn(u8) -> bool) -> Vec<u16> {
        let mut tokens = Vec::new();
        for (at, ink) in &self.tokens {
            let Some(dial) = ink.dials.first().filter(|dial| dial.follows(changed)) else {
                continue;
            };
            if let Declaration::Set(value) = dial.fill(&ink.values[0], &modes.dials) {
                modes.inks[*at] = value;
                tokens.push((at >> modes.bits) as u16 + 1);
            }
        }
        tokens
    }
}

/// Empty on a host that draws no look of a state.
fn hovers(p: &Plan, links: &Links) -> BTreeMap<u32, DialSet> {
    #[cfg(any(
        exact_hover_look,
        exact_focus_look,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    {
        let parse = links.styles.map(|unit| unit.parse);
        let looks = parse.and_then(|parse| crate::paint::hover::StateLooks::new(p, parse));
        looks.map_or_else(BTreeMap::new, |looks| hovers::of(p, &looks))
    }
    #[cfg(not(any(
        exact_hover_look,
        exact_focus_look,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    )))]
    {
        let _ = (p, links);
        BTreeMap::new()
    }
}

/// The defaults of the dials.
pub(crate) fn initial(p: &Plan) -> Box<[u64]> {
    p.dials.iter().map(|dial| dial.initial.to_bits()).collect()
}

/// Bring the dials of a turn to the values that its state has settled at.
pub(crate) fn stage(
    p: &Plan,
    turn: &mut Turn<'_>,
    inks: &Inks,
    paint: Option<&PaintRows>,
    value: impl Fn(DerivesId) -> Option<f64>,
) -> Result<(), CoreFault> {
    let before = turn.modes().dials.clone();
    let next = p.dials.iter().zip(&before).map(|(dial, before)| {
        let value = value(dial.value).filter(|value| value.is_finite());
        value.map_or(*before, f64::to_bits)
    });
    let next: Box<[u64]> = next.collect();
    if next == before {
        return Ok(());
    }
    let changed = |dial: u8| next.get(usize::from(dial)) != before.get(usize::from(dial));
    let mut modes = turn.modes().clone();
    modes.dials.clone_from(&next);
    let tokens = inks.fill(&mut modes, &changed);
    let dials = (0..next.len()).filter_map(|dial| u8::try_from(dial).ok());
    let dials = dials.filter(|dial| changed(*dial));
    let dials = dials.fold(0, |set, dial| set | dial_set(dial));
    turn.set_dials(
        modes,
        dials,
        |token| tokens.contains(&token),
        |declaration, properties, mode| {
            paint.is_some_and(|rows| rows.follows(p, declaration, properties, mode, &changed))
                || inks
                    .hovers
                    .get(&declaration)
                    .is_some_and(|read| read & dials != 0)
        },
    )
}

/// The declarations that a step can paint anew, by the slot of a node that mounts once, or by
/// the declaration of a repeated one.
pub(crate) fn readers(
    p: &Plan,
    links: &Links,
    paint: Option<&PaintRows>,
    order: &[NodesId],
) -> Option<DialPaint> {
    if !p.has_dials() {
        return None;
    }
    let names: Vec<_> = (p.theme.iter())
        .flat_map(|row| {
            // `accent-color="auto"` reads the design's accent.
            let accent = p.str(row.role).eq_ignore_ascii_case("AccentColor");
            let names = [Some(p.str(row.name)), accent.then_some("auto")];
            let dials = modes::dialled(p, &row);
            names.into_iter().flatten().map(move |name| (name, dials))
        })
        .filter(|(_, dials)| *dials != 0)
        .collect();
    let hovers = crate::theme::in_batch(links, p, || hovers(p, links));
    let reads: Box<[DialSet]> = (0..p.nodes.len() as u32)
        .map(|id| {
            let paint = paint.map_or(0, |_| crate::paint::may_follow(p, NodesId(id), &names));
            paint | hovers.get(&id).copied().unwrap_or_default()
        })
        .collect();
    let order: Box<[NodesId]> = order.into();
    reads.iter().any(|dials| *dials != 0).then(|| {
        Box::new(move |slot: u32, declaration: Option<u32>| {
            let id = declaration.or_else(|| Some(order.get(slot as usize)?.0))?;
            let dials = *reads.get(id as usize)?;
            (dials != 0).then_some((id, dials))
        }) as DialPaint
    })
}

/// `modes` of a replaced design where its dials keep the values that `shown` has, and the
/// text colours that follow them.
pub(crate) fn carried(
    p: &Plan,
    links: &Links,
    mut modes: Modes,
    shown: &Modes,
) -> (Modes, Option<Box<Inks>>) {
    let inks = Inks::of(p, links);
    if let Some(inks) = inks
        .as_ref()
        .filter(|_| modes.dials.len() == shown.dials.len())
    {
        modes.dials.clone_from(&shown.dials);
        inks.fill(&mut modes, &|_| true);
    }
    (modes, inks)
}

/// Bring the paint to the values that a finished turn shows. A refused one leaves both.
pub(crate) fn refill(styles: &mut Option<Box<dyn Operands>>, core: &CoreSession) {
    if let Some(paint) = styles.as_mut().and_then(|styles| styles.paint_mut()) {
        paint.refill(&core.modes().dials);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn compile(design: &str, source: &str) -> Plan {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let app = dir.path().join("app.contract");
        std::fs::write(&app, source).unwrap();
        contract::compile_path(&app).unwrap()
    }

    /// A token that only a mode changes needs no visit in a step of a dial.
    #[test]
    fn a_step_visits_no_box_for_a_colour_that_only_a_mode_changes() {
        let design = "forma dials

dials
  hue: number = 295  in 0..360  step=1  runtime

axes
  dark-style = black | dim

theme
  surface.page = oklch(0.6 0.1 hue)
  surface.bar = #112233
    when dark-style=dim: #445566
";
        let source = r#"component App:
  action pick:
    setDial("hue", 120)
  action dim:
    setMode("dark-style", "dim")
  view:
    column background-color="surface.page":
      column background-color="surface.bar" height=9
      button "120" press=pick
      button "Dim" press=dim
"#;
        let p = compile(design, source);
        let links = crate::tests::DYNAMIC;
        let unit = links.styles.unwrap();
        let prepare = unit.paint.unwrap().prepare;
        let paint = prepare(&p, unit.parse, unit.metric, links.style_column);
        let read = readers(&p, &links, paint.as_ref(), &[]).unwrap();
        let read = (0..p.nodes.len() as u32).filter(|&id| read(0, Some(id)).is_some());
        assert_eq!(read.collect::<Vec<_>>(), [0]);
    }
}
