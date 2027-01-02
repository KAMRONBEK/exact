//! Check the same plain buttons that the Apple presenters can join. Only the
//! mounted group knows its final frames and the selection of a bound choice.
use super::{plain_segment, sized, Attr, Expr, LowerError, Node};
use crate::{err, menu_rows::literal, Lowerer};
use contract_syntax::Span;

fn refuse<T>(span: Span, why: impl std::fmt::Display) -> Result<T, LowerError> {
    err(
        "lower-appearance",
        format!(
            "This row requires `segmented-control`, but {why}. For separate buttons, remove `requires`."
        ),
        span,
    )
}

fn incompatible(a: &Attr, rows: &[Attr], button: bool) -> bool {
    if matches!(a.name.as_str(), "overflow" | "overflow-x" | "overflow-y") {
        return !plain_segment(a)
            && !crate::overflow::Overflow::of(rows, "visible").stays_visible();
    }
    if !plain_segment(a) {
        return true;
    }
    match a.name.as_str() {
        "flex-direction" if !button => {
            !matches!(&a.value, Expr::Str(v, _) if v == "row" || v == "row-reverse")
        }
        "aria-orientation" => !matches!(&a.value, Expr::Str(v, _) if v == "horizontal"),
        "display" => !matches!(&a.value, Expr::Str(v, _) if v == "flex"),
        "pointer-events" => matches!(&a.value, Expr::Str(v, _) if v == "none"),
        "press" => !button,
        "position" if button => {
            matches!(&a.value, Expr::Str(v, _) if v == "absolute" || v == "fixed")
        }
        "visibility" => matches!(&a.value, Expr::Str(v, _) if v == "hidden"),
        "keyup" => true,
        "margin"
        | "margin-left"
        | "margin-right"
        | "margin-inline"
        | "margin-inline-start"
        | "margin-inline-end"
            if button =>
        {
            !matches!(a.value, Expr::Number(0., _))
        }
        "width" | "height" | "max-width" | "max-height" => {
            a.value.numeric_literal().is_some_and(|v| v <= 0.)
        }
        _ => button && super::own_face(a),
    }
}

// A bound value can still exclude every size the other buttons allow.
fn sizes(size: Option<&Attr>) -> u32 {
    let Some(size) = size else {
        return 1 << super::ControlSize::default() as u32;
    };
    let Some(names) = crate::controls::literals(&size.value) else {
        return u32::MAX;
    };
    names
        .into_iter()
        .filter_map(super::word)
        .fold(0, |set, s| set | (1 << s as u32))
}

#[derive(Clone, PartialEq)]
struct Dimensions {
    sizes: u32,
    source: Option<Span>,
    heights: Heights,
}

#[derive(Clone, Default, PartialEq)]
struct Heights {
    explicit: Option<Span>,
    automatic: bool,
    minimum: f64,
    maximum: Option<f64>,
}

