//! Lower a collection alongside the ordinary plan (LLP 1172.026.006): an origin's, or a
//! served one whose rows come from a declared source.

use crate::{err, expr, LowerError, Lowerer};
use contract_syntax::{
    Attr, CollectionDecl, CollectionOp, CollectionWrite, Expr, File, Node, ServedFrom, Span, Stmt,
};
use contract_types::{Scope, StatusRef, Ty};
use exact_plan::{
    asm::Asm,
    collection::{
        encode_origin_order, AccountPartition, CollectionPlan, Declaration, Operation, Paging,
        ServedPart, WriteSite, ORIGIN, SERVED, SERVED_ORDER,
    },
    ActionsId, Code, FetchesId, FieldsId, Opcode, Plan, RegionsId, SlotsId, TypeKind, TypesId,
    Value,
};
use std::collections::{HashMap, HashSet};

type Outcome = (SlotsId, SlotsId);

pub(super) type FinalizeAccount<'a> = dyn FnMut(&mut Plan) -> Result<(), LowerError> + 'a;

pub(super) struct Origin<'a> {
    pub(super) state: OriginState,
    pub(super) finalize_account: Option<&'a mut FinalizeAccount<'a>>,
}

impl Origin<'_> {
    pub(super) fn new(file: &File) -> Result<Option<Self>, LowerError> {
        Ok(OriginState::new(file)?.map(|state| Self {
            state,
            finalize_account: None,
        }))
    }

    pub(super) fn check_windows(&self) -> Result<(), LowerError> {
        for o in self.state.all() {
            if o.pitch.is_none() || o.region.is_none() {
                return err(
                    "lower-collection-window",
                    format!(
                        "Place one direct repeat over collection `{}` under a virtualized list with literal estimated-item-height.",
                        o.decl.name
                    ),
                    o.decl.span,
                );
            }
        }
        Ok(())
    }

    pub(super) fn encode(
        &mut self,
        mut plan: Plan,
    ) -> Result<(CollectionPlan, Vec<u8>), LowerError> {
        if self.state.decl.partition.is_some() {
            if let Some(finalize) = self.finalize_account.take() {
                finalize(&mut plan)?;
            }
        }
        self.state.encode(plan)
    }
}

pub(super) struct OriginState {
    browser: bool,
    window: Option<SlotsId>,
    others: Vec<OriginState>,
    decl: CollectionDecl,
    paging: Option<Paging>,
    writes: HashMap<Span, CollectionWrite>,
    reads: HashSet<Span>,
    outcomes: HashMap<Span, Outcome>,
    statuses: Option<(SlotsId, SlotsId, SlotsId)>,
    types: Option<(TypesId, FieldsId, Option<TypesId>)>,
    /// Per field of the row shape, the entity an `Id` field names, else empty.
    entities: Vec<String>,
    region: Option<RegionsId>,
    pitch: Option<f64>,
    // A set's draft type by the field numbers it carries, the key's first.
    drafts: HashMap<Vec<u32>, TypesId>,
    sites: Vec<WriteSite>,
    action: ActionsId,
    #[cfg(test)]
    work: work::Work,
    #[cfg(test)]
    rescan_seed: bool,
}

impl OriginState {
    fn new(file: &File) -> Result<Option<Self>, LowerError> {
        if !file.browser_collections() {
            if let Some((error, _)) =
                contract_types::collection_count_error(file.collections().iter())
            {
                return Err(LowerError {
                    id: error.id,
                    message: error.message,
                    span: error.span,
                });
            }
        }
        let Some(decl) = file.collections().first() else {
            return Ok(None);
        };
        let mut first = Self::one(file, decl);
        first.others = file.collections()[1..]
            .iter()
            .map(|d| Self::one(file, d))
            .collect();
        Ok(Some(first))
    }

    fn all(&self) -> impl Iterator<Item = &Self> {
        std::iter::once(self).chain(&self.others)
    }

