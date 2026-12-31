//! `pending(r)`, `failed(r)`, `failure(r)` and `current(r)` of a resource (LLP 1212 D2).
//!
//! A route's screen names its visit in the read. The runner lists the visits that a status holds
//! for in a root slot, which exists only for a status that some screen reads. The read asks the
//! resource first, as a status that holds for one visit holds for the resource. So whatever looks
//! for the reads of a resource finds this one.
use crate::{expr, LowerError, Lowerer};
use contract_syntax::{Expr, Span};
use contract_types::{Scope, Ty};
use exact_plan::{asm::Asm, Opcode, SlotsId, Stdlib, Value, VisitStatus};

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
        let listed = self.visit_slot(index, status, visit.span())?;
        asm.load_slot(listed);
        expr::compile(self, asm, visit, scope, locals)?;
        asm.call(Stdlib::Includes);
        if name != "failure" {
            asm.jump(end).place(none);
            asm.bool(false).place(end);
            return Ok(Ty::Bool);
        }
        let causes = self.visit_slot(index, VisitStatus::Failures, visit.span())?;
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

    fn visit_slot(
        &mut self,
        index: usize,
        status: VisitStatus,
        span: Span,
    ) -> Result<SlotsId, LowerError> {
        let resource = self.resources[index];
        if let Some(slot) = self.b.plan().visit_status_slot(resource, status) {
            return Ok(slot);
        }
        let item = match status {
            VisitStatus::Failures => Ty::Record("Failure".into()),
            _ => Ty::Number,
        };
        let ty = self.ty_id(&Ty::List(Box::new(item)))?;
        let none = self.b.constant(&Value::List([].into()));
        let plan = self.b.plan();
        let of = plan.str(plan.resource(resource).name);
        let name = format!("{}{of}", status.prefix());
        let slot = self.b.slot(&name, ty, none);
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
