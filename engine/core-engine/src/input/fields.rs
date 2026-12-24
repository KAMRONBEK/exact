//! What the app says about a text field while input for it is on its way: a locked
//! field takes no edit, and the text of a password field stays out of the record.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// The app has made the field read-only, perhaps after the edit was sent.
    pub(crate) fn locked_field(&self, id: SlotId) -> bool {
        if const { SELECT & exact_core_plan::CARRIED == 0 } {
            return false;
        }
        let row = (self.session.as_ref()).and_then(|session| session.reader().get(id));
        row.and_then(|row| row.properties.flag(PropId::Editable as u16)) == Some(false)
    }
}

#[cfg(all(exact_native, exact_engine_development))]
pub(crate) use passwords::hide;
#[cfg(exact_native)]
pub(crate) use passwords::{declared, Password, Texts};

#[cfg(test)]
pub(crate) mod tests;

#[cfg(exact_native)]
mod passwords {
    use super::*;
    use exact_core_plan::{BindingKey, CARRIED, PROPERTY_WORDS};
    use exact_plan::{bytecode, BindingsRow, NodesId, Opcode};

    /// A field that can be a password field, and the root state that it shows.
    pub(crate) struct Password {
        declaration: u32,
        /// The app cannot turn it into a plain field.
        fixed: bool,
        slot: SlotsId,
        /// The record fields between the slot and the text.
        path: Vec<usize>,
    }

    /// A product without either bit gives no field a type.
    const fn typed(select: u32) -> bool {
        select & (CARRIED | PROPERTY_WORDS) != 0
    }

    pub(crate) fn declared<const SELECT: u32>(plan: &Plan) -> Vec<Password> {
        if const { !typed(SELECT) } {
            return Vec::new();
        }
        let steps = |b: &BindingsRow| -> Vec<_> {
            let code = plan.code_at(b.expr);
            bytecode::instructions(&code)
                .map_while(Result::ok)
                .map(|step| (step.op, step.args[0]))
                .collect()
        };
        let password = |declaration| {
            let node = plan.node(NodesId(declaration));
            let prop = |key| {
                let mut bindings = node.bindings.iter().map(|id| plan.binding(id));
                bindings.find(|b| b.is_prop(key))
            };
            let tag = prop(PropId::SemanticTag);
            if NodeType::from_wire(node.node_type) != Some(NodeType::TextInput)
                || tag.is_some_and(|tag| tag.direct_text(plan) == Some("textarea"))
            {
                return None;
            }
            // `None` stands for a result that the plan does not spell out.
            let secure = |ty: &Value| {
                let ty = ty.as_str();
                ty.is_some_and(|ty| ty.eq_ignore_ascii_case("password"))
            };
            let types = exact_core_plan::literal_values(plan, &prop(PropId::Type)?);
            let types = types.as_deref();
            if types.is_some_and(|types| !types.iter().any(secure)) {
                return None;
            }
            let value = steps(&prop(PropId::Value)?);
            let [(Opcode::LoadSlot, slot), path @ .., (Opcode::Return, _)] = value.as_slice()
            else {
                return None;
            };
            let path = path
                .iter()
                .map(|&(op, field)| (op == Opcode::Field).then_some(field as usize))
                .collect::<Option<_>>()?;
            Some(Password {
                declaration,
                fixed: types.is_some_and(|types| types.iter().all(secure)),
                slot: SlotsId(*slot as u32),
                path,
            })
        };
        (0..plan.nodes.len() as u32).filter_map(password).collect()
    }

    /// The password texts around the last recorded turn, as the record spells them. An
    /// action can move a text on, so the ones from before the turn count too.
    #[derive(Default)]
    pub(crate) struct Texts {
        all: Vec<String>,
        /// Where the texts after the turn start.
        now: usize,
    }

    impl Texts {
        fn forget_before(&mut self) {
            self.all.drain(..self.now);
            self.now = 0;
        }
    }

    /// Mask whole strings only: a password can be a comma.
    pub(crate) fn hide(texts: &Texts, value: &mut String) {
        if !texts.all.iter().any(|text| value.contains(text.as_str())) {
            return;
        }
        let shown = core::mem::take(value);
        let mut rest = shown.as_str();
        while let Some(start) = rest.find('"') {
            let mut escaped = false;
            let end = rest[start + 1..].find(|c| {
                let closes = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                closes
            });
            let Some(end) = end else { break };
            let (before, string) = rest.split_at(start);
            let (string, after) = string.split_at(end + 2);
            value.push_str(before);
            let private = texts.all.iter().any(|text| text == string);
            value.push_str(if private { "\"•••\"" } else { string });
            rest = after;
        }
        value.push_str(rest);
    }

    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    where
        Self: DataPath,
    {
        pub(crate) fn start_password_turn(&mut self) {
            if const { !typed(SELECT) } {
                return;
            }
            self.log.passwords.forget_before();
            // Focus that settles while the turn is recorded can clear a field.
            if cfg!(any(exact_engine_development, exact_mac_focus)) {
                self.add_password_texts();
            }
        }

        fn add_password_texts(&mut self) {
            if self.view.sites.passwords.is_empty() {
                return;
            }
            let texts = self.password_texts();
            self.log.passwords.now = self.log.passwords.all.len();
            self.log.passwords.all.extend(texts);
        }

        pub(crate) fn without_passwords(&mut self, mut writes: Vec<Write>) -> Vec<Write> {
            if const { !typed(SELECT) } {
                return writes;
            }
            self.add_password_texts();
            let texts = &self.log.passwords;
            if texts.all.is_empty() {
                return writes;
            }
            writes.iter_mut().for_each(|w| hide(texts, &mut w.value));
            // Development still masks the values that the turn replaced.
            if !cfg!(exact_engine_development) {
                self.log.passwords.forget_before();
            }
            writes
        }

        fn password_texts(&self) -> Vec<String> {
            let text = |field: &Password| {
                let session = self.session.as_ref()?;
                let mut value = session.slot(field.slot)?;
                for &i in &field.path {
                    let Value::Record(items) = value else {
                        return None;
                    };
                    value = items.get(i)?;
                }
                value.as_str().filter(|text| !text.is_empty())?;
                if !field.fixed && self.shows_plain_text(session, field) {
                    return None;
                }
                let mut text = String::new();
                exact_core_plan::untyped(value, &mut text);
                Some(text)
            };
            self.view.sites.passwords.iter().filter_map(text).collect()
        }

        /// Every mounted copy of the field is a plain field now, as after "Show password".
        fn shows_plain_text(&self, session: &Session<DATA, SELECT>, field: &Password) -> bool {
            let reader = session.reader();
            let mut copies = (0..reader.len())
                .filter_map(|i| {
                    let id = reader.node_at(i)?.id;
                    Some((id, self.view.sites.site(session.core(), id)?.1))
                })
                .filter(|(_, site)| site.declaration == field.declaration)
                .peekable();
            copies.peek().is_some()
                && copies.all(|(id, site)| !self.is_secure_slot(session, id, site))
        }
    }
}
