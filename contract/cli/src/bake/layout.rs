//! Hostless exact-layout bridge over [`exact_kernel_style::style_tree::StyleTree`] for
//! build-time layout lint (`bake_lint`), previews, and snapshot placement checks.
//!
//! Lays out a [`StyleTree`] directly on `exact-layout` (`layout/api`, `layout/block`,
//! `layout/flex`, `layout/grid`) and `exact_kernel_style::mono_text::Monospace` with zero
//! `exact-kernel` dependency.

use exact_kernel_style::control::{control_kind, default_control_size, ControlKind};
use exact_kernel_style::mono_text::{AxisOffer, FromStyleRows as _, Monospace, Paragraph, TextRun};
use exact_kernel_style::style_tree::{StyleNodeRef, StyleTree};
use exact_kernel_style::{
    AlignContent, AlignItems, AlignSelf, Appearance, BorderStyle, BoxSizing, Dimension, Direction,
    Display, Env, FlexDirection, FlexWrap, JustifyContent, NodeType, Overflow, PositionType,
    PropId, RowValue, StyleId, StyleProps,
};
use exact_layout::{
    self as el, Available, BoxStyle, Budget, CalcExpression, ConstraintSpace, DeterministicShaper,
    EnvRevision, LayoutJob, LayoutReleases, LayoutTree as _, LayoutUnit, LeafFailure, LeafMetrics,
    LeafSizing, LengthValue, MeasureLeaf, MinMaxSizes, NodeKey, Poll, Rounding, Shaper as _,
    SimpleTree, Solver, SolverRegistry,
};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Absolute laid-out border-box frame in points.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    /// X offset relative to the layout root in points.
    pub x: f32,
    /// Y offset relative to the layout root in points.
    pub y: f32,
    /// Border-box width in points.
    pub width: f32,
    /// Border-box height in points.
    pub height: f32,
    /// Bottom padding in points, with percentages and `env()` resolved.
    pub padding_bottom: f32,
}

fn px(v: f32) -> LayoutUnit {
    LayoutUnit::saturating_from_f64(f64::from(v), Rounding::NearestAway).unwrap_or(LayoutUnit::ZERO)
}

fn from_unit(u: LayoutUnit) -> f32 {
    u.to_f64() as f32
}

struct TextLeaf {
    text: String,
    paragraph: Paragraph,
    reserved: [LayoutUnit; 2],
    intrinsic: OnceCell<([MinMaxSizes; 2], Option<LayoutUnit>)>,
}

impl MeasureLeaf for TextLeaf {
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let mono = Monospace::default();
        let runs = [TextRun::new(&self.text, self.paragraph.strut)];
        let height = |h| px(h).max(self.reserved[1]);
        let &(contributions, natural_baseline) = self.intrinsic.get_or_init(|| {
            let width = |w| px(w).max(self.reserved[0]);
            let min = mono.measure(&runs, &self.paragraph, AxisOffer::MinContent);
            let max = mono.measure(&runs, &self.paragraph, AxisOffer::MaxContent);
            let inline = MinMaxSizes {
                min_content: width(min.width),
                max_content: width(max.width),
            };
            let block = MinMaxSizes {
                min_content: height(max.height),
                max_content: height(min.height),
            };
            ([inline, block], max.first_baseline.map(px))
        });
        let (block, baseline) = match known[0] {
            None => (contributions[1].min_content, natural_baseline),
            Some(w) => {
                let m = mono.measure(&runs, &self.paragraph, AxisOffer::Definite(from_unit(w)));
                (height(m.height), m.first_baseline.map(px))
            }
        };
        Ok(LeafMetrics {
            size: [
                known[0].unwrap_or(contributions[0].max_content),
                known[1].unwrap_or(block),
            ],
            has_natural_size: true,
            compresses: false,
            contributions,
            ratio: None,
            baseline,
            widest_line: LayoutUnit::ZERO,
        })
    }
}

struct FixedLeaf {
    width: f32,
    height: f32,
    has_ratio: bool,
}

