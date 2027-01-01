//! Host-installed CSS math and environment length resolution (`min()`, `max()`,
//! `clamp()`, `env()`). Unlinked products (such as `#![no_std]` `hello`) carry
//! `math: None` and link zero bytes of comparison-tree evaluation.
use super::*;
use exact_core::{
    layout_seam::{FontBases, FontCalculation, FontSize, LayoutEnv, MeasureFont},
    style_ir::{named::line_and_room, BodyFont, ComputedStyle, StyleValue},
};
pub use exact_layout::{
    AuthoredPercentage, CalcExpression, CalcFunction, CalcId, CalcOperator, CalcValue, LengthValue,
};

/// Resolve a host-interned CSS math/environment expression (`StyleValue::Math(id)`).
/// Arguments: `(id, env, signed, intern)`.
/// Returning `None` means the expression is undefined at computed-value time (e.g.
/// an undefined `viewport-segment-*`), so the property takes its initial value.
pub type MathResolver =
    fn(u32, MathEnv<'_>, bool, &mut dyn FnMut(CalcValue) -> CalcId) -> Option<LengthValue>;

/// A box observes the overlap at its own position. The document remains
/// immutable even when one expression combines both kinds of inset.
pub struct MathEnv<'a> {
    document: &'a LayoutEnv,
    input_px: f64,
    root_font: f32,
    /// The element's used line height in px, asked only by a length that reads it.
    line: Option<&'a dyn Fn() -> Option<f64>>,
    font: Option<(&'a FontBases<'a>, &'a Cell<FontCalculation>)>,
    local: [i32; 5],
    regional: Option<&'a [[i32; 4]; 5]>,
    margins: observations::Margins,
    extension: [i32; 4],
    pane: Option<&'a observations::PaneQuery>,
    rtl: bool,
    read: Option<&'a Cell<InsetReads>>,
}

impl<'a> From<&'a LayoutEnv> for MathEnv<'a> {
    fn from(document: &'a LayoutEnv) -> Self {
        Self {
            document,
            input_px: 0.,
            root_font: BodyFont::default().points(),
            line: None,
            font: None,
            local: [0; 5],
            regional: None,
            margins: Default::default(),
            extension: [0; 4],
            pane: None,
            rtl: false,
            read: None,
        }
    }
}

impl core::ops::Deref for MathEnv<'_> {
    type Target = LayoutEnv;
    fn deref(&self) -> &LayoutEnv {
        self.document
    }
}

// Track sources while evaluating the existing expression, including both
// arms of comparisons. The used length comes from the accepted fragment.
#[derive(Clone, Copy, Default)]
struct InsetReads {
    window: u8,
    local_edges: u8,
    region_credit: [i32; 4],
    region_edges: u8,
    view_edges: u16,
    container: bool,
    margins: bool,
}

impl MathEnv<'_> {
    fn mark_font(&self, f: impl FnOnce(&mut FontCalculation)) {
        if let Some((_, reads)) = self.font {
            let mut next = reads.get();
            f(&mut next);
            reads.set(next);
        }
    }

    fn mark_read(&self, f: impl FnOnce(&mut InsetReads)) {
        if let Some(read) = self.read {
            let mut next = read.get();
            f(&mut next);
            read.set(next);
        }
    }

    fn viewport_length(&self, axis: ViewportAxis, amount: f64) -> f64 {
        self.mark_font(|r| r.reads_viewport = true);
        f64::from(vp_basis(axis, self.viewport)) * amount / 100.
    }

    fn rem(&self, amount: f64) -> f64 {
        self.mark_font(|r| r.reads_root = true);
        f64::from(self.root_font) * amount
    }

    fn font_percent(&self, amount: f64) -> Option<f64> {
        // The scalar path retains an authored zero percentage on the result.
        if self.font.is_none() && amount == 0. {
            return Some(0.);
        }
        let (bases, _) = self.font?;
        self.mark_font(|r| r.reads_parent = true);
        Some(f64::from(bases.parent) * amount / 100.)
    }

    fn container_length(&self, axis: ViewportAxis, n: f64) -> f64 {
        self.mark_read(|r| r.container = true);
        let axes = match self.font {
            Some((bases, _)) => {
                let axes = (bases.pane)();
                self.mark_font(|r| {
                    r.reads_pane = true;
                    r.reads_viewport |= match axis {
                        ViewportAxis::Width => axes[0].is_none(),
                        ViewportAxis::Height => axes[1].is_none(),
                        ViewportAxis::Min | ViewportAxis::Max => axes.contains(&None),
                    };
                });
                axes
            }
            None => self.pane.map(|q| q.size).unwrap_or_default(),
        };
        let size = core::array::from_fn(|i| axes[i].map_or(self.viewport[i], |v| v as f32 / 64.));
        f64::from(vp_basis(axis, size)) * n / 100.
    }

    fn window_edge(&self, edge: u8) -> Option<f64> {
        let value = *self.safe_area.get(usize::from(edge))?;
        self.mark_read(|r| r.window |= 1 << edge);
        Some(f64::from(value))
    }

    fn window_region(&self, region: u8, edge: u8) -> Option<f64> {
        let value = self.regions.inset_or(region, edge, self.safe_area)?;
        self.mark_read(|r| r.window |= 1 << edge);
        Some(f64::from(value))
    }

    // Resolve before tracking reads. Scroll credit and view subscriptions
    // always refer to the physical edge that supplied the value.
    fn physical(&self, edge: u8) -> Option<u8> {
        match edge {
            0..=3 => Some(edge),
            4 | 5 => Some(if (edge == 5) != self.rtl { 1 } else { 3 }),
            _ => None,
        }
    }

    fn window_inset(&self, screen: bool, edge: u8, fallback: Option<f32>) -> Option<f64> {
        let band = if screen {
            self.screen
        } else {
            self.window_content
        };
        Some(f64::from(match band {
            Some(values) => *values.get(usize::from(edge))?,
            None => fallback?,
        }))
    }

    fn title_bar(&self, var: u8, fallback: Option<(f32, f32)>) -> Option<CalcExpression> {
        let reported = match self.titlebar_area {
            Some(area) => Some(*area.get(usize::from(var))?),
            None => None,
        };
        reported_or(reported, fallback)
    }

    fn region_depth(&self, region: u8, edge: u8) -> Option<f64> {
        let edge = usize::from(edge);
        let extension = *self.extension.get(edge)?;
        let value = match self.regional {
            Some(bands) => (bands.get(usize::from(region))?[edge] - extension).max(0),
            None if region < 5 => 0,
            None => return None,
        };
        self.mark_read(|r| {
            r.region_credit[edge] = r.region_credit[edge].max(value);
            r.region_edges |= 1 << edge;
            if region != 0 {
                r.view_edges |= 1 << (4 * usize::from(region - 1) + edge);
            }
        });
        Some(f64::from(value) / 64.)
    }

    fn container_margin(&self, end: bool, fallback: Option<f32>) -> Option<f64> {
        self.mark_read(|r| r.margins = true);
        let observations::Margins::Sides(sides) = self.margins else {
            return fallback.map(f64::from);
        };
        let edge = usize::from(self.physical(4 + u8::from(end))?);
        let value = (sides[edge / 2] - self.extension[edge]).max(0);
        self.mark_read(|r| {
            r.region_credit[edge] = r.region_credit[edge].max(value);
            r.region_edges |= 1 << edge;
        });
        Some(f64::from(value) / 64.)
    }

    fn depth(&self, edge: u8) -> Option<f64> {
        self.mark_read(|r| r.local_edges |= 1 << edge);
        Some(f64::from(*self.local.get(usize::from(edge))?) / 64.)
    }
}

