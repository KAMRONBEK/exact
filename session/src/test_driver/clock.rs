use super::{advance, call, wait, Answer, Client, Op, TestClock, Until};
use crate::api::TestValue;
use std::collections::BTreeMap;

/// How often `clock settle` runs work that is due within a millisecond.
pub(crate) const SETTLE_ROUNDS: usize = 16;

pub(crate) fn unsettled() -> String {
    format!("After {SETTLE_ROUNDS} rounds of `clock settle`, work is still due within 1 ms. Use `clock +N` to advance explicitly.")
}

pub(super) fn settle(client: &Client) -> Result<BTreeMap<String, usize>, String> {
    let mut rounds = 0;
    loop {
        super::settle(client)?;
        let Answer::TestDeadline(schedule) = call(client, Op::TestDeadline)? else {
            return Err("the session did not return its next deadline".into());
        };
        let schedule = schedule?;
        let Some(next) = schedule.next.filter(|d| d.at_ms <= d.now_ms + 1.) else {
            return Ok(schedule.held_sends);
        };
        if rounds == SETTLE_ROUNDS {
            return Err(unsettled());
        }
        let by_ms = (next.at_ms - next.now_ms).max(0.);
        advance(client, TestClock::Advance(by_ms))?;
        rounds += 1;
    }
}

fn expected_value(json: serde_json::Value) -> Result<TestValue, String> {
    use serde_json::Value;
    Ok(match json {
        Value::Null => TestValue::None,
        Value::Bool(b) => TestValue::Bool(b),
        Value::String(s) => TestValue::Text(s),
        Value::Number(n) => TestValue::Number(n.as_f64().ok_or("expected a finite number")?),
        Value::Array(items) => TestValue::List(
            items
                .into_iter()
                .map(expected_value)
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(_) => return Err("select a field of the record with `.field`".into()),
    })
}

/// The parser writes the literal as JSON. It can itself contain ` == ` or ` within `.
pub(super) fn until(client: &Client, arg: &str) -> Result<(), String> {
    let (path, rest) = arg
        .strip_prefix("until state ")
        .and_then(|s| s.split_once(" == "))
        .ok_or("`clock until` takes `state <path> == <literal> within <ms>`")?;
    let (literal, bound) = rest
        .rsplit_once(" within ")
        .ok_or("missing `within <ms>`")?;
    let within_ms = bound
        .parse::<u64>()
        .ok()
        .filter(|ms| (1..=3_600_000).contains(ms))
        .ok_or("`within` takes positive whole milliseconds up to an hour")?;
    let expected =
        expected_value(serde_json::from_str(literal).map_err(|_| "invalid state literal")?)?;

    // The session checks on admission, on committed turns and at the wall-clock bound.
    // Posting a clock event here would fire app timers while the test waits.
    let until = Until::TestState {
        path: path.into(),
        expected,
    };
    wait(client, until, within_ms).map_err(|why| format!("clock {arg}: {why}"))
}
