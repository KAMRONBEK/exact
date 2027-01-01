//! Steps that the page's helper sends as several browser events (LLP 1172.025.000 §1.7).
use super::{ask_clock, clock, Action, Browser, Clock, Move, Problem, Remembered, Requests};
use crate::hosts::journal::TestJournal;
use crate::test_driver::fixture;
use contract_syntax::{DragLeg, DragOffer, DuringOp, MenuFrom, Span, Step, TapForm};
use serde_json::{json, Value};
use std::path::Path;

/// A browser exchange has 30 seconds. One wait takes at most this much of it.
const LONGEST_MS: f64 = 20_000.;

enum Event<'a> {
    Send(Value),
    /// Time passes for the person and on the page's clock.
    Wait(f64),
    /// The pointer moves for this long, for the person and on the page's clock.
    Move(Value, f64),
    /// The test looks at the page while the pointer is down.
    Check(Span, Action<'a>),
    /// Only the page's clock moves while the pointer is down.
    Clock(Move),
}

pub(super) struct Gesture<'a> {
    /// The input as a report names it.
    name: String,
    /// What happens, in order.
    events: Vec<Event<'a>>,
    /// The text may belong to a secure field, so the checkpoint leaves it out.
    typed: bool,
}

/// `None` if no browser input stands for the step.
pub(super) fn read<'a>(step: &'a Step, root: &Path) -> Option<Result<Gesture<'a>, String>> {
    let (target, form, modifiers, refused) = match step {
        Step::Scroll { target, .. } => {
            return Some(Ok(one("scroll", target, json!({}))));
        }
        Step::Key {
            target,
            key,
            phase,
            duration,
            ..
        } => return Some(press(target, key, phase.as_deref(), *duration)),
        Step::Type {
            target,
            text,
            append,
            ..
        } => {
            return Some(Ok(edit(
                "type",
                target,
                json!({"text":text,"append":append}),
            )));
        }
        Step::TypeRefusal {
            target,
            text,
            append,
            ..
        } => {
            let more = json!({"text":text,"append":append,"refused":true});
            return Some(Ok(edit("type", target, more)));
        }
        Step::Clipboard {
            target,
            edit: kind,
            text,
            ..
        } => return Some(Ok(edit(kind, target, json!({ "text": text })))),
        Step::Drag { release: None, .. } => return Some(drag(step)),
        Step::Pick {
            target,
            failed: true,
            ..
        } => {
            return Some(Err(format!(
                "a file input has no `error` action on the web. Run `pick {target:?} error` with `exact test` without a host"
            )));
        }
        Step::Pick { target, paths, .. } => {
            let files = files(paths, root);
            return Some(files.map(|files| one("pick", target, json!({ "files": files }))));
        }
        Step::Tap {
            target,
            form,
            modifiers,
            ..
        } => (target, form, modifiers, false),
        Step::TapRefusal {
            target,
            form,
            modifiers,
            ..
        } => (target, form, modifiers, true),
        _ => return None,
    };
    let (kind, more) = match form {
        TapForm::Press => match held(modifiers) {
            Ok(held) => ("press", json!({ "held": held })),
            Err(why) => return Some(Err(why)),
        },
        TapForm::PressAt(x, y) => ("press", json!({"at":[x, y]})),
        TapForm::Hover => ("hover", json!({})),
        TapForm::Dblclick => ("dblclick", json!({})),
        TapForm::Contextmenu(from) => (
            "contextmenu",
            match from {
                MenuFrom::Middle => json!({}),
                MenuFrom::Point(x, y) => json!({"at":[x, y]}),
                MenuFrom::Keyboard => json!({"key":"ContextMenu"}),
            },
        ),
        TapForm::Wheel { dx, dy } => ("wheel", json!({"by":[dx, dy]})),
        TapForm::Action(name) => ("action", json!({ "name": name })),
        TapForm::Into(key) => ("into", json!({ "key": key })),
        TapForm::History(by) => ("history", json!({ "by": by })),
        TapForm::DragEnter(offer) => match offered(offer, root) {
            Ok(offer) => ("dragenter", json!({ "offer": offer })),
            Err(why) => return Some(Err(why)),
        },
        TapForm::Drop { offer, refused } => {
            let offer = offered(offer, root);
            return Some(
                offer.map(|offer| one("drop", target, json!({"offer":offer,"refused":refused}))),
            );
        }
        TapForm::Pinch { scale, at } => ("pinch", json!({"scale":scale,"at":at})),
        TapForm::MediaSession { .. } => return None,
    };
    if refused && matches!(form, TapForm::Into(_) | TapForm::History(_)) {
        return None;
    }
    let mut more = more;
    more["refused"] = json!(refused);
    Some(Ok(one(kind, target, more)))
}

