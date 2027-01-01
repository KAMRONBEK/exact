//! `truncationchange` in a window that paints itself.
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
    /// Tell each text on screen that has not heard it whether it is cut. Returns whether one was
    /// told. An action can change what a text after it has to hear. That one hears after the frame
    /// that the action made.
    pub fn report_cuts(&mut self) -> Result<bool, String> {
        if self.stale || self.unshown.is_some() || self.awaiting_display {
            return Ok(false);
        }
        let Some(mut cuts) = self.cuts.take() else {
            return Ok(false);
        };
        let due = cuts.due(&self.engine, &self.snapshot);
        let told = !due.is_empty();
        let mut result = Ok(told);
        for (text, cut) in due {
            // The action before this one can have removed the text or changed its answer.
            if self.engine.node_generation(text.0) != Some(text.1)
                || self.engine.text_is_cut(text.0) != Some(cut)
            {
                continue;
            }
            cuts.tell(text, cut);
            let sent = self.engine.terminal_truncation(text.0);
            if let Err(why) = sent.and_then(|()| self.settle()) {
                result = Err(why);
                break;
            }
        }
        self.cuts = Some(cuts);
        result
    }
}
