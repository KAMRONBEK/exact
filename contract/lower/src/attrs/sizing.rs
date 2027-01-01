use super::{err, result_arms, Attr, Expr, LowerError};
use contract_syntax::{BinOp, Node};
use exact_kernel_style::{ControlSize, NodeType};

mod segments;

pub(crate) const SIZE: &str = "-exact-control-size";

pub(crate) fn container(tag: &str) -> bool {
    crate::tags::tag(tag).is_some_and(|t| {
        matches!(
            t.node_type,
            NodeType::View | NodeType::List | NodeType::ScrollView
        )
    })
}

fn mentions_size<'a>(attrs: &[Attr], style: impl Fn(&str) -> Option<&'a [Attr]>) -> bool {
    attrs.iter().any(|a| {
        sized(a) || a.name == "class" && a.value.walk().any(|e| {
            matches!(e, Expr::Ident(name, _) if style(name).is_some_and(|rows| rows.iter().any(sized)))
        })
    })
}

pub(crate) fn sets_size(
    tag: &str,
    attrs: &[Attr],
    styles: &std::collections::BTreeMap<&str, &[Attr]>,
) -> bool {
    mentions_size(attrs, |name| styles.get(name).copied()) && container(tag)
}

fn word(name: &str) -> Option<ControlSize> {
    ControlSize::from_name(if name == "regular" { "medium" } else { name })
}

pub(crate) fn range(a: &Attr) -> Result<Option<(usize, usize)>, LowerError> {
    let Expr::Str(text, _) = &a.value else {
        return Ok(None);
    };
    let mut parts = text.split_ascii_whitespace();
    let first = parts.next();
    let Some(end) = parts.next() else {
        return Ok(None);
    };
    if let (Some(lo), Some(hi), None) = (first.and_then(word), word(end), parts.next()) {
        if lo as usize <= hi as usize {
            return Ok(Some((lo as usize, hi as usize)));
        }
    }
    err(
        "lower-button-style-attr",
        "Write two sizes in increasing order for `-exact-control-size`, such as \"small regular\".",
        a.span,
    )
}

fn clamp(a: &Attr, parent: Option<&Attr>, (lo, hi): (usize, usize)) -> Result<Attr, LowerError> {
    let mut size = a.clone();
    size.value = parent.map_or_else(
        || Expr::Str(ControlSize::default().name().into(), a.span),
        |p| p.value.clone(),
    );
    // Each result stays a literal so the host can prepare just the reachable metrics.
    result_arms(&mut size.value, false, &mut |value| {
        if let Expr::Str(name, _) = value {
            if let Some(s) = word(name) {
                *name = ControlSize::ALL[(s as usize).clamp(lo, hi)].name().into();
                return Ok(());
            }
        }
        err("lower-button-style-attr", "To clamp `-exact-control-size`, write the enclosing size as a literal or a choice between literal sizes.", a.span)
    })?;
    Ok(size)
}

fn equals(value: &Expr, word: &str) -> Box<Expr> {
    let span = value.span();
    Box::new(Expr::Binary(
        BinOp::Eq,
        Box::new(value.clone()),
        Box::new(Expr::Str(word.into(), span)),
        span,
    ))
}

