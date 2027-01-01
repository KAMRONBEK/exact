//! The `StyleUnit` of a product, printed as Rust: the plan's declarations and the parts that read them.
use super::*;

/// What the paint of a product starts with where the engine resolves roles that follow `accent-color`.
pub(super) const ACCENT_READER: &str = ".with_accent_roles(";

/// One plus the colour role that a declaration keeps.
pub(super) fn colour_role(declaration: &Declaration) -> Option<u8> {
    use paint::PaintValue::{AccentRole, Role};
    match declaration {
        Declaration::Set(StyleValue::ColorRole(role)) => Some(*role),
        Declaration::Paint(op) => match op.value {
            Role(role) | AccentRole(role) => Some(role),
            _ => None,
        },
        _ => None,
    }
}

/// What a product answers for a kept role: its pair outside every `accent-color`, and how it follows one.
fn accent_arm(p: &Plan, role: u8, host: AdmissionHost) -> Option<String> {
    let (pair, how) = if host == AdmissionHost::AppKit {
        style::appkit_pair(p, role)?
    } else {
        style::accent_pair(p, role)?
    };
    Some(format!(
        "{role} => Some(({pair:?}, exact_core_plan::paint::AccentUse::{how:?})),"
    ))
}

fn line_height_reader(p: &Plan) -> &'static str {
    use exact_core_plan::BindingKey;
    use exact_kernel_style::StyleId;
    if exact_core_plan::LineHeights::needs_theme(p) {
        "Some(exact_core_plan::LineHeights::THEMED)"
    } else if p.bindings.unique_iter().any(|b| {
        b.is_style(StyleId::LineHeight) && exact_core_plan::LineHeights::needs_writers(p, &b)
    }) {
        "Some(exact_core_plan::LineHeights::PLAIN)"
    } else {
        "Some(exact_core_plan::LineHeights::PLAIN_NO_WRITERS)"
    }
}

/// A declaration with a value for each mode, given the source of its values.
#[cfg(exact_theme_modes)]
fn moded(moded: &exact_core_plan::modes::Moded, values: &str) -> String {
    let by = &moded.by;
    #[cfg(exact_dials)]
    if !moded.dials.is_empty() {
        let dials: String = moded.dials.iter().map(style::dials::emit).collect();
        return format!(
            "{{ use exact_core_plan::dials::*; exact_core_plan::modes::Moded::dialed(&{by:?}, vec![{values}], vec![{dials}]) }}"
        );
    }
    format!("exact_core_plan::modes::Moded::declare(&{by:?}, vec![{values}])")
}

