//! Observed send refusals and unexpected failures have independent readers.
use super::call;
use crate::api::{Answer, Commit, Op, Range, TestFailure};
use crate::client::Client;
use crate::test_faults::{import_fetch, Faults, Hit};
use exact_engine_api::Reply;

#[derive(Default)]
pub(super) struct Unarranged {
    checkpoint: Option<String>,
    last_refusal: Option<u64>,
    first_hit: usize,
    arrived: Vec<String>,
    pub(super) refused: std::collections::BTreeSet<String>,
}

impl Unarranged {
    /// Turn and ticket numbers start over. Unreported failures belong to the whole test.
    pub(super) fn reload(&mut self, first_hit: usize) {
        self.checkpoint = None;
        self.last_refusal = None;
        self.first_hit = first_hit;
    }

    pub(super) fn observe(&mut self, client: &Client, faults: &Faults) -> Result<(), String> {
        let Answer::TestFailures(failed) = call(client, Op::TestFailures)? else {
            return Err("the session did not return its failures".into());
        };
        for failure in failed? {
            // The case arranged this refusal: its store holds no secret to sign with.
            let table = faults.lock();
            let unsigned = table.unsigned.contains(&failure.ticket);
            if !unsigned && !arranged(&table.hits[self.first_hit..], &failure) {
                let kind = if failure.send { "send" } else { "resource" };
                let (target, message) = (&failure.target, &failure.message);
                let remedy = import_fetch(message);
                self.arrived
                    .push(format!("{kind} {target} failed: {message}{remedy}"));
            }
            // A supplied error is expected, but still proves the send failed.
            if failure.send {
                self.refused.insert(failure.target);
            }
        }

        for turn in super::recorded(client, Range::Since(self.checkpoint.clone()))? {
            self.checkpoint = Some(turn.checkpoint);
            let refusal = matches!(
                turn.commit,
                Commit::Refused { .. } | Commit::ReplyRefused { .. }
            );
            // Refused inputs can share a checkpoint, so the range can repeat a turn.
            if refusal && self.last_refusal.is_none_or(|seen| turn.turn > seen) {
                self.last_refusal = Some(turn.turn);
                let (index, input, commit) = (turn.turn, &turn.input, &turn.commit);
                self.arrived
                    .push(format!("turn {index} (`{input}`): {commit}"));
            }
        }
        Ok(())
    }

    pub(super) fn report(&mut self, mut fail: impl FnMut(String)) {
        for failure in self.arrived.drain(..) {
            fail(format!("expected no failures, but {failure}"));
        }
    }
}

/// A successful response that the app could not decode still counts as an app failure.
/// A TypeScript call can make several requests under its one ticket. Its last reply explains
/// the failure, or an earlier one whose error the function threw again.
fn arranged(hits: &[Hit], failure: &TestFailure) -> bool {
    let mut replies = hits
        .iter()
        .filter(|hit| hit.work.capability.ticket == failure.ticket)
        .map(|hit| &hit.reply);
    let last = replies
        .clone()
        .next_back()
        .is_some_and(|reply| match reply {
            Reply::Failed { .. } | Reply::Called(Err(_)) => true,
            Reply::Response { status, .. } => !(200..300).contains(status),
            _ => false,
        });
    last || replies.any(
        |reply| matches!(reply, Reply::Failed { message, .. } if failure.message.contains(message)),
    )
}