fn edit(form: &str, target: &str, event: Value) -> Gesture<'static> {
    Gesture {
        typed: true,
        ..one(form, target, event)
    }
}

fn press(
    target: &str,
    key: &str,
    phase: Option<&str>,
    duration: Option<f64>,
) -> Result<Gesture<'static>, String> {
    let half = |phase: Option<&str>| one("key", target, json!({"key":key,"phase":phase}));
    let Some(ms) = duration else {
        return Ok(half(phase));
    };
    let mut held = half(Some("down"));
    held.events.push(wait("for", ms)?);
    held.events.extend(half(Some("up")).events);
    Ok(held)
}

fn wait(word: &str, ms: f64) -> Result<Event<'static>, String> {
    if (0. ..=LONGEST_MS).contains(&ms) {
        return Ok(Event::Wait(ms));
    }
    Err(format!(
        "`{word}` takes from 0 to {LONGEST_MS} milliseconds in a browser"
    ))
}

/// The [`DragData`](https://chromedevtools.github.io/devtools-protocol/tot/Input/#type-DragData)
/// of an offer.
fn offered(offer: &DragOffer, root: &Path) -> Result<Value, String> {
    let item = |(kind, data): (&str, &String)| json!({"mimeType":kind,"data":data});
    let text = offer.text.iter().map(|text| ("text/plain", text));
    let url = offer.url.iter().map(|url| ("text/uri-list", url));
    let typed = (offer.items.iter()).map(|(kind, data)| (kind.as_str(), data));
    let items: Vec<_> = text.chain(url).chain(typed).map(item).collect();
    Ok(json!({"items":items,"files":files(&offer.files, root)?,"dragOperationsMask":1}))
}

/// What the test does at the end of a move, before the pointer rests or lifts.
fn during(op: &DuringOp) -> Result<Event<'_>, String> {
    Ok(match op {
        DuringOp::Expect(step) => {
            let check = match &**step {
                Step::ExpectText { target, value, .. } => Action::Text(target, value),
                Step::ExpectTree {
                    target, present, ..
                } => Action::Tree(target, *present),
                step => Action::Check(step),
            };
            Event::Check(step.span(), check)
        }
        DuringOp::Read(op) => {
            let op = op.trim();
            let by = op.strip_prefix("clock").and_then(|arg| clock(arg.trim()));
            Event::Clock(by.ok_or_else(|| {
                format!("web tests do not support `during \"{op}\"`. Use `expect state`, `expect tree`, `expect text`, `clock data`, `clock settle` or `clock +MS`.")
            })?)
        }
    })
}

fn drag(step: &Step) -> Result<Gesture<'_>, String> {
    let Step::Drag {
        target,
        dx,
        dy,
        to,
        from,
        mouse,
        into,
        press,
        over,
        hold,
        during: ops,
        path,
        ..
    } = step
    else {
        unreachable!("the caller matched a drag");
    };
    let keyboard = into.is_some();
    if keyboard && *mouse {
        return Err("`into keyboard` needs a finger. Remove `mouse`.".into());
    }
    let down = json!({"at":from,"mouse":mouse,"keyboard":keyboard});
    let mut gesture = one("down", target, down);
    gesture.name = format!("drag {target}");
    let first = DragLeg {
        dx: *dx,
        dy: *dy,
        over: *over,
        hold: *hold,
        during: Vec::new(),
    };
    let events = &mut gesture.events;
    events.extend(press.map(|ms| wait("press", ms)).transpose()?);
    let legs = std::iter::once((&first, ops)).chain(path.iter().map(|leg| (leg, &leg.during)));
    for (index, (leg, ops)) in legs.enumerate() {
        let ms = leg.over.unwrap_or(0.);
        wait("over", ms)?;
        let mut to_there = json!({"form":"move","target":target,"by":[leg.dx, leg.dy],"ms":ms});
        if let Some((to, at)) = to.as_ref().filter(|_| index == 0) {
            to_there["to"] = json!(to);
            to_there["at"] = json!(at);
            to_there["keyboard"] = json!(keyboard);
        }
        events.push(Event::Move(to_there, ms));
        for op in ops {
            events.push(during(op)?);
        }
        events.extend(leg.hold.map(|ms| wait("hold", ms)).transpose()?);
    }
    events.extend(one("up", target, json!({})).events);
    Ok(gesture)
}

