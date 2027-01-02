//! Where a warning stands among a build's (LLP 1116 D6), source order kept within a rank:
//! first what changes what the app shows, or how a person reaches it, on its native targets
//! (a header item the bar leaves out, a button in a button, a scroller that
//! grows, a flex property on a block); then the rest; then naming advice that changes
//! nothing shown; last a symbol blank on the web alone. Lowering keeps its first
//! [`crate::MAX_WARNINGS`] by this order, and `contract` orders a build's warnings by it,
//! so a warning that changes the app is never the one the cap drops.

use crate::LowerError;
use std::collections::HashMap;

/// The warning `id`, saying `message`, by its rank: 0 first.
pub fn rank(id: &str, message: &str) -> u8 {
    if web_only(id, message) {
        return 3;
    }
    match id {
        "lower-header-unplaced"
        | "lower-toolbar-order"
        | "lower-header-nested"
        | "lower-header-routeless"
        | "lower-header-no-bar"
        | "lower-navigation-key"
        | "lower-navigation-back-id"
        | "lower-empty-path-parameter"
        | "lower-screen-by-state"
        | "lower-nested-button"
        | "lower-idle-button"
        | "lower-decoration-unseen"
        | "lower-round-button-label"
        | "lower-dialog-role"
        | "lower-level-without-heading"
        | "lower-role-keys"
        | "lower-scroll-grows"
        | "lower-view-no-height"
        | "lower-flex-on-block"
        | "lower-align-self-on-block"
        | "lower-button-stacks"
        | "lower-field-invisible"
        | "lower-border-no-style"
        | "lower-width-padding"
        | "lower-swipe-wiring"
        | "lower-transform-drag-ineligible"
        | "lower-row-delete-button"
        | "lower-delete-row"
        | "lower-row-inset"
        | "lower-row-motion"
        | "lower-byte-bound"
        | "lower-fixed-height"
        | "lower-fixed-text"
        | "lower-saved-size"
        | "lower-live-page"
        | "lower-lowest-param"
        | "lower-shared-then"
        | "lower-shared-twice"
        | "lower-sound-undeclared"
        | "lower-stale-answer"
        | "lower-surface-unknown"
        | "lower-symbol-tint"
        | "lower-unheard-failure"
        | "lower-unshown-app"
        | "lower-symbol-unknown" => 0,
        "lower-symbol-alias" | "lower-dialog-unnamed" | "lower-image-unnamed" | MORE => 2,
        _ => 1,
    }
}

/// A warning only the web's picture shows: an SF Symbol drawn blank where
/// the web is the one target besides Apple's (with Linux too, it is blank on
/// a native host). A build's text says these in one line.
pub fn web_only(id: &str, message: &str) -> bool {
    // Its first use names the targets, `ships web (…) and linux (…), where
    // it is blank`; a later one, `blank on web too`.
    let shipped = message
        .split_once(" ships ")
        .and_then(|(_, rest)| rest.split_once(", where it is blank"))
        .map(|(targets, _)| targets);
    id == "lower-symbol-platform"
        && match shipped {
            Some(targets) => targets.starts_with("web (") && !targets.contains(") and "),
            None => message.contains(" blank on web too"),
        }
}

/// A warning that is information, not a problem: `forma-unreachable` names
/// a control whose host draws the platform's own look, and `style-undrawn` a
/// style a host the app ships does not draw (LLP 1159.000 D4), each of which
/// the author should know of and cannot change (LLP 1121 D9). `--strict`
/// leaves it out.
pub fn information(id: &str) -> bool {
    id == "forma-unreachable" || id == "style-undrawn"
}

/// A warning that lowering gives for some hosts and not for others: a check of one host gives it
/// only for what that host shows.
pub fn some_hosts(id: &str) -> bool {
    matches!(
        id,
        "forma-unreachable"
            | "lower-back-twice"
            | "lower-fixed-height"
            | "lower-fixed-text"
            | "lower-header-nested"
            | "lower-header-no-bar"
            | "lower-header-routeless"
            | "lower-header-unplaced"
            | "lower-list-beside-fixed"
            | "lower-live-page"
            | "lower-role-keys"
            | "lower-row-above-tabs"
            | "lower-row-delete-button"
            | "lower-row-inset"
            | "lower-surface-unknown"
            | "lower-symbol-platform"
            | "lower-title-twice"
            | "lower-toolbar-order"
            | "style-undrawn"
    )
}

/// The line that counts the warnings past the first [`crate::MAX_WARNINGS`] causes.
const MORE: &str = "lower-more-warnings";