/// Viewport axis for `#![no_std]` static CSS math tables (`O5`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportAxis {
    Width,
    Height,
    Min,
    Max,
}

/// What the host reports, else the `(percent, px)` fallback.
fn reported_or(value: Option<f32>, fallback: Option<(f32, f32)>) -> Option<CalcExpression> {
    let (percent, px) = value.map(|px| (0., px)).or(fallback)?;
    Some(if percent == 0. {
        CalcExpression::pixels(f64::from(px))
    } else {
        linear(f64::from(percent), f64::from(px))
    })
}

/// Compact `#![no_std]`-compatible immutable expression IR emitted into generated
/// products that author CSS math/viewport/environment lengths (`P9`, `O5`).
///
/// Composite nodes store `(start, len)` subslice ranges into the same static
/// `&[MathOp]` slice; the root expression for `StyleValue::Math(id)` (`1..=k`)
/// lives at `roots[id - 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MathOp {
    Auto,
    /// One finite px value supplied by the mounted binding.
    InputPx,
    /// The same value as the amount of the number or length at this index.
    Input(u16),
    Points(f32),
    Percent(f32),
    Number(f64),
    Calc(f32, f32),
    Env(u8, f32),
    Viewport(ViewportAxis, f32),
    Rem(f64),
    /// Line heights of the element itself.
    Lh(f64),
    Px(f64),
    PercentF64(f64),
    ViewportF64(ViewportAxis, f64),
    Container(ViewportAxis, f64),
    EnvInset(u8),
    /// Physical top, right, bottom, left (0..=3), inline start or end (4, 5).
    LocalInset(u8),
    /// A region clipped to this box by the nearest content owner.
    LocalRegion(u8, u8),
    /// Display (true) or content layout rect (false), physical edge and optional fallback.
    WindowInset(bool, u8, Option<f32>),
    KeyboardBottom,
    /// Navigation width at inline start (false) or end (true).
    Bar(bool),
    /// What the controller's margin at inline start (false) or end (true)
    /// still reaches of this box, and an optional fallback.
    ContainerMargin(bool, Option<f32>),
    /// `env(-exact-<region>-inset-<edge>)`: `(region 0..5, edge 0..4)`.
    Region(u8, u8),
    /// `env(-exact-<region>-inset-<edge>) + plus`: compact form `(region, edge, plus)`.
    RegionPlus(u8, u8, f32),
    /// `env(viewport-segment-<var> <x> <y>)`: `(var 0..6, x, y)`.
    /// `var`: `0=width, 1=height, 2=top, 3=left, 4=bottom, 5=right`.
    Segment(u8, u8, u8),
    /// `env(viewport-segment-<var> <x> <y>) + plus`: compact form `(var, x, y, plus)`.
    SegmentPlus(u8, u8, u8, f32),
    /// Index into `[x, y, width, height]` and optional `(percent, px)` fallback.
    TitleBar(u8, Option<(f32, f32)>),
    /// The display's corner radius, with a fallback as in [`Self::TitleBar`].
    DisplayCorner(Option<(f32, f32)>),
    Sum(u16, u16),
    Product(u16, u16),
    Negate(u16),
    Invert(u16),
    Min(u16, u16),
    Max(u16, u16),
    /// `(min_idx, val_idx, max_idx)` where `u16::MAX` represents CSS `none`.
    Clamp(u16, u16, u16),
}