    fn one(file: &File, decl: &CollectionDecl) -> Self {
        Self {
            browser: file.browser_collections(),
            window: None,
            others: vec![],
            decl: decl.clone(),
            paging: None,
            writes: file
                .names
                .collection_writes()
                .filter(|(_, w)| w.target == decl.name)
                .map(|(at, write)| (*at, write.clone()))
                .collect(),
            reads: file.names.collection_reads().iter().copied().collect(),
            outcomes: HashMap::new(),
            statuses: None,
            types: None,
            entities: Vec::new(),
            region: None,
            pitch: None,
            drafts: HashMap::new(),
            sites: Vec::new(),
            action: ActionsId(0),
            #[cfg(test)]
            work: work::Work::default(),
            #[cfg(test)]
            rescan_seed: false,
        }
    }

    pub(super) fn serves(&self, source: &str) -> bool {
        self.decl
            .served
            .as_ref()
            .is_some_and(|from| from.source == source)
    }

    pub(super) fn set_paging(&mut self, paging: Paging) {
        self.paging = Some(paging);
    }

    pub(super) fn encode(&mut self, plan: Plan) -> Result<(CollectionPlan, Vec<u8>), LowerError> {
        let (Some(region), Some(pitch)) = (self.region, self.pitch) else {
            return err(
                "lower-collection-window",
                "place one direct collection repeat under a virtualized list with literal estimated-item-height",
                self.decl.span,
            );
        };
        let (shape, key, _) = self.types.expect("the collection shape is lowered first");
        let (pending, current, failure) = self.statuses.expect("status slots are allocated first");
        let served = match &self.decl.served {
            Some(from) => Some(served_part(&plan, shape, &self.decl, from)?),
            None => None,
        };
        let order = if self.decl.order_served {
            vec![SERVED_ORDER]
        } else {
            let order_field = if self.decl.order == self.decl.key {
                key
            } else {
                plan.type_(shape)
                    .fields
                    .iter()
                    .find(|&id| plan.str(plan.field(id).name) == self.decl.order)
                    .expect("type checking admits the collection's order field")
            };
            encode_origin_order(key, order_field, self.decl.descending)
        };
        let declaration = Declaration {
            name: self.decl.name.clone(),
            shape,
            key,
            authority: match served {
                Some(_) => SERVED,
                None => ORIGIN,
            },
            order,
            region,
            pitch,
            pending,
            current,
            failure,
            sites: std::mem::take(&mut self.sites).into(),
            entities: std::mem::take(&mut self.entities),
            served,
        };
        #[cfg(test)]
        {
            self.work.encodes += 1;
        }
        let encoded = match (self.decl.partition, &self.paging) {
            (Some(_), _) => CollectionPlan::from_plan_account(
                plan,
                declaration,
                &AccountPartition::keep_sealed(),
            ),
            (None, Some(paging)) => CollectionPlan::from_plan_paged(plan, declaration, paging),
            (None, None) => CollectionPlan::from_plan(plan, declaration),
        };
        encoded.map_err(|error| LowerError {
            id: "lower-collection-plan",
            message: error.to_string(),
            span: self.decl.span,
        })
    }

    fn is_window(&self, list: &Expr) -> bool {
        self.reads.contains(&list.span())
            && matches!(list, Expr::Ident(name,_) if name==&self.decl.name)
    }

    pub(super) fn set_action(&mut self, action: ActionsId) {
        self.action = action;
    }

    pub(super) fn has_write(&self, at: Span) -> bool {
        self.all().any(|o| o.writes.contains_key(&at))
    }

    pub(super) fn list_pitch(&mut self, attrs: &[Attr], children: &[Node]) {
        for o in &mut self.others {
            o.list_pitch(attrs, children);
        }
        if let [Node::Each { list, .. }] = children {
            if self.is_window(list) {
                self.pitch = attrs
                    .iter()
                    .rev()
                    .find(|a| a.name == "estimated-item-height")
                    .and_then(|a| crate::values::numeric_literal(&a.value));
            }
        }
    }