/// The first [`crate::MAX_WARNINGS`] causes in `out` by rank, source order kept within one, then
/// one that counts the other warnings by id, at the first of them. A cause is an id and a message.
/// Its places follow one another and count once, so one repeated cause does not hide the others.
/// Returns those that `out` no longer has.
pub(crate) fn keep_first(out: &mut Vec<LowerError>) -> Vec<LowerError> {
    let mut all = crate::error::distinct_errors(std::mem::take(out));
    all.sort_by_key(|w| rank(w.id, &w.message));
    let mut causes = HashMap::new();
    let mut numbered: Vec<(usize, LowerError)> = (all.into_iter())
        .map(|w| {
            let next = causes.len();
            (*causes.entry((w.id, w.message.clone())).or_insert(next), w)
        })
        .collect();
    numbered.sort_by_key(|&(cause, _)| cause);
    let kept = numbered.partition_point(|&(cause, _)| cause < crate::MAX_WARNINGS);
    let left = numbered.split_off(kept);
    out.extend(numbered.into_iter().map(|(_, w)| w));
    let left: Vec<_> = left.into_iter().map(|(_, w)| w).collect();
    let Some(first) = left.first() else {
        return left;
    };
    out.push(LowerError {
        id: MORE,
        message: not_listed("warning", left.iter().map(|w| (w.id, 1))),
        span: first.span,
    });
    left
}

/// How many of `what` a report leaves out: `left` has the id and the number of each.
pub fn not_listed<'a>(what: &str, left: impl IntoIterator<Item = (&'a str, usize)>) -> String {
    let mut ids: Vec<(&str, usize)> = Vec::new();
    for (id, count) in left {
        match ids.iter_mut().find(|(known, _)| *known == id) {
            Some((_, n)) => *n += count,
            None => ids.push((id, count)),
        }
    }
    let more = match ids.iter().map(|(_, n)| n).sum() {
        1usize => format!("1 more {what} is"),
        n => format!("{n} more {what}s are"),
    };
    let ids: Vec<String> = ids.iter().map(|(id, n)| format!("{n} `{id}`")).collect();
    format!(
        "{more} not listed ({}): repair those above and check again to see the rest",
        ids.join(", ")
    )
}

/// A `lower-colour-one-scheme` line for one site: a literal colour or a
/// theme token, not the closing line.
pub fn one_scheme_site(id: &str, message: &str) -> bool {
    id == "lower-colour-one-scheme" && !message.starts_with("these ")
}

/// The closing line of the colours that stay one in dark mode.
pub fn one_scheme_close(id: &str, message: &str) -> bool {
    id == "lower-colour-one-scheme" && message.starts_with("these ")
}

/// The one line a build's text says for its colours that stay one in dark mode, past one,
/// each as said (`file:line:col warning [id] …`): their closing line with the first three
/// sites' `file:line`, theme tokens included, at the first's place (: a chat app said 31 in
/// every build). `contract build --json` lists each, with a token's own repair;
/// scripts/app-cli.mjs `oneScheme` is the same.
pub fn one_scheme_line(close: &str, sites: &[String]) -> String {
    let place = |said: &str| {
        said.split_once(" warning [")
            .map_or("", |(at, _)| at)
            .to_string()
    };
    let line = |said: &str| {
        let at = place(said);
        at.rsplit_once(':')
            .map_or(at.clone(), |(line, _)| line.to_string())
    };
    let mut shown: Vec<String> = sites.iter().take(3).map(|s| line(s)).collect();
    if sites.len() > 3 {
        shown.push("…".into());
    }
    let message = close.split_once("] ").map_or(close, |(_, message)| message);
    // After `these N colours`, `these N literal colours` or `these N tokens`.
    let named = [" colours ", " tokens "]
        .iter()
        .filter_map(|word| message.find(word).map(|at| at + word.len() - 1))
        .min()
        .unwrap_or(message.len());
    let mut message = format!(
        "{} ({}){}",
        &message[..named],
        shown.join(", "),
        &message[named..]
    )
    .replace(
        "each line above says how to repair it",
        "`contract build --json` says how to repair each",
    )
    .replace(
        " (each token's line says its own repair)",
        " (`contract build --json` says each token's repair)",
    );
    if !message.contains("`contract build --json`") {
        message.push_str(" `contract build --json` names each.");
    }
    format!(
        "{} warning [lower-colour-one-scheme] {message}",
        place(&sites[0])
    )
}

#[cfg(test)]
#[path = "warning_rank_tests.rs"]
mod tests;