/// Immutable per-product math expression table emitted only when a plan uses
/// `StyleValue::Math(_)` (`P9`: 0 B when unused).
#[derive(Clone, Copy, Debug)]
pub struct MathTable {
    pub roots: &'static [u16],
    pub ops: &'static [MathOp],
}

const MAX_CALC_PX: f64 = 33_554_432.0;

#[inline]
fn narrow_px(v: f64) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(-MAX_CALC_PX, MAX_CALC_PX) as f32 + 0.0
    }
}

#[inline]
fn clamp_px(v: f32, signed: bool) -> Option<LengthValue> {
    if !v.is_finite() {
        return None;
    }
    Some(LengthValue::Px(if signed { v } else { v.max(0.0) }))
}

#[inline]
fn vp_basis(axis: ViewportAxis, vp: [f32; 2]) -> f32 {
    match axis {
        ViewportAxis::Width => vp[0],
        ViewportAxis::Height => vp[1],
        ViewportAxis::Min => vp[0].min(vp[1]),
        ViewportAxis::Max => vp[0].max(vp[1]),
    }
}

#[inline]
fn segment_wide(env: &LayoutEnv, var: u8, x: u8, y: u8) -> Option<f64> {
    let rect = env.fold.segment(x, y)?;
    Some(match var {
        0 => f64::from(rect.width),
        1 => f64::from(rect.height),
        2 => f64::from(rect.y),
        3 => f64::from(rect.x),
        4 => f64::from(rect.y) + f64::from(rect.height),
        5 => f64::from(rect.x) + f64::from(rect.width),
        _ => return None,
    })
}

#[inline]
fn pick_f64(a: f64, b: f64, max: bool) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let a_first = if a == b {
        a.is_sign_negative() != max
    } else {
        (a < b) != max
    };
    if a_first {
        a
    } else {
        b
    }
}

fn px_leaf(op: MathOp, env: &MathEnv<'_>) -> Option<Option<f64>> {
    Some(match op {
        MathOp::InputPx => Some(env.input_px),
        MathOp::Px(v) => Some(v),
        MathOp::Points(v) => Some(f64::from(v)),
        MathOp::Rem(v) => Some(env.rem(v)),
        // Every line of a terminal is one row, and its driver measures none.
        MathOp::Lh(n) => match env.line {
            Some(line) => line().map(|line| line * n),
            None => Some(f64::from(crate::terminal::ROW_PX) * n),
        },
        MathOp::Viewport(axis, n) => Some(env.viewport_length(axis, f64::from(n))),
        MathOp::Container(axis, n) => Some(env.container_length(axis, n)),
        MathOp::ViewportF64(axis, n) => Some(env.viewport_length(axis, n)),
        MathOp::Env(edge, plus) => env.window_edge(edge).map(|v| v + f64::from(plus)),
        MathOp::LocalInset(edge) => env.depth(env.physical(edge)?),
        MathOp::WindowInset(screen, edge, fallback) => {
            env.window_inset(screen, env.physical(edge)?, fallback)
        }
        MathOp::LocalRegion(region, edge) => env.region_depth(region, env.physical(edge)?),
        MathOp::KeyboardBottom => env.depth(4),
        MathOp::Bar(end) => {
            env.mark_read(|r| r.container = true);
            let side = usize::from(end != env.rtl);
            Some(f64::from(env.pane.map_or(0, |q| q.bar[side])) / 64.)
        }
        MathOp::ContainerMargin(end, fallback) => env.container_margin(end, fallback),
        MathOp::EnvInset(edge) => env.window_edge(edge),
        MathOp::Region(region, edge) => env.window_region(region, edge),
        MathOp::RegionPlus(region, edge, plus) => {
            env.window_region(region, edge).map(|v| v + f64::from(plus))
        }
        MathOp::Segment(var, x, y) => segment_wide(env, var, x, y),
        MathOp::SegmentPlus(var, x, y, plus) => {
            segment_wide(env, var, x, y).map(|v| v + f64::from(plus))
        }
        _ => return None,
    })
}

/// The operation at `idx`, with the binding's number as its amount where it takes one.
fn operation(ops: &[MathOp], idx: u16, env: &MathEnv<'_>) -> Option<MathOp> {
    let op = *ops.get(usize::from(idx))?;
    let MathOp::Input(leaf) = op else {
        return Some(op);
    };
    let n = env.input_px;
    Some(match *ops.get(usize::from(leaf))? {
        MathOp::Number(_) => MathOp::Number(n),
        MathOp::PercentF64(_) => MathOp::PercentF64(n),
        MathOp::Rem(_) => MathOp::Rem(n),
        MathOp::Lh(_) => MathOp::Lh(n),
        MathOp::ViewportF64(axis, _) => MathOp::ViewportF64(axis, n),
        MathOp::Container(axis, _) => MathOp::Container(axis, n),
        _ => return None,
    })
}