impl MeasureLeaf for FixedLeaf {
    fn measure(&self, known: [Option<LayoutUnit>; 2]) -> Result<LeafMetrics, LeafFailure> {
        let w = px(self.width);
        let h = px(self.height);
        Ok(LeafMetrics {
            size: [known[0].unwrap_or(w), known[1].unwrap_or(h)],
            has_natural_size: true,
            compresses: false,
            contributions: [
                MinMaxSizes {
                    min_content: w,
                    max_content: w,
                },
                MinMaxSizes {
                    min_content: h,
                    max_content: h,
                },
            ],
            ratio: (self.has_ratio && self.width > 0.0 && self.height > 0.0)
                .then(|| f64::from(self.width) / f64::from(self.height)),
            baseline: Some(h),
            widest_line: LayoutUnit::ZERO,
        })
    }
}

fn lower_dim(
    d: &Dimension,
    env: &Env,
    calc: &mut el::CalcTable,
    auto_default: LengthValue,
) -> LengthValue {
    match d {
        Dimension::Auto => auto_default,
        Dimension::Intrinsic(size) => {
            use exact_kernel_style::style::IntrinsicSize;
            LengthValue::Keyword(match size {
                IntrinsicSize::MinContent => el::SizeKeyword::MinContent,
                IntrinsicSize::MaxContent => el::SizeKeyword::MaxContent,
                IntrinsicSize::FitContent => el::SizeKeyword::FitContent,
            })
        }
        Dimension::Points(v) => LengthValue::Px(*v),
        Dimension::Percent(p) => match exact_num::roundtrip_basis_points(*p) {
            Some(bp) => LengthValue::from_basis_points(bp),
            None => LengthValue::Percent(*p / 100.),
        },
        Dimension::Calc(p, v) => LengthValue::Calc(calc.insert(CalcExpression {
            px: f64::from(*v),
            fraction: f64::from(*p) / 100.0,
            percent: Default::default(),
        })),
        Dimension::Viewport(unit, n) => LengthValue::Px(n * unit.basis(env) / 100.0),
        Dimension::Env(..)
        | Dimension::Region(..)
        | Dimension::Segment(..)
        // The preview's text has no measured line, so an `lh` is a terminal's row.
        | Dimension::Compare(_) => match d.clone().in_rows().resolve(env) {
            // A percentage inside a comparison finds no basis here.
            resolved @ Dimension::Compare(_) => {
                let v = resolved.at_basis(env, 0.0);
                if v.is_finite() {
                    LengthValue::Px(v)
                } else {
                    auto_default
                }
            }
            resolved => lower_dim(&resolved, env, calc, auto_default),
        },
    }
}

fn lower_overflow(o: Overflow) -> el::Overflow {
    match o {
        Overflow::Visible => el::Overflow::Visible,
        Overflow::Hidden => el::Overflow::Hidden,
        Overflow::Clip => el::Overflow::Clip,
        Overflow::Scroll => el::Overflow::Scroll,
        Overflow::Auto => el::Overflow::Auto,
    }
}

