//! Check the HTTP requests an authored test released, and hold their replies back.
use super::{call, settle, Request, TestResult};
use crate::api::{Answer, Op};
use crate::client::Client;
use crate::test_faults::Faults;
use contract_syntax::Step;

pub(super) fn take_requests(
    client: &Client,
    faults: Option<&Faults>,
) -> Result<(Vec<Request>, Vec<String>), String> {
    let Answer::Work(work) = call(client, Op::TakeWork)? else {
        return Err("the session did not return its released work".into());
    };
    let mut labels = faults
        .map(|f| std::mem::take(&mut f.lock().secret_headers))
        .unwrap_or_default();
    Ok(work
        .into_iter()
        .map(|w| {
            let fields = labels.remove(&w.capability.ticket).unwrap_or_default();
            ((w.method, w.url, w.body), fields)
        })
        .unzip())
}

fn format_requests(issued: &[Request], labels: &[String]) -> String {
    if issued.is_empty() {
        return "no HTTP requests".into();
    }
    issued
        .iter()
        .zip(labels)
        .map(|((method, url, body), fields)| {
            format!("{method} {url}{fields} {}", String::from_utf8_lossy(body))
                .trim_end()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn checks_requests(steps: &[Step]) -> bool {
    steps.iter().any(|step| {
        matches!(
            step,
            Step::ExpectRequest { .. } | Step::ExpectNoRequests { .. } | Step::ExpectFetch { .. }
        )
    })
}

pub(super) fn defer(client: &Client, step: &Step, faults: &Faults) -> Result<(), String> {
    match step {
        Step::DeferFetch {
            prefix,
            method,
            span,
        } => {
            let selector = (prefix.clone(), method.clone());
            call(client, Op::TestDeferFetch(selector.clone()))?;
            faults.lock().defers(selector, *span);
            Ok(())
        }
        Step::ReleaseFetch {
            prefix,
            method,
            times,
            ..
        } => {
            let op = Op::TestReleaseFetch {
                selector: (prefix.clone(), method.clone()),
                times: *times,
            };
            call(client, op)?;
            settle(client)
        }
        _ => unreachable!("only `defer fetch` and `release fetch` reach this"),
    }
}

pub(super) fn expect(
    client: &Client,
    step: &Step,
    faults: &Faults,
    result: &mut TestResult,
) -> Result<(), String> {
    let mut fail = |why| result.assertions.push((step.span(), why));
    match step {
        Step::ExpectFetch { assertion, .. } => {
            if let Some(why) = faults.lock().check_fetch(assertion) {
                fail(why);
            }
        }
        Step::ExpectNoRequests { .. } | Step::ExpectRequest { .. } => {
            use crate::request_json::{matches_request, parse_expected};
            let expected = match step {
                Step::ExpectRequest {
                    method, url, body, ..
                } => Some((method, url, body, parse_expected(body.as_deref())?)),
                _ => None,
            };
            let (issued, labels) = take_requests(client, Some(faults))?;
            let (wanted, hint) = match expected {
                None if issued.is_empty() => return Ok(()),
                None => ("no HTTP requests".into(), String::new()),
                Some((method, url, body, parsed)) => {
                    if matches_request(method, url, parsed.as_ref(), &issued)? {
                        return Ok(());
                    }
                    let wanted = match body {
                        Some(body) => format!("exactly one {method} {url} {body}"),
                        None => format!("exactly one {method} {url}"),
                    };
                    let hint = match (body, issued.as_slice()) {
                        (None, [(m, u, b)]) if m == method && u == url && !b.is_empty() => {
                            " (request carried a JSON body; include the expected body after the URL)".into()
                        }
                        (_, []) => faults.lock().unsent(),
                        _ => String::new(),
                    };
                    (wanted, hint)
                }
            };
            let released = format_requests(&issued, &labels);
            fail(format!("expected {wanted}, released {released}{hint}"));
            result.request_mismatches.push((step.span().line, issued));
        }
        _ => unreachable!("only request assertions reach this check"),
    }
    Ok(())
}
