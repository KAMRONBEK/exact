//! A saved label can change a row's byte charge. Reconcile the mounted
//! children in their existing window, including any gaps between them.
use super::*;

impl List {
    pub(in crate::state) fn replay_single(
        &self,
        program: &rows::Program<'_>,
        plan: &Plan,
        scope: &mut dyn Scope,
        turn: &mut Turn<'_>,
        region: &MountedRegion,
    ) -> Result<RegionChange, rows::Failure> {
        let children = self.mounted.iter().map(|m| m.child).collect();
        let rows = within(&self.site.frames, scope, |scope| {
            self.realize(
                children,
                self,
                program,
                plan,
                scope,
                &BTreeSet::new(),
                &region.live,
                &LocalWrites::new(),
                true,
                MAX_STRING,
            )
        })?;
        let patch = self.clone().place(
            self,
            program,
            turn,
            region.position.parent,
            &region.live,
            rows,
        )?;
        Ok(RegionChange::Rows(Box::new(patch)))
    }
}