fn lower_style(node: &StyleNodeRef<'_>, env: &Env, calc: &mut el::CalcTable) -> BoxStyle {
    let s: &StyleProps = node.style;
    let display = match s.display {
        Display::None => el::Display::None,
        Display::Block => el::Display::Block,
        Display::Flex => el::Display::Flex,
        Display::InlineFlex => el::Display::InlineFlex,
        Display::Grid => el::Display::Grid,
    };
    let position = match s.position_type {
        PositionType::Static => el::Position::Static,
        PositionType::Relative => el::Position::Relative,
        PositionType::Absolute => el::Position::Absolute,
        PositionType::Sticky => el::Position::Sticky,
        PositionType::Fixed => el::Position::Fixed,
    };
    let border_side = |w: f32, st: BorderStyle| match st {
        BorderStyle::None | BorderStyle::Hidden => LayoutUnit::ZERO,
        _ => px(w.max(0.0)),
    };
    let ov_y = if matches!(node.node_type, NodeType::ScrollView | NodeType::List)
        && !s.mask.has(StyleId::OverflowY)
    {
        el::Overflow::Auto
    } else {
        lower_overflow(s.overflow_y)
    };
    let leaf_sizing = match node.node_type {
        NodeType::Text => LeafSizing::BlockText,
        NodeType::TextInput
            if node.style.field_sizing == exact_kernel_style::FieldSizing::Content =>
        {
            LeafSizing::BlockText
        }
        NodeType::Image | NodeType::Svg | NodeType::WebView => LeafSizing::Replaced {
            ratio_from_host: true,
        },
        NodeType::Canvas if node.children().is_empty() => LeafSizing::Replaced {
            ratio_from_host: true,
        },
        _ => LeafSizing::Intrinsic,
    };
    let mut size = [
        lower_dim(&s.width, env, calc, LengthValue::Auto),
        lower_dim(&s.height, env, calc, LengthValue::Auto),
    ];
    if node.node_type == NodeType::Canvas
        && matches!(size[0], LengthValue::Auto)
        && matches!(size[1], LengthValue::Auto)
    {
        size = [LengthValue::Px(300.0), LengthValue::Px(150.0)];
    }
    let direction = node.computed_row(StyleId::Direction, |r| r.direction);
    let dir = match direction {
        Direction::Ltr => el::Direction::Ltr,
        Direction::Rtl => el::Direction::Rtl,
    };
    let is_block_button = node.node_type == NodeType::Pressable
        && display == el::Display::Block
        && node.props.str(PropId::AccessibilityRole) == Some("button");
    let align_content = if is_block_button && !s.mask.has(StyleId::AlignContent) {
        el::AlignContent::Center
    } else {
        match s.align_content {
            AlignContent::Normal => el::AlignContent::Normal,
            AlignContent::Stretch => el::AlignContent::Stretch,
            AlignContent::FlexStart | AlignContent::UnsafeFlexStart => el::AlignContent::FlexStart,
            AlignContent::SafeFlexStart => el::AlignContent::SafeFlexStart,
            AlignContent::FlexEnd => el::AlignContent::FlexEnd,
            AlignContent::UnsafeFlexEnd => el::AlignContent::UnsafeFlexEnd,
            AlignContent::SafeFlexEnd => el::AlignContent::SafeFlexEnd,
            AlignContent::Start | AlignContent::UnsafeStart | AlignContent::SafeStart => {
                el::AlignContent::Start
            }
            AlignContent::End => el::AlignContent::End,
            AlignContent::UnsafeEnd => el::AlignContent::UnsafeEnd,
            AlignContent::SafeEnd => el::AlignContent::SafeEnd,
            AlignContent::Center => el::AlignContent::Center,
            AlignContent::UnsafeCenter => el::AlignContent::UnsafeCenter,
            AlignContent::SafeCenter => el::AlignContent::SafeCenter,
            AlignContent::SpaceBetween => el::AlignContent::SpaceBetween,
            AlignContent::SpaceAround => el::AlignContent::SpaceAround,
            AlignContent::SpaceEvenly => el::AlignContent::SpaceEvenly,
        }
    };
    let aspect_ratio = s
        .rare
        .aspect_ratio
        .preferred()
        .filter(|r| r.is_finite() && *r > 0.0)
        .map(|r| el::AspectRatio::new(r, 1.0));
    let mut out = BoxStyle {
        display,
        position,
        contains_fixed: exact_core_plan::FIXED_EFFECTS.iter().any(|&id| {
            s.mask.has(id)
                && match s.get(id) {
                    RowValue::Number(0.) if id == StyleId::Perspective => false,
                    RowValue::Filter(f) => !f.is_none(),
                    RowValue::BackdropFilter(f) => !f.is_none(),
                    RowValue::Transform(t) => !t.is_none(),
                    _ => true,
                }
        }) || matches!(s.get(StyleId::Transition), RowValue::Transitions(t) if exact_core_plan::fixed_transition(t))
            || node.props.str(PropId::SemanticTag) == Some("dialog")
            || node.props.get(PropId::Popover).is_some()
            || matches!(
                node.props.str(PropId::NavigationPresentation),
                Some("sheet" | "modal")
            ),
        order: s.order,
        inset: s
            .inset_rows(|| direction)
            .map(|(_, d)| lower_dim(d, env, calc, LengthValue::Auto)),
        size,
        min_size: [
            lower_dim(&s.min_width, env, calc, LengthValue::Auto),
            lower_dim(&s.min_height, env, calc, LengthValue::Auto),
        ],
        max_size: [
            lower_dim(&s.max_width, env, calc, LengthValue::Auto),
            lower_dim(&s.max_height, env, calc, LengthValue::Auto),
        ],
        box_sizing: match s.box_sizing {
            BoxSizing::ContentBox => el::BoxSizing::ContentBox,
            BoxSizing::BorderBox => el::BoxSizing::BorderBox,
        },
        padding: s
            .padding_rows(direction)
            .map(|d| lower_dim(d, env, calc, LengthValue::Px(0.0))),
        margin: s
            .margin_rows(direction)
            .map(|d| lower_dim(d, env, calc, LengthValue::Px(0.0))),
        border: el::LayoutSides {
            top: border_side(s.border_width_top, s.border_style_top),
            right: border_side(s.border_width_right, s.border_style_right),
            bottom: border_side(s.border_width_bottom, s.border_style_bottom),
            left: border_side(s.border_width_left, s.border_style_left),
        },
        overflow: [lower_overflow(s.overflow_x), ov_y],
        flex_direction: match s.flex_direction {
            FlexDirection::Row => el::FlexDirection::Row,
            FlexDirection::RowReverse => el::FlexDirection::RowReverse,
            FlexDirection::Column => el::FlexDirection::Column,
            FlexDirection::ColumnReverse => el::FlexDirection::ColumnReverse,
        },
        flex_wrap: match s.flex_wrap {
            FlexWrap::Nowrap => el::FlexWrap::Nowrap,
            FlexWrap::Wrap => el::FlexWrap::Wrap,
            FlexWrap::WrapReverse => el::FlexWrap::WrapReverse,
        },
        flex_grow: s.flex_grow,
        flex_shrink: s.flex_shrink,
        flex_basis: lower_dim(&s.flex_basis, env, calc, LengthValue::Auto),
        gap: [
            LengthValue::Px(s.column_gap.max(0.0)),
            LengthValue::Px(s.row_gap.max(0.0)),
        ],
        align_items: match s.align_items {
            AlignItems::Normal => el::AlignItems::Normal,
            AlignItems::Stretch => el::AlignItems::Stretch,
            AlignItems::FlexStart | AlignItems::UnsafeFlexStart => el::AlignItems::FlexStart,
            AlignItems::SafeFlexStart => el::AlignItems::SafeFlexStart,
            AlignItems::FlexEnd | AlignItems::UnsafeFlexEnd => el::AlignItems::FlexEnd,
            AlignItems::SafeFlexEnd => el::AlignItems::SafeFlexEnd,
            AlignItems::Start
            | AlignItems::SelfStart
            | AlignItems::UnsafeStart
            | AlignItems::SafeStart => el::AlignItems::Start,
            AlignItems::End | AlignItems::SelfEnd | AlignItems::UnsafeEnd => el::AlignItems::End,
            AlignItems::SafeEnd => el::AlignItems::SafeEnd,
            AlignItems::Center | AlignItems::UnsafeCenter => el::AlignItems::Center,
            AlignItems::SafeCenter => el::AlignItems::SafeCenter,
            AlignItems::Baseline => el::AlignItems::Baseline,
        },
        align_self: match s.align_self {
            AlignSelf::Auto => el::AlignSelf::Auto,
            AlignSelf::Stretch => el::AlignSelf::Stretch,
            AlignSelf::FlexStart | AlignSelf::UnsafeFlexStart => el::AlignSelf::FlexStart,
            AlignSelf::SafeFlexStart => el::AlignSelf::SafeFlexStart,
            AlignSelf::FlexEnd | AlignSelf::UnsafeFlexEnd => el::AlignSelf::FlexEnd,
            AlignSelf::SafeFlexEnd => el::AlignSelf::SafeFlexEnd,
            AlignSelf::Start
            | AlignSelf::SelfStart
            | AlignSelf::UnsafeStart
            | AlignSelf::SafeStart => el::AlignSelf::Start,
            AlignSelf::End | AlignSelf::SelfEnd | AlignSelf::UnsafeEnd => el::AlignSelf::End,
            AlignSelf::SafeEnd => el::AlignSelf::SafeEnd,
            AlignSelf::Center | AlignSelf::UnsafeCenter => el::AlignSelf::Center,
            AlignSelf::SafeCenter => el::AlignSelf::SafeCenter,
            AlignSelf::Baseline => el::AlignSelf::Baseline,
        },
        justify_content: match s.justify_content {
            JustifyContent::Normal => el::JustifyContent::Normal,
            JustifyContent::FlexStart | JustifyContent::UnsafeFlexStart => {
                el::JustifyContent::FlexStart
            }
            JustifyContent::SafeFlexStart => el::JustifyContent::SafeFlexStart,
            JustifyContent::FlexEnd | JustifyContent::UnsafeFlexEnd => el::JustifyContent::FlexEnd,
            JustifyContent::SafeFlexEnd => el::JustifyContent::SafeFlexEnd,
            JustifyContent::Start | JustifyContent::UnsafeStart | JustifyContent::SafeStart => {
                el::JustifyContent::Start
            }
            JustifyContent::End | JustifyContent::UnsafeEnd => el::JustifyContent::End,
            JustifyContent::SafeEnd => el::JustifyContent::SafeEnd,
            JustifyContent::Center | JustifyContent::UnsafeCenter => el::JustifyContent::Center,
            JustifyContent::SafeCenter => el::JustifyContent::SafeCenter,
            JustifyContent::SpaceBetween => el::JustifyContent::SpaceBetween,
            JustifyContent::SpaceAround => el::JustifyContent::SpaceAround,
            JustifyContent::SpaceEvenly => el::JustifyContent::SpaceEvenly,
        },
        align_content,
        aspect_ratio,
        writing: el::Writing {
            direction: dir,
            mode: el::WritingMode::HorizontalTb,
        },
        leaf_sizing,
        ..Default::default()
    };
    if matches!(
        s.align_self,
        AlignSelf::UnsafeStart
            | AlignSelf::UnsafeCenter
            | AlignSelf::UnsafeEnd
            | AlignSelf::UnsafeFlexStart
            | AlignSelf::UnsafeFlexEnd
    ) {
        // Between two insets a positioned box is safe unless this says otherwise.
        out.grid_item.align_self = el::GridAlignment::Unsafe(out.align_self);
    }
    if node.node_type == NodeType::Text
        && s.writing_mode == exact_kernel_style::WritingMode::VerticalRl
    {
        out.set_vertical_text();
    }
    out
}

