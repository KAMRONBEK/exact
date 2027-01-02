use super::*;
use exact_engine_api::{Touch, TouchPhase};

/// Return an observed refusal for replay, or why the test cannot find the point to drag. A session error leaves the test unconfirmed.
pub(super) fn run(
    client: &Client,
    step: &Step,
    node: u32,
    mount: u32,
) -> Result<Option<Unmeasured>, String> {
    let Step::Drag {
        target,
        dx,
        dy,
        from,
        release,
        press,
        over,
        hold,
        ..
    } = step
    else {
        unreachable!()
    };
    let measures = ["left", "top", "width", "height"].map(|key| (target.clone(), key.into()));
    let Answer::Layout(frame) = call(client, Op::Layout(measures.into()))? else {
        return Err("could not read the drag frame".into());
    };
    let [left, top, width, height]: [f64; 4] = match frame {
        Ok(frame) => frame.try_into().map_err(|_| "missing drag frame")?,
        Err(Unmeasured::Absent(why)) => return Err(why),
        Err(unknown) => return Ok(Some(unknown)),
    };
    let (x, y) = from.unwrap_or((width / 2., height / 2.));
    check_times(&[*press, *over, *hold])?;
    let end = (x + dx, y + dy);
    for (phase, (x, y), delays) in [
        (TouchPhase::Down, (x, y), [None, None]),
        (TouchPhase::Move, end, [*press, *over]),
        (TouchPhase::Up, release.unwrap_or(end), [*hold, None]),
    ] {
        wait(client, &delays)?;
        let event = Event::Touch(Touch {
            node,
            mount,
            phase,
            offset: [x, y],
            client: [x + left, y + top],
        });
        match call(client, Op::Input(event))? {
            Answer::Verdict(Verdict::Accepted) => settle(client)?,
            Answer::Verdict(Verdict::Dropped | Verdict::CommitRefused) => {
                let why = format!("touch {phase:?} refused on {target:?}");
                return Ok(Some(Unmeasured::Absent(why)));
            }
            _ => return Err(format!("could not deliver touch {phase:?} to {target:?}")),
        }
    }
    Ok(None)
}

fn check_times(times: &[Option<f64>]) -> Result<(), String> {
    let valid = |ms: &f64| *ms >= 0. && ms.is_finite();
    match times.iter().flatten().all(valid) {
        true => Ok(()),
        false => Err("drag durations must be finite and nonnegative".into()),
    }
}

fn wait(client: &Client, times: &[Option<f64>]) -> Result<(), String> {
    for &ms in times.iter().flatten() {
        advance(client, TestClock::Advance(ms))?;
        settle(client)?;
    }
    Ok(())
}

/// A plain drag moves content with the finger. A timed gesture or a particular
/// starting point needs the host's gesture recognizer and hit testing.
pub(super) fn scroll(
    client: &Client,
    step: &Step,
    node: u32,
    horizontal: bool,
    by: [f64; 2],
) -> Result<Answer, String> {
    if !plain(step) {
        return Ok(Answer::TestPointerMount(None));
    }
    let [along, across] = if horizontal { by } else { [by[1], by[0]] };
    let event = if across == 0. {
        Event::Scroll {
            node,
            motion: exact_engine_api::ScrollMotion::By(-along),
            position: None,
        }
    } else {
        Event::Pan { node, by }
    };
    call(client, Op::Input(event))
}

/// Whether the step says only how far the finger goes.
fn plain(step: &Step) -> bool {
    matches!(
        step,
        Step::Drag {
            from: None,
            release: None,
            press: None,
            over: None,
            hold: None,
            ..
        }
    )
}

/// The distance reaches `pan` at once, and the finger lifts at rest.
pub(super) fn pan(client: &Client, step: &Step, node: u32) -> Result<Answer, String> {
    match step {
        Step::Drag { dx, dy, .. } if plain(step) => {
            let by = [*dx, *dy];
            match call(client, Op::Input(Event::Drag { node, by }))? {
                Answer::Verdict(Verdict::AppRefused) => Ok(Answer::TestPointerMount(None)),
                answer => Ok(answer),
            }
        }
        _ => Ok(Answer::TestPointerMount(None)),
    }
}

/// Moves the row of a grip to the place of another row, or says why it cannot. A drag of anything
/// else to an element needs a host. The row lands once the times of the step have passed.
pub(super) fn onto(
    client: &Client,
    step: &Step,
    grip: u32,
    known_ids: &[String],
) -> Result<Option<Unmeasured>, String> {
    let Step::Drag {
        target,
        to: Some((to, _)),
        press,
        over,
        hold,
        ..
    } = step
    else {
        unreachable!()
    };
    let absent = |why| Ok(Some(Unmeasured::Absent(why)));
    let times = [*press, *over, *hold];
    check_times(&times)?;
    // Nothing may change before a drag that needs a host.
    if !matches!(
        call(client, Op::TestGrip(grip))?,
        Answer::Verdict(Verdict::Accepted)
    ) {
        return Ok(Some(Unmeasured::Unknown(format!(
            "drag of {target:?} to {to:?} needs a host, because {target:?} is no handle with `reorderFor`"
        ))));
    }
    wait(client, &times)?;
    let Some(onto) = find(client, to)? else {
        let hint = missing_hint(to, known_ids);
        return absent(format!(
            "the Contract test found no place {to:?} to drop {target:?} on{hint}"
        ));
    };
    match call(client, Op::Input(Event::Drop { grip, onto }))? {
        Answer::Verdict(Verdict::Accepted) => settle(client).map(|()| None),
        Answer::Verdict(Verdict::Dropped) => absent(format!(
            "dragging {target:?} to {to:?} moved no row: {target:?} must be an enabled handle with `reorderFor`, and {to:?} in another row of a list with `reorderdrop`"
        )),
        Answer::Verdict(Verdict::CommitRefused) => {
            let refused = format!("the drop of {target:?} on {to:?} was refused");
            Err(input::with_cause(client, refused)?)
        }
        _ => Err(format!("could not drop {target:?} on {to:?}")),
    }
}