// A runtime caption can use the fallback button metrics. Reserve room for
// the picker even when those metrics make a shorter button (LLP 1172.001).
fn radio_minimum(size: &Attr, attrs: &[Attr]) -> Result<Option<Attr>, LowerError> {
    let Some(role) = attrs.iter().rfind(|a| a.name == "role") else {
        return Ok(None);
    };
    if matches!(&role.value, Expr::Str(name, _) if name != "radio") {
        return Ok(None);
    }
    let mut value = size.value.clone();
    let mut needed = false;
    result_arms(&mut value, true, &mut |arm| {
        let span = arm.span();
        let height = |points| Expr::Number(points, span);
        *arm = if let Expr::Str(name, _) = arm {
            let tall = matches!(name.as_str(), "large" | "extra-large");
            needed |= tall;
            height(if tall { 48. } else { 0. })
        } else {
            needed = true;
            let binding = (!matches!(arm, Expr::Ident(..)))
                .then(|| std::mem::replace(arm, Expr::Ident("$radioSize".into(), span)));
            let tall = Expr::Binary(
                BinOp::Or,
                equals(arm, "large"),
                equals(arm, "extra-large"),
                span,
            );
            let minimum = Expr::Ternary(
                Box::new(tall),
                Box::new(height(48.)),
                Box::new(height(0.)),
                span,
            );
            match binding {
                Some(value) => Expr::Let {
                    name: "$radioSize".into(),
                    value: Box::new(value),
                    body: Box::new(minimum),
                    span,
                },
                None => minimum,
            }
        };
        Ok(())
    })?;
    if !matches!(role.value, Expr::Str(..)) {
        value = Expr::Ternary(
            equals(&role.value, "radio"),
            Box::new(value),
            Box::new(Expr::Number(0., role.span)),
            role.span,
        );
    }
    Ok(needed.then(|| Attr {
        name: "min-height".into(),
        value,
        span: size.span,
        written: crate::IMPLIED,
    }))
}

// Mirror the static checks in RadioSegments.buttons. UIKit checks the
// mounted views, selection and final frames on each revision.
pub(crate) fn plain_segment(a: &Attr) -> bool {
    match a.name.as_str() {
        "gap" | "column-gap" | "row-gap" => matches!(a.value, Expr::Number(0., _)),
        "flex-wrap" => matches!(&a.value, Expr::Str(v, _) if v == "nowrap"),
        "overflow" | "overflow-x" | "overflow-y" => {
            matches!(&a.value, Expr::Str(v, _) if v == "visible")
        }
        "appearance" => !matches!(&a.value, Expr::Str(v, _) if v == "none"),
        "box-shadow" | "clip-path" | "hover" | "contextmenu" | "keydown" | "keycapture" => false,
        _ => !crate::tags::rows(a)
            .into_iter()
            .any(crate::fields::disables),
    }
}

impl crate::Lowerer<'_> {
    pub(crate) fn radio_picker(
        &self,
        attrs: &[Attr],
        children: &[Node],
        size: Option<&Attr>,
    ) -> bool {
        use crate::menu_rows::literal;
        if !self.cx.ios_target
            || literal(attrs, "role") != Some("radiogroup")
            || literal(attrs, "aria-orientation") == Some("vertical")
            || !attrs.iter().all(plain_segment)
        {
            return false;
        }
        let parent = size.or_else(|| inherited(&self.inherited_styles));
        let mut common = None;
        let mut plain = |rows: &[&Attr], children: &[Node]| {
            let faces = crate::controls::face_counts(self, children, false).ok()?;
            if rows.iter().any(|a| own_face(a)) || faces != [(1, 0)] {
                return None;
            }
            let size = rows.iter().copied().rfind(|a| sized(a)).or(parent);
            let known = known_size(size);
            let same = known.is_none_or(|size| *common.get_or_insert(size) == size);
            same.then_some(())
        };
        self.segment_count(children, "radio", &mut plain)
            .is_some_and(|n| n >= 2)
    }

    /// Count the most buttons with `role` that can appear together. An unknown list length can
    /// supply two, but two alternatives never appear together. `None` where something else can
    /// stand among them, or a button that is not `plain` by its rows and its children.
    pub(crate) fn segment_count(
        &self,
        nodes: &[Node],
        role: &str,
        plain: &mut dyn FnMut(&[&Attr], &[Node]) -> Option<()>,
    ) -> Option<usize> {
        count_segments(nodes, &mut Vec::<()>::new(), &mut |node, _| {
            let Node::Element {
                tag,
                attrs,
                children,
                ..
            } = node
            else {
                return Err(());
            };
            if tag != "button" {
                return Err(());
            }
            let class = self.class_rows(attrs).map_err(|_| ())?;
            let rows: Vec<_> = class
                .iter()
                .flat_map(|(_, rows)| rows)
                .chain(attrs)
                .collect();
            let said = rows.iter().rfind(|a| a.name == "role").ok_or(())?;
            if matches!(&said.value, Expr::Str(v, _) if v != role)
                || !rows.iter().all(|a| plain_segment(a))
            {
                return Err(());
            }
            plain(&rows, children).map(|_| 1).ok_or(())
        })
        .ok()
    }
}

