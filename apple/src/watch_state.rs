//! The root states that the phone sends to its watch app (LLP 1172.016 E4).
use crate::Session;
use exact_engine_api::Verdict;
use exact_plan::{Plan, SlotsId, Value};
use std::ffi::c_void;

/// Read each name and its saved text. The phone app can be of another version, so skip a
/// state that this plan does not keep, that its own actions write or that has another type.
fn decode(plan: &Plan, message: &str) -> Vec<(SlotsId, Value)> {
    let mut parts = message.split('\0');
    let mut states = Vec::new();
    while let (Some(name), Some(text)) = (parts.next(), parts.next()) {
        let Some(index) = plan
            .slots
            .iter()
            .position(|slot| slot.persist && slot.owner.is_none() && plan.str(slot.name) == name)
        else {
            continue;
        };
        let (id, ty) = (SlotsId(index as u32), plan.slots[index].ty);
        if plan.writes.iter().any(|write| write.slot == id) {
            continue;
        }
        let value = exact_plan_observe::decode(plan, ty, text.as_bytes());
        states.extend(
            value
                .filter(|value| value.conforms(plan, ty))
                .map(|value| (id, value)),
        );
    }
    states
}

/// Settle the phone's states in one turn.
///
/// # Safety
/// The session is live and exclusive. `bytes` is readable for `len` and holds each name
/// and its saved text, separated by NUL.
#[cfg_attr(not(feature = "captured-archive"), no_mangle)]
pub unsafe extern "C" fn exact_session_receive_state(
    raw: *mut c_void,
    bytes: *const u8,
    len: usize,
) -> bool {
    let session = &mut *raw.cast::<Session>();
    let settle = session.settler();
    let result = crate::captured_session::read(bytes, len).and_then(|message| {
        let loaded = session.engine()?;
        let states = decode(loaded.engine.plan(), message);
        match loaded.engine.settle_root_state(states) {
            Verdict::Accepted => {
                settle(loaded);
                Ok(())
            }
            Verdict::Idle => Ok(()),
            verdict => Err(format!("the phone's state was refused: {verdict:?}")),
        }
    });
    session.record(result)
}

#[cfg(test)]
#[path = "watch_state_tests.rs"]
mod tests;