fn collect_text_runs(tree: &StyleTree, id: u32, out: &mut String) {
    let Some(node) = tree.node(id) else {
        return;
    };
    if let Some(t) = node.props.str(PropId::Text) {
        out.push_str(t);
        if node.props.str(PropId::SemanticTag) == Some("time") {
            return;
        }
    }
    for child in node.children() {
        if tree
            .node(child)
            .is_some_and(|c| c.node_type == NodeType::Text)
        {
            collect_text_runs(tree, child, out);
        }
    }
}

fn is_leaf_node(node: &StyleNodeRef<'_>) -> bool {
    match node.node_type {
        NodeType::Text
        | NodeType::TextInput
        | NodeType::Image
        | NodeType::Svg
        | NodeType::WebView => true,
        NodeType::Canvas => node.children().is_empty(),
        NodeType::Control => {
            let kind = control_kind(node.node_type, node.props);
            kind != Some(ControlKind::Button) || node.style.appearance != Appearance::None
        }
        _ => false,
    }
}

fn make_leaf(tree: &StyleTree, node: &StyleNodeRef<'_>) -> Rc<dyn MeasureLeaf> {
    let em = node.computed_row(StyleId::FontSize, |s| s.font_size);
    match node.node_type {
        NodeType::Text => {
            let mut text = String::new();
            collect_text_runs(tree, node.id, &mut text);
            let resolved = node.computed_style(exact_kernel_style::StyleMask::INHERITED);
            let paragraph = Paragraph::from_style(&resolved);
            let mut reserved = [LayoutUnit::ZERO; 2];
            if let Some(samples) = node.props.str(PropId::TextReservation) {
                let mono = Monospace::default();
                for sample in samples.lines() {
                    let runs = [TextRun::new(sample, paragraph.strut)];
                    let size = mono.measure(&runs, &paragraph, AxisOffer::MaxContent);
                    // As in CoreLeaf, round an unwrapped width up to avoid an extra line.
                    let width =
                        LayoutUnit::saturating_from_f64(f64::from(size.width), Rounding::Ceil)
                            .unwrap_or(LayoutUnit::ZERO);
                    reserved[0] = reserved[0].max(width);
                    reserved[1] = reserved[1].max(px(size.height));
                }
            }
            Rc::new(TextLeaf {
                text,
                paragraph,
                reserved,
                intrinsic: OnceCell::new(),
            })
        }
        NodeType::TextInput => {
            if node.style.field_sizing == exact_kernel_style::FieldSizing::Content {
                let text = node.props.str(PropId::Value).unwrap_or("").to_owned();
                let mut resolved = node.style.clone();
                resolved.font_size = em;
                if node.props.str(PropId::SemanticTag) == Some("textarea")
                    && !resolved.mask.has(StyleId::WhiteSpace)
                {
                    resolved.white_space = exact_kernel_style::WhiteSpace::PreWrap;
                }
                let paragraph = Paragraph::from_style(&resolved);
                Rc::new(TextLeaf {
                    text,
                    paragraph,
                    reserved: [LayoutUnit::ZERO; 2],
                    intrinsic: OnceCell::new(),
                })
            } else {
                Rc::new(FixedLeaf {
                    width: 150.0,
                    height: (em * 1.25 + 16.0).max(36.0),
                    has_ratio: false,
                })
            }
        }
        NodeType::Control => {
            let (w, h) = control_kind(node.node_type, node.props)
                .map(|k| default_control_size(k, em))
                .unwrap_or((0.0, 0.0));
            Rc::new(FixedLeaf {
                width: w,
                height: h,
                has_ratio: false,
            })
        }
        NodeType::Image => Rc::new(FixedLeaf {
            width: 0.0,
            height: 0.0,
            has_ratio: false,
        }),
        NodeType::Canvas | NodeType::Svg | NodeType::WebView => Rc::new(FixedLeaf {
            width: 300.0,
            height: 150.0,
            has_ratio: false,
        }),
        _ => Rc::new(FixedLeaf {
            width: 0.0,
            height: 0.0,
            has_ratio: false,
        }),
    }
}

