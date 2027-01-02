//! The steps of one authored test, run in order against its session.

use super::*;

pub(super) fn run_lines(
    client: &mut Client,
    (launch, steps): (&[Step], &[Step]),
    faults: &Faults,
    app: &TestApp<'_>,
    result: &mut TestResult,
    mut restart: impl FnMut(f64) -> Result<Client, String>,
) -> Result<(), String> {
    let mut table = faults.lock();
    let (mut location, mut opening) = ("/", table.active_step);
    let mut environment = BTreeMap::new();
    let mut viewport = DEFAULT_VIEWPORT;
    let mut edges = None;
    let mut fold = Fold::default();
    for step in launch {
        table.active_step = step.span();
        match step {
            Step::At { location: at, span } => (location, opening) = (at.as_str(), *span),
            Step::BeforeData { .. }
            | Step::Stored { .. }
            | Step::Locale { .. }
            | Step::StoredSecret { .. }
            | Step::Epoch { .. }
            | Step::TimeZone { .. } => {}
            Step::Size { width, height, .. } => viewport = size(*width, *height),
            Step::Prefer { name, value, .. } if name == "safe-area" => edges = Some(insets(value)?),
            Step::Prefer { name, value, .. } if name == "hinge" => fold.hinge = Some(hinge(value)?),
            _ if table.arm(step) => {}
            Step::Prefer { name, .. } | Step::AnswerCall { source: name, .. } => {
                environment.insert(name, step);
            }
            _ => {
                return Err(format!(
                    "the hostless test cannot launch with {}",
                    step.kind()
                ))
            }
        }
    }
    table.active_step = opening;
    drop(table);
    // A reload has the MIDI ports of the steps before it, if any.
    let launch = |client: &Client,
                  viewport,
                  edges: Option<[f32; 4]>,
                  fold: Fold,
                  settings: &mut BTreeMap<&String, &Step>,
                  ports: Option<&[&MidiStep]>|
     -> Result<(), String> {
        if viewport != DEFAULT_VIEWPORT
            || edges.is_some()
            || fold.active
            || fold.orientation != TestOrientation::Portrait
        {
            resize(client, viewport, edges, fold)?;
        }
        let local = |name: &str| name.starts_with("reserved-regions.");
        for (_, step) in settings.iter().filter(|(name, _)| !local(name)) {
            configure(client, step).inspect_err(|_| faults.lock().active_step = step.span())?;
        }
        for prefer in ports.into_iter().flatten() {
            midi::prefer(client, prefer)?;
        }
        let before_data = faults.lock().before_data;
        open(client, location, before_data)?;
        let mut dropped = Vec::new();
        for (&name, step) in settings.iter().filter(|(name, _)| local(name)) {
            if !calls::configure_page(client, step, ports.is_some())
                .inspect_err(|_| faults.lock().active_step = step.span())?
            {
                dropped.push(name);
                continue;
            }
            if !before_data {
                settle(client)?;
            }
        }
        for name in dropped {
            settings.remove(name);
        }
        Ok(())
    };
    if viewport.width <= viewport.height {
        fold.orientation = TestOrientation::Portrait;
    }
    launch(client, viewport, edges, fold, &mut environment, None)?;
    let has_request_assertions = checks_requests(steps);
    let known_ids = std::cell::LazyCell::new(|| authored_test_ids(app.path, app.platform));
    let mut held_events = emit::Held::default();
    let mut midi_facts = Vec::<&MidiStep>::new();
    let mut layouts = layout::Layouts::default();
    let mut server = request::Server::default();
    let mut jars = BTreeMap::<&str, cookies::Jar>::new();
    for step in steps {
        {
            let mut table = faults.lock();
            if table.unpresented_command.is_some() {
                break;
            }
            table.active_step = step.span();
            table.calling_tool = matches!(step, Step::CallTool { .. });
            if table.arm(step) {
                drop(table);
                // A socket that is open hears the new schedule from now on.
                if matches!(step, Step::AnswerSocket { .. }) {
                    settle(client)?;
                }
                continue;
            }
        }
        let mut fail = |why| result.assertions.push((step.span(), why));
        match step {
            Step::Request {
                method,
                path,
                body,
                persona,
                status,
                span,
            } => {
                let persona =
                    (persona.as_deref()).map(|name| (name, jars.entry(name).or_default()));
                server
                    .address(app.path)
                    .and_then(|addr| {
                        request::send(addr, method, path, body.as_deref(), persona, *status)
                    })
                    .map_err(|why| format!("{span}: request {method}: {why}"))?;
            }
            Step::Reload { .. } => {
                let observed = result.watch.observe(client, faults);
                if faults.lock().watch_failures {
                    observed?;
                }
                result.turns.extend(recorded(client, Range::Since(None))?);
                let Answer::Progress(progress) = call(client, Op::Progress)? else {
                    return Err("the session did not return the clock reading".into());
                };
                *client = restart(progress.now_ms)?;
                {
                    let mut table = faults.lock();
                    table.failed_call = None;
                    table.picked.clear();
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    table.servers.reset();
                }
                result.watch.reload(faults.lock().hits.len());
                held_events.reload();
                let ports = Some(&midi_facts[..]);
                launch(client, viewport, edges, fold, &mut environment, ports)?;
            }
            Step::Midi { step: midi, .. } => {
                midi::run(client, midi)?.into_iter().for_each(fail);
                if matches!(midi, MidiStep::Prefer { .. }) {
                    midi_facts.push(midi);
                }
            }
            Step::Prefer { name, value, .. } if name == "safe-area" => {
                let next = insets(value)?;
                if next != edges.unwrap_or_default() {
                    edges = Some(next);
                    resize(client, viewport, edges, fold)?;
                    settle(client)?;
                }
            }
            Step::Prefer { name, value, .. } if name == "hinge" => {
                fold.hinge = Some(hinge(value)?);
                if fold.active {
                    resize(client, viewport, edges, fold)?;
                    settle(client)?;
                }
            }
            Step::Fold { degrees, .. } => {
                let next = *degrees > 0. && *degrees < 180.;
                let sample = faults.lock().set_hinge(Some(*degrees));
                let posture = fold.active != next;
                if posture {
                    fold.active = next;
                    resize(client, viewport, edges, fold)?;
                }
                if posture || sample {
                    settle(client)?;
                }
            }
            Step::Rotate { orientation, .. } => {
                let next = match orientation.as_str() {
                    "portrait" => TestOrientation::Portrait,
                    "landscapeLeft" => TestOrientation::LandscapeLeft,
                    "portraitUpsideDown" => TestOrientation::PortraitUpsideDown,
                    "landscapeRight" => TestOrientation::LandscapeRight,
                    _ => return Err(format!("unsupported orientation {orientation}")),
                };
                let before = (viewport, edges, fold.orientation);
                let turns = (next as usize + 4 - fold.orientation as usize) % 4;
                // From portrait the top edge becomes the left, bottom, then right.
                let leading = if fold.orientation.columns(viewport) {
                    3
                } else {
                    0
                };
                if matches!((leading + 4 - turns) % 4, 1 | 2) {
                    if let Some([start, gap]) = &mut fold.hinge {
                        *start = viewport.width.max(viewport.height) - *start - *gap;
                    }
                }
                if let Some(edges) = &mut edges {
                    edges.rotate_left(turns);
                }
                fold.orientation = next;
                // A window resize can change the aspect ratio without turning the edges.
                if (viewport.width > viewport.height) != next.landscape() {
                    std::mem::swap(&mut viewport.width, &mut viewport.height);
                }
                if before != (viewport, edges, next) {
                    resize(client, viewport, edges, fold)?;
                    settle(client)?;
                }
            }
            Step::Resize { width, height, .. } => {
                viewport = size(*width, *height);
                resize(client, viewport, edges, fold)?;
            }
            Step::Prefer { name, .. } | Step::AnswerCall { source: name, .. } => {
                run_step(client, step)?;
                environment.insert(name, step);
            }
            Step::ExpectTree {
                target, present, ..
            } => {
                let node = find(client, target)?;
                (expect::tree(target, *present, node.is_some()).into_iter()).for_each(fail);
            }
            Step::ExpectName { target, .. } => {
                let Answer::TestName(name) = call(client, Op::TestName(target.clone()))? else {
                    return Err(format!("could not read the name of {target:?}"));
                };
                expect::name(step, name).into_iter().for_each(fail);
            }
            Step::ExpectFocused { target, .. } => {
                let Answer::TestFocus(focused) = call(client, Op::TestFocus(target.clone()))?
                else {
                    return Err(format!("could not read focus for {target:?}"));
                };
                expect::focused(target, focused).into_iter().for_each(fail);
            }
            Step::Drag { target, span, .. } | Step::Scroll { target, span } => {
                let kind = step.kind().to_ascii_lowercase();
                let Some(node) = find(client, target)? else {
                    let hint = missing_hint(target, &known_ids);
                    fail(format!(
                        "the Contract test found no {kind} target {target:?}{hint}"
                    ));
                    break;
                };
                if has_request_assertions {
                    take_requests(client, Some(faults))?;
                }
                if matches!(step, Step::Drag { to: Some(_), .. }) {
                    match drag::onto(client, step, node, &known_ids)? {
                        None => continue,
                        Some(Unmeasured::Absent(why)) => fail(why),
                        Some(Unmeasured::Unknown(why)) => {
                            result.unknown = Some((*span, format!("line {}: {why}", span.line)));
                        }
                    }
                    break;
                }
                let op = match step {
                    Step::Scroll { .. } => Op::Input(Event::Reveal {
                        node,
                        to: exact_engine_api::RevealTo::Nearest,
                    }),
                    Step::Drag { dx, dy, .. } => Op::TestPointerMount {
                        node,
                        by: [*dx, *dy],
                    },
                    _ => unreachable!("matched above"),
                };
                let answer = match call(client, op)? {
                    Answer::TestScrollPort { horizontal, by } => {
                        drag::scroll(client, step, node, horizontal, by)?
                    }
                    Answer::TestPans => drag::pan(client, step, node)?,
                    answer => answer,
                };
                let refusal = match answer {
                    Answer::Verdict(Verdict::Accepted) => {
                        settle(client)?;
                        continue;
                    }
                    Answer::TestPointerMount(Some(mount)) => {
                        match drag::run(client, step, node, mount)? {
                            Some(Unmeasured::Unknown(reason)) => {
                                result.unknown =
                                    Some((*span, format!("line {}: {reason}", span.line)));
                                break;
                            }
                            Some(Unmeasured::Absent(why)) => Some(why),
                            None => None,
                        }
                    }
                    answer
                    @ (Answer::TestPointerMount(None) | Answer::TestScrollBlocked { .. }) => {
                        let need = match (answer, step) {
                            (_, Step::Drag { release: Some(_), .. }) => "explicit pointer handlers for `release`".into(),
                            // The blocking node was found at the center, where only a drag without `from` starts.
                            (
                                Answer::TestScrollBlocked { node, role },
                                Step::Drag { from: None, .. },
                            ) => format!("a host because {role} node {node} receives the touch at the center of {target:?}"),
                            _ => "a host, explicit pointer handlers or a local view drag in views.test.json".into(),
                        };
                        let reason = format!("line {}: drag on {target:?} needs {need}", span.line);
                        result.unknown = Some((*span, reason));
                        break;
                    }
                    Answer::Verdict(Verdict::Dropped) => {
                        Some(format!("{kind} target {target:?} is unavailable"))
                    }
                    Answer::Verdict(Verdict::CommitRefused) => {
                        let refused = format!("the Contract test's {kind} was refused");
                        return Err(input::with_cause(client, refused)?);
                    }
                    _ => return Err(format!("the Contract test's {kind} was refused")),
                };
                if let Some(why) = refusal {
                    fail(why);
                    break;
                }
            }
            Step::Emit { .. } | Step::ReleaseEmit { .. } => {
                if has_request_assertions {
                    take_requests(client, Some(faults))?;
                }
                if let Some(why) = held_events.run(client, step, &known_ids)? {
                    fail(why);
                    break;
                }
            }
            Step::DismissBrowser { .. } => {
                if has_request_assertions {
                    take_requests(client, Some(faults))?;
                }
                match call(client, Op::TestDismissBrowser)? {
                    Answer::Verdict(Verdict::Accepted | Verdict::Delayed) => settle(client)?,
                    Answer::Verdict(Verdict::Dropped) => fail("no open browser to dismiss".into()),
                    Answer::Verdict(Verdict::AppRefused) => {
                        fail("dismissal needs exactly one open browser".into())
                    }
                    _ => return Err("the session refused the browser dismissal".into()),
                }
            }
            Step::ExpectDrag {
                target,
                kind,
                present,
                value,
                name,
                ..
            } => {
                let Answer::DragOffer(read) = call(client, Op::DragOffer(target.clone()))? else {
                    return Err(format!("could not read the drag offer for {target:?}"));
                };
                let offer = read?;
                let matches = offer.iter().any(|entry| {
                    let (format, data, file) = match entry {
                        crate::api::DragFormat::Value(k, v) => (k, Some(v), None),
                        crate::api::DragFormat::File(k, n) => (k, None, Some(n)),
                    };
                    kind.as_ref().is_none_or(|k| k == format)
                        && value.as_ref().is_none_or(|v| Some(v) == data)
                        && name.as_ref().is_none_or(|n| Some(n) == file)
                });
                if matches != *present {
                    let want = if *present { "offer" } else { "omit" };
                    let format = kind.as_deref().unwrap_or("all formats");
                    let detail = match (value, name) {
                        (Some(v), _) => format!(" with value {v:?}"),
                        (_, Some(n)) => format!(" named {n:?}"),
                        _ => String::new(),
                    };
                    fail(format!(
                        "expected drag source {target:?} to {want} {format}{detail}"
                    ));
                }
            }
            Step::ExpectDisabled { target, .. } => {
                let question = Question::Disabled {
                    test_id: target.clone(),
                };
                let Answer::Answered(Answered::Disabled(actual)) =
                    call(client, Op::Sync(question))?
                else {
                    return Err(format!("could not read the disabled state of {target:?}"));
                };
                expect::disabled(step, actual).into_iter().for_each(fail);
            }
            Step::ExpectSound { present, .. } => {
                let (label, request) = crate::test_value::sound_request(step);
                let Answer::TestSound(found) = call(client, request)? else {
                    return Err("the session did not return a sound assertion".into());
                };
                if found? != *present {
                    fail(label);
                }
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Step::ExpectSocket { prefix, check, .. } => {
                if let Some(why) = faults.lock().servers.mismatch(prefix, check)? {
                    fail(why);
                }
            }
            Step::ExpectState { .. } | Step::ExpectSent { .. } => {
                let (label, request) = crate::test_value::request(step, faults)?;
                let Answer::TestMatches(result) = call(client, request)? else {
                    return Err("the session did not return a state assertion".into());
                };
                if let Err(why) = result {
                    fail(format!("{label}: {why}"));
                }
            }
            Step::RememberLayout { span, .. } | Step::ExpectLayout { span, .. } => {
                let found = layouts.run(step, |measures| {
                    match call(client, Op::Layout(measures)).map_err(layout::Stop::Failed)? {
                        Answer::Layout(Ok(values)) => Ok(Ok(values)),
                        Answer::Layout(Err(Unmeasured::Absent(why))) => Ok(Err(why)),
                        Answer::Layout(Err(Unmeasured::Unknown(why))) => {
                            Err(layout::Stop::Unknown(why))
                        }
                        _ => Err("the session did not return layout measurements"
                            .to_string()
                            .into()),
                    }
                });
                match found {
                    Ok(None) => {}
                    Ok(Some(why)) => {
                        fail(why);
                        if matches!(step, Step::RememberLayout { .. }) {
                            break;
                        }
                    }
                    Err(layout::Stop::Unknown(why)) => {
                        result.unknown = Some((*span, format!("line {}: {why}", span.line)));
                        break;
                    }
                    Err(layout::Stop::Failed(why)) => return Err(why),
                }
            }
            Step::ExpectText { target, value, .. } => {
                let actual = match find(client, target)? {
                    Some(node) => Some(read_text(client, node, target)?),
                    None => None,
                };
                let hint = || missing_hint(target, &known_ids);
                (expect::text(target, value, actual.as_deref(), hint).into_iter()).for_each(fail);
            }
            Step::ExpectWakelock { held, .. } => {
                // The session's committed wake result, the one a UIKit host applies
                // (LLP 1172.008.001 D2), not whether a platform granted it.
                let state = match call(client, Op::Sync(Question::Wakelock))? {
                    Answer::Answered(Answered::Wakelock(state)) => state,
                    _ => return Err("the session did not answer its wake result".into()),
                };
                if state.held != *held {
                    let (want, got) = match held {
                        true => ("held", "released"),
                        false => ("released", "held"),
                    };
                    fail(format!(
                        "expected wakelock {want}, the session has it {got}"
                    ));
                }
            }
            Step::ExpectRefusal { target, .. } => {
                result.watch.observe(client, faults)?;
                result.watch.refusal(target).into_iter().for_each(fail);
            }
            Step::ExpectNoFailures { .. } => {
                result.watch.observe(client, faults)?;
                result.watch.report(fail);
            }
            Step::ExpectStoredSecret { name, .. } => {
                if faults.lock().secrets.present(name) {
                    fail(format!(
                        "expected stored secret {name:?} none, but it is still stored"
                    ));
                }
            }
            Step::ExpectFetch { .. }
            | Step::ExpectNoRequests { .. }
            | Step::ExpectRequest { .. } => fetch::expect(client, step, faults, result)?,
            Step::DeferFetch { .. }
            | Step::ReleaseFetch { .. }
            | Step::DeferCall { .. }
            | Step::ReleaseCall { .. } => {
                fetch::defer(client, step, faults)?;
            }
            _ => {
                match menu::reach(client, step)? {
                    Ok(()) => {}
                    Err(Unmeasured::Unknown(why)) => {
                        let span = step.span();
                        result.unknown = Some((span, format!("line {}: {why}", span.line)));
                        break;
                    }
                    Err(Unmeasured::Absent(why)) => {
                        fail(why);
                        break;
                    }
                }
                input::run(
                    client,
                    step,
                    Some((app.fixtures, &mut *result)),
                    Some(faults),
                    has_request_assertions,
                    |target| missing_hint(target, &known_ids),
                )?
            }
        }
    }
    Ok(())
}
