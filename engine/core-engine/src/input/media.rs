//! Reports from the audio player of a UIKit host.
use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// `source` is what the player had loaded. An earlier event in the queue can replace it.
    /// `seconds` holds the bits of a time or a length.
    pub(super) fn dispatch_media(
        &mut self,
        target: Target,
        event: EventKind,
        seconds: u64,
        source: &str,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let session = self.session.as_ref().expect("mounted target");
        let Some(id) = session
            .shown_target(&self.view.numbers, target.node, target.generation)
            .filter(|&id| session.handler(id, event).is_some())
        else {
            return Verdict::Dropped;
        };
        if !matches!(
            self.view.sites.site(session.core(), id),
            Some((Kind::Video, _))
        ) || self.document_source(id).as_deref() != Some(source)
        {
            return Verdict::Dropped;
        }
        let payload = match event {
            EventKind::Error => Some(Value::str("error")),
            EventKind::Timeupdate | EventKind::Durationchange => {
                let seconds = f64::from_bits(seconds);
                if !seconds.is_finite() || seconds < 0. {
                    return Verdict::AppRefused;
                }
                Some(Value::Number(seconds))
            }
            _ => None,
        };
        self.deliver_action(id, event, payload, writes)
    }
}
