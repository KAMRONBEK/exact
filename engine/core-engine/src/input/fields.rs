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

    /// A picker or a settled text can arrive before the host learns that its input is read-only.
    #[cfg(exact_native)]
    pub(super) fn locked_control(&self, id: SlotId) -> bool {
        use publication::helpers::{read_only_picker, PICKERS};
        let session = self.session.as_ref().expect("mounted target");
        match self.view.sites.site(session.core(), id) {
            Some((control @ (Kind::Date | Kind::Time), _)) if PICKERS => (session.reader().get(id))
                .is_some_and(|row| read_only_picker(control, &row.properties)),
            Some((Kind::Field, _)) => self.locked_field(id),
            _ => false,
        }
    }
}

#[cfg(any(exact_native, exact_engine_development))]
pub(crate) use passwords::{declared, typed, Passwords};

#[cfg(test)]
pub(crate) mod tests;

#[cfg(any(exact_native, exact_engine_development))]
mod passwords {
    use super::*;
    use exact_core_plan::{BindingKey, CARRIED, PROPERTY_WORDS};
    use exact_plan::{bytecode, BindingsRow, NodesId, Opcode};
    #[cfg(exact_engine_development)]
    use std::{
        collections::{HashMap, HashSet},
        hash::BuildHasher,
    };

    /// A field that can be a password field, and the root state that it shows.
    struct Password {
        declaration: u32,
        /// The app cannot turn it into a plain field.
        fixed: bool,
        slot: SlotsId,
        /// The record fields between the slot and the text.
        path: Vec<usize>,
    }

    /// A product without either bit gives no field a type.
    pub(crate) const fn typed(select: u32) -> bool {
        select & (CARRIED | PROPERTY_WORDS) != 0
    }

    pub(crate) fn declared<const SELECT: u32>(plan: &Plan) -> Option<Box<Passwords>> {
        if const { !typed(SELECT) } {
            return None;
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
            let types = exact_core_plan::result_literals(plan, prop(PropId::Type)?.expr);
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
        let fields: Vec<_> = (0..plan.nodes.len() as u32).filter_map(password).collect();
        (!fields.is_empty()).then(|| {
            Box::new(Passwords {
                fields,
                ..Default::default()
            })
        })
    }

    #[derive(Default)]
    pub(crate) struct Passwords {
        pub(crate) edit: Option<SecureEdit>,
        /// A text edit may leave public members of a record unchanged.
        #[cfg(exact_engine_development)]
        pub(crate) records: Vec<(String, String)>,
        /// Remember which strings in each slot were hidden, even after forget_turns.
        #[cfg(exact_engine_development)]
        masked: HashMap<String, HashSet<u64>>,
        fields: Vec<Password>,
        /// Whole strings in the record's spelling, including values a handler replaced.
        texts: Vec<String>,
        recording: bool,
    }

    #[cfg(exact_engine_development)]
    impl Passwords {
        pub(crate) fn hide_previous(&self, write: &mut Write) {
            if let Some(hidden) = self.masked.get(&write.slot) {
                hide_strings(&mut write.value, |s| {
                    hidden.contains(&self.masked.hasher().hash_one(s))
                });
            }
        }

        pub(crate) fn hide(&self, value: &mut String) {
            if self.texts.iter().any(|text| value.contains(text.as_str())) {
                hide_strings(value, |s| self.texts.iter().any(|text| text == s));
            }
        }
    }

    /// A transform can remove every byte of an edit. A direct literal store
    /// is independent of the edit unless another path jumps to that store.
    #[cfg(not(exact_core_no_std))]
    fn literal_write<const DATA: bool, const SELECT: u32>(
        plan: &Plan,
        session: &Session<DATA, SELECT>,
        name: &str,
    ) -> Option<String> {
        use Opcode::{Filter, Jump, JumpIfFalse, JumpIfNone, Map};
        let slot = plan
            .slots
            .iter()
            .position(|s| s.owner.is_none() && plan.str(s.name) == name)?;
        let at = session.last_write_pc(SlotsId(slot as u32))?;
        let action = plan.action(exact_plan::ActionsId((at >> 32) as u32));
        let store = at as u32 as usize;
        let mut literal = None;
        for step in bytecode::instructions(&plan.code_at(action.body)).map_while(Result::ok) {
            if step.pc == store && step.op == Opcode::StoreSlot && step.args[0] == slot as u64 {
                let mut quoted = String::new();
                exact_plan::value::quote_json(plan.str(literal?), &mut quoted);
                return Some(quoted);
            }
            if matches!(step.op, Jump | JumpIfFalse | JumpIfNone | Map | Filter)
                && step.args[0] == store as u64
            {
                return None;
            }
            literal = (step.op == Opcode::Str).then_some(exact_plan::StrId(step.args[0] as u32));
        }
        None
    }

    /// Split off one quoted string. A password can itself be punctuation.
    fn next_string<'a>(rest: &mut &'a str) -> Option<(&'a str, &'a str)> {
        let start = rest.find('"')?;
        let mut escaped = false;
        let end = rest[start + 1..].find(|c| {
            let closes = c == '"' && !escaped;
            escaped = c == '\\' && !escaped;
            closes
        })?;
        let (before, string) = rest.split_at(start);
        let (string, after) = string.split_at(end + 2);
        *rest = after;
        Some((before, string))
    }