impl Heights {
    fn check(&mut self, rows: &[Attr]) -> Result<(), LowerError> {
        match rows.iter().rfind(|a| a.name == "height") {
            Some(a) if a.value.numeric_literal().is_some() => self.explicit = Some(a.span),
            None => self.automatic = true,
            _ => {}
        }
        if let Some(span) = self.explicit.filter(|_| self.automatic) {
            return refuse(
                span,
                "only some buttons have a height. Give them all the same height or let them size themselves",
            );
        }
        for a in rows {
            let Some(v) = a.value.numeric_literal() else {
                continue;
            };
            match a.name.as_str() {
                "height" | "min-height" | "max-height" => {
                    if a.name != "max-height" {
                        self.minimum = self.minimum.max(v);
                    }
                    if a.name != "min-height" {
                        self.maximum = Some(self.maximum.unwrap_or(v).min(v));
                    }
                    if self.maximum.is_some_and(|max| self.minimum > max) {
                        return refuse(a.span, "the buttons need the same height");
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Lowerer<'_> {
    pub(crate) fn require_segments(
        &self,
        row: &Node,
        attrs: &[Attr],
        size: Option<&Attr>,
        at: Span,
    ) -> Result<(), LowerError> {
        if self.cx.every_arm {
            return Ok(());
        }
        let target = self.cx.named_host.or(self.cx.shortcut_platform);
        if let Some(host) = target.filter(|host| !matches!(*host, "ios" | "macos")) {
            return refuse(
                at,
                format!("`{host}` has no native segmented control. Put the row under `if page.platform == \"ios\" || page.platform == \"macos\":`, with `page` from `exactPage()`"),
            );
        }
        if self.cx.drawn_controls {
            return refuse(
                at,
                "the uniform renderer draws its own buttons. Use the platform renderer",
            );
        }
        let Node::Element {
            tag,
            children,
            span,
            ..
        } = row
        else {
            unreachable!()
        };
        if tag != "row" || literal(attrs, "role") != Some("radiogroup") {
            return refuse(at, "it needs a `row` with `role=\"radiogroup\"`");
        }
        // A painted radio implies appearance=none at the row's span. Point to the paint.
        if let Some(a) = attrs
            .iter()
            .find(|a| a.span != *span && incompatible(a, attrs, false))
        {
            return refuse(
                a.span,
                format!("`{}` prevents one plain horizontal row", a.name),
            );
        }
        // A shared component body leaves a call here. Check the buttons at
        // each expanded call site with the props supplied by its caller.
        if Node::walk(children).any(|n| matches!(n, Node::Use { .. })) {
            let mut expanded = Node::walk(self.reveal_view)
                .filter_map(|n| match n {
                    Node::Element {
                        span: here,
                        children,
                        ..
                    } if here == span => Some(children),
                    _ => None,
                })
                .peekable();
            if expanded.peek().is_some() {
                return expanded.try_for_each(|buttons| self.require_radios(buttons, size, at));
            }
        }
        self.require_radios(children, size, at)
    }

    fn require_segment_face(
        &self,
        target: Option<&str>,
        rows: &[Attr],
        face: &[Node],
        span: Span,
    ) -> Result<(), LowerError> {
        let get = |name: &str| rows.iter().rfind(|a| a.name == name);
        if let Err(e) = self.check_native_button(rows, face, span) {
            return refuse(e.span, e.message);
        }
        if target == Some("macos") && get("press").is_none() {
            return refuse(span, "each AppKit segment needs a `press` action");
        }
        let faces = crate::controls::face_counts(self, face, false)?;
        if target != Some("ios") && faces.contains(&(0, 1)) {
            if get("aria-label").is_none() || !faces.iter().all(|f| matches!(f, (0, 1) | (1, 0))) {
                return refuse(
                    span,
                    "give a single template symbol an `aria-label` on its button",
                );
            }
            for image in Node::walk(face) {
                let Node::Element { tag, attrs, .. } = image else {
                    continue;
                };
                if tag == "image" {
                    let class = self.class_rows(attrs)?;
                    if let Some(a) = class
                        .iter()
                        .flat_map(|(_, rows)| rows)
                        .chain(attrs)
                        .find(|a| a.name == "-exact-tint-color")
                    {
                        return refuse(a.span, "AppKit needs an untinted template symbol");
                    }
                }
            }
        } else if faces != [(1, 0)] {
            return refuse(span, "each button needs one text label");
        }
        if target == Some("macos") {
            if let (
                Some(label),
                [Node::Element {
                    tag, positional, ..
                }],
            ) = (get("aria-label"), face)
            {
                if tag == "text"
                    && matches!((&label.value, positional.first()), (Expr::Str(name, _), Some(Expr::Str(title, _))) if name != title)
                {
                    return refuse(
                        label.span,
                        "AppKit needs the button’s `aria-label` to match its title",
                    );
                }
            }
        }
        Ok(())
    }

    fn require_radios(
        &self,
        children: &[Node],
        size: Option<&Attr>,
        at: Span,
    ) -> Result<(), LowerError> {
        let target = self.cx.named_host.or(self.cx.shortcut_platform);
        let parent = size.or_else(|| super::inherited(&self.inherited_styles));
        let frames = [parent.into_iter().cloned().collect()];
        let mut states = vec![Dimensions {
            sizes: u32::MAX,
            source: None,
            heights: Heights::default(),
        }];
        let mut selected = false;
        let mut dynamic = children.iter().any(|n| !matches!(n, Node::Element { .. }));
        let mut button = |node: &Node, states: &mut [Dimensions]| {
            let Node::Element {
                tag,
                attrs,
                children: face,
                span,
                ..
            } = node
            else {
                return refuse(node.span(), "put the radio buttons directly in the row");
            };
            let span = *span;
            if matches!(target, None | Some("ios"))
                && tag == "box"
                && face.is_empty()
                && literal(attrs, "position") == Some("absolute")
                && literal(attrs, "pointer-events") == Some("none")
                && !attrs.iter().any(|a| {
                    matches!(a.name.as_str(), "role" | "press" | "tabindex")
                        || a.name.starts_with("aria-")
                })
            {
                return Ok(0);
            }
            if tag != "button" {
                return refuse(
                    span,
                    format!("a `{tag}` stands where a radio button belongs"),
                );
            }
            let mut rows = self
                .class_rows(attrs)?
                .map(|(_, rows)| rows)
                .unwrap_or_default();
            rows.extend_from_slice(attrs);
            let get = |name: &str| rows.iter().rfind(|a| a.name == name);
            if literal(&rows, "role") != Some("radio") {
                return refuse(
                    get("role").map_or(span, |a| a.span),
                    "each button needs `role=\"radio\"`",
                );
            }
            if let Some(a) = rows.iter().find(|a| incompatible(a, &rows, true)) {
                return refuse(a.span, format!("`{}` prevents a plain segment", a.name));
            }
            self.require_segment_face(target, &rows, face, span)?;
            let Some(checked) = get("aria-checked") else {
                return refuse(span, "each radio needs `aria-checked`");
            };
            match checked.value {
                Expr::Bool(true, _) if selected && !dynamic => {
                    return refuse(checked.span, "the group needs a single selection")
                }
                Expr::Bool(true, _) => selected = true,
                Expr::Bool(false, _) => {}
                _ => dynamic = true,
            }
            let own = rows.iter().rfind(|a| sized(a));
            let size = self.resolved_size("button", own, &frames)?;
            let choices = sizes(size.as_ref());
            for state in states {
                state.heights.check(&rows)?;
                state.sizes &= choices;
                if let Some(a) = own {
                    state.source = Some(a.span);
                }
                if state.sizes == 0 {
                    return refuse(
                        state.source.unwrap_or(span),
                        "its buttons have different sizes. Set one `-exact-control-size` on the row",
                    );
                }
            }
            Ok(1)
        };
        let count = super::count_segments(children, &mut states, &mut button)?;
        if count < 2 {
            return refuse(at, "the group needs at least two radio buttons");
        }
        if !selected && !dynamic {
            return refuse(
                at,
                "the group needs one selection. Set one `aria-checked` to true",
            );
        }
        Ok(())
    }
}