fn eval_scalar(ops: &[MathOp], idx: u16, env: &MathEnv<'_>) -> Option<f64> {
    let op = operation(ops, idx, env)?;
    if let Some(px) = px_leaf(op, env) {
        return px;
    }
    match op {
        MathOp::Number(v) => Some(v),
        MathOp::TitleBar(var, fallback) => Some(env.title_bar(var, fallback)?.px),
        MathOp::DisplayCorner(fallback) => Some(reported_or(env.display_corner, fallback)?.px),
        MathOp::Sum(start, len) | MathOp::Product(start, len) => {
            let mul = matches!(op, MathOp::Product(..));
            let mut total = if mul { 1.0 } else { 0.0 };
            for i in start..start.checked_add(len)? {
                let v = eval_scalar(ops, i, env)?;
                total = if mul { total * v } else { total + v };
            }
            Some(total)
        }
        MathOp::Negate(inner) => Some(-eval_scalar(ops, inner, env)?),
        MathOp::Invert(inner) => Some(1.0 / eval_scalar(ops, inner, env)?),
        MathOp::Min(start, len) | MathOp::Max(start, len) => {
            let is_max = matches!(op, MathOp::Max(..));
            let mut out: Option<f64> = None;
            for i in start..start.checked_add(len)? {
                let v = eval_scalar(ops, i, env)?;
                out = Some(out.map_or(v, |o| pick_f64(o, v, is_max)));
            }
            out
        }
        MathOp::Clamp(lo, val, hi) => {
            // Visit the arms in eval_calc order so an undefined arm stops
            // observation at the same inset in either evaluator.
            let mut v = eval_scalar(ops, val, env)?;
            let lower = if lo == u16::MAX {
                None
            } else {
                Some(eval_scalar(ops, lo, env)?)
            };
            if hi != u16::MAX {
                v = pick_f64(v, eval_scalar(ops, hi, env)?, false);
            }
            Some(lower.map_or(v, |min| pick_f64(min, v, true)))
        }
        MathOp::Percent(p) => env.font_percent(f64::from(p)),
        MathOp::PercentF64(p) => env.font_percent(p),
        MathOp::Calc(p, px) => Some(env.font_percent(f64::from(p))? + f64::from(px)),
        _ => None,
    }
}

/// Resolve the two axes of a calculated `translate` to px. A percentage is of the box's `size`.
pub fn eval_offset(
    ops: &[MathOp],
    roots: [u16; 2],
    viewport: [f32; 2],
    size: [f32; 2],
) -> Option<[f32; 2]> {
    let axis = |i: usize| {
        let bases = FontBases {
            viewport,
            root: BodyFont::default().points(),
            parent: size[i],
            pane: &|| [None; 2],
        };
        Some(eval_font_ops(ops, roots[i], 0., bases)?.points)
    };
    Some([axis(0)?, axis(1)?])
}

/// Resolve a length of the text to px, as a font size, a line height or the distance of an
/// underline. The distance can be negative, so the caller sets the floor.
pub fn eval_font_ops(
    ops: &[MathOp],
    root: u16,
    input_px: f64,
    bases: FontBases<'_>,
) -> Option<FontCalculation> {
    let document = LayoutEnv {
        viewport: bases.viewport,
        ..LayoutEnv::default()
    };
    let reads = Cell::new(FontCalculation::default());
    let env = MathEnv {
        input_px,
        root_font: bases.root,
        font: Some((&bases, &reads)),
        ..MathEnv::from(&document)
    };
    let points = narrow_px(eval_scalar(ops, root, &env)?);
    Some(FontCalculation {
        points,
        ..reads.get()
    })
}

impl MathTable {
    pub fn font(&self, id: u32, input_px: f64, bases: FontBases<'_>) -> Option<FontCalculation> {
        let root = *self.roots.get(id.checked_sub(1)? as usize)?;
        eval_font_ops(self.ops, root, input_px, bases)
    }

    /// [`eval_offset`] of the expressions `ids`.
    pub fn offset(&self, ids: [u32; 2], viewport: [f32; 2], size: [f32; 2]) -> Option<[f32; 2]> {
        let root = |id: u32| self.roots.get(id.checked_sub(1)? as usize).copied();
        eval_offset(self.ops, [root(ids[0])?, root(ids[1])?], viewport, size)
    }
}

#[inline]
fn linear(percent: f64, px: f64) -> CalcExpression {
    CalcExpression {
        px,
        fraction: percent / 100.,
        percent: AuthoredPercentage::from_basis_points(0),
    }
}

#[inline]
fn linear_px(px: f64) -> CalcValue {
    CalcValue::Linear(CalcExpression::pixels(px))
}

/// Whether a calculation has only the binding's number and constants.
fn settled(ops: &[MathOp], idx: u16) -> bool {
    let all = |start: u16, len: u16| (start..start.saturating_add(len)).all(|i| settled(ops, i));
    match ops.get(usize::from(idx)) {
        Some(MathOp::InputPx | MathOp::Px(_) | MathOp::Number(_)) => true,
        Some(&(MathOp::Input(i) | MathOp::Negate(i) | MathOp::Invert(i))) => settled(ops, i),
        Some(
            &(MathOp::Sum(s, l) | MathOp::Product(s, l) | MathOp::Min(s, l) | MathOp::Max(s, l)),
        ) => all(s, l),
        Some(&MathOp::Clamp(lo, value, hi)) => [lo, value, hi]
            .into_iter()
            .all(|i| i == u16::MAX || settled(ops, i)),
        _ => false,
    }
}

