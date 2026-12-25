//! What an Android `iframe` reports of its page (LLP 1020.002 D2).
use super::*;
use exact_plan::Value;
use exact_scene::NativeEvent;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
where
    Self: DataPath,
{
    /// Deliver a page's report. `None` leaves every other native event to its own receiver.
    pub(super) fn frame_event(
        &mut self,
        target: Target,
        kind: NativeEvent,
        value: &str,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        if kind != NativeEvent::Navigate {
            return None;
        }
        let session = self.view.scene.session();
        let (slot, _) = self.webview_target(session, target)?;
        let Some((event, source, record)) = report(value) else {
            return Some(Verdict::AppRefused);
        };
        let listens = |s: &Session<DATA, SELECT>| s.handler(slot, event).is_some();
        if !self.webview_source_matches(session, target, source)
            || !self.session.as_ref().is_some_and(listens)
        {
            return Some(Verdict::Dropped);
        }
        Some(self.deliver_action(slot, event, Some(record), writes))
    }
}

/// Eight lines: the row of `FRAME_EVENTS`, the state bits, the address, the destination, the
/// title, the error, its message and the declared source, which can hold line breaks.
fn report(value: &str) -> Option<(EventKind, &str, Value)> {
    let mut lines = value.splitn(8, '\n');
    let mut line = || lines.next();
    let event = *exact_core_plan::FRAME_EVENTS.get(line()?.parse::<usize>().ok()?)?;
    let state: u8 = line()?.parse().ok()?;
    let [url, destination, title, error, message] = [line()?, line()?, line()?, line()?, line()?];
    let source = line()?;
    let flag = |bit: u8| Value::Bool(state & bit != 0);
    let record = vec![
        Value::str(url),
        Value::str(destination),
        Value::Number(0.),
        Value::str(""),
        Value::str(title),
        Value::list(vec![]),
        flag(1),
        flag(2),
        flag(4),
        Value::Bool(false),
        Value::str(""),
        Value::str(error),
        Value::str(message),
        Value::Bool(false),
    ];
    Some((event, source, Value::record(record)))
}
