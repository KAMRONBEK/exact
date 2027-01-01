//! Finite style alternatives for the live template and their build-time declarations.
use crate::projection::props::artwork;
use crate::{
    census::Census,
    expr::Scope,
    mode::{self, Ink, Tuples},
    plan::Plan,
    projection::styles::{disposition, Disposition},
    resource::quote,
};
use exact_kernel_style::style::{offset::Offset, space::Transform};
use exact_kernel_style::{StyleId, StyleMask};
use exact_plan::{BindingsId, BindingsRow};
use std::collections::BTreeMap;

fn shadow_binding(b: &BindingsRow) -> bool {
    b.kind == exact_plan::BindingKind::Style && b.id == StyleId::BoxShadow as u16
}

pub(crate) fn has_live_shadow(plan: &Plan, site: exact_plan::NodesId) -> bool {
    let mut bindings = plan.node(site).bindings.iter();
    bindings.any(|id| shadow_binding(&plan.binding(id)))
}

/// Whether the build does not know each number that an `:active` opacity or scale can have. The
/// element then prints the number as a custom property, which its `:active` rule reads.
pub(crate) fn open_press_number(
    plan: &Plan,
    b: &BindingsRow,
    arm: Option<exact_plan::ArmsId>,
) -> bool {
    let style = StyleId::from_bit(b.id.into());
    if !matches!(style, Some(StyleId::PressOpacityTo | StyleId::PressScale))
        || !live_choice(plan, b)
    {
        return false;
    }
    let mut scope = Scope::at_arm(plan, arm).unprinted();
    scope.string_choices = true;
    scope.optional_style = true;
    crate::expr::finite(plan, b.expr, &scope, &mut |_| Ok(String::new())).is_err()
}

pub(crate) fn live_choice(plan: &Plan, b: &BindingsRow) -> bool {
    b.kind == exact_plan::BindingKind::Style
        && match StyleId::from_bit(b.id.into()) {
            Some(
                StyleId::PressColor
                | StyleId::PressBackgroundColor
                | StyleId::PressCursor
                | StyleId::PressOpacityTo
                | StyleId::PressScale,
            ) => crate::expr::constant(plan, b.expr, &Scope::default()).is_none(),
            Some(
                StyleId::BoxShadow | StyleId::Animation | StyleId::ClipPath | StyleId::PressHaptic,
            ) => crate::active::reads_state(plan, b.expr),
            Some(StyleId::ExitAnimation | StyleId::LayoutTransition) => {
                plan.facts.motion.live_choice(plan, b.expr)
            }
            Some(id)
                if id == StyleId::PlaceholderColor
                    || matches!(disposition(id), Disposition::Print(_)) =>
            {
                crate::active::depends(plan, b.expr)
            }
            _ => false,
        }
}

pub(crate) fn margin(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        MarginTop | MarginRight | MarginBottom | MarginLeft | MarginInlineStart | MarginInlineEnd
    )
}

/// Whether `id` is a padding or a margin.
pub(crate) fn spacing(id: StyleId) -> bool {
    margin(id) || exact_kernel_style::style::sides::is_padding(id)
}

pub(crate) fn inset(id: StyleId) -> bool {
    use StyleId::*;
    matches!(
        id,
        Left | Right | Top | Bottom | InsetInlineStart | InsetInlineEnd
    )
}

pub(crate) fn numeric(b: &BindingsRow) -> Option<StyleId> {
    StyleId::from_bit(b.id.into()).filter(|&id| sized(id))
}

fn sized(id: StyleId) -> bool {
    use StyleId::*;
    inset(id)
        || matches!(
            id,
            Width
                | Height
                | MinWidth
                | MinHeight
                | MaxWidth
                | MaxHeight
                | FlexBasis
                | FlexGrow
                | FlexShrink
                | Order
                | Rotate
                | LineHeight
                | LineClamp
                | FontSize
                | ColumnGap
                | RowGap
                | BorderRadiusTopLeft
                | BorderRadiusTopRight
                | BorderRadiusBottomLeft
                | BorderRadiusBottomRight
                | Scale
                | Translate
                | TransformOrigin
                | AspectRatio
                | X
                | Y
                | Rx
                | Ry
                | Cx
                | Cy
                | R
                | GridTemplateColumns
                | GridTemplateRows
        )
}

