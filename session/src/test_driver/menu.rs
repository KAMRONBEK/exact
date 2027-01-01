//! A `contextmenu` step: bring the place into view and tell why a person could not ask there.
use super::{call, settle, Answer, Client, Event, MenuFrom, Op, Step, TapForm, Verdict};
use crate::api::Unmeasured;
use exact_engine_api::{MenuAt, RevealTo};

pub(super) fn at(from: &MenuFrom) -> MenuAt {
    match *from {
        MenuFrom::Middle => MenuAt::Middle,
        MenuFrom::Point(x, y) => MenuAt::Point([x, y]),
        MenuFrom::Keyboard => MenuAt::Keyboard,
    }
}

/// Scroll to the element of a `contextmenu` step as `exact test web` does. A step at a point does
/// not scroll. Every other step is ready.
pub(super) fn reach(client: &Client, step: &Step) -> Result<Result<(), Unmeasured>, String> {
    let (Step::Tap { target, form, .. } | Step::TapRefusal { target, form, .. }) = step else {
        return Ok(Ok(()));
    };
    let TapForm::Contextmenu(from) = form else {
        return Ok(Ok(()));
    };
    // The step itself reports a target that is not there.
    let Some(node) = super::find(client, target)? else {
        return Ok(Ok(()));
    };
    let at = at(from);
    let ask = |scrolled| {
        let op = Op::TestMenu { node, at, scrolled };
        match call(client, op)? {
            Answer::TestMenu(reach) => Ok(reach),
            _ => Err(format!(
                "could not find the place of the menu of {target:?}"
            )),
        }
    };
    let reveal = |to| {
        let op = Op::Input(Event::Reveal { node, to });
        match call(client, op)? {
            Answer::Verdict(Verdict::Accepted) => settle(client),
            _ => Ok(()),
        }
    };
    let place = ask(false)?;
    if place == Ok(false) || matches!(from, MenuFrom::Point(..)) {
        return Ok(place.map(|_| ()));
    }
    if place.is_err() {
        reveal(RevealTo::Middle)?;
    }
    let key = *from == MenuFrom::Keyboard;
    if key {
        reveal(RevealTo::Key)?;
    }
    Ok(match ask(true)? {
        // The input refuses an element that cannot have the focus.
        Err(Unmeasured::Absent(_)) if key && matches!(step, Step::TapRefusal { .. }) => Ok(()),
        place => place.map(|_| ()),
    })
}