fn eval_calc(ops: &[MathOp], idx: u16, env: &MathEnv<'_>) -> Option<CalcValue> {
    let op = operation(ops, idx, env)?;
    if let Some(px) = px_leaf(op, env) {
        return px.map(linear_px);
    }
    // Such a calculation is one value to the parser when the number is written out. Evaluating it
    // whole keeps the terms from being narrowed before they are added.
    if settled(ops, idx) {
        match scalar_check(ops, idx, &mut false)?.0 {
            0 => return eval_scalar(ops, idx, env).map(CalcValue::Number),
            1 => return eval_scalar(ops, idx, env).map(linear_px),
            _ => {}
        }
    }
    match op {
        MathOp::Percent(p) => Some(CalcValue::Linear(linear(f64::from(p), 0.))),
        MathOp::PercentF64(p) => Some(CalcValue::Linear(linear(p, 0.))),
        MathOp::Number(v) => Some(CalcValue::Number(v)),
        MathOp::TitleBar(var, fallback) => Some(CalcValue::Linear(env.title_bar(var, fallback)?)),
        MathOp::DisplayCorner(fallback) => {
            reported_or(env.display_corner, fallback).map(CalcValue::Linear)
        }
        MathOp::Calc(p, v) => Some(CalcValue::Linear(linear(f64::from(p), f64::from(v)))),
        MathOp::Sum(start, len) | MathOp::Product(start, len) => {
            let end = start.checked_add(len)?;
            if start >= end {
                return None;
            }
            let bin = if matches!(op, MathOp::Sum(..)) {
                CalcOperator::Add
            } else {
                CalcOperator::Multiply
            };
            let mut acc = eval_calc(ops, start, env)?;
            for i in (start + 1)..end {
                acc = CalcValue::binary(bin, acc, eval_calc(ops, i, env)?).ok()?;
            }
            Some(acc)
        }
        MathOp::Negate(inner) => CalcValue::binary(
            CalcOperator::Multiply,
            CalcValue::Number(-1.0),
            eval_calc(ops, inner, env)?,
        )
        .ok(),
        MathOp::Invert(inner) => CalcValue::binary(
            CalcOperator::Divide,
            CalcValue::Number(1.0),
            eval_calc(ops, inner, env)?,
        )
        .ok(),
        MathOp::Min(start, len) | MathOp::Max(start, len) => {
            let end = start.checked_add(len)?;
            let func = if matches!(op, MathOp::Min(..)) {
                CalcFunction::Min
            } else {
                CalcFunction::Max
            };
            let mut args = Vec::with_capacity(usize::from(len));
            for i in start..end {
                args.push(eval_calc(ops, i, env)?);
            }
            CalcValue::compare(func, args).ok()
        }
        MathOp::Clamp(lo, val, hi) => {
            let v = eval_calc(ops, val, env)?;
            let (func, args) = match (lo != u16::MAX, hi != u16::MAX) {
                (true, true) => (
                    CalcFunction::Clamp,
                    vec![eval_calc(ops, lo, env)?, v, eval_calc(ops, hi, env)?],
                ),
                (true, false) => (CalcFunction::Max, vec![eval_calc(ops, lo, env)?, v]),
                (false, true) => (CalcFunction::Min, vec![v, eval_calc(ops, hi, env)?]),
                (false, false) => return Some(v),
            };
            CalcValue::compare(func, args).ok()
        }
        _ => None,
    }
}

/// Evaluate a slice of `MathOp`s rooted at `root` under `env` (`#![no_std]`, single
/// evaluator shared by dynamic `exact-core-link` and static `MathTable`, `P11`).
pub fn eval_ops<'a>(
    ops: &[MathOp],
    root: u16,
    env: impl Into<MathEnv<'a>>,
    signed: bool,
    intern_calc: &mut dyn FnMut(CalcValue) -> CalcId,
) -> Option<LengthValue> {
    let env = &env.into();
    let op = *ops.get(usize::from(root))?;
    match op {
        MathOp::Auto => Some(LengthValue::Auto),
        MathOp::Points(v) => clamp_px(v, signed),
        MathOp::Percent(p) => {
            let scaled = f64::from(p) * 100.0;
            let bp = (scaled + if scaled >= 0.0 { 0.5 } else { -0.5 }) as i32;
            Some(if (f64::from(bp) / 100.0) as f32 == p {
                LengthValue::from_basis_points(bp)
            } else {
                LengthValue::Percent(p / 100.0)
            })
        }
        MathOp::Calc(p, v) if p != 0. => {
            let expr = CalcValue::Linear(linear(f64::from(p), f64::from(v)));
            Some(LengthValue::Calc(intern_calc(if signed {
                expr
            } else {
                expr.at_least_zero()
            })))
        }
        MathOp::Viewport(axis, n) => clamp_px(vp_basis(axis, env.viewport) * n / 100.0, signed),
        _ => expression(ops, root, env, signed, intern_calc),
    }
}

