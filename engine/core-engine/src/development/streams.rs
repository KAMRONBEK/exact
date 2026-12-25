//! Test deliveries use the resource's live capability through the terminal turn.
use super::*;
use exact_core_plan::WorkFailure;
use exact_plan::{ActionsId, Value};

#[derive(Clone, Debug)]
pub enum TestStream {
    Open(ActionsId),
    Event(String, ActionsId),
    Sample(Value),
    End(Option<&'static str>, Option<ActionsId>),
}

impl CoreEngine {
    /// `ReplyRefused` leaves no turn. A refused callback leaves one, and a stream whose end
    /// callback refuses has still ended, as failed.
    pub fn test_stream(&mut self, cap: &Capability, event: &TestStream) -> Verdict {
        if let Err(verdict) = self.check_reply_admitted(cap) {
            return verdict;
        }
        let session = self.session.as_mut().expect("admitted stream");
        let (action, result) = match event {
            TestStream::Open(action) => {
                let turn = session.stream_event(cap.record, None, *action);
                (Some(*action), turn.map(|changed| (changed, None)))
            }
            TestStream::Sample(value) => {
                let turn = session.publish_module_value(cap.record, value.clone(), None);
                (None, turn.map(|changed| (changed, None)))
            }
            TestStream::Event(json, action) => {
                let Some(value) = session.decode_http(cap.record, json.as_bytes()) else {
                    return Verdict::ReplyRefused;
                };
                let turn = session.stream_event(cap.record, Some(value), *action);
                (Some(*action), turn.map(|changed| (changed, None)))
            }
            TestStream::End(why, action) => {
                let failure = why.map(|why| WorkFailure::new("error", why, ""));
                (*action, session.end_stream(cap.record, failure, *action))
            }
        };
        let (changed, refused) = result.unwrap_or_else(|error| (Vec::new(), Some(error)));
        let mut writes = Vec::new();
        self.append_writes(&changed, &mut writes);
        let windows = self.project_changes(&changed, false);
        self.apply_changes(windows);
        let verdict = refused.map_or(Verdict::Accepted, |error| {
            let (reason, verdict) = refusal::Reason::delivery(action, error);
            self.log.refused.push((self.recorded(), reason));
            verdict
        });
        self.record(Cause::Deliver(cap.ticket()), verdict, writes)
    }
}