fn solver_for(display: el::Display) -> Solver {
    match display {
        el::Display::Flex | el::Display::InlineFlex => Solver::Flex,
        el::Display::Grid
        | el::Display::InlineGrid
        | el::Display::GridLanes
        | el::Display::InlineGridLanes => Solver::Grid,
        _ => Solver::Block,
    }
}

fn registry() -> SolverRegistry {
    // Each text is a measured leaf, but an inline flex box stands in a line.
    let mut r = SolverRegistry::new(|_, kind| {
        Ok(Box::new(
            exact_layout_block::BlockFrame::new(kind).with_block_alignment(),
        ))
    });
    r.flex = exact_layout_flex::flex_factory;
    exact_layout_grid::register_grid(&mut r);
    r.register_measured_leaves();
    r
}

fn run_job(
    job: &mut LayoutJob,
    root: NodeKey,
    space: ConstraintSpace,
    solver: Solver,
) -> Result<el::AcceptedLayout, String> {
    job.start(root, space, solver)
        .map_err(|e| format!("{e:?}"))?;
    loop {
        let mut budget = Budget::new(100_000);
        match job.step(&mut budget) {
            Poll::Done(accepted) => return Ok(accepted),
            Poll::Refused(err) => return Err(format!("{err:?}")),
            Poll::Yielded => {}
            Poll::NeedsShaping(batch) => {
                for (ticket, input) in batch.requests {
                    let shaped = DeterministicShaper::default().shape(&input.request());
                    job.deliver_shaping(ticket, Ok(shaped))
                        .map_err(|e| format!("{e:?}"))?;
                }
            }
        }
    }
}