    pub(super) fn set_region(&mut self, list: &Expr, region: RegionsId) {
        for o in &mut self.others {
            o.set_region(list, region);
        }
        if self.is_window(list) {
            self.region = Some(region);
            #[cfg(test)]
            {
                self.work.window += 1;
            }
        }
    }
}

/// The `fetches` row a served collection's rows come from: its source, declared with no
/// parameters as a list of the collection's shape, and called with no arguments.
fn served_part(
    plan: &Plan,
    shape: TypesId,
    decl: &CollectionDecl,
    from: &ServedFrom,
) -> Result<ServedPart, LowerError> {
    let name = &from.source;
    let list = plan.str(plan.type_(shape).name);
    if let Some(first) = from.arguments.first() {
        return err(
            "lower-collection-argument",
            format!("`{name}` serves the whole collection: call it with no arguments, `{name}()`"),
            first.span(),
        );
    }
    let row = (plan.fetches.iter())
        .position(|row| plan.str(plan.sources[row.source.0 as usize].name) == name);
    let Some(row) = row else {
        return err(
            "lower-collection-source",
            format!("declare `source {name}() as shape {list}[]` with its `url`"),
            from.span,
        );
    };
    let fetch = &plan.fetches[row];
    if plan.str(fetch.body) == "graphql"
        && !exact_plan::collection::served_graphql_pointer(plan.str(fetch.pointer))
    {
        return err(
            "lower-collection-pointer",
            format!(
                "serve `{name}` from a named GraphQL root member, as in `pointer \"/data/items\"`"
            ),
            from.span,
        );
    }
    let source = &plan.sources[fetch.source.0 as usize];
    if plan.skips_answer(source) {
        return err(
            "lower-collection-skip-invalid",
            format!(
                "remove `skip invalid` from `source {name}()`: a collection deletes the stored rows that its reply leaves out"
            ),
            from.span,
        );
    }
    if source.params.len != 0 {
        return err(
            "lower-collection-argument",
            format!("declare `source {name}()` with no parameters: it serves the whole collection"),
            from.span,
        );
    }
    let ty = plan.type_(source.ty);
    if ty.kind != TypeKind::List || ty.elem != Some(shape) {
        return err(
            "lower-collection-source",
            format!(
                "declare `source {name}() as shape {list}[]`: its reply is the collection's rows"
            ),
            from.span,
        );
    }
    let fields = plan.type_(shape).fields;
    // The shape's fields by name, indexed once when a mapping or a second key reads them.
    let named: HashMap<&str, FieldsId> =
        match decl.field_paths.is_empty() && decl.second_key.is_none() {
            true => HashMap::new(),
            false => (fields.iter())
                .map(|id| (plan.str(plan.field(id).name), id))
                .collect(),
        };
    let field_at = |name: &str| named.get(name).copied();
    let second_key = decl
        .second_key
        .as_ref()
        .and_then(|(name, _)| field_at(name.as_str()));
    let mut field_pointers = Vec::new();
    if !decl.field_paths.is_empty() {
        field_pointers.resize(fields.len as usize, String::new());
        for path in &decl.field_paths {
            let Some(id) = field_at(path.field.as_str()) else {
                return err(
                    "lower-collection-field-path",
                    format!("`{}` is not a field of shape `{list}`", path.field),
                    path.field_span,
                );
            };
            if path.pointer.is_empty() {
                return err(
                    "lower-collection-field-path",
                    "start a field pointer with `/`",
                    path.pointer_span,
                );
            }
            field_pointers[(id.0 - fields.start) as usize] = path.pointer.clone();
        }
        if let Some(slot) =
            exact_plan::collection::invalid_field_pointer(plan, shape, &field_pointers)
        {
            let field = plan.str(plan.field(FieldsId(fields.start + slot as u32)).name);
            let at = decl
                .field_paths
                .iter()
                .find(|p| p.field == field)
                .map_or(decl.span, |p| p.pointer_span);
            return err(
                "lower-collection-field-path",
                format!(
                    "give `{field}` a non-overlapping RFC 6901 pointer with at most {} tokens",
                    exact_plan::collection::FIELD_POINTER_DEPTH
                ),
                at,
            );
        }
    }
    Ok(ServedPart {
        source: FetchesId(row as u32),
        second_key,
        field_pointers,
    })
}