// Check that a `MathOp` subtree is pure-scalar, dimensionally valid, and within `CalcValue`'s
// 64-node cap so `expression` can run `eval_scalar` directly without heap allocations.
fn scalar_check(ops: &[MathOp], idx: u16, percent: &mut bool) -> Option<(i8, usize)> {
    const MAX: usize = 64;
    let op = *ops.get(usize::from(idx))?;
    match op {
        MathOp::Percent(0.) | MathOp::PercentF64(0.) | MathOp::Calc(0., _) => {
            *percent = true;
            Some((1, 1))
        }
        MathOp::Percent(_)
        | MathOp::PercentF64(_)
        | MathOp::Calc(..)
        | MathOp::TitleBar(..)
        | MathOp::DisplayCorner(_)
        | MathOp::Auto => None,
        MathOp::Number(_) => Some((0, 1)),
        MathOp::Input(i) => scalar_check(ops, i, percent),
        MathOp::Negate(i) | MathOp::Invert(i) => {
            let (p, n) = scalar_check(ops, i, percent)?;
            let pow = if matches!(op, MathOp::Invert(_)) {
                p.checked_neg()?
            } else {
                p
            };
            (n <= MAX - 2).then_some((pow, n + 2))
        }
        MathOp::Sum(s, l) | MathOp::Product(s, l) | MathOp::Min(s, l) | MathOp::Max(s, l) => {
            let end = s.checked_add(l).filter(|&e| e > s)?;
            let (mul, cmp) = (
                matches!(op, MathOp::Product(..)),
                matches!(op, MathOp::Min(..) | MathOp::Max(..)),
            );
            let (mut pow, mut nodes) = scalar_check(ops, s, percent)?;
            nodes = nodes.saturating_add(usize::from(cmp));
            for i in (s + 1)..end {
                let (rp, rn) = scalar_check(ops, i, percent)?;
                pow = if mul {
                    pow.checked_add(rp)?
                } else if pow == rp {
                    pow
                } else {
                    return None;
                };
                nodes = nodes.saturating_add(rn).saturating_add(usize::from(!cmp));
                if nodes > MAX {
                    return None;
                }
            }
            (nodes <= MAX).then_some((pow, nodes))
        }
        MathOp::Clamp(lo, val, hi) => {
            let (pow, mut nodes) = scalar_check(ops, val, percent)?;
            for arm in [lo, hi].into_iter().filter(|&a| a != u16::MAX) {
                let (p, n) = scalar_check(ops, arm, percent)?;
                if p != pow {
                    return None;
                }
                nodes = nodes.saturating_add(n);
            }
            nodes = nodes.saturating_add(usize::from(lo != u16::MAX || hi != u16::MAX));
            (nodes <= MAX).then_some((pow, nodes))
        }
        _ => Some((1, 1)),
    }
}

/// A length that still needs a definite basis.
fn zero_percent(px: f32) -> CalcValue {
    CalcExpression {
        px: f64::from(px),
        percent: AuthoredPercentage::from_basis_points(0),
        ..Default::default()
    }
    .into()
}

// Evaluate all terms before narrowing a length or clamping a size.
fn expression(
    ops: &[MathOp],
    root: u16,
    env: &MathEnv<'_>,
    signed: bool,
    intern_calc: &mut dyn FnMut(CalcValue) -> CalcId,
) -> Option<LengthValue> {
    let op = operation(ops, root, env)?;
    if let Some(px) = px_leaf(op, env) {
        return clamp_px(narrow_px(px?), signed);
    }
    let mut percent = false;
    if scalar_check(ops, root, &mut percent).is_some() {
        let px = narrow_px(eval_scalar(ops, root, env)?);
        if percent {
            let px = if signed { px } else { px.max(0.) };
            return Some(LengthValue::Calc(intern_calc(zero_percent(px))));
        }
        return clamp_px(px, signed);
    }
    let calc = eval_calc(ops, root, env)?;
    if !calc.reads_basis() {
        let v = narrow_px(eval_scalar(ops, root, env)?);
        return clamp_px(v, signed);
    }
    // CSS Values 4 §10.9: a calculation that is not a number is zero, whatever its percentage.
    let val = if calc.has_nan() {
        zero_percent(0.)
    } else if signed {
        calc
    } else {
        calc.at_least_zero()
    };
    Some(LengthValue::Calc(intern_calc(val)))
}

/// Evaluate an entry `id` (`1..=table.roots.len()`) from an immutable static
/// [`MathTable`] with exact parity to dynamic `exact-core-link::math::resolve`
/// (`#![no_std]`, zero `exact-kernel` dependency).
pub fn eval_table<'a>(
    table: &MathTable,
    id: u32,
    env: impl Into<MathEnv<'a>>,
    signed: bool,
    intern_calc: &mut dyn FnMut(CalcValue) -> CalcId,
) -> Option<LengthValue> {
    let root = *table.roots.get(id.checked_sub(1)? as usize)?;
    eval_ops(table.ops, root, env, signed, intern_calc)
}

// Only drivers with a box calculation need to retain and roll back its root.
pub(super) struct BoxMath {
    resolve: MathResolver,
    lines: Option<LineHeight>,
    /// The font of the box being solved, when `lines` reads it.
    font: Option<FontSize>,
    /// The text size category that limits the box being solved, or zero.
    #[cfg(exact_text_limit)]
    limit: u16,
    pub root: BodyFont,
    pub before: Option<BodyFont>,
    pub(super) nodes: BTreeSet<SlotId>,
}

/// The used line height of a font in px.
type LineHeight = fn(&TextSource, FontSize) -> Option<f64>;