fn walk_fragments(
    arena: &el::FragmentArena,
    frag_id: el::FragmentId,
    origin_x: f32,
    origin_y: f32,
    key_to_view: &HashMap<NodeKey, u32>,
    frames: &mut HashMap<u32, Frame>,
) {
    let f = arena.get(frag_id);
    if let Some(&view) = key_to_view.get(&f.node) {
        frames.insert(
            view,
            Frame {
                x: origin_x,
                y: origin_y,
                width: from_unit(f.size.width),
                height: from_unit(f.size.height),
                padding_bottom: from_unit(f.padding.bottom),
            },
        );
    }
    for edge in f.children.iter() {
        walk_fragments(
            arena,
            edge.fragment,
            origin_x + from_unit(edge.offset.x),
            origin_y + from_unit(edge.offset.y),
            key_to_view,
            frames,
        );
    }
}

/// Lay out `root` inside `tree` at `(width, height)` and return absolute frames per view id.
pub fn compute_layout(
    tree: &StyleTree,
    root: u32,
    width: f32,
    height: f32,
    frames: &mut HashMap<u32, Frame>,
) -> Result<(), String> {
    compute_layout_with_text(tree, root, width, height, None, frames)
}

/// Lay out `root` inside `tree` at `(width, height)` with an optional fixed `(width, height)` text override.
pub fn compute_layout_with_text(
    tree: &StyleTree,
    root: u32,
    width: f32,
    height: f32,
    fixed_text: Option<(f32, f32)>,
    frames: &mut HashMap<u32, Frame>,
) -> Result<(), String> {
    lay_out(tree, root, (width, height), fixed_text, None, frames)
}