impl Lowerer<'_> {
    pub(super) fn declare_origin(&mut self) -> Result<(), LowerError> {
        let Some(origin) = self.origin.take() else {
            return Ok(());
        };
        if !origin.others.is_empty() {
            let writes = origin
                .all()
                .flat_map(|o| o.writes.iter().map(|(&at, w)| (at, w.clone())))
                .collect();
            for action in &self.root.actions {
                write_bound(&action.body, &writes, 0, None, &mut |_, _| {})?;
            }
        }
        self.prepare_origin(origin)?;
        for other in &mut origin.others {
            self.prepare_origin(other)?;
        }
        self.origin = Some(origin);
        Ok(())
    }

    fn prepare_origin(&mut self, origin: &mut OriginState) -> Result<(), LowerError> {
        #[cfg(test)]
        {
            origin.work.declaration += 1;
        }
        let shape = self.ty_id(&Ty::Record(origin.decl.shape.clone()))?;
        let declared = self.types.shapes.map.get(&origin.decl.shape);
        origin.entities = (declared.into_iter().flatten())
            .map(|(_, ty)| match ty {
                Ty::Id(entity, _) => entity.clone(),
                _ => String::new(),
            })
            .collect();
        let mut names = Vec::new();
        let mut seen = HashSet::new();
        let mut add = false;
        for action in &self.root.actions {
            write_bound(&action.body, &origin.writes, 0, None, &mut |at, write| {
                #[cfg(test)]
                {
                    origin.work.bounded_sites += 1;
                }
                add |= write.op == CollectionOp::Add;
                if let Some((name, _)) = &write.result {
                    if seen.insert(at) {
                        names.push((at, name.clone()));
                    }
                }
            })?;
        }

        let plan = self.b.plan();
        let mut key = None;
        let mut fields = Vec::new();
        for id in plan.type_(shape).fields.iter() {
            #[cfg(test)]
            {
                origin.work.schema_fields += 1;
            }
            let field = plan.field(id);
            let name = plan.str(field.name);
            if name == origin.decl.key {
                key = Some(id);
            } else if add {
                fields.push((name.to_owned(), field.ty));
            }
        }
        let key = key.expect("the type pass resolves the collection key");
        let draft = add.then(|| {
            let borrowed: Vec<_> = fields
                .iter()
                .map(|(name, ty)| (name.as_str(), *ty))
                .collect();
            self.b.record("#collection-add", &borrowed)
        });
        origin.types = Some((shape, key, draft));

        let bool_ty = self.ty_id(&Ty::Bool)?;
        let failure_ty = self.ty_id(&failure_type())?;
        let yes = self.b.constant(&Value::Bool(true));
        let no = self.b.constant(&Value::Bool(false));
        let none = self.b.constant(&Value::Option(None));
        let mut status = |name: &str, subject: &str, ty, init| {
            #[cfg(test)]
            {
                origin.work.status_slots += 1;
            }
            self.b
                .slot(&format!("#collection:{name}:{subject}"), ty, init)
        };
        let pending = status("pending", &origin.decl.name, bool_ty, yes);
        let current = status("current", &origin.decl.name, bool_ty, no);
        let failure = status("failure", &origin.decl.name, failure_ty, none);
        origin.statuses = Some((pending, current, failure));
        for (at, name) in names {
            let pending = status("pending", &name, bool_ty, no);
            let failure = status("failure", &name, failure_ty, none);
            origin.outcomes.insert(at, (pending, failure));
        }
        if origin.browser {
            let d = &origin.decl;
            let ty = self.b.list(shape);
            let init = self.b.constant(&Value::list(vec![]));
            origin.window = Some(self.b.slot(
                &format!(
                    "#window:{}:{}:{}:{}:{}:{}:{}",
                    d.name, d.key, d.order, d.descending, pending.0, current.0, failure.0
                ),
                ty,
                init,
            ));
        }
        Ok(())
    }

    pub(super) fn origin_subject(
        &mut self,
        list: &Expr,
        scope: &Scope,
        locals: u16,
    ) -> Result<(Code, Ty), LowerError> {
        if let Some(origin) = self
            .origin
            .as_ref()
            .and_then(|o| o.all().find(|o| o.is_window(list)))
        {
            let ty = Ty::List(Box::new(Ty::Record(origin.decl.shape.clone())));
            let mut empty = Asm::new();
            if let Some(slot) = origin.window {
                empty.load_slot(slot);
            } else {
                empty.list(0);
            }
            return Ok((self.b.code(empty), ty));
        }
        self.sharing_general(|l| l.typed_code(list, scope, locals))
    }

    pub(super) fn origin_status(
        &mut self,
        asm: &mut Asm,
        name: &str,
        args: &[Expr],
        scope: &Scope,
    ) -> Option<Ty> {
        let origin = self.origin.as_mut()?;
        if !matches!(name, "pending" | "current" | "failed" | "failure") {
            return None;
        }
        let [Expr::Ident(target, at)] = args else {
            return None;
        };
        let slot = match scope.status_ref(target, *at, &self.types.shapes)? {
            StatusRef::Collection(span) => {
                let (pending, current, failure) =
                    origin.all().find(|o| o.decl.span == span)?.statuses?;
                match name {
                    "pending" => pending,
                    "current" => current,
                    _ => failure,
                }
            }
            StatusRef::Write(at) => {
                let &(pending, failure) = origin.all().find_map(|o| o.outcomes.get(&at))?;
                if name == "pending" {
                    pending
                } else {
                    failure
                }
            }
            _ => return None,
        };
        #[cfg(test)]
        {
            origin.work.status_reads += 1;
        }
        asm.load_slot(slot);
        if name == "failed" {
            asm.simple(Opcode::None).simple(Opcode::Ne);
        }
        Some(if name == "failure" {
            failure_type()
        } else {
            Ty::Bool
        })
    }

    pub(super) fn origin_write(
        &mut self,
        asm: &mut Asm,
        args: &[Expr],
        at: Span,
        scope: &Scope,
        locals: u16,
        bind_id: bool,
    ) -> Result<(), LowerError> {
        let origin = self
            .origin
            .as_ref()
            .expect("the write selected its collection");
        let origin = origin.all().find(|o| o.writes.contains_key(&at)).unwrap();
        let write = &origin.writes[&at];
        let binding = origin.outcomes.get(&at).copied();
        let action = origin.action;
        let operation = match write.op {
            CollectionOp::Add => Operation::Add,
            CollectionOp::Put => Operation::Put,
            CollectionOp::Remove => Operation::Remove,
            CollectionOp::Set => Operation::Set,
        };
        let window = origin.window;
        let mut separate = Asm::new();
        let body = if window.is_some() {
            &mut *asm
        } else {
            &mut separate
        };
        let ty = match operation {
            Operation::Add | Operation::Put => {
                let (shape, _, draft) =
                    origin.types.expect("the collection shape is lowered first");
                let declaration = origin.decl.clone();
                let without_key = operation == Operation::Add;
                let ty = if without_key {
                    draft.expect("add has a keyless type")
                } else {
                    shape
                };
                self.origin_record(body, &args[0], &declaration, ty, without_key, scope, locals)?;
                ty
            }
            Operation::Set => self.origin_set(body, at, args, scope, locals)?,
            Operation::Remove => {
                expr::compile(self, body, &args[0], scope, &mut locals.clone())?;
                self.ty_id(&Ty::String)?
            }
        };
        if let Some(window) = window {
            let status =
                binding.map_or_else(|| ":".to_owned(), |(p, f)| format!("{}:{}", p.0, f.0));
            let name = format!("#point:{}:{operation:?}:{status}", window.0);
            let init = self.b.constant(&Value::Option(None));
            let opt = self.b.option(ty);
            let slot = self.b.slot(&name, opt, init);
            asm.simple(Opcode::Some).store_slot(slot);
            if bind_id {
                let string = self.ty_id(&Ty::String)?;
                let init = self.b.constant(&Value::str(""));
                asm.load_slot(self.b.slot("#made-key", string, init))
                    .bind_local();
            }
            return Ok(());
        }
        let argument = self.b.code(separate);
        let statement_offset = asm.position();
        asm.simple(if binding.is_some() {
            Opcode::None
        } else {
            Opcode::Unit
        })
        .simple(if bind_id {
            Opcode::BindLocal
        } else {
            Opcode::Pop
        });
        let origin = self.origin.as_mut().expect("write has a collection");
        #[cfg(test)]
        {
            origin.work.sites += 1;
        }
        origin.sites.push(WriteSite {
            action,
            statement_offset,
            operation,
            argument,
            result: binding.map(|(_, failure)| failure),
            pending: binding.map(|(pending, _)| pending),
        });
        if let Some(sites) = &mut self.sites {
            sites.writes.push((u64::from(statement_offset), at));
        }
        Ok(())
    }

    fn origin_record(
        &mut self,
        asm: &mut Asm,
        expr: &Expr,
        decl: &CollectionDecl,
        ty: TypesId,
        without_key: bool,
        scope: &Scope,
        mut locals: u16,
    ) -> Result<(), LowerError> {
        let Expr::Call(_, args, _) = expr else {
            return err(
                "lower-collection-argument",
                "give the collection write a row constructor",
                expr.span(),
            );
        };
        let authored: HashMap<_, _> = args
            .iter()
            .filter_map(|arg| match arg {
                Expr::NamedArg(name, value, _) => Some((name.as_str(), value.as_ref())),
                _ => None,
            })
            .collect();
        let fields = self.types.shapes.map[&decl.shape].clone();
        for (name, field_ty) in fields
            .iter()
            .filter(|(name, _)| !without_key || name != &decl.key)
        {
            #[cfg(test)]
            {
                self.origin.as_mut().unwrap().work.argument_fields += 1;
            }
            let Some(arg) = authored.get(name.as_str()) else {
                return err(
                    "lower-collection-argument",
                    format!("supply the {name} field"),
                    expr.span(),
                );
            };
            let have = expr::compile(self, asm, arg, scope, &mut locals)?;
            crate::tagged_enums::coerce_id(asm, &have, field_ty);
        }
        asm.record(ty);
        Ok(())
    }
}