/// Paths are relative to the test file, and the browser needs whole ones.
fn files(paths: &[String], root: &Path) -> Result<Vec<String>, String> {
    let root = root.canonicalize().map_err(|why| why.to_string())?;
    let read = |path: &String| {
        let file = fixture(&root, path).ok_or(format!(
            "there is no file {path:?} in the test file's directory"
        ))?;
        Ok(file.display().to_string())
    };
    paths.iter().map(read).collect()
}

fn one(form: &str, target: &str, mut event: Value) -> Gesture<'static> {
    event["form"] = json!(form);
    event["target"] = json!(target);
    Gesture {
        name: format!("{form} {target}"),
        events: vec![Event::Send(event)],
        typed: false,
    }
}

/// The keys of `modifiers "Shift+Meta"`.
fn held(modifiers: &str) -> Result<Vec<&str>, String> {
    let keys: Vec<_> = modifiers.split('+').filter(|key| !key.is_empty()).collect();
    match (keys.iter()).find(|key| !["Alt", "Control", "Meta", "Shift"].contains(key)) {
        None => Ok(keys),
        Some(key) => Err(format!(
            "`modifiers` does not know the key {key:?}. Join `Alt`, `Control`, `Meta` and `Shift` with `+`"
        )),
    }
}

impl<'a> Gesture<'a> {
    pub(super) fn execute(
        self,
        browser: &mut dyn Browser,
        journal: &mut TestJournal,
        requests: &mut Requests,
        inputs: &mut Vec<String>,
        remembered: &mut Remembered<'a>,
    ) -> Result<(), Problem> {
        let ask = |browser: &mut dyn Browser, event: &Value| {
            let reply = browser.ask(&json!({ "gesture": event }));
            let reply = reply.map_err(|why| Problem::browser(&self.name, why))?;
            match reply["inputRefusal"].as_str() {
                Some(why) => Err(Problem::Failed(why.into())),
                None => Ok(reply),
            }
        };
        for event in self.events {
            if matches!(event, Event::Clock(_) | Event::Check(..)) {
                // The app gets its replies first, as after a whole input.
                requests.serve(browser, journal, true)?;
                requests.release(browser, journal)?;
            }
            match event {
                Event::Send(event) => {
                    ask(browser, &event)?;
                    journal.gestured(&match self.typed {
                        true => self.name.clone(),
                        false => event.to_string(),
                    });
                }
                Event::Wait(ms) => {
                    ask(browser, &json!({"form":"wait","ms":ms}))?;
                    requests.clock(browser, journal, Move::By(ms))?;
                }
                Event::Clock(by) => requests.clock(browser, journal, by)?,
                Event::Check(span, check) => {
                    match check.execute(browser, journal, requests, inputs, remembered) {
                        // The pointer still lifts, so that later steps find the page as it would be.
                        Err(Problem::Failed(why)) => requests.missed.push((span, why)),
                        done => done?,
                    }
                }
                Event::Move(event, ms) => {
                    let from = ask_clock(browser, json!("read"))?.now;
                    let mut timed = event.clone();
                    timed["from"] = json!(from);
                    let clock = ask(browser, &timed)?["clock"].take();
                    let clock: Clock = serde_json::from_value(clock)
                        .map_err(|why| Problem::browser(&self.name, why.to_string()))?;
                    journal.gestured(&event.to_string());
                    journal.clocked(clock.now - from);
                    // The page's clock stops where a timer sends a request. The rest follows here.
                    // Otherwise the pointer lifts without a pause, as in a fling.
                    if !clock.done {
                        requests.advance(browser, journal, clock.now, from + ms)?;
                    }
                }
            }
        }
        inputs.push(self.name);
        Ok(())
    }
}
