//! The words of a header button whose role the system names, on a host that has no system
//! toolbar buttons (LLP 1252, "System buttons in a native header").

use crate::{controls, err, menus::BUTTON_ROLE, LowerError, Lowerer};
use contract_syntax::Nodes;
use contract_syntax::{Attr, Node, Span};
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