/// The height a font declares for its lines, or that of a line in its first available face with
/// the room before the next one.
fn line_height(source: &TextSource, font: FontSize) -> Option<f64> {
    let (line, room) = font.leading().map_or((None, 0.), line_and_room);
    let room = f64::from(room);
    if let Some(line) = line {
        return Some(f64::from(line) + room);
    }
    let font = MeasureFont {
        size: font,
        typography: None,
        runs: None,
    };
    let (line, points) = source.unwrapped("0", font, i32::MAX).ok()?;
    let height = points.map_or(f64::from(line.height) / 64., |p| f64::from(p[1]));
    Some(height + room)
}

/// Resolve `lh` in a driver that [`with_math`] prepared. Without a length in `lh`, nothing
/// measures a line.
pub fn with_lines(mut driver: Box<dyn LayoutDriver>) -> Result<Box<dyn LayoutDriver>, String> {
    if let Some(math) = (&mut *driver as &mut dyn core::any::Any)
        .downcast_mut::<CoreLayoutDriver>()
        .and_then(|inner| inner.math.as_deref_mut())
    {
        math.lines = Some(line_height);
    }
    Ok(driver)
}

/// Attach a CSS math/environment length resolver to a `CoreLayoutDriver` or terminal driver.
/// Non-core custom drivers (e.g. test doubles) are returned unchanged.
pub fn with_math(
    mut driver: Box<dyn LayoutDriver>,
    resolver: MathResolver,
) -> Result<Box<dyn LayoutDriver>, String> {
    let linked = |driver: &CoreLayoutDriver| {
        let nodes = driver
            .nodes
            .iter()
            .filter_map(|(b, m)| {
                (m.key.is_some() && has_math(&m.style)).then_some(SlotId {
                    slot: b as u32,
                    generation: (b >> 32) as u32,
                })
            })
            .collect();
        Box::new(BoxMath {
            resolve: resolver,
            lines: None,
            font: None,
            #[cfg(exact_text_limit)]
            limit: 0,
            root: BodyFont::default(),
            before: None,
            nodes,
        })
    };
    if let Some(inner) =
        (&mut *driver as &mut dyn core::any::Any).downcast_mut::<CoreLayoutDriver>()
    {
        inner.math = Some(linked(inner));
        inner.job.share_calculations();
    } else if let Some(term) = (&mut *driver as &mut dyn core::any::Any)
        .downcast_mut::<crate::terminal::TerminalLayoutDriver>()
    {
        term.0.math = Some(linked(&term.0));
        term.0.job.share_calculations();
    }
    Ok(driver)
}

pub(crate) fn has_math(style: &ComputedStyle) -> bool {
    let m = |v: StyleValue| matches!(v, StyleValue::Math(_) | StyleValue::MathPx(..));
    m(style.width)
        || m(style.height)
        || m(style.flex_basis)
        || style.limits.iter().flatten().copied().any(m)
        || style.insets.iter().copied().any(m)
        || style.padding.iter().copied().any(m)
        || style.margin.iter().copied().any(m)
        || style.gap.iter().copied().any(m)
}

impl CoreLayoutDriver {
    pub(super) fn resolve_before_extension(
        &mut self,
        (id, input_px): (u32, f64),
        signed: bool,
        initial: LengthValue,
        padding: Option<usize>,
        by: [i32; 4],
    ) -> Result<(LengthValue, Option<i32>), CoreFault> {
        let math = self.math.as_deref().ok_or(CoreFault::MalformedStyle)?;
        let vp = self.viewport_px();
        let env = match self.env.as_deref() {
            Some(held) => LayoutEnv {
                viewport: if held.viewport[0] > 0.0 && held.viewport[1] > 0.0 {
                    held.viewport
                } else {
                    vp
                },
                ..*held
            },
            None => LayoutEnv {
                safe_area: self.safe_area.map(|v| v as f32 / 64.),
                viewport: vp,
                ..LayoutEnv::default()
            },
        };
        let read = Cell::new(InsetReads::default());
        let slot = self.math_slot.map(|(id, _)| id);
        let reader = slot.and_then(|s| self.observations.as_ref()?.readers.get(&s));
        let place = |r: &observations::Depths| if signed { r.place } else { r.insets };
        let mut local = reader.map(place).unwrap_or_default();
        if by != [0; 4] {
            for i in 0..4 {
                local[i] = (local[i] - by[i]).max(0);
            }
            local[4] = (local[4] - by[2]).max(0);
        }
        let measurer = &self.measurer;
        let line = math.lines.zip(math.font);
        #[cfg(exact_text_limit)]
        let root = math.root.limited(math.limit);
        #[cfg(not(exact_text_limit))]
        let root = math.root;
        let line = line.map(|(height, font)| move || height(&measurer.borrow(), font));
        let input = MathEnv {
            input_px,
            line: line.as_ref().map(|line| line as &dyn Fn() -> Option<f64>),
            pane: slot.and_then(|s| self.observations.as_ref()?.queries.get(&s)),
            rtl: self.math_slot.is_some_and(|(_, rtl)| rtl),
            document: &env,
            root_font: root.points(),
            font: None,
            local,
            regional: reader.and_then(|r| Some(&r.regions.as_deref()?[usize::from(signed)])),
            margins: reader.map_or(Default::default(), |r| r.margins[usize::from(signed)]),
            extension: by,
            read: Some(&read),
        };
        let resolved = (math.resolve)(id, input, signed, &mut |val| {
            self.job.intern_calc_value(val)
        });
        let sources = read.get();
        if sources.container {
            if !cfg!(exact_pane_queries) {
                return Err(CoreFault::InvalidPlan);
            }
            let slot = slot.ok_or(CoreFault::InvalidPlan)?;
            self.observe_query(slot);
        }
        if sources.local_edges != 0 || sources.region_edges != 0 || sources.margins {
            let slot = slot.ok_or(CoreFault::InvalidPlan)?;
            exact_core::layout_diagnostics! {
                self.inset_changes.reads |= sources.local_edges;
            }
            self.observe_reader(
                slot,
                sources.region_edges != 0,
                sources.view_edges,
                sources.margins,
            );
        }
        let mut limit = 0;
        let mut matched = false;
        if let Some(edge) = padding {
            matched =
                (sources.local_edges | sources.window | sources.region_edges) & (1 << edge) != 0;
            if sources.window & (1 << edge) != 0 {
                limit = self.safe_area[edge];
            }
            if sources.local_edges & (1 << edge) != 0 {
                limit = limit.max(local[edge]);
            }
            // The part beyond the safe band is an ordinary layout margin.
            limit = limit.max(sources.region_credit[edge].min(local[edge]));
            if edge == 2 && sources.local_edges & (1 << 4) != 0 {
                matched = true;
                limit = limit.max(local[4]);
            }
        }
        Ok((resolved.unwrap_or(initial), matched.then_some(limit)))
    }

