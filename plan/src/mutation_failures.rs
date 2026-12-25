use super::*;

impl Plan {
    /// Each enclosing condition admits at most one observer. Also reject
    /// cycles in decoded arm chains before following them at run time.
    pub(crate) fn single_mutation_owner(&self, mut owner: Option<ArmsId>) -> bool {
        for _ in 0..=MAX_SITE_DEPTH {
            let Some(id) = owner else { break };
            let parent = self.arm(id).region;
            let region = self.region(parent);
            if region.kind != RegionKind::When || self.is_component_region(parent) {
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