/// Whether the style `id` takes a number. The page checks one that the build does not know.
pub(crate) fn takes_number(id: StyleId) -> bool {
    use crate::projection::styles::Printer::{Length, Number, Percent, Px};
    checked(id)
        || matches!(
            disposition(id),
            Disposition::Print(Length | Number | Percent | Px)
        )
}

/// Whether the signs and units of the style `id` are listed here. Its row answers for another.
pub(crate) fn checked(id: StyleId) -> bool {
    sized(id) || spacing(id)
}

// Fixed routes use the runner's markup. Check the same result alternatives
// as the live writer without selecting any script for the page.
pub(crate) fn static_route_lengths(plan: &Plan, node: &exact_plan::NodesRow, census: &mut Census) {
    use exact_plan::Opcode;
    let Some(router) = plan.router else { return };
    let reads_router =
        |code| crate::active::access(plan, code, Opcode::LoadSlot).contains(&router.0);
    for id in node.bindings.iter() {
        let b = plan.binding(id);
        if !super::length(&b) || exact_plan::bytecode::is_literal(plan, plan.code(b.expr)) {
            continue;
        }
        if !reads_router(b.expr)
            && !plan.arm_path(node.arm).any(|(_, region)| {
                let region = plan.region(region);
                matches!(
                    region.kind,
                    exact_plan::RegionKind::Each | exact_plan::RegionKind::Match
                ) && reads_router(region.subject)
            })
        {
            continue;
        }
        let mut scope = Scope::at_arm(plan, node.arm).unprinted();
        scope.string_choices = true;
        scope.optional_style = true;
        scope.numeric_style = StyleId::from_bit(b.id.into());
        if let Err(why) = crate::expr::finite(plan, b.expr, &scope, &mut |_| Ok(String::new())) {
            census.refuse(format!("binding:{}", id.0), why);
        }
    }
}

#[derive(Default)]
pub(crate) struct Parts {
    pub static_css: Vec<String>,
    pub live_css: Vec<(u16, super::ValueBinding)>,
    pub declared: StyleMask,
    pub tokens: BTreeMap<&'static str, String>,
    pub link_ink: Option<String>,
    pub paint_parts: Vec<(usize, usize)>,
}

pub(crate) struct Site<'a> {
    pub scope: &'a Scope,
    pub tuples: &'a Tuples,
    pub tag: &'a str,
    pub ink: &'a str,
    pub demand: &'a Ink,
    pub node_site: usize,
    pub shaped: bool,
    pub declares_defaults: bool,
    pub omitted_color: bool,
    pub root_background: bool,
    pub document_root: bool,
}