    fn viewport_px(&self) -> [f32; 2] {
        [
            self.viewport_space.width as f32 / 64.,
            self.viewport_space.height as f32 / 64.,
        ]
    }

    pub(crate) fn update_safe_area(&mut self, values: [i32; 4]) -> Result<(), CoreFault> {
        let safe_area = values.map(|v| v as f32 / 64.);
        let env = match self.env.as_deref() {
            Some(held) => LayoutEnv { safe_area, ..*held },
            None => LayoutEnv {
                safe_area,
                viewport: self.viewport_px(),
                ..LayoutEnv::default()
            },
        };
        self.update_env(&env)
    }

    pub(crate) fn set_math_tracked(&mut self, slot: SlotId, present: bool) {
        let Some(math) = &mut self.math else { return };
        let changed = if present {
            math.nodes.insert(slot)
        } else {
            !math.nodes.is_empty() && math.nodes.remove(&slot)
        };
        if changed && !present {
            // A shared fixed style skips conversion, including its padding read.
            self.record_padding(slot, [None; 4]);
        }
        if changed && self.txn_active {
            self.undo.push(DriverUndo::MathReader(slot, !present));
        }
    }

    /// Whether `style` has a calculation, which is noted for `slot` with the font that its `lh`
    /// reads. A line of a field is a line of its text, without the height of the editor.
    pub(crate) fn track_math(&mut self, slot: SlotId, style: &ComputedStyle) -> bool {
        let present = self.math.is_some() && has_math(style);
        self.set_math_tracked(slot, present);
        let math = self.math.as_deref_mut().filter(|_| present);
        #[cfg(exact_text_limit)]
        let math = math.map(|math| {
            math.limit = style.text_limit();
            math
        });
        if let Some(math) = math.filter(|m| m.lines.is_some()) {
            math.font = Some(font_size(LayoutKind::Text, style));
        }
        present
    }

    /// Solve lengths again after the host's faces have changed.
    pub(crate) fn restyle_lines(&mut self) {
        if self.math.as_ref().is_some_and(|m| m.lines.is_some()) {
            // These styles solved before, and a face changes nothing that can refuse one.
            let solved = self.restyle_math_nodes();
            debug_assert!(solved.is_ok());
        }
    }

    pub(crate) fn commit_math(&mut self) {
        if let Some(math) = &mut self.math {
            math.before = None;
        }
    }

    pub(crate) fn rollback_math(&mut self) {
        if let Some(math) = &mut self.math {
            if let Some(root) = math.before.take() {
                math.root = root;
            }
        }
    }

    pub(crate) fn update_root_font(&mut self, root: BodyFont) -> Result<bool, CoreFault> {
        let Some(math) = &mut self.math else {
            return Ok(false);
        };
        if math.root == root {
            return Ok(false);
        }
        if self.txn_active {
            math.before.get_or_insert(math.root);
        }
        math.root = root;
        self.restyle_math_nodes()?;
        Ok(true)
    }

    pub(crate) fn update_env(&mut self, next: &LayoutEnv) -> Result<(), CoreFault> {
        let units = next.safe_area_units().ok_or(CoreFault::OutOfBounds)?;
        let env_changed = self.env.as_deref() != Some(next);
        let safe_changed = self.safe_area != units;
        if !env_changed && !safe_changed {
            return Ok(());
        }
        if self.txn_active {
            if self.safe_area_before.is_none() {
                self.safe_area_before = Some(self.safe_area);
            }
            if self.env_before.is_none() {
                self.env_before = Some(self.env.clone());
            }
        }
        self.safe_area = units;
        self.env = Some(Box::new(*next));
        self.restyle_math_nodes()
    }

    pub(crate) fn restyle_math_nodes(&mut self) -> Result<(), CoreFault> {
        let Some(math) = self.math.as_deref().filter(|m| !m.nodes.is_empty()) else {
            return Ok(());
        };
        let slots: Vec<SlotId> = math.nodes.iter().copied().collect();
        for slot in slots {
            #[cfg(exact_view_that_fits)]
            self.forget_width(slot);
            self.restyle_slot(slot)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