fn known_size(size: Option<&Attr>) -> Option<ControlSize> {
    match size.map(|a| &a.value) {
        None => Some(ControlSize::default()),
        Some(Expr::Str(name, _)) => word(name),
        _ => None,
    }
}

fn own_face(a: &Attr) -> bool {
    match a.name.as_str() {
        "buttonStyle" | "-exact-corner-style" | "accent-color" | "transform" => true,
        "opacity" => !matches!(a.value, Expr::Number(1., _)),
        "display" => matches!(&a.value, Expr::Str(v, _) if v == "none"),
        _ => false,
    }
}

fn count_segments<T: Clone + PartialEq, E>(
    nodes: &[Node],
    states: &mut Vec<T>,
    visit: &mut dyn FnMut(&Node, &mut [T]) -> Result<usize, E>,
) -> Result<usize, E> {
    let mut count = 0;
    for node in nodes {
        count += match node {
            Node::Each { list, body, .. } => {
                let n = match list {
                    Expr::List(items, _) => items.len().min(2),
                    _ => 2,
                };
                n * count_segments(body, states, visit)?.min(2)
            }
            Node::Let { body, .. } | Node::WithStyle { body, .. } => {
                count_segments(body, states, visit)?
            }
            Node::When { .. } | Node::Match { .. } | Node::MatchArms { .. } => {
                // Each arm follows the same preceding buttons. Later siblings
                // must be compatible with every outcome of the choice.
                let mut most = 0;
                let mut outcomes = Vec::new();
                for arm in node.child_lists() {
                    let mut branch = states.clone();
                    most = most.max(count_segments(arm, &mut branch, visit)?);
                    for state in branch {
                        if !outcomes.contains(&state) {
                            outcomes.push(state);
                        }
                    }
                }
                *states = outcomes;
                most
            }
            _ => visit(node, states)?,
        }
    }
    Ok(count)
}

fn sized(a: &Attr) -> bool {
    a.written && a.name == SIZE
}

fn inherited(frames: &[Vec<Attr>]) -> Option<&Attr> {
    frames.iter().flatten().rev().find(|a| sized(a))
}

