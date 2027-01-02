use super::*;
use exact_plan::table_id::ALL_MASK;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Apply a Contract save only when all programs retained by the running
    /// session still address the same code and the changed literals can repaint.
    pub fn replace_presentation(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.replace_publication(bytes, true)
    }

    pub(super) fn replace_publication(
        &mut self,
        bytes: &[u8],
        literals: bool,
    ) -> Result<(), String> {
        let input = exact_core_plan::PlanInput::decode_product::<ALL_MASK, false>(bytes)
            .map_err(|e| e.to_string())?;
        let admitted = Admitted::<DATA, SELECT>::new(input, *self.admitted.links())?;
        let (shared, links) = admitted.selection();
        let mut sites = publication::Sites::new(shared.clone(), admitted.used(), links)?;
        sites.back_guards = self.view.sites.back_guards;
        #[cfg(exact_native)]
        if self.authored_test() {
            sites.dialogs = false;
        }
        sites.set_drawn_bars(self.view.sites.drawn_bars());
        #[cfg(exact_canvas_images)]
        {
            sites.portable_symbols = self.view.sites.portable_symbols;
        }
        {
            let session = self.session.as_mut().ok_or("open the app before editing")?;
            let roots = &self.view.sites.roots;
            if literals {
                session.save_presentation(shared.clone(), links, roots)?;
            } else {
                session.replace_design_plan(shared.clone(), links, roots)?;
            }
        }
        sites.roots = core::mem::take(&mut self.view.sites.roots);
        self.plan = shared;
        self.admitted = admitted;
        self.view.sites = sites;
        self.view.last = None;
        self.view.status.changed(true);
        Ok(())
    }
}