/// [`compute_layout_with_text`]. `extra` adds a child of the given height to one view.
pub(super) fn lay_out(
    tree: &StyleTree,
    root: u32,
    (width, height): (f32, f32),
    fixed_text: Option<(f32, f32)>,
    extra: Option<(u32, f32)>,
    frames: &mut HashMap<u32, Frame>,
) -> Result<(), String> {
    let Some(root_node) = tree.node(root) else {
        return Err(format!("unknown layout root {root}"));
    };
    if root_node.style.display == Display::None {
        return Ok(());
    }
    let mut env = tree.env_with_root_insets();
    if width.is_finite() {
        env.viewport_width = width;
    }
    if height.is_finite() {
        env.viewport_height = height;
    }

    let mut simple = SimpleTree::default();
    let mut key_to_view: HashMap<NodeKey, u32> = HashMap::new();

    fn build(
        tree: &StyleTree,
        view: u32,
        parent: Option<NodeKey>,
        env: &Env,
        fixed_text: Option<(f32, f32)>,
        extra: Option<(u32, f32)>,
        simple: &mut SimpleTree,
        key_to_view: &mut HashMap<NodeKey, u32>,
    ) -> Option<NodeKey> {
        let node = tree.node(view)?;
        if node.node_type.is_metadata() {
            return None;
        }
        let style = lower_style(&node, env, &mut simple.calc);
        let key = simple.insert(parent, style);
        key_to_view.insert(key, view);
        if is_leaf_node(&node) {
            let epoch = simple.epoch(key);
            let leaf: Rc<dyn MeasureLeaf> = if let Some((w, h)) = fixed_text {
                if node.node_type == NodeType::Text {
                    Rc::new(FixedLeaf {
                        width: w,
                        height: h,
                        has_ratio: false,
                    })
                } else {
                    make_leaf(tree, &node)
                }
            } else {
                make_leaf(tree, &node)
            };
            let _ = simple.set_measured_leaf(key, epoch, Some(leaf));
        } else {
            for child in node.children() {
                build(
                    tree,
                    child,
                    Some(key),
                    env,
                    fixed_text,
                    extra,
                    simple,
                    key_to_view,
                );
            }
            if let Some((_, height)) = extra.filter(|&(at, _)| at == view) {
                let style = BoxStyle {
                    display: el::Display::Block,
                    size: [LengthValue::Auto, LengthValue::Px(height)],
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                simple.insert(Some(key), style);
            }
        }
        Some(key)
    }

    let Some(root_key) = build(
        tree,
        root,
        None,
        &env,
        fixed_text,
        extra,
        &mut simple,
        &mut key_to_view,
    ) else {
        return Ok(());
    };
    // Only fixed boxes that reach the viewport need a separate root.
    // A dialog or popover forms its own top layer outside the document flow.
    let mut needs_viewport = false;
    let mut surfaces = std::collections::BTreeSet::new();
    if width.is_finite() && height.is_finite() {
        for &key in key_to_view
            .keys()
            .filter(|&&k| simple.style(k).position == el::Position::Fixed)
        {
            let path = || std::iter::successors(Some(key), |&k| simple.parent(k));
            if path().any(|k| simple.style(k).display == el::Display::None) {
                continue;
            }
            let mut contained = false;
            for ancestor in path().skip(1).filter(|&k| simple.style(k).contains_fixed) {
                contained = true;
                let node = tree.node(key_to_view[&ancestor]).unwrap();
                if node.props.str(PropId::SemanticTag) == Some("dialog")
                    || node.props.get(PropId::Popover).is_some()
                {
                    surfaces.insert(ancestor);
                }
            }
            needs_viewport |= !contained;
        }
    }
    let root_key = if needs_viewport || !surfaces.is_empty() {
        let viewport = simple.insert(
            None,
            BoxStyle {
                display: el::Display::Block,
                position: el::Position::Relative,
                size: [width, height].map(LengthValue::Px),
                ..Default::default()
            },
        );
        simple.reparent(root_key, viewport, 0);
        for surface in surfaces {
            let mut style = simple.style(surface).clone();
            style.position = el::Position::Absolute;
            simple.set_style(surface, style);
            simple.reparent(surface, viewport, 0);
        }
        viewport
    } else {
        root_key
    };
    let root_solver = solver_for(simple.style(root_key).display);
    let mut session = LayoutReleases::default().into_job(1, 1, simple, registry());
    let space = ConstraintSpace::root(
        [
            if width.is_finite() {
                Available::Definite(px(width))
            } else {
                Available::MaxContent
            },
            if height.is_finite() {
                Available::Definite(px(height))
            } else {
                Available::MaxContent
            },
        ],
        EnvRevision(1),
    );
    let accepted = run_job(&mut session, root_key, space, root_solver)?;
    walk_fragments(
        session.arena(),
        accepted.root,
        0.0,
        0.0,
        &key_to_view,
        frames,
    );
    Ok(())
}

/// Compute fit-content height for `child` at `width` (for Live Activity slot sizing checks).
#[cfg(test)]
pub(crate) fn fit_content_height(tree: &StyleTree, child: u32, width: f32) -> Result<f32, String> {
    let mut frames = HashMap::new();
    compute_layout(tree, child, width, f32::INFINITY, &mut frames)?;
    Ok(frames.get(&child).map_or(0.0, |f| f.height))
}