pub(super) fn style_entries<const EMIT: bool>(
    p: &Plan,
    used_overflows: &[bool],
    painted_edges: &mut BTreeSet<u16>,
    unread: u32,
    choices: u32,
    offsets: bool,
    terminal_surface: bool,
    update_lengths: bool,
    base_links: Links,
    host: AdmissionHost,
    paint_gaps: &mut Vec<PaintGap>,
    record: impl FnMut(usize, &str, Option<&style::math::Source>, Option<StyleReader>) -> Option<()>,
) -> Option<(String, bool, bool)> {
    use exact_core_plan::BindingKey;
    use exact_kernel_style::StyleId;
    use paint::PaintField as F;
    use StyleReader as R;
    let _batch = style::theme_batch::enter(p);
    let record = std::cell::RefCell::new(record);
    let record_key = |index: usize, key: &str, math: Option<&style::math::Source>, reader| {
        (record.borrow_mut())(index, key, math, reader)
    };
    let record =
        |index, key: &str, math: Option<&style::math::Source>| record_key(index, key, math, None);
    let reader = |index, reader: R| record_key(index, reader.name(), None, Some(reader));
    let styles = base_links.styles?;
    let palette =
        std::cell::LazyCell::new(|| exact_core_plan::theme_css_colours(p).collect::<Vec<_>>());
    let box_lists = std::cell::LazyCell::new(|| crate::box_lists(p).collect::<BTreeSet<_>>());
    let lists = std::cell::LazyCell::new(|| !box_lists.is_empty() || crate::animates_list(p));
    let rect_dims = std::cell::LazyCell::new(|| {
        p.nodes
            .iter()
            .filter(|n| n.node_type == exact_kernel_style::NodeType::SvgRect as u8)
            .flat_map(|n| n.bindings.iter().map(|id| p.binding(id)))
            .filter(|r| r.kind == exact_plan::BindingKind::Style)
            .map(|r| (r.id, r.expr.offset, r.expr.len))
            .collect::<BTreeSet<_>>()
    });
    let parse_fn = styles.parse;
    let metric = styles.metric?;
    let metric_cols: &[StyleColumn] = if terminal_surface {
        &[StyleColumn::Terminal]
    } else {
        &METRIC_COLUMNS
    };
    let mut arms = BTreeSet::new();
    let mut mac_inks = std::collections::BTreeMap::new();
    let mut accents = BTreeSet::new();
    let accented =
        styles.paint.is_some_and(|paint| paint.keeps_accent_roles()) && plan_uses_accent_color(p);
    let follows = |role: &u8| {
        accented
            && if terminal_surface {
                style::terminal_pair(p, *role).is_some()
            } else if host == AdmissionHost::AppKit {
                style::appkit_pair(p, *role).is_some()
            } else {
                style::accent_pair(p, *role).is_some()
            }
    };
    let mut theme_inputs = false;
    let mut metric_inputs = false;
    let mut open_values = BTreeSet::new();
    let mut nonnegative_lengths = BTreeSet::new();
    let mut templates = BTreeSet::new();
    let mut insets = update_lengths;
    let mut controller = false;
    let mut pane_math = false;
    let mut font_math = false;
    let mut box_math = false;
    let mut offset_math = false;
    let mut math_sources = Vec::new();
    let mut math_roots: Vec<u16> = Vec::new();
    let mut math_ops: Vec<exact_core_layout::math::MathOp> = Vec::new();
    let mut metrics = BTreeSet::new();
    let mut styled = update_lengths;
    let mut borders = false;
    let mut typography = false;
    let (grid_choices, mut baked) = exact_core_plan::grid_style_links(p);
    let components = !p.component_defs.is_empty();
    let mut bound_block = false;
    let mut bound_display = false;
    let mut filter_calls = BTreeSet::new();
    let mut filters = None;
    let mut indirect_filter = false;
    let mut table_choices = BTreeSet::new();
    let mut computed = grid_choices;
    let mut open_scalar = false;
    let mut open_srgb = false;
    let theme_numbers = p.theme.iter().any(|row| row.kind == 2);
    let mut open_numbers = false;
    let mut line_height = None;
    let live_height = std::cell::LazyCell::new(|| line_height_reader(p));
    let mut open_edge = false;
    let mut paints = false;
    let mut bound_paint = false;
    let mut selection = unread;
    let mut open_paint = false;
    let mut rotation = None;
    let mut photo = false;
    let mut scale_origin = false;
    let mut root_paint = false;
    #[cfg(exact_theme_modes)]
    let mut inks = BTreeSet::new();
    // A declaration that can name a text style: the product links the styles' reader.
    let mut named = false;
    let mut scaled = false;
    let mut lengths = false;
    let mut body = update_lengths;
    // A product whose plan has a guard that calls reads each binding's alternatives, and
    // bakes them, by the links that admit the call.
    let guarded = choices & exact_core_plan::GUARD_CALLS != 0;
    let pressed = exact_core_plan::pressed_rows(p).filter(|_| host.plays_press());
    let pressed: std::collections::BTreeMap<_, _> = pressed.collect();
    if !pressed.is_empty() {
        selection |= paint::PRESSED_CHILDREN;
    }
    'bindings: for (index, b) in p.bindings.iter().enumerate() {
        if !EMIT && pressed.contains_key(&exact_plan::BindingsId(index as u32)) {
            reader(index, R::PressedChildren)?;
        }
        let b = pressed
            .get(&exact_plan::BindingsId(index as u32))
            .copied()
            .unwrap_or(b);
        if exact_core_plan::bound_overflow(p, &b)
            && !used_overflows.get(index).copied().unwrap_or(false)
        {
            continue;
        }
        if b.kind != exact_plan::BindingKind::Style {
            photo |= b.id == exact_kernel_style::PropId::TransformDragFor as u16;
            styled |= b.id == exact_kernel_style::PropId::FontShorthand as u16;
            if exact_core_plan::typography_style(&b) {
                (styled, typography) = (true, true);
            }
            continue;
        }
        if exact_core_plan::typography_style(&b) {
            typography = true;
            record(index, "typography", None)?;
        }
        if exact_core_plan::names_text_style(p, &b, base_links) {
            named = true;
            record(index, "named font", None)?;
        }
        if exact_core_plan::grid_binding(&b) {
            record(index, "style", None)?;
            if b.direct_text(p).is_none() {
                record(index, "grid choice", None)?;
                if components {
                    reader(index, R::GridComponentScope)?;
                }
                record(index, "bind", None)?;
            } else {
                record(index, "baked", None)?;
            }
            for (_, word) in exact_core_plan::grid_templates::<true>(p, &b) {
                let template = exact_kernel_style::style::GridTracks::parse(word)?;
                body |= template.reads_rem();
                let tracks = grid::recipe(&template)?;
                let track = format!("{word:?} => Some(&{tracks:?}),");
                record(index, &format!("grid {} {} {track}", b.id, b.written), None)?;
                templates.insert(track);
                arms.insert((false, format!("{} if b.written == {} && v.as_str() == Some({word:?}) => exact_core_plan::grid_template_id::<{grid_choices}>(p, b, {word:?}).map(|id| Set(GridTracks(id))),", b.id, b.written)));
            }
            styled = true;
            continue;
        }
        let id = StyleId::from_bit(u32::from(b.id))?;
        let operand = style_operand(id);
        let literal = exact_core_plan::literal_value(p, &b);
        let grouped = host == AdmissionHost::UIKit
            && !b.written
            && literal
                .as_ref()
                .and_then(|v| v.as_str())
                .is_some_and(exact_core_plan::presentation::grouped_margin);
        insets |= grouped;
        controller |= grouped;
        // A mounted box takes a new text size only through the body reader.
        if (host == AdmissionHost::UIKit && id == StyleId::MaxTextSize)
            || matches!(
                literal.as_ref().and_then(|v| parse_fn(p, &b, v)),
                Some(Declaration::Set(StyleValue::Rem(_)))
            )
        {
            body = true;
            record(index, "body", None)?;
        }
        let mut link_math = |source: style::math::Source, insets: &mut bool| {
            if operand.is_some_and(|prop| prop.font_math()) {
                font_math = true;
                *insets = true;
            } else if id == StyleId::Translate
                || matches!(
                    super::paint::field(id.name()),
                    Some(super::paint::PaintField::Corner(_))
                )
            {
                // The session keeps the window's size in the layout environment.
                offset_math = true;
                *insets = true;
            } else {
                box_math = true;
                // The owning pane supplies the percentage basis of a route height.
                pane_math |= id == StyleId::Height;
            }
            if let Some(pos) = math_sources.iter().position(|s| *s == source) {
                return Some((pos + 1) as u32);
            }
            let start = math_ops.len();
            math_roots.push(source.lower(&mut math_ops)?);
            *insets |= style::math::reads_env(&math_ops[start..]);
            math_sources.push(source);
            Some(math_sources.len() as u32)
        };
        let mut render_one = |d: Declaration| -> Option<String> {
            controller |= matches!(
                d,
                Declaration::Set(
                    StyleValue::ControllerMargin(_)
                        | StyleValue::ControllerPadding(..)
                        | StyleValue::ReadableInset(_)
                )
            );
            body |= matches!(d, Declaration::Set(StyleValue::Rem(_)));
            if let Some(role) = colour_role(&d).filter(follows) {
                let arm = accent_arm(p, role, host)?;
                record_key(index, &arm, None, Some(R::AccentRole))?;
                accents.insert(arm);
            }
            let expr = match d {
                Declaration::Set(StyleValue::Direction(d)) => format!("Set(Direction(Dir::{d:?}))"),
                Declaration::Set(StyleValue::FlexDirection(d)) => {
                    format!("Set(FlexDirection(exact_core::style_ir::FlexDirection::{d:?}))")
                }
                Declaration::Set(StyleValue::Align(a)) => {
                    format!("Set(Align(exact_core::style_ir::Align::{a:?}))")
                }
                Declaration::Set(StyleValue::Display(d)) => {
                    format!("Set(Display(exact_core::style_ir::Display::{d:?}))")
                }
                Declaration::Set(StyleValue::Calc(c)) => {
                    format!("Set(Calc(exact_core::style_ir::{c:?}))")
                }
                Declaration::Set(StyleValue::Inset(v)) => {
                    insets = true;
                    format!("Set(Inset(exact_core::style_ir::{v:?}))")
                }
                Declaration::Set(StyleValue::Math(orig_id)) => {
                    let local_id = link_math(style::math::Source::Dimension(orig_id), &mut insets)?;
                    format!("Set(Math({local_id}))")
                }
                Declaration::Set(v) => format!("Set({v:?})"),
                Declaration::Paint(op) => {
                    use paint::PaintValue as V;
                    let constructor = match (op.field, op.value) {
                        (field @ (F::Background | F::Border(_)), V::Role(role)) => {
                            format!("role(exact_core_plan::paint::PaintField::{field:?}, {role})")
                        }
                        (field @ (F::Background | F::Border(_)), V::AccentRole(role)) => {
                            let mark = if host == AdmissionHost::UIKit { "accent_role" } else { "role" };
                            format!("{mark}(exact_core_plan::paint::PaintField::{field:?}, {role})")
                        }
                        #[cfg(any(not(exact_core_product), exact_platform_paint))]
                        (F::Background, V::Platform(key, pair)) => format!("platform_background({key}, {pair:?})"),
                        (F::Background, V::Accent(c)) if host == AdmissionHost::UIKit => format!("accent_background({c:?})"),
                        (F::Border(i), V::Accent(c)) if host == AdmissionHost::UIKit => format!("accent_border({i}, {c:?})"),
                        (F::Background, V::Pair(c) | V::Accent(c)) => format!("background({c:?})"),
                        (F::Border(i), V::Pair(c) | V::Accent(c)) => format!("border({i}, {c:?})"),
                        (F::Border(i), V::Current) => format!("border_current({i})"),
                        (F::Fill, c @ (V::None | V::Current | V::Pair(_) | V::Role(_))) => {
                            format!("fill(exact_core_plan::paint::VectorColor::{c:?})")
                        }
                        (F::Stroke, c @ (V::None | V::Current | V::Pair(_) | V::Role(_))) => {
                            format!("stroke(exact_core_plan::paint::VectorColor::{c:?})")
                        }
                        (F::Tint, c @ (V::Current | V::Pair(_) | V::Role(_))) => {
                            format!("tint(exact_core_plan::paint::Tint::{c:?})")
                        }
                        (F::ZIndex, V::Index(z)) => format!("z_index({z:?})"),
                        (F::VectorMetric(i), V::Points(n)) => format!("vector_metric({i},{n})"),
                        (F::Opacity, V::Opacity(bits)) => format!("opacity({bits})"),
                        (F::SymbolValue, V::Fit(i)) => format!("symbol_value({i})"),
                        (F::AnimationStart, V::Fit(ms)) => format!("animation_start({ms})"),
                        (F::SymbolEffect, V::Fit(i)) => format!("symbol_replace({i})"),
                        (F::SymbolRendering, V::Fit(i)) => format!("symbol_rendering({i})"),
                        (F::SymbolScale, V::Fit(i)) => format!("symbol_scale({i})"),
                        (F::SymbolColorRenderingMode, V::Fit(i)) => format!("symbol_color_rendering_mode({i})"),
                        (F::SymbolVariableValueMode, V::Fit(i)) => format!("symbol_variable_value_mode({i})"),
                        (F::ObjectFit, V::Fit(i)) => format!("fit({i})"),
                        (F::Corner(i), V::Em(n)) => format!("em({i}, {n})"),
                        (F::Corner(i), V::Rem(n)) => {
                            root_paint = true;
                            reader(index, R::RootPaint)?;
                            format!("rem({i}, f32::from_bits({n}))?")
                        }
                        (F::Corner(i), V::Points(n)) => format!("points({i}, {n})"),
                        (F::Corner(i), V::Percent(n)) => format!("percent({i}, {n})"),
                        (F::Corner(i), V::Concentric(n)) => format!("concentric({i}, {n})"),
                        (F::Corner(i), V::Math([id, _])) => {
                            let id = link_math(style::math::Source::Dimension(id), &mut insets)?;
                            format!("corner_math::<Offsets>({i}, {id})")
                        }
                        (F::Corner(i), V::Display(radius)) => {
                            // The session keeps the display's corner in the layout environment.
                            insets = true;
                            format!("display({i}, exact_core_plan::paint::{radius:?})")
                        }
                        (F::Translate, V::Pair(p)) => format!("translate({p:?})"),
                        (F::Translate, V::Math(ids)) => {
                            let mut link =
                                |id| link_math(style::math::Source::Dimension(id), &mut insets);
                            let ids = [link(ids[0])?, link(ids[1])?];
                            format!("translate_math::<Offsets>({ids:?})")
                        }
                        (F::TranslatePercent, V::Pair(p)) => format!("translate_percent({p:?})"),
                        (F::TranslateZ, V::Points(n)) => format!("translate_z({n})"),
                        (F::ForegroundBlur, V::Points(bits)) => format!("foreground_blur({bits})"),
                        (F::PositionArea, V::Fit(n)) => format!("popover_side({n})"),
                        (F::PressHaptic, V::Fit(n)) => format!("press_haptic({n})"),
                        (F::Scale, V::Pair(p)) => format!("scale({p:?})"),
                        (F::Rotate, V::None) => "clear_rotation()".into(),
                        (F::Rotate, V::Rotation(axis, degrees)) => {
                            format!("rotation({axis:?}, {degrees})")
                        }
                        (F::Transition, V::Fit(i)) => format!("skip_transition({})", i != 0),
                        (F::Transition, V::Points(n)) => format!("layout_duration({n})"),
                        (F::TransformOrigin, V::Origin(pair, axes)) => {
                            format!("transform_origin({pair:?}, {axes})")
                        }
                        (F::ColorScheme, V::Fit(c)) => format!("color_scheme({c})"),
                        (F::FontSmoothing, V::Fit(n)) => format!("font_smoothing({n})"),
                        (F::AccentColor, V::None) => {
                            "accent_color(exact_core_plan::paint::ScopeColor::Auto)".into()
                        }
                        (F::AccentColor, V::Current) => {
                            "accent_color(exact_core_plan::paint::ScopeColor::Inherit)".into()
                        }
                        (F::AccentColor, V::Pair(p)) => {
                            format!("accent_color(exact_core_plan::paint::ScopeColor::Pair({p:?}))")
                        }
                        (F::TextStrokeWidth, V::Points(n)) => format!("text_stroke_width({n})"),
                        (F::TextStrokeColor, V::Current) => "text_stroke_color(None)".into(),
                        (F::TextStrokeColor, V::Pair(p)) => format!("text_stroke_color(Some({p:?}))"),
                        (F::CaretColor, V::Role(role)) => format!("caret_role({role})"),
                        (F::CaretColor, V::None) => "caret_color(None)".into(),
                        (F::CaretColor, V::Pair(p)) => format!("caret_color(Some({p:?}))"),
                        (F::GlassTint, V::Pair(p)) => format!("glass_tint({p:?})"),
                        (F::ScrollEdgeEffect, V::Fit(c)) => format!("scroll_edge_effect({c})"),
                        (F::PressOpacity, V::Opacity(bits)) => format!("press_opacity({bits})"),
                        (F::PressOpacityTo, V::Opacity(bits)) => {
                            format!("press_opacity_to({bits})")
                        }
                        (F::PressScale, V::Points(n)) => format!("press_scale({n})"),
                        (F::PressBackgroundColor, V::RolePair(role, p))
                            if host == AdmissionHost::Gtk =>
                        {
                            format!("press_background_role({role}, {p:?})")
                        }
                        (F::PressBackgroundColor, V::Pair(p) | V::RolePair(_, p)) => {
                            format!("press_background_color({p:?})")
                        }
                        (F::ScrollEdgeHidden, V::Fit(c)) => format!("scroll_edge_hidden({c})"),
                        (F::Cursor, V::Fit(c)) => format!("cursor({c})"),
                        _ => unreachable!("a paint operand has its field's type"),
                    };
                    format!("Paint(exact_core_plan::paint::PaintOp::{constructor})")
                }
                Declaration::Clear => "Clear".into(),
                Declaration::Gradient(None) => "Gradient(None)".into(),
                Declaration::Gradient(Some(g)) => {
                    format!("Gradient(Some({}.into()))", style::paint_values::emit_gradient(&g))
                }
                Declaration::Shadows(s) => format!(
                    "Shadows(exact_core_plan::paint::ShadowList::{}(Box::new({:?})))",
                    if id == StyleId::TextShadow { "text" } else { "new" }, s.layers()
                ),
                Declaration::Palette(p) => format!("Palette(vec!{p:?}.into())"),
                #[cfg(any(not(exact_core_product), exact_vectors))]
                Declaration::Dashes(d) => format!("Dashes({d:?}.into())"),
                #[cfg(any(not(exact_core_product), exact_box_transforms))]
                Declaration::TransformList(list) => format!(
                    "TransformList(exact_core_plan::paint::BoxList {{ text: alloc::borrow::Cow::Borrowed({:?}), matrix: exact_core_plan::paint::BoxMatrix::{:?} }}.into())", list.text, list.matrix
                ),
                Declaration::Transition(list) => format!(
                    "{{ use exact_core_plan::presentation::{{CssList, TransitionTiming}}; Transition(CssList(std::borrow::Cow::Borrowed(&{:?}))) }}", list.0
                ),
                Declaration::EmptyShadow => "EmptyShadow".into(),
                Declaration::Timeline(t) => {
                    let expr = match t {
                        paint::Timeline::Scope(ids) => format!("Scope(Box::new({ids:?}))"),
                        t => format!("{t:?}"),
                    };
                    format!("Timeline(exact_core_plan::paint::Timeline::{expr})")
                }
                Declaration::KeyframeAnims(a) => style::paint_values::render_anim_list(&a, *lists),
                Declaration::EmptyAnim(is_exit) => format!("EmptyAnim({is_exit})"),
                Declaration::PlaceholderColour(pair) => format!("PlaceholderColour({pair:?})"),
                Declaration::MalformedHeight => "MalformedHeight".into(),
                Declaration::Invalid(s) => format!("Invalid({s:?}.into())"),
                #[cfg(exact_theme_modes)]
                Declaration::Moded(_) => unreachable!("a mode has one declaration"),
            };
            Some(expr)
        };
        let mut render_decl = |d: Declaration| {
            #[cfg(exact_theme_modes)]
            if let Declaration::Moded(mut moded) = d {
                let values = Vec::from(std::mem::take(&mut moded.values));
                let values = values.into_iter().map(&mut render_one);
                let values = values.collect::<Option<Vec<_>>>()?.join(", ");
                return Some(self::moded(&moded, &values));
            }
            render_one(d)
        };
        if id == StyleId::PositionArea
            && !(host == AdmissionHost::AppKit
                || host == AdmissionHost::UIKit
                    && exact_core_plan::native_tables::uikit_popover_side(p))
        {
            continue;
        }
        let drawn = id == StyleId::Transform
            && matches!(
                host,
                AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::AndroidCanvas
            )
            && box_lists.contains(&index)
            || matches!(id, StyleId::Cursor | StyleId::FontSmoothing)
                && host == AdmissionHost::AppKit;
        if !drawn && exact_core_plan::unread_style(id)
            || host != AdmissionHost::AppKit && exact_core_plan::implicit_control_size(&b)
            || exact_core_plan::visibility::declaration(&b)
        {
            continue;
        }
        styled = true;
        record(index, "style", None)?;
        if id == StyleId::Filter {
            *filters.get_or_insert(false) |= literal.is_none();
            if components {
                reader(index, R::FilterComponents)?;
            }
            if literal.is_none() {
                reader(index, R::FilterChoices)?;
            }
        }
        if id == StyleId::Rotate {
            *rotation.get_or_insert(false) |= literal.is_none();
            if literal.is_none() {
                reader(index, R::RotationChoices)?;
            }
        }
        if id == StyleId::TransformOrigin {
            scale_origin = true;
            reader(index, R::ScaleOrigin)?;
        }
        let binding = exact_plan::BindingsId(index as u32);
        let border_style = operand.is_some_and(|p| p.border_style_side().is_some());
        if border_style {
            borders = true;
            record(index, "border", None)?;
        }
        let field = paint::field(id.name());
        let paint = field.is_some() || id == StyleId::PlaceholderColor;
        let mut emit = |v: &Value, d: Declaration, column: Option<StyleColumn>| -> Option<()> {
            scaled |= matches!(d, Declaration::Set(StyleValue::ScaledFont(..)));
            let math = native::math_sources(&d);
            let role = colour_role(&d).is_some();
            #[cfg(exact_theme_modes)]
            let modes = match &d {
                Declaration::Moded(_) => style::modes::guard(p, &b, v),
                Declaration::Set(StyleValue::ModeColor(row, _)) => {
                    inks.insert(*row);
                    style::modes::guard(p, &b, v)
                }
                _ => String::new(),
            };
            #[cfg(not(exact_theme_modes))]
            let modes = String::new();
            let expr = render_decl(d)?;
            let (rows, inputs, pattern) = if let Some(col) = column {
                let not = if b.written { "" } else { "!" };
                let pattern = format!("({}, {col:?}) if {not}b.written", b.id);
                (&mut metrics, &mut metric_inputs, pattern)
            } else {
                let pattern = format!("{} if b.written == {}", b.id, b.written);
                (&mut arms, &mut theme_inputs, pattern)
            };
            *inputs |= !modes.is_empty();
            for (alias, guard) in style::guards(p, &b, v, role, inputs)? {
                let guard = guard + &modes;
                let entry = format!("{pattern} && {guard} => Some({expr}),");
                let key = match column {
                    _ if math.is_empty() => &entry,
                    None => &guard,
                    Some(col) => &format!("{col:?} {guard}"),
                };
                if math.is_empty() {
                    record(index, key, None)?;
                }
                for (axis, source) in math.iter().enumerate() {
                    let key = if axis == 0 { key } else { &format!("y {key}") };
                    record(index, key, Some(source))?;
                }
                if host == AdmissionHost::AppKit && column.is_none() && id == StyleId::TextColor {
                    // A shared arm must retain the role for SVG. Publication gives labels its pair.
                    let key = (alias, format!("{pattern} && {guard}"));
                    if role {
                        mac_inks.insert(key, entry);
                    } else {
                        mac_inks.entry(key).or_insert(entry);
                    }
                } else {
                    rows.insert((alias, entry));
                }
            }
            Some(())
        };
        let mut forms = core::cell::LazyCell::new(|| native::product_forms(p, &b, base_links));
        let height = id == StyleId::LineHeight && literal.is_none() && forms.is_none();
        // A helper can name a base length that differs in each host column.
        let (known, closed) = if height {
            exact_core_plan::LineHeights::known(p, &b)?
        } else {
            Default::default()
        };
        for (v, initial) in literal
            .iter()
            .map(|v| (v, true))
            .chain(known.iter().map(|(v, i)| (v, *i)))
        {
            let mut decided = false;
            for &col in metric_cols {
                if let Some(decl) = metric(p, &b, v, col) {
                    named |= matches!(decl, Declaration::Set(v) if v.is_text_style());
                    lengths |= matches!(decl, Declaration::Set(StyleValue::LengthRamp(_)));
                    paints |= paint && matches!(decl, Declaration::Paint(_));
                    emit(v, decl, Some(col))?;
                    decided = true;
                }
            }
            if decided && literal.is_some() {
                baked = true;
                continue 'bindings;
            }
            if !decided && height {
                if !closed && exact_core_plan::themed_line_height(p, &b, v).is_some() {
                    continue;
                }
                let decl = parse_fn(p, &b, v).filter(crate::open_lengths::lowers);
                let d = match decl {
                    None | Some(Declaration::Invalid(_)) if !closed && initial => continue,
                    None | Some(Declaration::Invalid(_)) if !closed => Declaration::MalformedHeight,
                    other => other?,
                };
                emit(v, d, None)?;
            }
        }
        let mut arm = |v: &Value, d| emit(v, d, None);
        if height {
            record(index, "bind", None)?;
            record(index, "line height", None)?;
            computed = true;
            table_choices.insert(binding);
            if closed {
                line_height.get_or_insert("Some(exact_core_plan::LineHeights::FIXED)");
            } else {
                for (v, d) in crate::open_lengths::open_lengths(p, &b, index, parse_fn).fixed {
                    arm(&v, d)?;
                }
                if exact_core_plan::may_return_unit(p, &b, "rem") {
                    body = true;
                    record(index, "body", None)?;
                }
                let reader = *live_height;
                record(index, reader, None)?;
                line_height = Some(reader);
            }
            continue;
        }
        if let Some(declaration) = exact_core_plan::linked_declaration(p, &b, base_links) {
            let v = literal.as_ref()?;
            let mount = !matches!(declaration, Declaration::Clear)
                || !exact_core_plan::baked::scalar_clear(p, v.as_str());
            arm(v, declaration)?;
            if mount {
                baked = true;
                record(index, "baked", None)?;
            }
            continue;
        }
        if let Some(v) = literal.as_ref().filter(|_| paint) {
            let declaration = parse_fn(p, &b, v)?;
            paints |= !matches!(
                declaration,
                Declaration::EmptyShadow | Declaration::EmptyAnim(_)
            );
            arm(v, declaration)?;
            continue;
        }
        if matches!(id, StyleId::Width | StyleId::Height)
            && rect_dims.contains(&(b.id, b.expr.offset, b.expr.len))
        {
            painted_edges.insert(b.id);
            record_key(
                index,
                &format!("edge {}", b.id),
                None,
                Some(R::RectangleEdge),
            )?;
            open_edge = true;
        }
        let edge = operand.is_some_and(|p| p.paints_edge());
        let mut forms = forms.take();
        if forms.is_none() {
            forms = paint::optional_scheme(p, &b, parse_fn);
            if forms.is_some() {
                selection |= paint::OPTIONAL_SCHEME;
                reader(index, R::OptionalScheme)?;
            }
        }
        let Some(forms) = forms else {
            if literal.is_none() {
                if exact_core_plan::theme_takes_number(b.id) && theme_numbers {
                    open_numbers = true;
                    record(index, "open number", None)?;
                }
                let srgb = native::uses_open_srgb(host, id, field);
                // A shadow holds colours among its lengths, so it takes no colour arms below.
                if srgb || field == Some(F::Shadows) {
                    open_srgb = true;
                    record(index, "open sRGB", None)?;
                }
                let android = host == AdmissionHost::AndroidCanvas;
                if srgb || android && matches!(field, Some(F::AccentColor | F::GlassTint | F::Tint))
                {
                    crate::open_colours::open_roles(p, &b, parse_fn, &mut arm, android)?;
                }
                // A token name may come from state or an argument, outside the binding's code.
                if srgb
                    || id == StyleId::PlaceholderColor
                    || matches!(
                        field,
                        Some(F::Fill | F::Stroke | F::Tint | F::AccentColor | F::GlassTint)
                    )
                {
                    for &(name, _) in palette.iter() {
                        let value = Value::str(name);
                        let declaration = parse_fn(p, &b, &value);
                        // A placeholder takes no system colour, and a line takes none from a
                        // token that follows a mode. Such a token has no arm.
                        if declaration.is_none()
                            && matches!(
                                id,
                                StyleId::PlaceholderColor | StyleId::TextDecorationColor
                            )
                        {
                            continue;
                        }
                        arm(&value, declaration?)?;
                    }
                }
                if native::supports_open_paint(host, id, field) {
                    // Identical alternatives also reach the open reader. Resolve border
                    // keywords before the sRGB fallback, even without a palette.
                    if host == AdmissionHost::AndroidCanvas && matches!(field, Some(F::Border(_))) {
                        for word in ["currentcolor", "unset"] {
                            let decl = render_decl(parse_fn(p, &b, &Value::str(word))?)?;
                            open_values.insert(format!(
                                "if b.id == {} && v.as_str()?.trim().eq_ignore_ascii_case({word:?}) {{ return Some({decl}); }}",
                                b.id
                            ));
                        }
                    }
                    record(index, "open paint", None)?;
                    record(index, "bound paint", None)?;
                    paints = true;
                    bound_paint = true;
                    open_paint = true;
                    if matches!(field, Some(F::Corner(_))) {
                        root_paint = true;
                        reader(index, R::RootPaint)?;
                    }
                    // The mounted row holds angles, symbol levels and start times directly.
                    open_scalar |= !matches!(
                        id,
                        StyleId::Rotate | StyleId::SymbolValue | StyleId::AnimationStartTime
                    );
                } else if paint {
                    paint_gaps.push((COMPUTED, AdmissionSite::Binding(binding)));
                } else if operand.is_some_and(exact_core_plan::open_style_supported) {
                    computed = true;
                    open_scalar = true;
                    record(index, "bind", None)?;
                    record(index, "open style", None)?;
                    if style::is_length(id) && exact_kernel_style::style::calc::nonnegative_row(id)
                    {
                        let name = id.name().replace('_', "-");
                        let arm = format!(
                            "({}, {}) => exact_core_plan::Declaration::negative_length({name:?}, v),",
                            b.id, b.written
                        );
                        record(index, &arm, None)?;
                        nonnegative_lengths.insert(arm);
                    }
                    // Regional rows need the mounted table even without baked constants.
                    if id.codec() == exact_kernel_style::StyleCodec::Dimension
                        && !id.refuses_percent()
                        && exact_core_plan::may_return_unit(p, &b, "%")
                    {
                        table_choices.insert(binding);
                    }
                    if id == StyleId::Mode {
                        reader(index, R::OpenMode)?;
                        open_values.insert(format!(
                            "if b.id == {} {{ return Some(Set(exact_core_plan::modes::pin(p, v.as_str()?))); }}",
                            b.id
                        ));
                    }
                    let lengths = crate::open_lengths::open_lengths(p, &b, index, parse_fn);
                    for (v, d) in lengths.fixed {
                        if operand
                            .is_some_and(|prop| exact_core_plan::baked::needs_table(prop, &v, &d))
                        {
                            table_choices.insert(binding);
                        }
                        arm(&v, d)?;
                    }
                    for crate::open_lengths::Term {
                        pieces,
                        sum,
                        source,
                    } in lengths.terms
                    {
                        table_choices.insert(binding);
                        record(
                            index,
                            &format!(
                                "input {}",
                                pieces
                                    .iter()
                                    .map(|p| format!("{p:?}"))
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            ),
                            Some(&source),
                        )?;
                        let root = u16::try_from(link_math(source, &mut insets)?).ok()?;
                        let read = match &pieces[..] {
                            [prefix, between, suffix] => format!(
                                "math_px_sum(v, {prefix:?}, {between:?}, {suffix:?}, &{sum:?})"
                            ),
                            [prefix, suffix] => format!("math_px(v, {prefix:?}, {suffix:?})"),
                            _ => return None,
                        };
                        open_values.insert(format!(
                            "if b.id == {} && b.written == {} {{ if let Some(px) = exact_core_plan::{read} {{ return Some(Set(MathPx({root}, px))); }} }}",
                            b.id, b.written
                        ));
                    }
                    if matches!(id, StyleId::LetterSpacing | StyleId::TextUnderlineOffset)
                        && exact_core_plan::may_return_unit(p, &b, "rem")
                    {
                        body = true;
                        record(index, "body", None)?;
                    }
                    if edge {
                        painted_edges.insert(b.id);
                        record(index, &format!("edge {}", b.id), None)?;
                        open_edge = true;
                    }
                }
            }
            continue;
        };
        if id == StyleId::Display {
            let block = forms.iter().any(|(v, _)| v.as_str() == Some("block"));
            bound_block |= block;
            // The flow check covers a panel's guard. A text's needs the scope reader.
            let text = |n: exact_plan::NodesRow| {
                n.node_type == exact_kernel_style::NodeType::Text as u8
                    && n.bindings.iter().any(|id| id == binding)
            };
            if !block || p.nodes.iter().any(text) {
                bound_display = true;
                reader(index, R::DisplayScope)?;
                if components {
                    reader(index, R::DisplayComponentScope)?;
                }
            }
            if block {
                reader(index, R::BlockChoices)?;
            }
            if !EMIT
                && choices & exact_core_plan::DISPLAY_TOGGLE != 0
                && exact_core_plan::guarded_forms::<
                    { STYLE_CHOICES & !exact_core_plan::DISPLAY_TOGGLE },
                >(p, &b, parse_fn)
                .is_none()
            {
                reader(index, R::DisplayToggle)?;
            }
            if !EMIT
                && choices & exact_core_plan::OPTIONAL_DISPLAY != 0
                && exact_core_plan::guarded_forms::<
                    { STYLE_CHOICES & !exact_core_plan::OPTIONAL_DISPLAY },
                >(p, &b, parse_fn)
                .is_none()
            {
                reader(index, R::OptionalDisplay)?;
            }
        }
        let calls = guarded
            && (!EMIT || id == StyleId::Filter)
            && exact_core_plan::needs_guard_calls(p, &b);
        if calls {
            reader(index, R::GuardCalls)?;
        }
        if id == StyleId::Filter {
            if paint::direct_filter_calls(p, &b).is_none() {
                indirect_filter = true;
                reader(index, R::IndirectFilter)?;
            }
            if calls {
                filter_calls.insert(binding);
                reader(index, R::FilterScope)?;
            }
        }
        if id == StyleId::PositionType {
            reader(index, R::PositionChoices)?;
        }
        computed |= !paint;
        paints |= paint;
        bound_paint |= paint;
        for (v, d) in forms {
            lengths |= matches!(d, Declaration::Set(StyleValue::LengthRamp(_)));
            if !baked
                && !p.regions.is_empty()
                && operand.is_some_and(|prop| exact_core_plan::baked::needs_table(prop, &v, &d))
            {
                table_choices.insert(binding);
            }
            arm(&v, d)?;
        }
        if edge {
            painted_edges.insert(b.id);
            record(index, &format!("edge {}", b.id), None)?;
        }
        record(index, if paint { "bound paint" } else { "bind" }, None)?;
    }
    arms.extend(
        mac_inks
            .into_iter()
            .map(|((alias, _), entry)| (alias, entry)),
    );
    if !EMIT && photo && rotation.is_some() {
        for (index, b) in p.bindings.iter().enumerate() {
            if b.is_style(StyleId::Rotate) {
                reader(index, R::PhotoRotation)?;
            }
        }
    }
    let mut recorded = Some(());
    let filter_rows = (!filter_calls.is_empty()).then(|| {
        exact_core_plan::filter_row_reader(p, &filter_calls, |id, level| {
            recorded = recorded.and(reader(id.0 as usize, R::FilterRow));
            if level == 2 {
                recorded = recorded.and(reader(id.0 as usize, R::ComputedFilterRow));
            }
        })
    });
    let guards = match rotation {
        Some(true) => exact_core_plan::presentation::rotation_guards(p, host, |id, mut bits| {
            while !EMIT && bits != 0 {
                recorded = recorded.and(record_key(
                    id.0 as usize,
                    &format!("rotation guard {}", bits.trailing_zeros()),
                    None,
                    Some(R::RotationGuard),
                ));
                bits &= bits - 1;
            }
        }),
        _ => 0,
    };
    if !EMIT {
        recorded?;
        return Some((String::new(), false, false));
    }
    // A canvas passes its surface a token as a text reads it.
    #[cfg(exact_theme_modes)]
    inks.extend(exact_core_plan::modes::surface_tokens(p));
    #[cfg(exact_theme_modes)]
    for ink in inks {
        use exact_core_plan::modes::{slices, INK};
        let row = &p.theme[usize::from(ink) - 1];
        for text in slices(p, row) {
            let declared = parse_fn(p, &INK, &Value::str(text))?;
            if let Some(role) = colour_role(&declared).filter(follows) {
                accents.insert(accent_arm(p, role, host)?);
            }
            let value = match declared {
                Declaration::Set(value) => format!("Set({value:?})"),
                #[cfg(exact_dials)]
                Declaration::Moded(ink) => {
                    let Declaration::Set(value) = ink.values[0] else {
                        return None;
                    };
                    moded(&ink, &format!("Set({value:?})"))
                }
                _ => return None,
            };
            let entry = format!(
                "{} if b.written == true && v.as_str() == Some({text:?}) => Some({value}),",
                INK.id
            );
            arms.insert((true, entry));
        }
    }
    if !styled {
        return None;
    }
    let borders = selected(borders, "Some(exact_core_plan::read_border)");
    let scalar = !update_lengths
        && arms.is_empty()
        && metrics.is_empty()
        && !open_scalar
        && !paints
        && line_height.is_none();
    let named = native::named_reader(named, scaled, lengths, body, scalar);
    let typography_fn = typography.then_some(if terminal_surface {
        "exact_core_layout::terminal::with_typography"
    } else {
        "exact_core_layout::with_typography"
    });
    if scalar {
        let typo = typography_fn.map_or_else(String::new, |f| format!("typography: Some({f}), "));
        let entry = format!(
            "Some(&exact_core_plan::StyleUnit {{ borders: {borders}, {named}{typo}..exact_core_plan::SCALAR_STYLES }})"
        );
        return Some((entry, false, false));
    }
    let reader = |enabled, name: &str, flag: bool| {
        if enabled {
            format!("Some(exact_core_plan::{name}::<{flag}>)")
        } else {
            "None".into()
        }
    };
    let optional = choices & exact_core_plan::OPTIONAL_DISPLAY != 0;
    let display_scope = if let Some(rows) = filter_rows {
        format!("Some(exact_core_plan::style_in_scope::<{components}, {bound_display}, {rows}>)")
    } else {
        reader(bound_display, "display_in_scope", components)
    };
    let block = reader(bound_block, "unsupported_blocks", optional);
    let line_height = line_height.unwrap_or("None");
    let mut out =
        format!("Some(&exact_core_plan::StyleUnit {{ block: {block}, display_scope: {display_scope}, borders: {borders}, line_height: {line_height}, {named}");
    // A unit whose every literal is a column's has no arm to read the value.
    let argument = |used, name| if used { name } else { "_" };
    let value = argument(update_lengths || open_scalar || !arms.is_empty(), "v");
    let plan = argument(
        update_lengths || open_scalar || theme_inputs || !templates.is_empty(),
        "p",
    );
    write!(out, "parse: |{plan}, b, {value}| {{ #[allow(unused_imports)] use exact_core_plan::{{Declaration::*, StyleValue::*, Direction as Dir, paint::{{ShadowLayer, ShadowColour::*}}}}; match b.id {{\n").unwrap();
    for (_, arm) in arms {
        writeln!(out, "        {arm}").unwrap();
    }
    let lengths = "exact_core_plan::update_lengths::parse(p, b, v)";
    if open_scalar {
        let reader = if open_numbers {
            "parse_scalar_open_with_numbers"
        } else {
            "parse_scalar_open_with"
        };
        let mut parse = format!("exact_core_plan::{reader}::<{open_srgb}>(p, b, v)");
        if update_lengths {
            parse = format!("{lengths}.or_else(|| {parse})");
        }
        if !nonnegative_lengths.is_empty() {
            parse.push_str(".or_else(|| match (b.id, b.written) {");
            parse.extend(nonnegative_lengths);
            parse.push_str("_ => None, })");
        }
        if open_values.is_empty() {
            write!(out, "        _ => {parse}, }} }}, bind: ").unwrap();
        } else {
            out.push_str("        _ => {\n");
            for arm in open_values {
                writeln!(out, "            {arm}").unwrap();
            }
            write!(out, "            {parse} }} }} }}, bind: ").unwrap();
        }
    } else {
        let fallback = if update_lengths { lengths } else { "None" };
        write!(out, "        _ => {fallback}, }} }}, bind: ").unwrap();
    }
    let bind = match (open_scalar, guarded) {
        (true, _) => "bind_scalar_style",
        (_, true) => "bind_guarded_style",
        _ => "bind_style",
    };
    let selected_keywords = choices & KEYWORDS != 0;
    if painted_edges.is_empty() && !selected_keywords {
        if computed {
            write!(out, "Some(exact_core_plan::{bind})").unwrap();
        } else {
            out.push_str("None");
        }
    } else {
        let fields: Vec<_> = painted_edges.iter().map(u16::to_string).collect();
        let fields = fields.join(" | ");
        let edge = match (open_edge, guarded) {
            (true, _) => "bind_painted_style",
            (_, true) => "bind_guarded_border",
            _ => "bind_border",
        };
        out.push_str("Some(|p,b,parse,at| match b.id { ");
        if !fields.is_empty() {
            write!(out, "{fields} => exact_core_plan::{edge}(p,b,parse,at), ").unwrap();
        }
        for (mask, id) in [
            (DISPLAY_CHOICES, StyleId::Display),
            (exact_core_plan::POSITION_CHOICES, StyleId::PositionType),
        ] {
            if choices & mask != 0 {
                write!(
                    out,
                    "{} => exact_core_plan::bind_selected_style::<{choices}>(p,b,parse,at), ",
                    id as u16
                )
                .unwrap();
            }
        }
        write!(out, "_ => exact_core_plan::{bind}(p,b,parse,at) }})").unwrap();
    }
    if metrics.is_empty() {
        out.push_str(", metric: None");
    } else {
        write!(out, ", metric: Some(|{}", argument(metric_inputs, "p")).unwrap();
        out.push_str(", b, v, column| { #[allow(unused_imports)] use exact_core_plan::{Declaration::*, StyleColumn::*, StyleValue::*, Direction as Dir}; match (b.id, column) {\n");
        for (_, arm) in metrics {
            writeln!(out, "        {arm}").unwrap();
        }
        out.push_str("        _ => None, } })");
    }
    // An update can move any linked literal into a conditional or keyed row.
    // Mount it with the same reader that admitted it.
    baked |= update_lengths && !p.regions.is_empty();
    if !baked && !exact_core_plan::baked::mounts_any(p, &table_choices) {
        let fallback = selected(
            update_lengths,
            "Some(exact_core_plan::update_lengths::mounted)",
        );
        write!(out, ", baked: {fallback}").unwrap();
    } else if selected_keywords {
        write!(
            out,
            ", baked: Some(exact_core_plan::baked::prepare_with::<{choices}>)"
        )
        .unwrap();
    } else if guarded {
        out.push_str(", baked: Some(exact_core_plan::baked::prepare_guarded)");
    } else {
        out.push_str(", baked: Some(exact_core_plan::baked::prepare)");
    }
    if root_paint {
        selection |= exact_core_plan::ROOT_FONT;
    }
    if guarded && bound_paint {
        selection |= exact_core_plan::GUARD_CALLS;
    }
    let paint = if paints {
        let mut unit = match (open_paint, bound_paint, selection) {
            (true, ..) => format!("dynamic_bound_with::<{selection}>()"),
            (_, true, 0) => "BOUND".into(),
            (_, false, 0) => "FIXED".into(),
            (_, true, _) => format!("bound_with::<{selection}>()"),
            (_, false, _) => format!("fixed_with::<{selection}>()"),
        };
        if host == AdmissionHost::AndroidCanvas && filters.is_some() {
            unit.push_str(".picture_filters()");
        } else if let Some(choices) = filters {
            write!(
                unit,
                ".filter_checks::<{components}, {choices}, {indirect_filter}>()"
            )
            .unwrap();
        }
        if let Some(choices) = rotation {
            if guards & !exact_core_plan::BOUND_STYLE != 0 {
                write!(unit, ".rotation_checks::<{guards}, {photo}>()").unwrap();
            } else {
                write!(unit, ".with_rotation::<{choices}, {photo}>()").unwrap();
            }
        }
        if scale_origin {
            unit.push_str(".with_scale_origin()");
        }
        if !accents.is_empty() {
            let accents: String = accents.into_iter().collect();
            write!(
                unit,
                "{ACCENT_READER}|_, role| match role {{ {accents} _ => None }})"
            )
            .unwrap();
        }
        if unit == "FIXED" || unit == "BOUND" {
            format!("Some(&exact_core_plan::paint::{unit})")
        } else {
            format!("Some(const {{ &exact_core_plan::paint::{unit} }})")
        }
    } else {
        "None".to_owned()
    };
    let offsets = selected(offsets, "Some(&exact_core_plan::OFFSET_BASES)");
    write!(out, ", paint: {paint}, offsets: {offsets}, grid: ").unwrap();
    if templates.is_empty() {
        out.push_str("None");
    } else {
        let guard = reader(grid_choices, "grid_guard_in_scope", components);
        let install = if terminal_surface {
            "exact_core_layout::terminal::install_grid_templates"
        } else {
            "exact_core_layout::templates::install"
        };
        out.push_str("Some({ const TRACKS: fn(&str) -> Option<&'static [exact_core_layout::templates::Track]> = |word| { #[allow(unused_imports)] use exact_core_layout::templates::{Breadth::*, Length::*, Track::*}; match word {");
        for template in templates {
            out.push_str(&template);
        }
        write!(
            out,
            "_ => None, }} }}; exact_core_plan::GridLink {{ guard_in_scope: {guard}, tracks: |p, b| exact_core_plan::grid_track_count::<{grid_choices}>(p, b, |word| TRACKS(word).map(|t| t.len())), configure: |p, driver| {{ let rows = p.bindings.iter().flat_map(|b| exact_core_plan::grid_templates::<{grid_choices}>(p, &b)).map(|(id, word)| Ok((id, TRACKS(word).ok_or(\"unlinked grid template\")?.to_vec()))).collect::<Result<_, String>>()?; {install}(driver, rows) }} }} }})"
        )
        .unwrap();
    }
    use exact_core_layout::math::MathOp;
    pane_math |= math_ops
        .iter()
        .any(|op| matches!(op, MathOp::Container(..) | MathOp::Bar(_)));
    let lines = !terminal_surface && style::math::reads_lines(&math_ops);
    if !math_roots.is_empty() {
        let ops = math_ops
            .into_iter()
            .map(style::math::format_op)
            .collect::<Vec<_>>()
            .join(", ");
        out.insert_str(0, &format!("{{ const MATH_TABLE: &exact_core_layout::math::MathTable = &{{ #[allow(unused_imports)] use exact_core_layout::math::{{MathOp as Op, ViewportAxis as Axis}}; exact_core_layout::math::MathTable {{ roots: &{math_roots:?}, ops: &[{ops}] }} }}; {}", if offset_math {
            "struct Offsets; impl exact_core_plan::paint::OffsetReader for Offsets { fn read(ids: [u32; 2], viewport: [f32; 2], size: [f32; 2]) -> Option<[f32; 2]> { MATH_TABLE.offset(ids, viewport, size) } } "
        } else {
            ""
        }));
    }
    let math = selected(
        box_math,
        if lines {
            "Some(|d| exact_core_layout::with_math(d, |id, env, signed, intern| exact_core_layout::math::eval_table(MATH_TABLE, id, env, signed, intern)).and_then(exact_core_layout::with_lines))"
        } else {
            "Some(|d| exact_core_layout::with_math(d, |id, env, signed, intern| exact_core_layout::math::eval_table(MATH_TABLE, id, env, signed, intern)))"
        },
    );
    let font_math = selected(
        font_math,
        "Some(|id, px, bases| MATH_TABLE.font(id, px, bases))",
    );
    let insets = selected(insets, "Some(exact_core::layout_seam::enable_insets)");
    let typography = typography_fn.map_or_else(|| "None".into(), |f| format!("Some({f})"));
    write!(
        out,
        ", math: {math}, font_math: {font_math}, insets: {insets}, typography: {typography} }})"
    )
    .unwrap();
    if !math_roots.is_empty() {
        out.push('}');
    }
    Some((
        out,
        guards & exact_core_plan::GUARD_CALLS != 0,
        controller || pane_math,
    ))
}
