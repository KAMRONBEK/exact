//! `pending(r)`, `failed(r)`, `failure(r)` and `current(r)` of a resource (LLP 1212 D2).
//!
//! A screen or row names its key in the read. The runner lists the keys that a status holds
//! for in a root slot, which exists only for a status that a component reads. The read asks the
//! resource first, as a status that holds for one visit holds for the resource. So whatever looks
//! for the reads of a resource finds this one.
use crate::{expr, LowerError, Lowerer};
use contract_syntax::{Component, Expr, Span, Stmt};
use contract_types::{Scope, Ty};
use exact_plan::{asm::Asm, Opcode, SlotsId, Stdlib, VisitStatus};

impl Lowerer<'_> {
    /// Push the status `name` of the resource at `index`, for one `visit` or for the whole
    /// resource.
    pub(crate) fn resource_read(
        &mut self,
        asm: &mut Asm,
        name: &str,
        index: usize,
        visit: Option<&Expr>,
        scope: &Scope,
        locals: &mut u16,
    ) -> Result<Ty, LowerError> {
        let failure = Ty::Option(Box::new(Ty::Record("Failure".into())));
        let resource = self.resources[index];
        let Some(visit) = visit else {
            match name {
                "pending" => asm.pending_resource(resource),
                "failed" => asm.failed_resource(resource),
                "current" => asm.current_resource(resource),
                _ => {
                    asm.failure_resource(resource);
                    return Ok(failure);
                }
            };
            return Ok(Ty::Bool);
        };
        let (none, end) = (asm.label(), asm.label());
        let status = match name {
            "pending" => {
                asm.pending_resource(resource);
                VisitStatus::Pending
            }
            // The resource is current when all its visits are. It has a row for each of them.
            "current" => {
                asm.load_resource(resource).call(Stdlib::Length);
                asm.number(0.).simple(Opcode::Gt);
                VisitStatus::Current
            }
            "failed" => {
                asm.failed_resource(resource);
                VisitStatus::Failed
            }
            _ => {
                asm.failure_resource(resource);
                asm.simple(Opcode::None).simple(Opcode::Ne);
                VisitStatus::Failed
            }
        };
        asm.jump_if_false(none);
        let key = self.member_key_type(visit, scope)?;
        let listed = self.visit_slot(index, status, key, visit.span())?;
        asm.load_slot(listed);
        expr::compile(self, asm, visit, scope, locals)?;
        asm.call(Stdlib::Includes);
        if name != "failure" {
            asm.jump(end).place(none);
            asm.bool(false).place(end);
            return Ok(Ty::Bool);
        }
        let causes = self.visit_slot(
            index,
            VisitStatus::Failures,
            Ty::Record("Failure".into()),
            visit.span(),
        )?;
        let (other, own) = (asm.label(), asm.label());
        asm.jump_if_false(other);
        asm.load_slot(causes).load_slot(listed);
        expr::compile(self, asm, visit, scope, locals)?;
        asm.call(Stdlib::IndexOf).call(Stdlib::At);
        // The web prints branches that nest.
        asm.jump(own).place(other);
        asm.simple(Opcode::None).place(own);
        asm.jump(end).place(none);
        asm.simple(Opcode::None).place(end);
        Ok(failure)
    }

    /// Ask for the resource at `index` again, for one `visit` or for the whole resource.
    pub(crate) fn ask_again(
        &mut self,
        asm: &mut Asm,
        index: usize,
        visit: Option<&Expr>,
        scope: &Scope,
        locals: &mut u16,
    ) -> Result<(), LowerError> {
        if let Some(visit) = visit {
            let asks = self
                .b
                .plan()
                .visit_status_slot(self.resources[index], VisitStatus::Asks)
                .expect("declared among the action's writes");
            expr::compile(self, asm, visit, scope, locals)?;
            asm.store_slot(asks);
        }
        asm.refresh(self.resources[index]);
        Ok(())
    }

    /// An action may write the slots that [`Self::ask_again`] uses in `body`.
    pub(crate) fn visit_asks(
        &mut self,
        body: &[Stmt],
        root: &Component,
        scope: &Scope,
        writes: &mut Vec<SlotsId>,
    ) -> Result<(), LowerError> {
        for stmt in body {
            if let Stmt::Refresh {
                target,
                visit: Some(visit),
                ..
            }
            | Stmt::Retry {
                target,
                visit: Some(visit),
                ..
            } = stmt
            {
                let index = root.resources.iter().position(|r| &r.name == target);
                let index = index.expect("the type pass resolved it");
                let each = root.resources[index].each.as_ref().expect("a row or visit");
                let mut inner = scope.clone();
                self.bind_resource_item(each, &mut inner);
                let key = each.key.as_ref().expect("a lifted request has a key");
                let ty = self.member_key_type(key, &inner)?;
                writes.push(self.visit_slot(index, VisitStatus::Asks, ty, visit.span())?);
            }
            for block in stmt.blocks() {
                self.visit_asks(block, root, scope, writes)?;
            }
        }
        Ok(())
    }

    fn member_key_type(&self, key: &Expr, scope: &Scope) -> Result<Ty, LowerError> {
        contract_types::infer(key, scope, &self.types.shapes).map_err(|e| LowerError {
            id: e.id,
            message: e.message,
            span: e.span,
        })
    }

    fn visit_slot(
        &mut self,
        index: usize,
        status: VisitStatus,
        item: Ty,
        span: Span,
    ) -> Result<SlotsId, LowerError> {
        let resource = self.resources[index];
        if let Some(slot) = self.b.plan().visit_status_slot(resource, status) {
            return Ok(slot);
        }
        let ty = match status {
            VisitStatus::Asks => item,
            _ => Ty::List(Box::new(item)),
        };
        let type_id = self.ty_id(&ty)?;
        let none = contract_types::placeholder::zero(&ty, &self.types.shapes)
            .expect("a scalar key or a list");
        let none = self.b.constant(&none);
        let plan = self.b.plan();
        let of = plan.str(plan.resource(resource).name);
        let name = format!("{}{of}", status.prefix());
        let slot = self.b.slot(&name, type_id, none);
        if let Some(sites) = &mut self.sites {
            sites.slots.push(crate::Declared {
                name,
                span,
                instance: 0,
                component: None,
            });
        }
        Ok(slot)
    }
}