impl Site<'_> {
    pub(crate) fn live(
        &self,
        plan: &Plan,
        mut styles: Vec<(u16, super::ValueBinding)>,
        census: &mut Census,
    ) -> Vec<String> {
        styles.sort_by_key(|(id, _)| *id);
        // Join equal tests before grouping inputs. A different test at the
        // start of a group must not hide a later run of equal tests.
        styles.dedup_by(|(_, later), (_, prev)| {
            let (Some(left), Some(right)) = (&mut prev.choice, &later.choice) else {
                return false;
            };
            if left.test != right.test {
                return false;
            }
            match (&prev.cache, &later.cache) {
                (Some((_, a)), Some((_, b))) if a == b => {
                    left.yes = format!("({})+({})", left.yes, right.yes);
                    left.no = format!("({})+({})", left.no, right.no);
                }
                (None, None) => {
                    // Keep the literal marks so the page can share each string.
                    left.yes.push('+');
                    left.yes.push_str(&right.yes);
                    left.no.push('+');
                    left.no.push_str(&right.no);
                }
                _ => return false,
            }
            prev.js = crate::expr::conditional(&left.test, &left.yes, &left.no);
            true
        });
        // Adjacent declarations with the same inputs always change together.
        // Keep their order and the first cache key. Development counts each read.
        if !census.development {
            styles.dedup_by(|(_, later), (_, prev)| {
                let (Some((_, a)), Some((_, b))) = (&later.cache, &prev.cache) else {
                    return false;
                };
                if a != b {
                    return false;
                }
                prev.js = format!("({})+({})", prev.js, later.js);
                true
            });
        }
        styles
            .into_iter()
            .map(|(_, v)| v.emit(plan, self.scope, census))
            .collect()
    }

    pub(crate) fn binding(
        &self,
        plan: &Plan,
        id: BindingsId,
        b: &BindingsRow,
        census: &mut Census,
        parts: &mut Parts,
        attrs: &mut Vec<String>,
    ) -> Result<(), String> {
        let Self {
            scope,
            tuples,
            tag,
            ink,
            demand,
            node_site,
            shaped,
            declares_defaults,
            omitted_color,
            root_background,
            document_root,
        } = *self;
        let Parts {
            static_css: styles,
            live_css: live_styles,
            declared,
            tokens,
            link_ink,
            paint_parts,
        } = parts;
        let site = format!("binding:{}", id.0);
        let style = StyleId::from_bit(b.id.into()).expect("validated style");
        if crate::mode::pin(b) || style == StyleId::RotateAxis {
            return Ok(());
        }
        let mut style_scope = scope.clone();
        style_scope.string_choices = true;
        style_scope.optional_style = true;
        if crate::projection::styles::changing_hint(plan, b) {
            style_scope.swatch = Some(crate::expr::Swatch {
                id: style,
                reset: String::new(),
                arm: plan.node(exact_plan::NodesId(node_site as u32)).arm,
            });
            let (css, _) = crate::expr::finite(plan, b.expr, &style_scope, &mut |value| {
                if matches!(value, exact_plan::Value::Option(None)) {
                    return Ok(quote(""));
                }
                let (css, _) = mode::leaf(plan, b, value, tuples, census)?;
                census.sides |= css.sides;
                Ok(quote(&css.text))
            })?;
            let css = if shaped {
                css
            } else {
                crate::bindings::value(plan, b.expr, scope, id, css, census)?
            };
            live_styles.push((b.id, super::ValueBinding::plain(css)));
            return Ok(());
        }
        if let Some((selector, property)) = crate::projection::styles::part(style) {
            if style != StyleId::PlaceholderColor && live_choice(plan, b) {
                let paint = BindingsRow {
                    id: crate::projection::styles::part_row(b.id, property),
                    ..*b
                };
                let number = census.control_number(node_site).unwrap_or(node_site);
                let mut rules = Vec::new();
                let attr = format!("data-exact-press-{}", b.id);
                let choices = crate::expr::finite(plan, b.expr, &style_scope, &mut |value| {
                    if matches!(value, exact_plan::Value::Option(None)) {
                        return Ok("null".into());
                    }
                    let (css, _) = mode::leaf(plan, &paint, value, tuples, census)?;
                    census.sides |= css.sides;
                    let key = crate::chunk_api::digest(css.text.as_bytes());
                    let choice = format!(r#"[{attr}="{key}"]"#);
                    let rule = crate::projection::styles::state_paint(
                        plan, number, paint.id, &choice, selector, &css.text,
                    );
                    rules.push(rule);
                    Ok(quote(&key))
                });
                let value = match choices {
                    Ok((value, _)) => value,
                    Err(_) if takes_number(property) => {
                        // The rule cannot hold a number that the build does not know. It reads the
                        // number from the element.
                        style_scope.numeric_style = Some(property);
                        let print = &mut |value: &exact_plan::Value| {
                            if matches!(value, exact_plan::Value::Option(None)) {
                                return Err(format!(
                                    "A changing {} under :active needs a number in every case",
                                    crate::projection::styles::css_name(property)
                                ));
                            }
                            let none = |n: &f64| property == StyleId::Scale && *n <= 0.0;
                            if matches!(value, exact_plan::Value::Number(n) if none(n)) {
                                return Err("A scale under :active needs a number above 0".into());
                            }
                            let (css, _) = mode::leaf(plan, &paint, value, tuples, census)?;
                            Ok(quote(&css.text))
                        };
                        let (css, _) = crate::expr::finite(plan, b.expr, &style_scope, print)?;
                        // `opacity:0.5;` becomes `--exact-press-opacity:0.5;`.
                        let css = format!("'--exact-press-'+{css}");
                        let css = if shaped {
                            css
                        } else {
                            crate::bindings::value(plan, b.expr, scope, id, css, census)?
                        };
                        live_styles.push((b.id, super::ValueBinding::plain(css)));
                        let rule = crate::projection::styles::state_paint(
                            plan,
                            number,
                            paint.id,
                            "",
                            selector,
                            &format!(
                                "{}:var({})",
                                crate::projection::styles::css_name(property),
                                crate::projection::styles::css_name(style)
                            ),
                        );
                        census.press_rule(number, &rule);
                        return Ok(());
                    }
                    Err(why) => return Err(why),
                };
                for rule in rules {
                    census.press_rule(number, &rule);
                }
                let value = crate::bindings::value(plan, b.expr, scope, id, value, census)?;
                attrs.push(format!("'{attr}':{value}"));
            }
            return Ok(());
        }
        if !crate::projection::nodes::keep_style(tag, b.id, b.written) {
            return Ok(());
        }
        let node_type = || {
            exact_kernel_style::NodeType::from_wire(
                plan.node(exact_plan::NodesId(node_site as u32)).node_type,
            )
        };
        if crate::projection::styles::region_length(style)
            && node_type().is_some_and(crate::projection::styles::svg_region)
        {
            let row = style;
            style_scope.svg_length = Some(row);
            let name = crate::projection::styles::css_name(row);
            let (length, _) = crate::expr::finite(plan, b.expr, &style_scope, &mut |value| {
                let length = |tuple| {
                    let (style, _) = mode::read(plan, b, value, tuple)?;
                    if !style.mask.has(row) {
                        return Ok(String::from("0"));
                    }
                    crate::projection::styles::region_value(tag, &style, row, plan)
                };
                let mut values = tuples.iter().copied().map(length);
                let first = values.next().expect("a style has a tuple")?;
                for other in values {
                    if other? != first {
                        return Err(format!(
                            "SVG {tag} {name} needs the same length in each theme mode or an explicit state binding"
                        ));
                    }
                }
                Ok(quote(&first))
            })?;
            let length = if shaped {
                length
            } else {
                crate::bindings::value(plan, b.expr, scope, id, length, census)?
            };
            attrs.push(format!("{name}:{length}"));
            census.record(
                crate::census::binding_key(exact_plan::NodesId(node_site as u32), id),
                "script",
            );
            return Ok(());
        }
        let translation = matches!(
            style,
            StyleId::Translate | StyleId::TranslatePercent | StyleId::TranslateZ
        );
        if translation && !plan.facts.motion.enabled() && style != StyleId::Translate {
            return Ok(());
        }
        if (!translation || plan.facts.motion.enabled())
            && !crate::projection::STYLES
                .iter()
                .any(|(s, ..)| *s as u16 == b.id)
        {
            if plan.facts.motion.enabled() {
                if let Some(css_expr) =
                    crate::motion::dynamic_style(plan, id, b, scope, shaped, census, &site)?
                {
                    live_styles.push((b.id, super::ValueBinding::plain(css_expr)));
                    return Ok(());
                }
            }
            if matches!(disposition(style), Disposition::Attribute) {
                return Ok(());
            }
            if matches!(disposition(style), Disposition::AnimationStart) {
                let start = census.expression(plan, b.expr, scope, &site);
                let start = if shaped {
                    start
                } else {
                    crate::bindings::value(plan, b.expr, scope, id, start, census)?
                };
                attrs.push(format!("'{}':{start}", crate::animation_start::ATTRIBUTE));
                return Ok(());
            }
            if matches!(disposition(style), Disposition::RemovalOrLayout) {
                let motion = &plan.facts.motion;
                let (name, number) = if style == StyleId::ExitAnimation {
                    ("exit", motion.closing_row(plan, scope, node_site)?)
                } else {
                    ("move", motion.layout_row(plan, scope, node_site)?)
                };
                attrs.extend(number.map(|number| format!("'data-exact-{name}':{number}")));
                return Ok(());
            }
            return Err(crate::projection::styles::unsupported(style));
        }
        if census.pointer.binding(id.0) {
            declared.set(style);
            return Ok(());
        }
        let is_link_color = crate::resource::link_color(plan, b, tag);
        if is_link_color && !b.written {
            let native = exact_plan::Value::str("LinkText");
            let (color, _) = mode::leaf(plan, b, &native, &[0].into(), census)?;
            let color = demand.color(plan, ink, color.text, None)?;
            let inherit = demand.color(plan, ink, "color:inherit;".into(), None)?;
            let value = census.expression(plan, b.expr, scope, &site);
            let value = if shaped {
                value
            } else {
                crate::bindings::value(plan, b.expr, scope, id, value, census)?
            };
            let ink = format!(
                "((v)=>{{if(v==='inherit')return '{inherit}';if(v==='LinkText')return {};throw Error('A live routed link tint needs LinkText or inherit')}})({value})",
                quote(&color)
            );
            *link_ink = Some(ink.clone());
            styles.push(ink);
            census.record(
                crate::census::binding_key(exact_plan::NodesId(node_site as u32), id),
                "script",
            );
            return Ok(());
        }
        style_scope.numeric_style = takes_number(style).then_some(style);
        style_scope.block_gutter = crate::projection::styles::gutter_side(style)
            && plan.facts.replies.handle_sites.contains(&node_site);
        style_scope.root_background = root_background && style == StyleId::BackgroundColor;
        let icon_tint =
            matches!(tag, "svg" | "img") && style == StyleId::TextColor && !demand.resets;
        let swatch = |reset| crate::expr::Swatch {
            id: style,
            reset,
            arm: plan.node(exact_plan::NodesId(node_site as u32)).arm,
        };
        style_scope.swatch = if is_link_color {
            // A raw hex value must clear inherited theme ink just as a literal does.
            Some(swatch(demand.color(plan, ink, String::new(), None)?))
        } else {
            (!document_root && (style == StyleId::BackgroundColor || icon_tint))
                .then(|| swatch(String::new()))
        };
        // The page needs no check of a number from a short list that the build knows.
        let stops = crate::bindings::length(b)
            .then(|| {
                let stops = plan.facts.length_stops.get();
                let stops = stops.unwrap_or(&census.length_stops);
                stops.for_binding(plan, b.expr)
            })
            .flatten();
        if plan.facts.motion.enabled()
            && matches!(
                style,
                StyleId::Rotate | StyleId::Scale | StyleId::Opacity | StyleId::Height
            )
            && crate::active::reads_state(plan, b.expr)
        {
            if let Some(css_expr) =
                crate::motion::dynamic_style(plan, id, b, scope, shaped, census, &site)?
            {
                live_styles.push((b.id, super::ValueBinding::plain(css_expr)));
                return Ok(());
            }
        }
        let declares =
            |id| mode::style(plan, &plan.node(exact_plan::NodesId(node_site as u32)), id).is_some();
        // A split template can load without this view's declarations.
        let share = plan.facts.release_single_session
            && !plan.facts.tx_split
            && !census.data_regions
            && scope.flat
            && !shaped
            && !shadow_binding(b)
            && !exact_plan::bytecode::is_literal(plan, plan.code(b.expr));
        let mut choice = None;
        let capture =
            !census.development && !plan.facts.test_hooks && plan.facts.binding_graph.get();
        let mut leaf = |value: &exact_plan::Value| {
            // A choice can carry its option on each arm. Only a present arm sets a style.
            let value = match value {
                exact_plan::Value::Option(None) => {
                    let reread = style == StyleId::AccentColor
                        && crate::tint::enabled(plan)
                        && declares(StyleId::ColorScheme);
                    return Ok(quote(if reread { crate::tint::AGAIN } else { "" }));
                }
                exact_plan::Value::Option(Some(payload)) => payload.as_ref(),
                value => value,
            };
            if style == StyleId::Transform
                && node_type().and_then(|ty| ty.svg_tag()).is_some()
                && value.as_str().and_then(Transform::tilt).is_some()
            {
                return Err(
                    "SVG takes affine transforms. Put the tilt on a surrounding box.".into(),
                );
            }
            if style == StyleId::LetterSpacing && value.as_str() == Some("normal") {
                return Ok(quote("letter-spacing:normal;"));
            }
            if style == StyleId::Translate && !plan.facts.motion.enabled() {
                let planar = value.as_str().is_some_and(|s| {
                    Offset::read(s).is_some() || s.split_ascii_whitespace().count() <= 2
                });
                if !planar {
                    return Err("translate needs one or two lengths or percentages".into());
                }
            }
            let (mut css, themed) = crate::mode::leaf(plan, b, value, tuples, census)?;
            if style == StyleId::ColorScheme
                && crate::tint::enabled(plan)
                && !declares(StyleId::AccentColor)
            {
                css.text.push_str(crate::tint::AGAIN);
            }
            census.root_height |= document_root && css.root_height;
            if !shadow_binding(b) || census.mounted_shadows.contains(&node_site) {
                census.sides |= css.sides;
            }
            if themed {
                tokens.insert(style.name(), value.text().to_string());
            }
            css.text = crate::native_caption::place(plan, node_site, style, css.text);
            let mut css = if style == StyleId::Display {
                census.frame_sizing.display(node_site, css.text)
            } else if style == StyleId::TextColor {
                demand.color(plan, ink, css.text, themed.then_some((b, value)))?
            } else {
                crate::projection::styles::element_spacing(
                    tag,
                    style,
                    css.text,
                    style_scope.block_gutter,
                )
            };
            if style == StyleId::TintColor
                && !exact_plan_kernel_helpers::bridge::unsets(b.id, value)
                && artwork::templated(plan, &plan.node(exact_plan::NodesId(node_site as u32)))
            {
                css.push_str(&artwork::tint(&css));
            }
            let css = crate::svg_refs::live(plan, node_site, &css);
            // A string with the id of its row stays in the row.
            Ok(if share && !css.contains("$ids") {
                census.view_functions.literal(&css)
            } else {
                css
            })
        };
        let css = if let Some(dyn_css) =
            crate::component_factories::prop_tint(plan, b, scope, &mut leaf)?
        {
            dyn_css
        } else if let Some(stops) = stops {
            super::stops::print(plan, b.expr, &style_scope, &stops, &mut leaf)?
        } else {
            crate::expr::finite_style(
                plan,
                b.expr,
                &style_scope,
                &mut leaf,
                capture.then_some(&mut choice),
            )?
            .0
        };
        if declares_defaults {
            declared.set(style);
        }
        // A folded choice is still a static declaration. Only live alternatives
        // take their strings from the view.
        let css = match css.strip_prefix('\0').and_then(|s| s.strip_suffix('\0')) {
            Some(folded) if !folded.contains('\0') => folded.to_owned(),
            _ => css,
        };
        let literal = serde_json::from_str::<String>(&css).is_ok();
        if let Some(edit) = &mut census.shadow_edit {
            if shadow_binding(b) {
                edit.used = true;
                if !literal {
                    edit.alternatives.insert(id.0, css.clone());
                }
            }
        }
        if literal && !crate::css_sheet::follows_animation(plan, node_site, style) {
            if census.paint.is_some() && (omitted_color || crate::paint_edit::eligible(b)) {
                paint_parts.push((id.0 as usize, styles.len()));
            }
            styles.push(css);
        } else {
            let mut value = super::prepare_value(plan, b.expr, scope, id, css, census)?;
            value.choice = choice.filter(|arms| {
                if value.cache.is_some() {
                    return true;
                }
                // Without a cache, share only a root derive choosing two literals.
                let literal = |s: &str| {
                    s.starts_with('\0') && s.ends_with('\0') && s.matches('\0').count() == 2
                };
                arms.test
                    .strip_prefix('d')
                    .and_then(|s| s.strip_suffix("('')"))
                    .is_some_and(|id| id.parse::<u32>().is_ok())
                    && literal(&arms.yes)
                    && literal(&arms.no)
            });
            live_styles.push((b.id, value));
        }
        Ok(())
    }
}