impl Lowerer<'_> {
    // A record of the key, then the named fields in the row's order. The
    // values are evaluated in the row's order, as a record literal's are, and
    // packed key first. Naming every other field of a row whose key comes
    // first builds the row itself.
    fn origin_set(
        &mut self,
        asm: &mut Asm,
        at: Span,
        args: &[Expr],
        scope: &Scope,
        mut locals: u16,
    ) -> Result<TypesId, LowerError> {
        let root = self.origin.as_mut().unwrap();
        let index = root.others.iter().position(|o| o.writes.contains_key(&at));
        let origin = match index {
            Some(i) => &mut root.others[i],
            None => root,
        };
        let (shape, key, _) = origin.types.expect("the collection shape is lowered first");
        let start = self.b.plan().type_(shape).fields.start;
        let key = (key.0 - start) as usize;
        let fields = &self.types.shapes.map[&origin.decl.shape];
        // One visit of each named argument, then of each row field.
        let mut named = HashMap::new();
        #[cfg(test)]
        let rescan = origin.rescan_seed;
        #[cfg(not(test))]
        let rescan = false;
        for arg in args[1..].iter().filter(|_| !rescan) {
            #[cfg(test)]
            {
                origin.work.argument_fields += 1;
            }
            if let Expr::NamedArg(name, value, _) = arg {
                named.insert(name.as_str(), value.as_ref());
            }
        }
        let mut values = Vec::new();
        for (number, (name, ty)) in fields.iter().enumerate() {
            #[cfg(test)]
            {
                origin.work.argument_fields += 1;
            }
            #[cfg(test)]
            if rescan {
                // The seed scans every argument again for each row field.
                for arg in &args[1..] {
                    origin.work.argument_fields += 1;
                    if let Expr::NamedArg(field, value, _) = arg {
                        if field == name {
                            named.insert(name.as_str(), value.as_ref());
                            break;
                        }
                    }
                }
            }
            let value = if number == key {
                Some(&args[0])
            } else {
                named.get(name.as_str()).copied()
            };
            if let Some(value) = value {
                values.push((number as u32, value, ty.clone()));
            }
        }
        // Values run in field order. Those before the key are held in locals
        // and loaded after it, so only they take locals.
        let ahead = values
            .iter()
            .position(|(n, ..)| *n as usize == key)
            .unwrap();
        let base = locals;
        for (at, (_, value, ty)) in values.iter().enumerate() {
            let have = expr::compile(self, asm, value, scope, &mut locals)?;
            crate::tagged_enums::coerce_id(asm, &have, ty);
            if at < ahead {
                asm.bind_local();
                crate::next_local(&mut locals, value.span())?;
            } else if at == ahead {
                for held in base..locals {
                    asm.load_local(held);
                }
            }
        }
        for _ in 0..ahead {
            asm.drop_local();
        }
        let mut numbers = vec![key as u32];
        numbers.extend(
            values
                .iter()
                .map(|(n, ..)| *n)
                .filter(|&n| n as usize != key),
        );
        let root = self.origin.as_mut().unwrap();
        let origin = match index {
            Some(i) => &mut root.others[i],
            None => root,
        };
        let ty = if numbers.iter().copied().eq(0..fields.len() as u32) {
            shape
        } else if let Some(ty) = origin.drafts.get(&numbers) {
            *ty
        } else {
            let plan = self.b.plan();
            let draft: Vec<_> = numbers
                .iter()
                .map(|n| {
                    let field = plan.field(exact_plan::FieldsId(start + n));
                    (plan.str(field.name).to_owned(), field.ty)
                })
                .collect();
            let borrowed: Vec<_> = draft
                .iter()
                .map(|(name, ty)| (name.as_str(), *ty))
                .collect();
            let ty = self.b.record("#collection-set", &borrowed);
            origin.drafts.insert(numbers, ty);
            ty
        };
        asm.record(ty);
        Ok(ty)
    }
}