    fn hide_strings(value: &mut String, mut private: impl FnMut(&str) -> bool) {
        let shown = core::mem::take(value);
        let mut rest = shown.as_str();
        while let Some((before, string)) = next_string(&mut rest) {
            value.push_str(before);
            value.push_str(if private(string) {
                "\"•••\""
            } else {
                string
            });
        }
        value.push_str(rest);
    }

    impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
        CoreEngine<DATA, EDITS, ROUTES, SELECT>
    where
        Self: DataPath,
    {
        /// An unrecorded callback can change a field's type between turns.
        pub(crate) fn start_password_turn(&mut self) {
            if const { !typed(SELECT) } {
                return;
            }
            if let Some(passwords) = &mut self.log.passwords {
                if !passwords.recording && self.session.is_some() {
                    passwords.texts.clear();
                    passwords.recording = true;
                    self.sample_passwords();
                }
            }
        }

        pub(crate) fn sample_passwords(&mut self) {
            if const { !typed(SELECT) } {
                return;
            }
            let Some(mut passwords) = self.log.passwords.take() else {
                return;
            };
            if passwords.recording {
                passwords.texts.extend(
                    passwords
                        .fields
                        .iter()
                        .filter_map(|field| self.password_text(field)),
                );
            }
            self.log.passwords = Some(passwords);
        }

        pub(crate) fn mask_passwords(&mut self, writes: &mut [Write]) {
            if const { !typed(SELECT) } {
                return;
            }
            let Some(passwords) = &mut self.log.passwords else {
                return;
            };
            passwords.recording = false;
            let edit = passwords.edit.take();
            #[cfg(exact_engine_development)]
            let records = core::mem::take(&mut passwords.records);
            for write in writes {
                #[cfg(exact_engine_development)]
                let previous = passwords.masked.remove(&write.slot);
                #[cfg(exact_engine_development)]
                let mut hidden = HashSet::new();
                if !write.value.contains('"') && edit != Some(SecureEdit::Compound) {
                    continue;
                }
                let sampled = passwords
                    .texts
                    .iter()
                    .any(|s| write.value.contains(s.as_str()));
                #[cfg(exact_engine_development)]
                let sampled = sampled || previous.is_some();
                if edit.is_none() && !sampled {
                    continue;
                }
                let computed = match edit {
                    #[cfg(not(exact_core_no_std))]
                    Some(SecureEdit::Text) if let Some(session) = &self.session => {
                        literal_write(&self.plan, session, &write.slot).as_ref()
                            != Some(&write.value)
                    }
                    _ => edit.is_some(),
                };
                #[cfg(exact_engine_development)]
                let mut prior = records
                    .iter()
                    .find(|(name, _)| *name == write.slot)
                    .map_or("", |(_, s)| s.as_str());
                hide_strings(&mut write.value, |s| {
                    #[cfg(exact_engine_development)]
                    let computed =
                        computed && next_string(&mut prior).is_none_or(|(_, old)| s != old);
                    let private =
                        (computed && s != "\"\"") || passwords.texts.iter().any(|text| text == s);
                    #[cfg(exact_engine_development)]
                    {
                        let key = passwords.masked.hasher().hash_one(s);
                        if private || previous.as_ref().is_some_and(|p| p.contains(&key)) {
                            hidden.insert(key);
                            return true;
                        }
                    }
                    private
                });
                if edit == Some(SecureEdit::Compound) {
                    write.value = format!("\"{MASKED}\"");
                }
                #[cfg(exact_engine_development)]
                if !hidden.is_empty() {
                    passwords.masked.insert(write.slot.clone(), hidden);
                }
            }
            if !cfg!(exact_engine_development) {
                passwords.texts.clear();
            }
        }

        fn password_text(&self, field: &Password) -> Option<String> {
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
