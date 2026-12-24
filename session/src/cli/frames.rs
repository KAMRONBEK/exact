use super::*;
use exact_session_host::FrameSpan;

pub(super) fn record(r: &Request) -> Outcome {
    let span = target(r);
    let scroll = r.string("scroll").map(String::from);
    let usage = "Use `exact record ios <span> --frames start [--scroll <id>]` or `--frames stop`.";
    if r.host != Some("ios") || span.trim().is_empty() || r.flag("since") {
        return conflicting(usage);
    }
    let command = match r.string("frames") {
        Some("start") if scroll.as_deref().is_none_or(|s| !s.is_empty()) => Record::StartFrames {
            span: span.into(),
            scroll,
        },
        Some("stop") if scroll.is_none() => Record::StopFrames(span.into()),
        _ => return conflicting(usage),
    };
    run(r, |_, client| {
        let mut result = json!({"span":span});
        let text = match on(client, "ios", command)? {
            Hosted::Recording => {
                result["recording"] = json!(true);
                format!("Recording {span}\n")
            }
            Hosted::Frames(capture) => report(span, capture, &mut result)?,
            answer => return Err(other(answer)),
        };
        result["checkpoint"] = json!(client.checkpoint());
        Ok(Outcome::new(result, text))
    })
}

fn report(span: &str, capture: FrameSpan, result: &mut Value) -> Result<String, Diagnostic> {
    let [first, .., last] = capture.samples.as_slice() else {
        return Err(explained(
            ids::SESSION_REFUSED,
            "Record a longer span to sample two display times.",
        ));
    };
    let duration = last.timestamp_ms - first.timestamp_ms;
    let mut frames = Vec::with_capacity(capture.samples.len() - 1);
    let mut worst = 0.0_f64;
    let mut late = 0;
    let mut active = 0;
    let mut active_worst = 0.0_f64;
    let mut active_late = 0;
    for pair in capture.samples.windows(2) {
        let frame = &pair[0];
        let elapsed = pair[1].timestamp_ms - frame.timestamp_ms;
        let budget = frame.target_ms - frame.timestamp_ms;
        if budget <= 0. || elapsed <= 0. {
            return Err(internal(
                "Invalid display link interval. Record a new span.",
            ));
        }
        // The preceding target is the deadline, even across refresh rate changes.
        let missed = elapsed > 1.5 * budget;
        if frame.dragging || frame.decelerating {
            active += 1;
            active_worst = active_worst.max(elapsed);
            active_late += usize::from(missed);
        }
        late += usize::from(missed);
        worst = worst.max(elapsed);
        let mut row = json!(frame);
        row["duration_ms"] = json!(elapsed);
        row["hitch_ms"] = json!(if missed { elapsed - budget } else { 0. });
        frames.push(row);
    }
    let share = late as f64 / frames.len() as f64;
    result["duration_ms"] = json!(duration);
    result["observer_ms"] = json!(capture.observer_ms);
    result["worst_ms"] = json!(worst);
    result["late_share"] = json!(share);
    result["scroll"] = json!(capture.scroll);
    result["scroll_frames"] = json!(active);
    result["scroll_worst_ms"] = json!((active > 0).then_some(active_worst));
    result["scroll_late_share"] = json!((active > 0).then(|| active_late as f64 / active as f64));
    result["frames"] = Value::Array(frames);
    Ok(format!(
        "{span}  {duration:.2} ms  worst {worst:.2} ms  {:.2}% late\n",
        share * 100.
    ))
}
