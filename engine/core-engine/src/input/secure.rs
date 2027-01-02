//! Which input types into a password field, and what a record keeps of it.
use super::*;

/// What a secure field's typed value is recorded as.
pub(crate) const MASKED: &str = "•••";

#[cfg(any(exact_native, exact_engine_development))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecureEdit {
    Text,
    Compound,
}

/// Compound key and composition payloads can supply several values.
#[cfg(any(exact_native, exact_engine_development))]
pub(crate) fn mask(event: &mut Event) -> SecureEdit {
    match event {
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        Event::Append { text, .. } => {
            text.clear();
            return SecureEdit::Text;
        }
        Event::Text { text, .. }
        | Event::Paste { text, .. }
        | Event::Field {
            action: FieldAction::Change(text),
            ..
        } => {
            text.clear();
            return SecureEdit::Text;
        }
        #[cfg(not(any(exact_core_no_std, exact_core_product)))]
        Event::Key { key, .. } => key.clear(),
        Event::Shown { input, .. } => return mask(input),
        Event::Observed { record, value } => {
            record.value_offset = 0;
            record.value_count = 0;
            value.clear();
        }
        #[cfg(exact_native)]
        Event::Native { value, .. } => value.clear(),
        _ => {}
    }
    SecureEdit::Compound
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(crate) fn is_secure_slot(
        &self,
        session: &Session<DATA, SELECT>,
        id: SlotId,
        site: exact_core_plan::Site,
    ) -> bool {
        let row = session.reader().get(id);
        let textarea = row.as_ref().is_some_and(|row| {
            row.properties
                .string(StringProperty::SemanticTag)
                .is_some_and(|tag| tag == "textarea")
        }) || (site.declaration != exact_core_plan::lists::VIEW
            && self
                .plan
                .node(exact_plan::NodesId(site.declaration))
                .bindings
                .iter()
                .any(|b_id| {
                    let b = self.plan.binding(b_id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_core_plan::vocab::PropId::SemanticTag as u16
                        && exact_core_plan::literal_value(&self.plan, &b)
                            .is_some_and(|v| v.as_str() == Some("textarea"))
                }));
        if textarea {
            return false;
        }
        let properties = row.as_ref().map(|row| &row.properties);
        carried::control_is(properties, self.view.sites.control(site), "password")
    }

    /// The event types into a password field.
    #[cfg(any(exact_native, exact_engine_development))]
    pub(crate) fn secure(&self, event: &Event) -> bool {
        #[cfg(exact_native)]
        use exact_scene::NativeEvent as E;
        let node = match event {
            Event::Text { node, .. }
            | Event::Paste { node, .. }
            | Event::Field {
                node,
                action: FieldAction::Change(_),
            } => *node,
            #[cfg(not(any(exact_core_no_std, exact_core_product)))]
            Event::Key { node, .. } | Event::Append { node, .. } => *node,
            Event::Shown { input, .. } => return self.secure(input),
            #[cfg(exact_native)]
            Event::Native {
                kind: E::ControlChange | E::MarkedInput | E::CompositionStart | E::CompositionEnd,
                request,
                ..
            } if *request & 1 != 0 => return true,
            #[cfg(exact_native)]
            Event::Native {
                target,
                kind:
                    E::ControlChange
                    | E::Key
                    | E::SelectionChange
                    | E::RangeReplacement
                    | E::Paste
                    | E::MarkedInput
                    | E::CompositionStart
                    | E::CompositionEnd,
                ..
            } => target.node,
            #[cfg(exact_native)]
            Event::Observed { record, .. }
                if matches!(
                    Observed::of(record.kind),
                    Some(Observed::Value | Observed::Composition)
                ) =>
            {
                if self
                    .shown_node(record.node, record.node_generation)
                    .is_none()
                {
                    return true;
                }
                record.node
            }
            _ => return false,
        };
        self.secure_node(node)
    }

    #[cfg(any(exact_native, exact_engine_development))]
    pub(crate) fn secure_node(&self, node: u32) -> bool {
        let Some((session, id)) = self.mounted_node(node) else {
            return false;
        };
        self.view
            .sites
            .site(session.core(), id)
            .is_some_and(|(_, site)| self.is_secure_slot(session, id, site))
    }
}
