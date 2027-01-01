//! `resize` in a window that paints itself.
use super::*;

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Tell each element on screen the size that its content box has now, if it has not heard it.
    /// Returns whether one was told. An action can change the size of an element after it, which
    /// then hears the new one.
    pub fn report_sizes(&mut self) -> Result<bool, String> {
        if self.stale || self.unshown.is_some() || self.awaiting_display {
            return Ok(false);
        }
        let Some(mut sizes) = self.sizes.take() else {
            return Ok(false);
        };
        let due = sizes.due(&self.engine, &self.snapshot);
        let told = !due.is_empty();
        let mut result = Ok(told);
        for element in due {
            // The action before this one can have removed the element.
            if self.engine.node_generation(element.0) != Some(element.1) {
                continue;
            }
            let sent = self.engine.terminal_resize(element.0);
            if let Err(why) = sent.and_then(|()| self.settle()) {
                result = Err(why);
                break;
            }
            sizes.tell(&self.engine, element);
        }
        self.sizes = Some(sizes);
        result
    }
}
