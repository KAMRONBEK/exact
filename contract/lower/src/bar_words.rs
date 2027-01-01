//! The words and symbols of a native bar button (LLP 1252, LLP 1069.011.001).

use crate::{controls, err, menus::BUTTON_ROLE, LowerError, Lowerer};
use contract_syntax::Nodes;
use contract_syntax::{Attr, Expr, Node, Span};
use contract_types::{Scope, Ty};

pub(crate) const FALLBACK_TITLE: &str = "-exact-fallback-title";
pub(crate) const NEEDS_ROLE: &str = "`-exact-fallback-title` stands in for the words of a system toolbar button, so it needs an `-exact-button-role` beside it. Give any other button a title: `button \"Done\"`";

impl Lowerer<'_> {
    /// The attributes and children of a header button as this target shows it. With a title of
    /// its own or a fallback title, the button is an ordinary one where the platform has no
    /// system toolbar buttons. Without either, the role stays and the target refuses it.
    pub(crate) fn bar_words(
        &self,
        (tag, parent): (&str, Option<&str>),
        attrs: &[Attr],
        children: &[Node],
        scope: &Scope,
        (span, instance): (Span, u32),
    ) -> Result<Option<(Vec<Attr>, Vec<Node>)>, LowerError> {
        let words = attrs.iter().rev().find(|a| a.name == FALLBACK_TITLE);
        let role = attrs.iter().any(|a| a.name == BUTTON_ROLE);
        if let Some(words) = words {
            let refuse = |message| err("lower-attr-tag", message, words.span);
            if !role {
                return refuse(NEEDS_ROLE);
            }
            if !children.is_empty() {
                return refuse("This button shows its own title or image on every host. Remove `-exact-fallback-title`");
            }
            let ty = contract_types::infer(&words.value, scope, &self.types.shapes);
            if !matches!(ty, Ok(Ty::String)) || controls::always_empty(&words.value) {
                return err(
                    "lower-attr-value",
                    "`-exact-fallback-title` takes the words to show, such as \"Done\"",
                    words.span,
                );
            }
        }
        if !role {
            return Ok(None);
        }
        // Every target checks the role's place, so one source gets one answer.
        crate::menus::check_button_role(tag, parent, attrs)?;
        let ordinary = match self.cx.shortcut_platform {
            Some("ios" | "macos") => false,
            Some(_) => words.is_some() || self.always_titled(children),
            // Without a target the app runs as on the web, but its plan can go to any host.
            None => words.is_some(),
        };
        if words.is_none() && !ordinary {
            return Ok(None);
        }
        let mut attrs = attrs.to_vec();
        attrs.retain(|a| a.name != FALLBACK_TITLE && !(ordinary && a.name == BUTTON_ROLE));
        let mut children = children.to_vec();
        if let Some(words) = words.filter(|_| ordinary) {
            children.push(Node::Element {
                tag: "text".into(),
                positional: vec![words.value.clone()],
                attrs: Vec::new(),
                children: Nodes::new(),
                span,
                instance,
            });
        }
        Ok(Some((attrs, children)))
    }

    /// A bar has no image box. Give its single symbol the requested point size.
    pub(crate) fn bar_symbol(
        &self,
        button: &[Attr],
        children: &[Node],
    ) -> Result<Option<Vec<Node>>, LowerError> {
        if self.menu_parent.is_some() || !self.platform_presents() {
            return Ok(None);
        }
        let [Node::Element {
            tag,
            positional,
            attrs,
            ..
        }] = children
        else {
            return Ok(None);
        };
        if tag != "image"
            || !matches!(positional.as_slice(), [Expr::Str(s, _)] if s.starts_with("symbol:"))
        {
            return Ok(None);
        }
        let attr = |key: &str| attrs.iter().rfind(|a| a.name == key);
        let hidden = attr("aria-hidden").filter(|a| {
            matches!(a.value, Expr::Bool(true, _))
                || matches!(
                    crate::values::aria_bool_literal(&a.value),
                    Some(Expr::Bool(true, _))
                )
        });
        let points = |key| match attr(key)?.value {
            Expr::Number(n, _) if n > 0.0 && n.is_finite() => Some(n),
            _ => None,
        };
        let square = matches!((points("width"), points("height")), (Some(w), Some(h)) if w == h)
            && attr("font-size").is_none();
        if !square && hidden.is_none() {
            return Ok(None);
        }
        let mut face = children.to_vec();
        let Node::Element { attrs, .. } = &mut face[0] else {
            unreachable!()
        };
        attrs.retain_mut(|a| match a.name.as_str() {
            "aria-hidden" if hidden.is_some() => false,
            "height" if square => false,
            "width" if square => {
                a.name = "font-size".into();
                true
            }
            _ => true,
        });
        if let Some(a) = hidden {
            if !controls::button_labelled(button)
                && self.check_native_face(button, &face, a.span).is_ok()
            {
                return err("lower-button-content", "An `image` with `aria-hidden=true` cannot name its bar button. Give the `button` an `aria-label` that is never empty.", a.span);
            }
        }
        Ok(Some(face))
    }

    fn always_titled(&self, children: &[Node]) -> bool {
        let shown = controls::shown(children);
        let children = shown.as_deref().unwrap_or(children);
        let Ok(spinner) = crate::button_spinner::spinner_as_image(children) else {
            return false;
        };
        controls::face_counts(self, spinner.as_deref().unwrap_or(children), false)
            .is_ok_and(|faces| faces.iter().all(|&(texts, _)| texts > 0))
    }
}
