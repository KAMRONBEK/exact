use super::*;

impl PlanBuilder {
    /// A compiled-once Contract `fn`, run by `Opcode::CallFn` with its arguments as locals.
    #[cfg(exact_functions)]
    pub fn function(&mut self, arity: u16, body: Code) -> FunctionsId {
        self.plan.functions.push(FunctionsRow { arity, body });
        FunctionsId(self.plan.functions.len() as u32 - 1)
    }

    /// Count the scalars in the string on the stack and select its Format 7 extension.
    #[cfg(exact_count_scalars)]
    pub fn count_scalars(&mut self, asm: &mut Asm) {
        if self.plan.scalar_counts.is_empty() {
            self.plan.scalar_counts.push(ScalarCountsRow {});
        }
        asm.simple(Opcode::CountScalars);
    }
}