impl crate::Lowerer<'_> {
    pub(crate) fn resolved_size(
        &self,
        tag: &str,
        local: Option<&Attr>,
        frames: &[Vec<Attr>],
    ) -> Result<Option<Attr>, LowerError> {
        let parent = || {
            let size = inherited(frames);
            if let Some(row) = size {
                self.check_carried(std::slice::from_ref(row), tag)?;
            }
            Ok::<_, LowerError>(size)
        };
        let Some(size) = local else {
            return Ok(parent()?.cloned());
        };
        if let Some(bounds) = range(size)? {
            return clamp(size, parent()?, bounds).map(Some);
        }
        let mut size = size.clone();
        result_arms(&mut size.value, false, &mut |value| {
            if matches!(value, Expr::None(_)) {
                *value = parent()?.map_or_else(
                    || Expr::Str(ControlSize::default().name().into(), size.span),
                    |a| a.value.clone(),
                );
            } else if matches!(value, Expr::Str(name, _) if word(name).is_none())
                || matches!(value, Expr::Bool(..) | Expr::Number(..))
            {
                return err("lower-attr-value", "Use mini, small, regular, large or extra-large for `-exact-control-size`, or a pair such as \"small regular\".", value.span());
            }
            Ok(())
        })?;
        Ok(Some(size))
    }

    /// Apply the same optional overrides and class choices before allocating keyed bodies.
    pub(crate) fn size_context(
        &mut self,
        writer: &contract_syntax::Component,
        tag: &str,
        attrs: &[Attr],
        frames: &mut Vec<Vec<Attr>>,
    ) -> Result<(), LowerError> {
        let style = |name: &str| self.styles.get(name).map(Vec::as_slice);
        if !mentions_size(attrs, style) || !container(tag) {
            return Ok(());
        }
        let Some(types) = self.types.components.iter().find(|c| c.name == writer.name) else {
            return Ok(());
        };
        let scope = self.types.component_scope(writer, types);
        let (prepared, optional) =
            crate::media_rows::declarations(attrs, &scope, &self.types.shapes, &|f| {
                self.fns.get(f).map(|(_, body)| *body)
            })?;
        let attrs = prepared.as_deref().unwrap_or(attrs);
        let mut class = crate::class::rows_mapped(attrs, &[], &style, &[], &optional, None, None)?
            .map(|(_, rows)| rows);
        let filled = crate::media_rows::fill(&mut class, attrs, &Vec::new, &optional);
        let rows = class
            .iter()
            .flatten()
            .chain(filled.as_deref().unwrap_or(attrs));
        if let Some(row) = rows.rev().find(|a| sized(a)) {
            let mut size = std::borrow::Cow::Borrowed(std::slice::from_ref(row));
            self.resolve_properties(tag, &mut size, &scope)?;
            if let Some(size) = self.resolved_size(tag, size.first(), frames)? {
                frames.push(vec![size]);
            }
        }
        Ok(())
    }

    pub(crate) fn apply_control_size(
        &self,
        tag: &str,
        button: bool,
        attrs: &mut std::borrow::Cow<'_, [Attr]>,
        class_len: &mut usize,
    ) -> Result<Option<Box<Attr>>, LowerError> {
        let index = attrs.iter().rposition(sized);
        if let Some(i) = index {
            if container(tag) {
                let size = self.resolved_size(tag, Some(&attrs[i]), &self.inherited_styles)?;
                *class_len -= attrs.iter().take(*class_len).filter(|a| sized(a)).count();
                attrs.to_mut().retain(|a| !sized(a));
                return Ok(size.map(Box::new));
            }
        }
        if button || crate::controls::sized_input(tag, attrs) {
            if index.is_none()
                && tag == "select"
                && (contract_syntax::select_multiple(tag, attrs)
                    || crate::menu_rows::literal(attrs, "appearance") == Some("-exact-wheel"))
            {
                return Ok(None);
            }
            if let Some(size) =
                self.resolved_size(tag, index.map(|i| &attrs[i]), &self.inherited_styles)?
            {
                if button
                    && self.in_radio_row
                    && !attrs
                        .iter()
                        .any(|a| matches!(a.name.as_str(), "height" | "min-height"))
                {
                    if let Some(minimum) = radio_minimum(&size, attrs)? {
                        attrs.to_mut().push(minimum);
                    }
                }
                match index {
                    Some(i) => attrs.to_mut()[i] = size,
                    None => attrs.to_mut().push(size),
                }
            }
        }
        Ok(None)
    }
}

#[test]
fn ios_radio_computes_the_size_once() {
    let span = contract_syntax::Span::default();
    let attr = |name: &str, value| Attr {
        name: name.into(),
        value,
        span,
        written: true,
    };
    let size = attr(SIZE, Expr::Call("size".into(), Default::default(), span));
    let role = attr("role", Expr::Str("radio".into(), span));
    let minimum = radio_minimum(&size, &[role]).unwrap().unwrap();
    assert_eq!(
        minimum
            .value
            .walk()
            .filter(|e| matches!(e, Expr::Call(..)))
            .count(),
        1
    );
}
