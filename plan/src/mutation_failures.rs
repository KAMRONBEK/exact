use super::*;

#[cfg(not(exact_core_no_std))]
impl builder::PlanBuilder {
    /// Mark a local failure read before it becomes an ordinary slot load.
    /// A boolean `failed` test alone needs no HTTP body decoder.
    pub fn read_failure_payload(&mut self, id: MutationsId, slot: SlotsId) {
        let name = self.plan.str(self.plan.mutation(id).name);
        let name = self.str(&format!("@failure:{name}"));
        self.plan.slots[slot.0 as usize].name = name;
    }
}

impl Plan {
    /// Whether a repeated mutation has a reader of its failure record.
    pub fn reads_local_failure(&self) -> bool {
        (0..self.mutations.len()).any(|i| {
            self.mutation_status(i)
                .is_some_and(|[_, slot]| self.str(self.slot(slot).name).starts_with("@failure:"))
        })
    }

    /// Repeated declarations reserve the next two local slots for their status.
    pub fn mutation_status(&self, index: usize) -> Option<[SlotsId; 2]> {
        let id = self.mutations[index].slot.0;
        let pending = self.slots.get(id as usize + 1)?;
        self.str(pending.name)
            .starts_with("@pending:")
            .then_some([SlotsId(id + 1), SlotsId(id + 2)])
    }

    /// Check the local status slots before admitting a repeated owner. Reject
    /// cycles in decoded arm chains before following them at run time.
    pub(crate) fn valid_mutation_owner(&self, index: usize, mut owner: Option<ArmsId>) -> bool {
        let status = self.mutation_status(index);
        if let Some([p, f]) = status {
            let Some(failure) = self.slots.get(f.0 as usize) else {
                return false;
            };
            let name = self.str(self.mutations[index].name);
            if self.str(self.slot(p).name).strip_prefix("@pending:") != Some(name)
                || !matches!(self.str(failure.name).split_once(':'), Some(("@failure" | "@failed", n)) if n == name)
                || owner.is_none()
                || self.slot(p).owner != owner
                || failure.owner != owner
                || self.type_(self.slot(p).ty).kind != TypeKind::Bool
                || self.type_(failure.ty).kind != TypeKind::Option
                || !self
                    .type_(failure.ty)
                    .elem
                    .is_some_and(|ty| self.is_failure_record(ty))
            {
                return false;
            }
        }
        for _ in 0..=MAX_SITE_DEPTH {
            let Some(id) = owner else { break };
            let parent = self.arm(id).region;
            let region = self.region(parent);
            if (region.kind == RegionKind::Each && status.is_none())
                || self.is_component_region(parent)
            {
                return false;
            }
            owner = region.arm;
        }
        owner.is_none()
    }

    /// Text fields in the value published by resource and mutation failures.
    pub const FAILURE_FIELDS: [&str; 3] = ["code", "message", "reason"];

    /// Whether the declared type matches every field of the built-in failure record.
    pub fn is_failure_record(&self, id: TypesId) -> bool {
        let failure = self.type_(id);
        self.failure_shape(failure, true) && self.str(failure.name) == "Failure"
    }

    fn failure_shape(&self, ty: &TypesRow, require_plain_text: bool) -> bool {
        ty.kind == TypeKind::Record
            && ty.fields.len as usize == Self::FAILURE_FIELDS.len()
            && ty
                .fields
                .iter()
                .zip(Self::FAILURE_FIELDS)
                .all(|(id, name)| {
                    let field = self.field(id);
                    let ty = self.type_(field.ty);
                    self.str(field.name) == name
                        && ty.kind == TypeKind::String
                        && (!require_plain_text || ty.fields.is_empty())
                })
    }

    /// The scalar type shared by sends, pending reads and the optional failure parameter.
    pub fn send_key_type(&self, mutation: MutationsId) -> Option<TypesId> {
        #[cfg(exact_send_keys)]
        return self
            .send_keys
            .binary_search_by_key(&mutation, |row| row.mutation)
            .ok()
            .map(|i| self.send_keys[i].ty);
        #[cfg(not(exact_send_keys))]
        {
            let _ = mutation;
            None
        }
    }

    #[cfg(exact_send_keys)]
    pub(crate) fn validate_send_keys(&self) -> Result<(), PlanError> {
        let mut previous = None;
        for (i, row) in self.send_keys.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "send_keys",
                row: i as u32,
                field,
            };
            let mutation = self.mutation(row.mutation);
            if previous >= Some(row.mutation)
                || mutation.mode != MutationMode::Parallel
                || mutation.then.is_some()
            {
                return Err(bad("mutation"));
            }
            let ty = self.type_(row.ty);
            if !matches!(
                ty.kind,
                TypeKind::Bool | TypeKind::Number | TypeKind::String
            ) || ty.elem.is_some()
                || !ty.fields.is_empty()
            {
                return Err(bad("ty"));
            }
            previous = Some(row.mutation);
        }
        Ok(())
    }

    /// The private action for an accepted failure (LLP 1172.013 E11).
    pub fn failure_action(&self, index: usize) -> Option<ActionsId> {
        self.mutation_failures
            .binary_search_by_key(&index, |row| row.mutation.0 as usize)
            .ok()
            .map(|i| self.mutation_failures[i].action)
    }

    pub(crate) fn validate_mutation_failures<const ADMITTED: u128>(&self) -> Result<(), PlanError> {
        let mut previous = None;
        for (i, row) in self.mutation_failures.iter().enumerate() {
            let bad = |field| PlanError::BadReference {
                table: "mutation_failures",
                row: i as u32,
                field,
            };
            if previous.is_some_and(|id| id >= row.mutation.0) {
                return Err(bad("mutation"));
            }
            previous = Some(row.mutation.0);
            let params = self.action(row.action).params;
            if params.len != 1
                && !(ADMITTED & table_id::SEND_KEY_MASK != 0
                    && params.len == 2
                    && self.send_key_type(row.mutation)
                        == Some(self.param(ParamsId(params.start + 1)).ty))
            {
                return Err(bad("action"));
            }
            let ty = self.type_(self.param(ParamsId(params.start)).ty);
            if !self.failure_shape(ty, false) {
                return Err(bad("action"));
            }
        }
        Ok(())
    }
}
