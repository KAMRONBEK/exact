//! What an app is waiting for: its open requests, their answers, and a wait for a result.
use super::*;

pub fn requests(request: &Request) -> Outcome {
    run(request, |r, client| {
        let work = listed(r, client)?;
        let line =
            |w: &Work<CapabilityInfo>| format!("{} {} {}\n", w.capability.ticket, w.method, w.url);
        let mut text: String = work.iter().map(line).collect();
        let outstanding: Vec<Value> = work.iter().map(released).collect();
        let calls = match r.host {
            Some(_) => vec![],
            None => ask(client, Op::Calls, pick!(Answer::Calls, c => c))?,
        };
        for c in &calls {
            let (ticket, source, args, settled) = (c.ticket, &c.source, &c.args, &c.settled);
            text += &format!("{ticket} call {source} {args} {settled}\n");
        }
        let calls = serde_json::to_value(calls).map_err(|e| internal(&e.to_string()))?;
        let result = json!({ "checkpoint": client.checkpoint(), "outstanding": outstanding, "calls": calls });
        Ok(Outcome::new(result, text))
    })
}

pub fn answer(request: &Request) -> Outcome {
    let (body, failed) = (
        request.path("body"),
        request.string("failed").map(String::from),
    );
    let reply = match (body, failed, request.integer("status")) {
        // The table bounds the status to 100..=599.
        (Some(body), None, status) => match std::fs::read(&body) {
            Ok(body) => Reply::Response {
                status: status.unwrap_or(200) as u16,
                headers: vec![],
                body,
            },
            Err(e) => return Outcome::refused(vec![internal(&e.to_string())]),
        },
        (None, Some(message), None) => Reply::Failed {
            kind: exact_engine_api::FailureKind::Network,
            message,
        },
        _ => return conflicting("give `--body` (with `--status` if not 200) or `--failed`"),
    };
    let ticket: Option<u64> = target(request).parse().ok();
    run(request, |r, client| {
        let unknown = || engine_refused("the ticket", Verdict::UnknownCapability);
        let mut listed = listed(r, client)?.into_iter().map(|w| w.capability);
        let found = listed.find(|c| Some(c.ticket) == ticket);
        let capability = found.ok_or_else(unknown)?;
        if let Some(host) = r.host {
            return step(client, host, Record::Reply { capability, reply });
        }
        let from = progress(client)?.next_turn;
        let ticket = capability.ticket;
        let delivery = ask(
            client,
            Op::AnswerReport { capability, reply },
            pick!(Answer::DeliveryReport, report => report),
        )?;
        match delivery.verdict {
            v if v.delivered() => {
                let (mut outcome, _) = settle(client, from, Some(ticket))?;
                if matches!(v, Verdict::CommitRefused | Verdict::ReplyRefused) {
                    report_reply_refusal(&mut outcome, v, delivery.refusal.as_deref());
                }
                Ok(outcome)
            }
            Verdict::StaleGeneration => Err(record(
                ids::SESSION_STALE_GENERATION,
                format!("answering {ticket}: the session abandoned this release by restoring a checkpoint"),
                Fix::command(
                    "Discard the old reply. Find a current request and answer it with its own reply.",
                    Applicability::MachineApplicable,
                    ["exact", "requests"],
                ),
            )),
            Verdict::OwnerGone => Err(reply_owner_refused(ticket, None)),
            v => Err(engine_refused(&format!("answering {ticket}"), v)),
        }
    })
}

pub fn wait(request: &Request) -> Outcome {
    // The table bounds both to non-negative values.
    let within_ms = request.integer("within").unwrap_or_default() as u64;
    let shows = request.string("shows").map(String::from);
    let until =
        match (
            request.target.clone(),
            shows,
            request.integer("settled"),
            request.string("state"),
            request.flag("presented"),
        ) {
            (Some(handle), None, None, None, false) if request.host.is_none() => {
                return run(request, |_, client| wait_handle(client, handle, within_ms));
            }
            (None, None, None, Some(expression), false) => {
                match crate::condition::compile(&request.cwd, expression) {
                    Ok(until) => until,
                    Err(message) => {
                        return Outcome::refused(vec![explained(ids::SESSION_REFUSED, message)])
                    }
                }
            }
            (revision, None, None, None, true) => {
                let revision = match revision.map(|v| v.parse::<u64>()).transpose() {
                    Ok(value) => value,
                    Err(_) => {
                        return conflicting("a presented revision must be a non-negative integer")
                    }
                };
                Until::Presented(revision)
            }
            (Some(test_id), Some(text), None, None, false) => Until::Shows { test_id, text },
            (None, None, Some(ticket), None, false) => Until::Settled(ticket as u64),
            _ => return conflicting(
                "give `--state`, `--presented`, a test id with `--shows`, `--settled`, or a handle",
            ),
        };
    run(request, |r, client| {
        let host = r.host.map(String::from);
        let op = Op::Wait {
            until,
            within_ms,
            host,
        };
        let held = asked(client, r.host, op, pick!(Answer::Held, h => h))?;
        let result = json!({ "checkpoint": client.checkpoint(), "held": held });
        Ok(Outcome::new(result, format!("{held}\n")))
    })
}