fn failure_type() -> Ty {
    Ty::Option(Box::new(Ty::Record("Failure".into())))
}

fn write_bound<'a>(
    body: &[Stmt],
    writes: &'a HashMap<Span, CollectionWrite>,
    mut count: u8,
    call: Option<Span>,
    named: &mut impl FnMut(Span, &'a CollectionWrite),
) -> Result<u8, LowerError> {
    for statement in body {
        count = match statement {
            Stmt::If {
                then, otherwise, ..
            } => write_bound(then, writes, count, call, named)?
                .max(write_bound(otherwise, writes, count, call, named)?),
            Stmt::Match { some, none, .. } => write_bound(&some.1, writes, count, call, named)?
                .max(write_bound(none, writes, count, call, named)?),
            Stmt::MatchArms { arms, .. } => {
                let mut best = count;
                for arm in arms {
                    best = best.max(write_bound(&arm.body, writes, count, call, named)?);
                }
                best
            }
            Stmt::Call { body, span, .. } => {
                write_bound(body, writes, count, call.or(Some(*span)), named)?
            }
            Stmt::Command { span, .. } if writes.contains_key(span) => {
                if count == 8 {
                    return err(
                        "lower-collection-write-limit",
                        "an action can write at most eight points in one turn; split the turn",
                        call.unwrap_or(*span),
                    );
                }
                named(*span, &writes[span]);
                count + 1
            }
            Stmt::Let { .. }
            | Stmt::Assign { .. }
            | Stmt::Command { .. }
            | Stmt::Send { .. }
            | Stmt::Refresh { .. }
            | Stmt::More { .. }
            | Stmt::Retry { .. } => count,
        };
    }
    Ok(count)
}

#[cfg(test)]
mod work;
