//! `contract vocab [--json] [<name> …]` — what the compiler admits: every tag,
//! every attribute by kind (a style's rows with codec, values and default; a
//! prop's type; a handler), the renamed spellings, and the rules no lookup
//! lists, the host commands an action states, the standard functions:
//! each one's signature, rules and example (LLP 1116.000 D5), and the
//! idioms a builder looks up by what they want (`plural`, LLP 1116.004 D4). @ref LLP 1086
//! D3. The list is `contract_lower::vocab`'s, which keeps only what the live
//! lookups admit; the commands are `contract_syntax::HOST_COMMANDS`; the
//! functions are `contract::functions`', the roster's signatures beside the
//! grammar's tables. Several names are one call, each entry in turn (LLP
//! 1116.001 D4.3), so a build's lookups are one step. A concept (`scroll`,
//! `plural`, `choice`, `modal`) answers with its whole idiom, after the
//! entries of a tag or attribute of the same name (`concepts.md`, LLP
//! 1116.004 D5.1).

mod card;
mod concepts;
mod frames;
mod hosts;
mod json;
mod near;
mod recipes;

use concepts::Concept;
use contract::functions::{self, Function};
use contract_lower::tags::{self, AttrTarget, Tag};
use contract_lower::vocab;
use contract_syntax::HOST_COMMANDS;
use exact_kernel_style::{PropId, StyleId};
use json::{attr_json, compile_attr_json, everything, heading_json, one_json, tag_json, HEADINGS};
use near::{named_like, one_edit};
use serde_json::Value;
use std::process::ExitCode;

const USAGE: &str = "usage: contract vocab [--json] [--all] [<name> …]\n  no name: the card, what an app writes, in one read; --all: every tag, attribute and function\n  names: each one's entry in turn, a recipe whole, a pattern's summary (exit 1 if one is unknown); --json: everything, as JSON";

pub fn run(args: &[String]) -> ExitCode {
    let mut json = false;
    let mut all = false;
    let mut names = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--json" => json = true,
            "--all" => all = true,
            // Look up vendor prefixes and registered custom properties such as
            // `--exact-safe-area-inset-top`. Other double-dash options are usage errors.
            _ if !arg.starts_with('-')
                || (arg.len() > 2
                    && (!arg.starts_with("--") || concepts::concept(arg).is_some())) =>
            {
                names.push(arg.as_str())
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    match names.as_slice() {
        [] if json => {
            println!("{:#}", everything());
            ExitCode::SUCCESS
        }
        [] if all => {
            print!("{}", listing());
            ExitCode::SUCCESS
        }
        [] => {
            print!("{}", card::card());
            ExitCode::SUCCESS
        }
        [name] if json => {
            let (doc, known) = one_json(name);
            println!("{doc:#}");
            exit(known)
        }
        // Several names: each entry in order, a refusal in its place, and exit 1
        // when any name is unknown (LLP 1116.001 D4.3). JSON is an array of the
        // entries one name prints.
        _ if json => {
            let (docs, known): (Vec<Value>, Vec<bool>) = names.iter().map(|n| one_json(n)).unzip();
            println!("{:#}", Value::Array(docs));
            exit(known.iter().all(|k| *k))
        }
        _ => {
            let mut known = true;
            // A concept or recipe two names share prints once, at the first.
            let mut shown = Shown::default();
            for (i, name) in names.iter().enumerate() {
                if i > 0 {
                    println!();
                }
                known &= one_text(name, &mut shown);
            }
            exit(known)
        }
    }
}

/// Exit 0 when every name was known, else 1.
fn exit(known: bool) -> ExitCode {
    if known {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// One name's entries, for its text and its JSON: its tag and attribute
/// (`input` is both), the style attributes it is a value of (`tabular-nums`),
/// an open set's rule, a host command, its function (`filter` is an attribute
/// and a function); `None` when nothing admits it.
struct Entry {
    tag: Option<Value>,
    attr: Option<Value>,
    value_of: Vec<&'static str>,
    open: Option<&'static str>,
    command: Option<String>,
    function: Option<Function>,
    part: Option<Part>,
    concept: Option<Concept>,
    recipe: Option<(&'static str, &'static str)>,
    pattern: Option<(&'static str, String)>,
}

/// The concepts and recipes printed so far in one call.
#[derive(Default)]
struct Shown {
    concepts: Vec<&'static str>,
    recipes: Vec<&'static str>,
}

/// A component of a built-in library (`exact:content`'s `RoundButton`), read
/// from its source: its props, the comment above it (LLP 1116.003 D4), and the
/// call that comment ends with (`// Call: EmptyState(…)`, LLP 1116.010 D3): one
/// that works as written, which a test compiles for every part, so it cannot
/// drift from the props.
struct Part {
    module: &'static str,
    props: Vec<String>,
    about: String,
    call: Option<String>,
}

const PARTS: &[(&str, &str)] = &[("exact:content", include_str!("../../lib/content.contract"))];

fn part(name: &str) -> Option<Part> {
    PARTS.iter().find_map(|(module, source)| {
        let lines: Vec<&str> = source.lines().collect();
        let at = lines.iter().position(|l| {
            l.strip_prefix("component ")
                .map(|s| s.trim_end_matches(':').trim_end_matches('{').trim())
                == Some(name)
        })?;
        let first = lines[..at]
            .iter()
            .rposition(|l| !l.starts_with("//"))
            .map_or(0, |i| i + 1);
        let comment: Vec<&str> = lines[first..at]
            .iter()
            .map(|l| l.trim_start_matches('/').trim())
            .collect();
        let call = comment
            .iter()
            .find_map(|l| l.strip_prefix("Call:"))
            .map(|c| c.trim().to_owned());
        let about: Vec<&str> = comment
            .into_iter()
            .filter(|l| !l.starts_with("Call:"))
            .collect();
        let mut props = Vec::new();
        let mut rest = lines[at + 1..]
            .iter()
            .skip_while(|l| !matches!(l.trim(), "props" | "props:"));
        if rest.next().is_some() {
            props = rest
                .take_while(|l| l.starts_with("    "))
                .map(|l| l.trim().to_owned())
                .collect();
        }
        Some(Part {
            module,
            props,
            about: about.join(" "),
            call,
        })
    })
}

/// An event record (`ScrollEvent`, `MIDIMessageEvent`): its fields as the type checker
/// declares them, and each handler that hands it to its action as an optional last
/// parameter, with the action that handler calls, for interpreting an arity
/// refusal.
struct Event {
    fields: Vec<(String, String)>,
    handlers: Vec<(&'static str, String)>,
}

/// The records a handler hands by the control it is on, which
/// `event_record` (one record a handler) does not say: the type checker's
/// `payload` and `edits_text` rules.
const CONTROL_RECORDS: &[(&str, &str, &str)] = &[
    ("PointerEvent", "hover", "on the web, iOS, macOS, Android and Linux, `hover=act` can call `action act(inside: bool, event: PointerEvent)`"),
    ("InputEvent", "select", "`select=act` on a text field calls `action act(event: InputEvent)`"),
    ("InputEvent", "selectionchange", "`selectionchange=act` on a text field or textarea hands its action the `InputEvent` as an optional last parameter"),
    ("TextRange", "selectionchange", "on the web, iOS and macOS, `selectionchange=act` on a text field or textarea can hand its action a `TextRange` in place of the `InputEvent`"),
    ("TextRange", "press", "`press=act` on a button with `-exact-menu=\"selection\"` or `\"selection only\"` can hand its action the selected `TextRange`, which `commitTextRange(range=, replacement=)` takes back (LLP 1258.001 D3.2)"),
    ("MarkdownSelection", "select", "`select=act` on the Markdown editor calls `action act(selection: MarkdownSelection)`; its `atom` is the selected atom's source"),
    ("FrameNavigation", "navigate", "`navigate=act` on an `iframe` calls `action act`, or `action act(event: FrameNavigation)` for its `FrameNavigation` (LLP 1020.002 D2)"),
    ("ImageLoadEvent", "load", "`load=act` on an `image` calls `action act`, or `action act(event: ImageLoadEvent)` for its `ImageLoadEvent`"),
];

fn event(name: &str) -> Option<Event> {
    let mut handlers: Vec<(&'static str, String)> = vocab::attrs()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|h| contract_types::event_record(h) == Some(name))
        .map(|h| {
            let calls = match h {
                "selectionchange" => format!("`selectionchange=act` outside a text field hands its action the `{name}` as an optional last parameter"),
                _ => contract_types::handler_signature(h).unwrap_or_else(|| {
                    format!("`{h}=act` hands its action the `{name}` as an optional last parameter, after what the control hands it")
                }),
            };
            (h, calls)
        })
        .collect();
    handlers.extend(
        CONTROL_RECORDS
            .iter()
            .filter(|(record, _, _)| *record == name)
            .map(|(_, h, calls)| (*h, calls.to_string())),
    );
    if handlers.is_empty() {
        return None;
    }
    // The compiler declares these four records only for a handler that takes one.
    let probe = r#"component G(tap: action(TapEvent), pan: action(number, number, PanEvent), over: action(bool, HoverEvent), loaded: action(ImageLoadEvent)):
  view:
    column gesture="tap(taps=2); pan" dblclick=tap panrelease=pan hover=over
      image src="a.png" alt="" load=loaded
"#;
    let shapes = contract_syntax::parse(probe)
        .ok()
        .and_then(|f| contract_types::check_declarations(&f, None).ok());
    let fields = shapes
        .and_then(|s| s.map.get(name).cloned())
        .unwrap_or_default()
        .into_iter()
        .map(|(f, t)| (f, t.to_string()))
        .collect();
    Some(Event { fields, handlers })
}

fn entry(name: &str) -> Option<Entry> {
    let tag = tags::tag(name)
        .map(|t| tag_json(name, &t))
        .or_else(|| heading_json(name));
    // Lowering's own row for `:active`'s opacity and compiler-assigned alert
    // parts are not authorable attributes (LLP 1121 D8).
    let attr = (!matches!(name, contract_lower::PRESS_OPACITY_TO | "alertPart"))
        .then(|| tags::attr(name))
        .flatten()
        .map(|a| attr_json(name, &a))
        .or_else(|| vocab::compile_attr(name).map(compile_attr_json));
    let value_of: Vec<&'static str> = vocab::attrs()
        .into_iter()
        .filter(|(n, a)| {
            rows_of(n, a)
                .iter()
                .any(|r| vocab::authored_names(*r).contains(&name))
        })
        .map(|(n, _)| n)
        .collect();
    let concept = concepts::concept(name);
    let recipe = recipes::recipe(name);
    let pattern = recipes::pattern(name);
    // A concept's own name (`placeholder-color`) is answered by the concept,
    // and a recipe's by the recipe, not by the open set's note that it might
    // be a native module.
    let open = vocab::open_set(name).filter(|_| {
        tag.is_none()
            && attr.is_none()
            && value_of.is_empty()
            && concept.is_none()
            && recipe.is_none()
            && pattern.is_none()
    });
    let command = match name {
        "exactMIDI" => Some(MIDI_SOURCE.to_string()),
        "dial" | "setDial" => Some(DIALS.to_string()),
        "scheduleLocal"
        | "notificationSettings"
        | "pushSubscription"
        | "cancelLocal"
        | "subscribePush"
        | "unsubscribePush"
        | "pushEvents"
        | "showNotification"
        | "closeNotification"
        | "pushmessage"
        | "PushMessage"
        | "notificationclick"
        | "notificationshow"
        | "setAppBadge"
        | "clearAppBadge"
        | "notificationStatus"
        | "requestNotificationPermission" => Some(NOTIFICATIONS.to_string()),
        _ => HOST_COMMANDS.contains(&name).then(|| command_text(name)),
    };
    let function = functions::function(name);
    let part = part(name);
    let known = tag.is_some()
        || attr.is_some()
        || !value_of.is_empty()
        || open.is_some()
        || command.is_some()
        || function.is_some()
        || part.is_some()
        || concept.is_some()
        || recipe.is_some()
        || pattern.is_some();
    known.then_some(Entry {
        tag,
        attr,
        value_of,
        open,
        command,
        function,
        part,
        concept,
        recipe,
        pattern,
    })
}

/// The compiler's refusal of a name nothing admits.
fn refusal(name: &str) -> String {
    idiom(name).unwrap_or_else(|| refused(name))
}

/// One name as text, printed (a refusal on stderr), and whether it was
/// known; a concept or recipe already in `shown` is named, not printed again.
fn one_text(name: &str, shown: &mut Shown) -> bool {
    if let Some(e) = event(name) {
        let fields: Vec<String> = e.fields.iter().map(|(f, t)| format!("{f}: {t}")).collect();
        println!("{name}: an event record, its fields {}", fields.join(", "));
        for (_, calls) in &e.handlers {
            println!("  {calls}");
        }
        return true;
    }
    let Some(Entry {
        tag,
        attr,
        value_of,
        open,
        command,
        function,
        part,
        concept,
        recipe,
        pattern,
    }) = entry(name)
    else {
        eprintln!("{}", refusal(name));
        return false;
    };
    // Nothing but the concept: a name the web has and Contract refuses
    // (`every`) says so first; anything else is printed above the concept.
    let only = tag.is_none()
        && attr.is_none()
        && value_of.is_empty()
        && open.is_none()
        && command.is_none()
        && function.is_none()
        && part.is_none();
    let above = !only || concept.is_some();
    if let Some(p) = part {
        println!(
            "{name}: a part of `{}` (`use {name} from \"{}\"`)",
            p.module, p.module
        );
        println!("  props {}", p.props.join(", "));
        println!("  {}", p.about);
        if let Some(call) = &p.call {
            println!("  call {call}");
        }
    }
    if let Some(t) = tags::tag(name) {
        println!("{name}: tag, {}", tag_text(&t));
        if let Some(note) = vocab::tag_note(name) {
            println!("  {note}");
        }
    } else if let Some(tag) = &tag {
        println!("{name}: {}", tag["note"].as_str().unwrap());
    }
    if let Some(a) = vocab::compile_attr(name) {
        println!("{name}: compile-time attribute");
        println!("  {}\n  {}\n  only on {}", a.accepts, a.note, a.only);
    }
    // A symbol refused at compile time points here for the roles (LLP 1116.021 D3).
    if name == "symbol" {
        println!("{}", symbol_roles());
    }
    if let Some(a) = tags::attr(name) {
        println!("{name}: {} attribute", kind(&a));
        for line in attr_detail(name, &a) {
            println!("  {line}");
        }
        if let Some(note) = frames::note(name).or_else(|| vocab::host_note(name)) {
            println!("  {note}");
        }
        if let Some(only) = only_on(name) {
            println!("  only on {only}");
        }
        if let Some(line) = hosts::line(name, &hosts::of_attribute(name, &a)) {
            println!("  {line}");
        }
        if name == "src" {
            println!("  an `image`'s source is its argument: `image url` (HTML's `img src`)");
        }
        if matches!(name, "min" | "max" | "step") {
            println!("  on an `input` a number of either sign is written as its text: `min=-40`, `step=0.5`, `max=1e6` (LLP 1116.010 D3); a decimal pad (`inputmode=\"decimal\"`) with a negative `min` has the ± key");
        }
        if name == "markup" {
            println!("  Use \"markdown\" or \"none\" (the default). A `text` reads its string as Markdown. A `textarea` edits it on the web, iOS, macOS, Android and Linux (LLP 1045).");
        }
        if matches!(name, "reachstart" | "reachend") {
            println!("  {}", vocab::collection_edge_refusal(name));
            println!("  {REACH_MARGIN}");
        }
        if name == "resize" {
            println!("  given an action, the element resize event: ResizeObserver's, after layout, with the content box's width and height and its `DOMRectReadOnly`");
        }
        if matches!(name, "focus" | "blur" | "focusin" | "focusout") {
            println!("  `focus` and `blur` apply to the control itself. `focusin` and `focusout` bubble without making ancestors Tab stops. Moving between descendants sends `focusout` before `focusin`. On macOS, removing the focused child also sends `focusout`.\n  `FocusEvent.within` tells whether the other element is this listener or a descendant, even without an ID, and `relatedTarget` is its ID or `none`.\n  On iOS and macOS, text fields and controls that take keyboard focus send these events. On iOS, a `view` or `canvas` with `tabindex` and a key handler can be the other element. Taking keys alone sends no focus event. Tapping a button on iOS does not give it keyboard focus. On Android, Linux and Windows, only text fields send these events.");
        }
        if name == "accessibilityfocuschange" {
            println!("  On iOS, the action gets `true` when VoiceOver or Switch Control enters the element or a descendant and `false` when it leaves the group. Moving within the group sends nothing. Keyboard focus stays where it is.");
        }
        if name == "truncationchange" {
            println!("  The action runs once on mount and then whenever the answer changes. It gets `true` when `line-clamp` or `text-overflow` cuts the text and `false` when all of it fits. With `text-fit`, the smaller size counts. Web, iOS, macOS and Android.");
        }
        if matches!(name, "swiperight" | "swipeleft") {
            println!("  the node follows a sideways drag in that direction (a node may have both), 64 points freely and then a fifth of the finger's travel; its action runs once, when the finger lifts at or past 64 points. The direction is the screen's, in a right-to-left layout too. A finger reaches it only with `touch-action=\"pan-y\"`. A list row's Delete is `delete=` (the concept `swipe`). docs/site/pages/motion.md");
        }
        if matches!(name, "pinch" | "pinchrelease") {
            println!("  with `gesture=\"pinch(...)\"` on the element: `pinch` runs while two fingers move, at most once per frame, and `pinchrelease` once at the end. The action takes three numbers: the scale relative to the start and the midpoint's `x` and `y` in the viewport. A pinch that the system takes away ends at scale 1. Put buttons beside it for a mouse and a keyboard. For one photo use `-exact-max-zoom`. Web, iOS, macOS and Android. docs/site/pages/motion.md");
        }
        if matches!(name, "scrolldragstart" | "scrolldragend") {
            println!("  Android and standalone iOS apps report a finger dragging a `scroll` or `list`. Each `scrolldragstart` has one `scrolldragend` on release or cancellation while the scroller stays on the page. Its action may take `ScrollDragEvent(velocityX: number, velocityY: number, targetLeft: option<number>, targetTop: option<number>, settling: bool)`. Velocity is in CSS pixels per millisecond, positive as the offset grows. The targets give the projected stop. When momentum or a snap continues, `settling` is true and `scrollend` follows at rest. If you hold the list still after moving it, `settling` is false and `scrollend` can follow immediately. Cancellation has zero velocity and `settling` false. On iOS and iPadOS, wheel pans and keyboard gestures recognized by the scroll view start on the first movement in range. Key release reports zero velocity, the current position and `settling` false. Use `scrollend` for the final position. macOS also reports both events for trackpad gestures, wheel turns, scrollbar drags and keyboard paging. It reports zero velocity and uses the release position when the destination is unknown. Programmatic scrolling sends neither event.");
        }
        if name == "scrollsnapchange" {
            println!("  on a scroller with `scroll-snap-type`: runs once when scrolling comes to rest on another element, before `scrollend`. Its action may take `SnapEvent(snapTargetBlock: option<SnapTarget>, snapTargetInline: option<SnapTarget>)`: the vertical and the horizontal axis, `none` where the scroller does not snap. A `SnapTarget(id: string, key: option<string>)` has the element's own `id`, empty without one, and the key of the innermost `for` around it. Web, standalone iOS apps, macOS, Android and Windows");
        }
        if name == "type" {
            println!("  {SEARCH_TYPE}");
        }
        if name == "title" {
            println!("  on `head`, the document's title; elsewhere HTML's advisory text, the platform's tooltip (prop title, str)");
        }
        if name == "navigationBar" {
            println!("  on a route (LLP 1115.000 D5.2). \"none\": the screen has no navigation bar on iOS, a full-bleed screen that draws its own chrome and way back (a photo viewer, a header laid out by hand); its `header` paints as written and the edge swipe still goes back. \"auto\", the default, is the platform's bar: the route's `header` when it is one (`contract vocab header`), else the system Back button alone on a pushed route, and no bar on a stack's first route. \"transparent\" clears the iOS bar's background at the top of the scroller and starts the content under it (a photo); \"clear\" draws no background at any position, for a page read behind the title and buttons; \"opaque\" draws one at every position. A `navigationBack` control drawn in a pushed route's page without it is a second Back (warning `lower-back-twice`). On the navigation root or off a route it is refused. See `contract vocab navigation-stack`.");
        }
        if name == "navigationDetent" {
            println!("  {DETENT}");
        }
        if name == "navigationInitialDetent" {
            println!("  on a sheet route (`navigationPresentation=\"modal\"`), the word of its `navigationDetent` the sheet opens at: `navigationDetent=\"medium large\" navigationInitialDetent=\"large\"` opens tall with a half-height stop below, `sheetInitialDetentIndex`. Unsaid or empty (as `navigationDetent=\"\"` is), the sheet opens at its first, the shortest, as UIKit does. It is read when the sheet's detents are set (when it opens, and when `navigationDetent` changes), so a change to it alone leaves the sheet where it is. Off a route, or as a literal that is not one of the route's words, it is refused; a bound one that names none of the detents iOS kept is journaled (`logs`), and the sheet opens at its first. UIKit's `selectedDetentIdentifier`; hosts whose sheets have one height ignore it");
        }
        if name == "navigationHistory" {
            println!("  on the navigation root (LLP 1115.000 D5.5), the ways through history it offers now: \"back forward\", the default, offers each wherever the router has somewhere to go; \"back\", \"forward\" or \"none\" withholds the rest. Bind it when the app's own Back and Forward go less far than its router's visits (a palette open over the page, a history it caps, a visit it will not return to). On macOS a way withheld is no two-finger swipe AppKit tracks (so no `historyswipe`), no three-finger swipe, no Go ▸ Back or Forward and no mouse side button; with Back withheld the toolbar's Back is disabled. The web's Back and Forward are the browser's, and other hosts ignore it");
        }
        if name == "-exact-return-presses" {
            println!("  On iOS and macOS, set `-exact-return-presses=\"default\"` on one alert button to give it Return. A disabled default leaves the alert open. On a route header button the same attribute gives the action prominent styling on iOS and makes it the window’s default on macOS. Return in a multiline editor still inserts a newline. On a Mac container, \"descendants\" makes Return press the focused button like Space and \"none\" restores the system behavior.");
        }
        if name == "menuOrder" {
            println!("  on a menu's trigger: a `popovertarget` button, a `header` button that opens a menu, or a node with `contextPopover`. \"fixed\" shows the menu's rows as written wherever it opens (a list of presets near the bottom of the screen); \"priority\" always puts the first row nearest the finger; \"automatic\", the default, is the platform's: iOS puts the first row nearest the finger only in a menu that opens upward, so a menu that opens from near the bottom shows its rows last first. UIKit's `preferredMenuElementOrder`; the web, the Mac and the other hosts show the rows as written and ignore it");
        }
        if name == "-exact-glass-tint" {
            println!("  on a box with `backgroundMaterial=\"glass\"` or `\"glass-clear\"`: the colour its glass is tinted with, resolved in its colour scheme (`-exact-glass-tint=\"rgba(232,192,99,0.9)\"`, a gold button). Unset, the glass is untinted. `UIGlassEffect.tintColor` on iOS and tvOS 26 and `NSGlassEffectView.tintColor` on macOS 26: the glass takes the colour, where a `background-color` is painted behind it. The web and Linux draw it as the material's background colour; Android and Windows draw no glass. Not on a native button: tint its glass with `accent-color` and `buttonStyle=\"prominent-glass\"`");
        }
        if name == "glassInteractive" {
            println!("  on a box with `backgroundMaterial=\"glass\"` or `\"glass-clear\"`: whether its glass swells and lights under a finger (`UIGlassEffect.isInteractive`). Unset, it does when the box has a `press` and is not disabled; `false` keeps a pressable box's glass still, `true` makes a box without a press react. Only iOS and tvOS 26 have interactive glass; other hosts ignore it");
        }
        if name == "navigationGrabber" {
            println!("  on a sheet route (`navigationPresentation=\"modal\"`). \"visible\" shows the sheet's grabber, the short bar at its top edge, \"hidden\" hides it; \"auto\", the default, is the platform's: iOS shows one on a sheet with several detents (`navigationDetent=\"medium large\"`), which the grabber resizes, and none on a sheet of one height. UIKit's `prefersGrabberVisible`. Draw no grabber of your own: say this. Hosts whose sheets have none ignore it");
        }
        if name == "navigationSplit" {
            println!("  on a stack's root route (LLP 1116.004 D1.2). A wide window (900 px and up on the web) shows a stack whose root route is a list whose rows push beside its top, as a split view does, with nothing to write: a row pushes when its press does: a `link` to one of the app's routes, or a `button` or pressable whose action writes the router (`push`, `open`, `go`). On the published web, the split appears only when the root route declares a positive width with `navigationSplit`. The publisher infers no split (LLP 1172.007.000 D3). A row's `image \"symbol:forward-chevron\"` (the disclosure an iOS list draws) is paint, which neither splits a list nor keeps one from splitting, and a list whose rows only select stays pushed. An action that writes the router only to go back or open a sheet looks the same, so say `navigationSplit=\"none\"` for such a list. The list is a 320-wide column, its chevrons hidden and the row whose press pushed the detail marked; the top route is the detail beside it (a detail a row pushed has no Back), a `navigationPresentation=\"modal\"` route stays a sheet, and a phone pushes. The router is unchanged: a push from a row while a detail shows stacks it, so `replace` there to swap the detail. \"none\" keeps the stack pushed; a number is the column's width and splits a list the rule does not find. While nothing is selected the detail pane shows the platform's placeholder (\"No Selection\" on a Mac or an iPad, \"Select an item\" on the web, centred, in the secondary label's colour); \"placeholder\" on a box in the root route (an `EmptyState`) is your own instead, shown only there and then and laid out nowhere else. A root `tablist` left as the tabs recipe places it is a sidebar on the same window. See `contract vocab navigation-stack`.");
        }
        if matches!(
            name,
            "transition" | "animation" | "-exact-exit-animation" | "-exact-layout-transition"
        ) {
            println!("  how motion is written, and what animates: `contract vocab motion` (docs/site/pages/motion.md)");
        }
        if name == "direction" {
            println!("  one box's direction; an app in a right-to-left language takes the page's from its strings table: `contract vocab rtl`");
        }
        if name == "content-visibility" {
            println!("  web only (`visible` or `auto`; `hidden` is refused); ignored by native hosts, whose lists lay out only visible rows");
        }
        if name == "contain-intrinsic-height" {
            println!("  web only (`none` or `auto <n>px` with a non-negative pixel length; bare lengths and other units are refused); ignored by native hosts");
        }
    }
    if !value_of.is_empty() {
        let of: Vec<String> = value_of.iter().map(|n| format!("`{n}`")).collect();
        println!(
            "{name}: a value of {} (`contract vocab {}` lists the others)",
            of.join(", "),
            value_of[0]
        );
    }
    if let Some(open) = open {
        // An author looking up a CSS property may never have intended a module.
        if open == vocab::MODULE_NOTE {
            println!("{name}: not a built-in tag or attribute, so a built-in tag refuses an attribute of that name; {open}");
        } else {
            println!("{name}: {open}");
        }
        if let Some((near, _)) = recipes::RECIPES.iter().find(|(r, _)| one_edit(name, r)) {
            println!("  did you mean the recipe `{near}`?");
        }
    }
    if let Some(command) = command {
        println!("{name}: {command}");
        if let Some(line) = hosts::line(name, &hosts::of_command(name)) {
            println!("  {line}");
        }
    }
    if let Some(f) = &function {
        print!("{}", function_text(f));
        if let Some(line) = hosts::line(name, &hosts::of_function(name)) {
            println!("  {line}");
        }
    }
    if let Some(c) = concept {
        if only {
            if let Some(note) = idiom(name) {
                println!("{note}");
            }
        }
        if shown.concepts.contains(&c.name) {
            println!("{name}: the concept `{}`, above", c.name);
        } else {
            if !only {
                println!();
            }
            print!("{}", c.text());
            shown.concepts.push(c.name);
        }
    }
    if let Some((recipe, text)) = recipe {
        if shown.recipes.contains(&recipe) {
            println!("{name}: the recipe `{recipe}`, above");
        } else {
            if above {
                println!();
            }
            println!("{name}: the recipe `{recipe}` ({})", recipes::page(recipe));
            print!("{text}");
            shown.recipes.push(recipe);
        }
    }
    if let Some((pattern, about)) = pattern {
        println!("{name}: a pattern, a tested app (`contract/reference/docs/patterns/{pattern}/app.contract`): {about}");
    }
    true
}

/// What `image "symbol:…"` takes: the roles each host draws from its own set.
fn symbol_roles() -> String {
    format!(
        "symbol: an image's source `symbol:<role>` is an icon each host draws from its own set; the roles: {}; `symbol:sf/<name>` is any SF Symbol, drawn on Apple and blank elsewhere (docs/site/pages/styles.md#icons-and-symbols)",
        exact_kernel_style::generated::SYMBOL_ROLES.join(", ")
    )
}

/// Why the compiler refuses a name the web has (`sort`, `now`, `padStart`),
/// with what to write instead; `None` for any other.
fn idiom(name: &str) -> Option<String> {
    if name == "now" {
        return Some(contract_syntax::idioms::NOW_REFUSED.into());
    }
    contract_syntax::idioms::refusal(name)
}

/// A name nothing admits: the lookups' hints, a function one edit away, what a common name
/// from elsewhere is written as, and the recipes, patterns and concepts named like it. A
/// lookup that misses can still point to the relevant guide.
fn refused(name: &str) -> String {
    let refusal = vocab::refusal(name);
    let head = format!("`{name}` is not a tag or an attribute");
    let hints = refusal.strip_prefix(&head).unwrap_or(&refusal);
    let mut out = format!(
        "`{name}` is not a tag, an attribute, a standard function, a recipe or a pattern{hints}"
    );
    if let Some(near) = functions::functions()
        .into_iter()
        .find(|f| one_edit(name, &f.name))
    {
        out += &format!("; did you mean the function `{}`?", near.name);
    }
    if let Some(means) = means(name) {
        out += &format!("; {means}");
    }
    let near = named_like(name);
    if !near.is_empty() {
        out += &format!("; try {}", near.join(", "));
    } else if means(name).is_none() {
        out += "; run `exact help` or `contract vocab` to list commands and vocabulary";
    }
    out
}

/// Names from other platforms that no entry answers to, and what is written.
const MEANS: &[(&[&str], &str)] = &[
    (
        &["checkbox", "check-box", "UISwitch"],
        "a checkbox is `input type=\"checkbox\" checked=… change=…`, an item checked off (iOS refuses it: a `button role=\"checkbox\" aria-checked=…` there); a setting on or off is a switch, the same with `switch` (`contract vocab input`, `contract vocab checklist`)",
    ),
    (
        &["switch", "Toggle"],
        "a switch is `input type=\"checkbox\" switch checked=… change=…`, a setting on or off; an item checked off is a checkbox (`contract vocab input`, `contract vocab checklist`)",
    ),
    (
        &["range", "slider", "Slider", "UISlider"],
        "a slider is `input type=\"range\" min=… max=… value=… input=…` (`contract vocab input`)",
    ),
    (
        &["strikethrough", "strike", "strike-through", "textDecorationLine"],
        "struck-through text is `text-decoration=\"line-through\"` (`contract vocab text-decoration`)",
    ),
    (
        &["picker", "Picker", "UIPickerView"],
        "a menu of values is a `select`, two to five side by side the concept `choice`, a date `input type=\"date\"`",
    ),
    (
        &["tablist", "tabbar", "tab-bar", "UITabBar", "TabView"],
        "a tab bar is the recipe `tabs`",
    ),
    (
        &["clipboard", "pasteboard", "UIPasteboard"],
        "on iOS, macOS, Android and web, `copyText(text)` copies after the action commits and requires the `clipboard.write` grant (`contract vocab copyText`)",
    ),
    (
        &[
            "Animated",
            "Reanimated",
            "LayoutAnimation",
            "withSpring",
            "withTiming",
        ],
        "transitions, keyframes, exit and layout animation are the recipe `motion`",
    ),
    (
        &["NativeModules", "TurboModule", "requireNativeModule"],
        "standard device packages live under `@exact/*` (`modules/registry/declarations/`); see the recipe `native-module`",
    ),
    (
        &["useColorScheme", "Appearance", "darkMode"],
        "colours, light and dark, are the recipe `theme`",
    ),
];

/// What a name from elsewhere is written as, from [`MEANS`]: said beside a
/// function of the same name (`range`, the slider's `type`).
fn means(name: &str) -> Option<&'static str> {
    MEANS
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map(|(_, means)| *means)
}

/// Whether the function exists only in an app with a `routes` declaration.
fn routed(f: &Function) -> bool {
    exact_plan::Stdlib::from_name(&f.name).is_some_and(contract_types::routes::needs_routes)
}

/// A function's entry: its signature, each row's call and rule, and its
/// example, then what the web's function of that name becomes.
fn function_text(f: &Function) -> String {
    let mut out = match &f.signature {
        Some(signature) => format!("{}: standard function\n  signature: {signature}\n", f.name),
        None => format!("{}: compiler intrinsic\n", f.name),
    };
    for row in &f.rows {
        out += &format!("  {}: {}\n", row.call, row.rule);
        if !row.example.is_empty() {
            out += &format!("    example: {}\n", row.example);
        }
    }
    if routed(f) {
        out += "  only in an app with a `routes` declaration\n";
    }
    if let Some(note) = idiom(&f.name) {
        out += &format!("  the web's `{}`: {note}\n", f.name);
    }
    if let Some(means) = means(&f.name) {
        out += &format!("  `{}` elsewhere: {means}\n", f.name);
    }
    out += "  contract/reference/docs/contract-grammar.md#standard-functions-and-intrinsics\n";
    out
}

/// `exactMIDI()`, a reserved source (LLP 1125 D6), and what `sent` lists:
/// the notes an app sends are listed whether or not an output is connected.
const MIDI_SOURCE: &str = "reserved source that no host supplies yet, `resource midi = exactMIDI() as shape MIDI`: `state`, `inputs` and `outputs` by Web MIDI's names, and `sent`, the last 128 messages that went out ({output, data, timeStamp}) by the runner's clock. `\"\"` is no output: a track's `output=\"\"` and `sendMIDI(\"\", …)` reach no device and need no access, and `sent` lists them with `output: \"\"`, so an activity log shows what plays with no device connected (filter on `output` for what reached one). A message to a named output that is not connected, or before access is granted, goes nowhere: `sendMIDI` and a sequence's notes drop it, the journal (`logs`) says so, and `sent` never lists it (LLP 1125 D6, D7)";

/// The two words of a dial that changes while the app runs (LLP 1172.020 E3).
const DIALS: &str = "`dial(\"hue\")` is the number of a dial that `app.forma` declares with `runtime`, in any expression; `setDial(\"hue\", value)`, an action statement, sets it within the dial's range and on a step. The colours that follow the dial change with it. Web, Linux, Android and Windows";

/// See `modules/registry/declarations/notifications.json` (LLP 1209.003 D1/D2).
const NOTIFICATIONS: &str = "On the web, Linux and Windows, on macOS with or without a local collection, and in standalone iOS and Android apps without collections, use `scheduleLocal` from `@exact/notifications` with the `notifications.deliver` grant. Pass `body` for detail and `requestPermission=true` from a button press. \
    Linux supports device-local collections and an app worker built from `app.ts`. Pass `tapUrl` to open a local route on click. A routed web reminder needs service worker notifications. On iOS, macOS, Android, Linux, Windows and the web, `notificationclick` on the root hears a tap without a route. On iOS, macOS, Linux and Windows, use `actions` for buttons on an immediate reminder. Linux takes no `placeholder`. After a Windows app ends, a click starts it again if `exact build windows` made it. On all of these hosts except the web, pass `at` in epoch milliseconds or `daily=\"08:30\"` for a reminder that comes later. It also shows after the app ends, except on Linux, where the app shows it at its next start. On all of these hosts except the web, `cancelLocal(id=...)` dismisses a reminder. On iOS, macOS and Android, `notificationSettings()` reads `authorizationStatus`, `alertSetting` and `badgeSetting` without prompting. With the same grant, `setAppBadge(count=...)` and `clearAppBadge()` write the number on the app's icon in the iOS, macOS and Linux apps that can call `scheduleLocal` and in installed web apps. iOS asks for permission at the first number. On Android, `group` bundles reminders under the one that passes `groupSummary=true`. On Linux, omit `app.ibc`, `rust.module.package`, `host.linux.updates`, `host.linux.drawing`, kept secrets and live activity calls such as `startActivity`. \
    On all of these hosts, `resource permission = notificationStatus() as shape NotificationStatus` reads permission without prompting. Ask from a press with `requestNotificationPermission()`. Linux and Windows have no prompt and return the current choice. Grant `notifications.push` for `subscribePush()`, `unsubscribePush()` and the passive `resource current = pushSubscription() as shape PushSubscription?`. Standalone iOS apps need an APNs provisioning profile. Android apps need `google-services.json` from Firebase beside app.json. \
    On the web, set `config[\"@exact/notifications\"][\"web.vapidPublicKey\"]` in app.json and subscribe from a button press. \
    In a standalone iOS app with one window, add `remote-notification` to `host.ios.backgroundModes` and grant `notifications.push`. Import `pushmessage` and `PushMessage` and write `column pushmessage=receive` on the root. `action receive(e: PushMessage)` can run before a window opens. For a silent push, `e.action` is empty and `e.data` is the payload’s data as JSON text. For a button declared in `notification_actions`, `e.action` is the button ID and `e.data` is the server’s JSON reply or `null` for HTTP 204. An unconfirmed answer runs no action. \
    With the same grant, an open page on Android or the web reads the messages that arrive through `resource alert = pushEvents() as shape PushEvent`. On the web it also gets the clicks. \
    On standalone iOS, macOS and the web, import `notificationshow` and `NotificationEvent` and write `column notificationshow=arrived` on the root component's outermost node. `action arrived(e: NotificationEvent)` runs when a reminder of this page appears while the page is visible, and reads `e.id`, `e.title`, `e.body` and `e.data`.";

/// A host command: an action statement, never a value.
fn command_text(name: &str) -> String {
    let what = match name {
        "cancelClose" => ". On macOS, `cancelClose()` declines a quit held by `beforeunload`. Use `close()` to approve it.",
        "blur" => "; `blur()` or `blur(id)` removes focus. On the web, Android and Windows, `blur(id)` does nothing while another element has the focus",
        "focus" => "; `focus(id)` focuses an element. `focus()` asks to bring the window forward. On the web this calls `window.focus()`",
        "selectText" => "; `selectText(id)` focuses a field and selects its text on every host except Windows",
        "setSelectionRange" => r#"; `setSelectionRange(id, start, end[, direction])` selects a range in a field. Focus the field first on iOS, Android and Windows. iOS refuses the direction. For a textarea caret on iOS and macOS, use equal offsets and replace the direction with `affinity="upstream"` or `affinity="downstream"` to choose a line at a soft wrap"#,
        "removeAllRanges" => "; `removeAllRanges()` clears the document selection on the web, macOS and Linux",
        "showModal" => "; `showModal(id)` opens a `dialog` and `close(id)` closes it",
        "showPopover" | "hidePopover" | "togglePopover" => "; `showPopover(id)` and `hidePopover(id)` open and close a popover on the web, iOS, Android, macOS, Windows and Linux. `togglePopover(id)` does either. On iOS, iPadOS, macOS and Windows, show and toggle take `source=\"page\", sourceRect=DOMRect(x=20, y=32, width=64, height=18)`",
        "openWindow" => "; `openWindow(location)` opens a route in a window. The app needs `routes`",
        "showPane" | "hidePane" => "; `showPane(route)` and `hidePane(route)` show and hide the list of a route with `split`",
        "copyImage" => r##"; `copyImage("#chart")` copies a picture of the mounted element with `id="chart"` on iOS and macOS. Declare `clipboard.write` in app.json"##,
        "showFile" => "; `showFile(\"app:/data/plan.pdf\", title=\"Plan.pdf\")` opens Quick Look on iOS and macOS, another app on Android and Windows, or a tab or download on the web. These native hosts need a grant such as `fs.read app:/data` in app.json, and the web gets the file from `shareFiles` in app.ts",
        "copyText" => "; declare `clipboard.write` in app.json. The foreground clipboard adapter writes the text after commit on iOS, macOS, Android and web",
        "requestMIDIAccess" | "sendMIDI" => "; no host runs the built-in MIDI yet, and no grant enables it. To read notes from a keyboard on the web and in standalone iOS, macOS and Android apps, run `exact module install midi`",
        "motion" => "; `motion(transition=\"none\")` shows every change that this action makes at once: no `transition` or `-exact-layout-transition` plays, on any element. A transition that already runs on something else goes on, and the next action plays its transitions as usual. Web and Android. `motion(\"card\", then=advance)` runs `action advance` once when the element with `id=\"card\"` has finished what this action makes it play: transitions, a finite animation, a layout change or its exit. It runs right after the action when nothing plays, and never when another action turns the motion around. Web",
        "setRangeText" => "; `setRangeText(id, text[, start, end[, selectionMode]])` replaces a range or the selection. Offsets count UTF-16 units. Modes are preserve (default), select, start and end. A change sends one input. On the web, macOS, iOS and Linux the command edits plain text or Markdown source. On the web, inputType is insertReplacementText. Only Markdown edits and web fields whose `decorations` change letters get an undo step on those hosts (LLP 1045 D1). Windows supports plain inputs and textareas with one undo step per change, and passwords without undo. Android and terminal do not support this command (LLP 1069.001)",
        "format" => "; `format(id, command[, value])` edits a `textarea markup=\"markdown\"` at its selection as one undo step, on web, iOS, macOS, Android and Linux. The commands are `bold`, `italic`, `strike`, `code`, `link` (value: the address), `heading` (value: `\"1\"` to `\"6\"`), `bullet`, `ordered`, `task`, `toggleTask`, `quote`, `codeblock`, `footnote`, `figure` (value: the address), `indent` and `outdent`. Write `\"moveBlockUp\"` or `\"moveBlockDown\"` as a literal to move the whole block at the selection of the focused field",
        "startTrace_EXPERIMENTAL" | "stopTrace_EXPERIMENTAL" => "; experimental: `startTrace_EXPERIMENTAL()` records each display-link callback from now, in any build; `stopTrace_EXPERIMENTAL()` ends the recording and puts its trace on the clipboard as JSON: on iOS each drag and glide of an element's scroller, a route's page or the document with an estimate of its hitch time ratio, and each late frame with what the main thread did in it; `stopTrace_EXPERIMENTAL(maxBytes)` copies it cut to that many bytes, the frames late the longest first, for a conversation that limits a message (a budget too small for its totals copies a note naming the size that fits them). Apple hosts (tvOS, with no clipboard, only saves the file); the web and Linux refuse it in the journal",
        "setMode" => "; `setMode(\"dark-style\", \"dim\")` sets one of the window's app modes, an axis of the app's design (`app.forma`) and one of its values; a subtree pins its own with `-exact-mode` (LLP 1121 D5)",
        "setPageZoom" => "; `setPageZoom(factor)` sets the window's page zoom, as View ▸ Zoom In does and `webContents.setZoomFactor`: CSS px per point, so the viewport, media queries, `px` and `rem` all follow (`setPageZoom(1)` is Actual Size). The Mac's own; iOS, Linux, Windows and the web refuse it in the journal (LLP 1021 §5.3.1)",
        "requestFullscreen" => ". `requestFullscreen()` shows the web page, or the window on macOS, Linux and Windows, full screen. `exactViewport().fullscreen` changes once the system has done it. On the web, call it from a press, and `requestFullscreen(id)` for one element. Bind `fullscreenchange` on that element to receive a boolean on entry and exit.",
        "exitFullscreen" => ". `exitFullscreen()` leaves full screen for the web page, its element, or the window on macOS, Linux and Windows.",
        "setWindowOpacity" => "; `setWindowOpacity(opacity[, durationMs])` sets the issuing Mac window's opacity from 0 to 1. Reduce Motion skips the fade. In shared code, guard the call with `if page.platform == \"macos\"`.",
        "setWindowAlwaysOnTop" => "; `setWindowAlwaysOnTop(flag)` switches the issuing Mac window between floating and normal levels.",
        "setWindowIgnoreMouseEvents" => "; `setWindowIgnoreMouseEvents(flag)` lets clicks pass through the issuing Mac window while true.",
        "setLocale" => ". In native apps and live standalone web pages, `setLocale(\"de\")` selects German for `t`. A native app that can save `persist` state opens in German from then on, and a web page does when local storage is available. Use `setLocale(\"\")` to follow the browser or system language again",
        "hideWindow" => "; `hideWindow()` puts the session's window away and keeps the app running, as the person's close does under `host.macos.window.keepRunning` or `host.windows.window.keepRunning`, or while a status item is placed, and as `BrowserWindow.hide`: `exactPage().visibilityState` reads `hidden` and `persisted` `true`, and bare `focus()`, a Dock click, the status item's own press or a second start on Windows shows it again as a restore (`restores`). For the menu-bar utility whose window goes once its work is done; `close()` still closes and ends the app. Where the app would not keep running (no `keepRunning`, no status item placed, a `navigate-new` app), the Mac refuses it in the journal and the checks for Windows and Linux refuse the app. Linux needs the status item, and on a desktop where no panel shows it the window stays. iOS, Android and the web refuse it in the journal (LLP 1133.025 D4, LLP 1231.000 D15, LLP 1271.005 D6 and D7)",
        "setRootFontSize" => "; `setRootFontSize(px)` sets CSS's `:root { font-size }`, the size every `rem` follows (px above 0), over the host's own; `setRootFontSize(\"125%\")` sets a percentage of the host's size that keeps following it (Dynamic Type, the browser's setting); `setRootFontSize(\"medium\")` hands it back (LLP 1069.000 D3, LLP 1121 D6)",
        _ => frames::command(name).unwrap_or(""),
    };
    format!("host command, an action statement (docs/site/pages/contract-grammar.md#host-commands){what}")
}

fn family(t: &Tag) -> &'static str {
    if t.node_type.name().starts_with("Svg") {
        "svg"
    } else {
        "html"
    }
}

fn kind(a: &AttrTarget) -> &'static str {
    match a {
        AttrTarget::Styles(_) => "style",
        AttrTarget::Prop(_) => "prop",
        AttrTarget::InvertedBoolProp(_) => "inverted-prop",
        AttrTarget::Handler(_) => "handler",
        AttrTarget::Flex => "flex",
        AttrTarget::Shorthand => "shorthand",
        AttrTarget::Surface => "surface",
        AttrTarget::MediaMetadata | AttrTarget::DataTransfer => "record",
        AttrTarget::RequiredLayout => "check",
        AttrTarget::FallbackTitle => "prop",
    }
}

fn prop_type(p: PropId) -> String {
    if p == PropId::DeferredGestureEdges {
        return "string literal".into();
    }
    if p == PropId::Atoms {
        return "a literal list of `atom` names: `atoms=\"citation mention\"`".into();
    }
    if p == PropId::AtomFaces {
        return "AtomFace[] keyed by the atom's full source text. Each record takes the named fields `source`, `label`, `icon`, `title`, `color`, `backgroundColor`, `direction` and `ariaLabel`".into();
    }
    if p == PropId::Decorations {
        return "TextDecorations(value, spans): the text the spans were computed for, and TextDecorationSpan(name, start, end) in UTF-16 offsets".into();
    }
    if p == PropId::TextReservation {
        return "list<string>".into();
    }
    format!("{:?}", tags::prop_ty(p)).to_lowercase()
}

/// What a long press (a right click) opens: the menu `contextPopover` names.
const CONTEXTMENU: &str = "a long press on iOS and Android, a right click on every other host: `contextmenu=aim(id)` notes which item it was and `contextPopover=\"<menu id>\"` names the `popover=\"auto\" role=\"menu\"` column it opens (iOS: a UIMenu over the item). See `contract vocab menu`; a test opens it with `tap \"<testId>\" contextmenu`";

/// HTML's capitalization hint, said for the fields that want other than sentences.
const AUTOCAPITALIZE: &str = "`words` for a person's name, `none` for a username or a code; unsaid is sentences (an email, URL or password field is never capitalized)";

/// LLP 1116.021 D6: `overflow-wrap=anywhere` breaks prose inside words.
const OVERFLOW_WRAP: &str = "text wraps between words by default; at a large text size give the row room (flex-wrap=\"wrap\" with a flex-basis in rem) rather than breaking words. `break-word` breaks only a word wider than its line (a pasted link); `anywhere` breaks inside any word (\"Octo/ber\"), which verify names on prose: it is for a URL or a token on a `link` or in a monospace face. `word-break` is not admitted";

const HIT_SLOP: &str = "not CSS: how far past its box a pointer still reaches the node, one to four nonnegative lengths as `padding` takes them (`hitSlop`): `-exact-hit-slop=\"8px\"` on a 28px icon button takes a tap 8px outside it. Layout, paint and accessibility never see it, and `tap <target>` still aims at the box's middle. Where boxes overlap the front one takes the pointer, slop and all; an `overflow` other than `visible` on the node or an ancestor clips it. On the web a positioned pseudo-element is the slop: it reaches from the padding edge, so a border's width comes off it, and a node that says no `position` becomes `position: relative`. An `image`, `input` or other replaced element refuses it (`lower-hit-slop`): give an image's slop to the button that holds it, and put an `input` in a `label` with its title, which hands it a tap anywhere inside (on iOS, no `range`; on Android, a checkbox or a switch only)";
const REACH_MARGIN: &str = "reach-margin on a `list virtualized=true`: how far ahead of an edge `reachstart` and `reachend` fire, a literal one or two nonnegative px or % lengths (before, after; a % is of the list's port along its axis), default one port, \"100%\". \"200%\" fires `reachend` when the last row is two ports away (LLP 1145 D4). While the list scrolls toward an end, that end's margin grows by the lead the list's window takes for the scroll, a quarter second of travel up to two ports, so a fling's edge fires as the window loads ahead for it";
/// What VoiceOver needs to move from a transcript's first message to its last.
const KEEP_MOUNTED: &str = "keep-mounted on a `list virtualized=true`: the keys of rows it keeps mounted wherever its window is, a list of up to 64 keys as the `for`'s `key=` gives them (an `option` of one too, `none` naming no row): `keep-mounted=[first(ids), ids.at(-1)]` keeps a transcript's first and last message in the accessibility tree, so VoiceOver moves from one to the other; a playing row keeps its player. A key the list does not hold is passed over; another value keeps none and says so in the journal (LLP 1010 §6.11)";
const TRANSCRIPT_END: &str = "on a `list virtualized=true`, `scroll-start=\"end\"` opens the list at its last row on iOS, Linux, Windows and the web and in standalone macOS and Android apps. On the web the list needs a height of its own. `scrollFollowEnd=true` keeps the reader at the end as rows arrive or the viewport resizes, until the reader scrolls away. See `contract vocab chat-thread` for a chat transcript. `scroll overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-start=\"end\"` opens at its trailing edge, such as a chart whose newest week comes last, and then leaves the reader where they scroll. In a right-to-left layout that is the left edge. Any other scroller opens at the offset its `scrollLeft=` and `scrollTop=` give, and moves when the value changes";

/// What reaches `navigate=`, and which tab a location lands in (LLP 1038 D8):
/// a warm deep link to another tab's route must not open over the tab the
/// app was on.
const NAVIGATE: &str = "on the navigation root: a location from outside the running app (a link, a protocol handler's or a notification's URL, the web's Back and Forward), whose action chooses the verb (LLP 1038 D8). `go` pops to the location when the selected stack holds it, selects the tab whose top it is, and otherwise pushes it on the selected tab, whatever tab declares its route. `open(nav, url)` lands in the route's declared tab, that tab's stack its declared chain. A cold launch's location is no event: it opens there, as `open` does";

const TRANSFER: &str = "DataTransfer(text=, html=, type=, data=, pictures=) or DataTransfer(files=, names=). HTML and the local type and data pair are optional. With files on macOS and iOS, add url or text to the first item. Pictures need HTML. Pictures, files and names take lists of strings. Pictures are JPEG or PNG paths below `assets/`. So are files, and on Linux, macOS and iOS also paths below `app:/data/` that app.ts can read. macOS and iOS also take files below `app:/tmp/`. On iOS, macOS and Linux, DataTransfer(type=, data=, effectAllowed=) keeps the item inside the app, and effectAllowed is \"copy\" (the default) or \"move\"";

/// What `requires=` checks, on a row of a grouped list or on a route's header.
const REQUIRES: &str = "on a row of a `list` with a grouped `listStyle`: `requires=\"value-row\"` refuses the row when it no longer has a title and a value, as direct `text` children or as the `dt` and `dd` of one `dl`. An `if` can show the value, and a view without a text can stand before the title. On a route's `header`, `requires=\"navigation-bar\"` refuses the header when iOS would draw it in the page and not as the navigation bar. On iOS and macOS, `requires=\"segmented-control\"` on a `row` with `role=\"radiogroup\"` checks for adjacent native radio buttons with one selection and a shared control size. Give each button one text label or, on macOS, one named template symbol";

/// What `metadata=` takes (LLP 1098 D1): the Media Session's record.
const METADATA: &str = "MediaMetadata(title=, artist=, album=, artwork=), each a string";

/// `border-radius` on a sheet route (ModalIOS.swift `cornerRadius(of:)`).
const SHEET_RADIUS: &str = "on iOS a sheet route's (`navigationPresentation=\"modal\"`) top-left radius is also its sheet's corner radius (`preferredCornerRadius`), which seats a large sheet flat on the bottom edge. Unsaid, the sheet is UIKit's: on iOS 26 and later rounded like the display and inset from the bottom edge, as Apple's own sheets are";
const DETENT: &str = "on a sheet route (`navigationPresentation=\"modal\"`), its resting heights; it opens at the first, the shortest, unless `navigationInitialDetent` names another: `\"45%\"` is that share of the sheet's maximum (UIKit's maximumDetentValue; `sheetAllowedDetents: [0.45]`, and `[1.0]` is `large`), so a share of the screen needs no measure. A sheet's corners are the route's `border-radius` (`sheetCornerRadius`); unsaid, a large sheet on iOS 26 and later floats inset from the bottom edge, as UIKit's does. A point height and fit-content stop at that maximum. UIKit takes detents shortest to tallest, and a point height and a share cross on some screen, so the words before large are one kind (points, or shares with medium as half), each taller than the one before. A bound value iOS cannot use is journaled (`logs`) with the route, and the sheet keeps its other detents or opens large. UIKit dialog sheets also support these heights. AppKit dialog sheets use the first height and update it when the binding changes. Percentages use the presenting window's available content height (LLP 1075.003 §9.11, §9.13 and LLP 1252 D3)";
/// LLP 1116.020 D3: a search field and a Search button in the
/// content; the bar's search field is one attribute away.
const SEARCH_TYPE: &str = "on an `input`, HTML's (`number`, `date`, `checkbox`, …); `type=\"search\"` in a route's `header` is the bar's search field, filtering as you type (iOS: UIKit's search controller; `contract vocab search`)";
/// `contract vocab color-scheme` (LLP 1034 §8): what it fixes, and the app's own scheme,
/// which is `setScheme`'s rather than the device preference `prefersColorScheme`.
const COLOR_SCHEME: &str = "`light` or `dark` fixes the node and its subtree in that scheme (`light-dark()`, platform colours, glass); left off, it follows the surrounding scheme. `normal`, `light dark` and `only` are refused, written or as a branch of a computed value. A Theme setting of Auto, Light and Dark is the app's own scheme: `setScheme(\"system\" | \"light\" | \"dark\")` in the action that chooses it (and a `mount` task, for a kept choice), which the bars, sheets and windows follow. `exactViewport().prefersColorScheme` is the system's scheme beneath `setScheme` and any subtree's, a fact to read, not one to paint by (`lower-scheme-color`)";
const APPEARANCE: &str = concat!(
    "Explicit none on a header or root tablist keeps the authored bar. On a header button it keeps only that button authored in place while the rest of the header projects. ",
    "A title button keeps its contents. An authored Back replaces UIKit Back. Search or a header tablist can opt out on that element. A tab button alone keeps its parent segmented. Tabs retain their panels and navigation stacks. Auto restores platform projection. ",
    r#"On iOS, use `appearance="-exact-wheel"` on a single-choice `select` to show its options on a wheel. Omit it for the menu. "#,
    r#"On an `input type="range"`, use "-exact-stepper" for plus and minus buttons on iOS and macOS. On iOS 26 and later, "-exact-thumbless" hides the slider thumb. Switch to "auto" to show it again at the same value. Earlier iOS versions keep the thumb."#,
);

/// Where an attribute is admitted, if not on every tag.
fn only_on(name: &str) -> Option<&'static str> {
    if name == "atoms" || name == "atomFaces" {
        return Some(
            "a Markdown `text` on the web, iOS, macOS and Android, or a `textarea` on the web, iOS, macOS and Android. Use `atoms=\"mention\"` with \
             `atom mention prefix=\"@\" role=\"none\"` to read the label inline on the web. A prefix token needs a matching \
             `atomFaces` entry. It can end at whitespace, before sentence punctuation or at the end of the text. Omit `markup` for literal text in a `textarea`. Link atoms require `markup=\"markdown\"`. \
             iOS, macOS and Android need a standalone app and `atomFaces`. \
             Other native targets refuse `atoms` and `atomFaces`.",
        );
    }
    if name == "paragraphDirs" {
        return Some("a `textarea` with `markup=\"markdown\"`: one HTML `dir` word per source line (a Markdown paragraph broken over three source lines takes three), in order, which the web, macOS and iOS draw as that line's base direction; a line past the last word takes the last, so one word sets every line. A list is bound to what the app derives from the value: a literal says one word (`lower-paragraph-dirs-literal`). Words stay with their lines through edits until the app's next words, and a line an edit adds takes the word above it. A line without a word takes the field's `direction`; `auto` is the line's first strong letter outside its syntax and atoms. Linux and Windows show the source as a plain field and ignore it. Android refuses Markdown fields (LLP 1045 D11).");
    }
    if name == "decorations" {
        return Some("paint UTF-16 ranges in a `text` on the web or in a standalone iOS or macOS app. Count the displayed text after Markdown. Each span names a `decoration` declaration (color, background-color, text-decoration-line). These hosts, Android and Linux also draw spans in a plain `textarea` or a text `input` with `value` and an `input` handler. A `textarea` also takes `font-style` and `font-weight` (LLP 1245.000)");
    }
    // `title` is every element's, HTML's tooltip; `head`'s is the document's.
    if tags::HEAD_FIELDS.contains(&name) && name != "title" {
        return Some("`head`");
    }
    vocab::CONTEXTUAL
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, on)| *on)
}

/// The rows `flex: <n>` sets.
const FLEX_ROWS: [StyleId; 3] = [StyleId::FlexGrow, StyleId::FlexShrink, StyleId::FlexBasis];

fn rows_of(name: &str, a: &AttrTarget) -> &'static [StyleId] {
    match a {
        AttrTarget::Styles(rows) => rows,
        AttrTarget::Flex => &FLEX_ROWS,
        AttrTarget::Shorthand => vocab::shorthand_rows(name),
        _ => &[],
    }
}

const GRID_TRACKS: &str = "CSS track lists: none, px, rem, %, fr, auto, min-content, max-content, named lines, fit-content(px or %), minmax(), and repeat() with a count, auto-fill or auto-fit. Lengths accept calc(), min(), max() and clamp() over px, rem and %, including in minmax() and valid repetitions. Percentages use the grid's content box in that axis; negative calculated results clamp to zero. Example: repeat(auto-fill, minmax(min(100%, 12rem), 1fr)). Calculated fit-content(), other length units (em among them), a design token (`var(--name)`) and env() are unsupported; grid-auto-columns/rows are not yet attributes.";

const TEXT_PX_WIDTH: &str = "A fixed ceiling from width or max-width (a number, px, pt, absolute calc(), or em against an authored absolute font), after min-width wins any conflict, can constrain scalable text at accessibility sizes (lower-text-px-width). Express the width and its bounds in rem (width=\"3rem\" or max-width=\"3rem\"), or let content determine the width. A minimum alone supplies no ceiling. The lint is deliberately conservative: it stays silent for unresolved classes, uncertain visibility or sizing, flex sizing that can supersede width without a fixed maximum, and minimum bounds that may grow past the ceiling. Text in absolute or fixed positioning, popovers and dialogs is checked inside that subtree, without counting against enclosing boxes. Text inherits the platform root font. Native Apple controls use the Apple control font, which can scale with Dynamic Type; web controls inherit, and Linux control defaults are fixed. An absolute font size stops scaling within that boundary; inherit and unset use the parent font even on controls. The warning checks layout boxes containing text runs or text fields, including HTML inside SVG foreignObject. It reads lowering’s parent layout, grouped-list typography and known styles. A computed width can still have a fixed maximum; computed fonts remain unknown.";

fn tag_text(t: &Tag) -> String {
    let mut text = format!("{} ({})", t.node_type.name(), family(t));
    let fixed: Vec<String> = t
        .fixed_styles
        .iter()
        .map(|(row, v)| format!("{}: {v}", row.name()))
        .chain(
            t.fixed_props
                .iter()
                .map(|(p, v)| format!("{}={v}", p.name())),
        )
        .collect();
    if !fixed.is_empty() {
        text += &format!("; sets {}", fixed.join(", "));
    }
    if let Some(p) = t.positional {
        text += &format!("; positional {}", p.name());
    }
    text
}

/// One row's codec, values and default, as one phrase.
fn row_text(row: StyleId) -> String {
    let mut text = vocab::codec(row);
    let values = vocab::authored_names(row);
    if !values.is_empty() {
        text += &format!(" {}", values.join("|"));
    }
    if let Some(default) = vocab::default(row) {
        text += &format!(", default {default}");
    }
    if !row.refused_enum_names().is_empty() {
        text += &format!("; refused: {}", row.refused_enum_names().join("|"));
    }
    text
}

/// What the schema's `hosts` column records for the rows (LLP 1159.000 D3):
/// a line an entry, hosts that share a scope and a reason together, and what
/// the absence of the others means. Nothing for rows with no entry, which is
/// no claim that every host draws them.
fn host_lines(rows: &[StyleId]) -> Vec<String> {
    let mut lines: Vec<(Vec<&str>, vocab::StyleHost)> = Vec::new();
    for entry in rows.iter().flat_map(|row| vocab::style_hosts(*row)) {
        match lines
            .iter_mut()
            .find(|(_, e)| (e.on, e.none, e.why) == (entry.on, entry.none, entry.why))
        {
            Some((hosts, _)) => {
                if !hosts.contains(&entry.host) {
                    hosts.push(entry.host);
                }
            }
            None => lines.push((vec![entry.host], entry)),
        }
    }
    let mut out: Vec<String> = lines
        .iter()
        .map(|(hosts, e)| {
            let scope = match e.on {
                Some("box") => ", on a box",
                Some(_) => ", inside an `svg`",
                None => "",
            };
            let what = if e.none { "not drawn" } else { "differs" };
            format!("{}{scope}: {what}: {}", hosts.join(", "), e.why)
        })
        .collect();
    if !out.is_empty() {
        out.push("no gap is recorded for the other hosts".into());
    }
    out
}

/// An attribute's detail lines: a style's rows (shared description once),
/// a prop's type, a handler's event.
fn attr_detail(name: &str, a: &AttrTarget) -> Vec<String> {
    match a {
        AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand => {
            let rows = rows_of(name, a);
            let names: Vec<&str> = rows.iter().map(|r| r.name()).collect();
            let texts: Vec<String> = rows.iter().map(|r| row_text(*r)).collect();
            let mut lines = vec![format!("rows {}", names.join(", "))];
            if texts.iter().all(|t| *t == texts[0]) {
                lines.push(texts[0].clone());
            } else {
                lines.extend(names.iter().zip(&texts).map(|(n, t)| format!("{n}: {t}")));
            }
            if matches!(a, AttrTarget::Flex) {
                lines.push("`flex: <n>` is CSS's `<n> 1 0%`".into());
            }
            // The roles a colour takes, listed for `contract vocab background-color`.
            if rows.iter().any(|r| vocab::takes_roles(*r)) {
                let (exact, css) = vocab::color_roles();
                lines.push(format!(
                    "roles `-exact-<role>`, a role that follows the platform and the scheme: {}",
                    exact.join(", ")
                ));
                lines.push(format!("CSS system colours, by name: {}", css.join(", ")));
            }
            if rows == [StyleId::Transition] {
                lines.push(format!(
                    "properties {}",
                    vocab::transition_properties().join(", ")
                ));
            }
            lines.extend(host_lines(rows));
            if matches!(name, "width" | "font-size") {
                lines.push(TEXT_PX_WIDTH.into());
            }
            if matches!(name, "grid-template-columns" | "grid-template-rows") {
                lines.push(GRID_TRACKS.into());
            }
            if name == "font-family" {
                lines.push("CSS family list: literal lists and literal choices work on every host; a string from state or data names installed or generic families on web, macOS, iOS and Linux. Invalid lists leave the row unset. Bundled faces use a `font` declaration".into());
            }
            if name == "appearance" {
                lines.push(APPEARANCE.into());
            }
            if name == "color-scheme" {
                lines.push(COLOR_SCHEME.into());
            }
            if name == "border-radius" {
                lines.push(SHEET_RADIUS.into());
            }
            if name == "overflow-wrap" {
                lines.push(OVERFLOW_WRAP.into());
            }
            if name.starts_with("-exact-hit-slop") {
                lines.push(HIT_SLOP.into());
            }
            if name == "transform" {
                lines.push(vocab::BOX_TRANSFORM_REFUSAL.into());
            }
            lines
        }
        AttrTarget::Prop(p) => {
            let mut line = format!("prop {}, {}", p.name(), prop_type(*p));
            if let Some(accepts) = vocab::accepts(*p) {
                line += &format!(", accepts {accepts}");
            }
            // A prop with a fixed set of names lists them.
            if p.name() == "buttonStyle" {
                line += &format!(
                    ", one of {}",
                    exact_kernel_style::generated::BUTTON_STYLES.join("|")
                );
                // LLP 1115.000 D14.5: a presentation default is the platform's, said per host.
                return vec![line, vocab::BUTTON_DEFAULT_NOTE.into()];
            }
            if name == "autocapitalize" {
                return vec![line, AUTOCAPITALIZE.into()];
            }
            if matches!(name, "scroll-start" | "scrollFollowEnd") {
                return vec![line, TRANSCRIPT_END.into()];
            }
            if name == "reach-margin" {
                return vec![line, REACH_MARGIN.into()];
            }
            if name == "keep-mounted" {
                return vec![line, KEEP_MOUNTED.into()];
            }
            if name == "accept" {
                return vec![line, contract_lower::controls::PICKER_ADMISSION.into()];
            }
            vec![line]
        }
        AttrTarget::InvertedBoolProp(p) => {
            vec![format!("prop {}, bool, set to the inverse", p.name())]
        }
        AttrTarget::Handler(event) if name == "contextmenu" => {
            vec![format!("event {event}"), CONTEXTMENU.into()]
        }
        AttrTarget::Handler(event) if name == "navigate" => {
            vec![format!("event {event}"), NAVIGATE.into()]
        }
        // The action's `moved(x, y)` signature comes before its optional `ScrollEvent`
        // parameter, so the event record is not mistaken for the action's only
        // argument.
        AttrTarget::Handler(event) => contract_types::handler_signature(name)
            .into_iter()
            .chain([format!("event {event}")])
            .collect(),
        AttrTarget::Surface => vec!["a canvas's surface binding: surface=name(args)".into()],
        AttrTarget::DataTransfer => vec![format!("record {TRANSFER}")],
        AttrTarget::RequiredLayout => vec![format!("check {REQUIRES}")],
        AttrTarget::FallbackTitle => vec!["string".into()],
        AttrTarget::MediaMetadata => vec![
            format!("record {METADATA}"),
            "props mediaTitle, mediaArtist, mediaAlbum, mediaArtwork, its fields".into(),
            "claims the media session (LLP 1098 D1)".into(),
        ],
    }
}

/// Names wrapped into indented lines.
fn wrapped(out: &mut String, names: impl IntoIterator<Item = String>) {
    let mut line = String::from(" ");
    for name in names {
        if line.len() + name.len() > 92 {
            out.push_str(line.trim_end_matches(','));
            out.push('\n');
            line = String::from(" ");
        }
        line += &format!(" {name},");
    }
    out.push_str(line.trim_end_matches(','));
    out.push('\n');
}

fn listing() -> String {
    let mut out = String::new();
    let tags = vocab::tags();
    out += &format!(
        "tags ({}): name  node (family); fixed rows and props\n",
        tags.len() + HEADINGS.len()
    );
    for (name, t) in &tags {
        out += &format!("  {name:<20} {}\n", tag_text(t));
    }
    for name in HEADINGS {
        let doc = heading_json(name).unwrap();
        out += &format!("  {name:<20} {}\n", doc["note"].as_str().unwrap());
    }
    let attrs = vocab::attrs();
    let of = |k: &'static str| attrs.iter().filter(move |(_, a)| kind(a) == k);
    out += &format!(
        "\nstyle attributes ({}): name  codec [values], default (rows, when not one of the same name)\n",
        of("style").count() + of("flex").count() + of("shorthand").count()
    );
    for (name, a) in of("style").chain(of("flex")).chain(of("shorthand")) {
        let rows = rows_of(name, a);
        let mut text = if rows.iter().all(|r| row_text(*r) == row_text(rows[0])) {
            row_text(rows[0])
        } else {
            rows.iter()
                .map(|r| format!("{}: {}", r.name(), row_text(*r)))
                .collect::<Vec<_>>()
                .join("; ")
        };
        if rows.len() > 1 || rows[0].name() != name.replace('-', "_") {
            text += &format!(
                " ({})",
                rows.iter().map(|r| r.name()).collect::<Vec<_>>().join(" ")
            );
        }
        if let Some(only) = only_on(name) {
            text += &format!("; only on {only}");
        }
        out += &format!("  {name:<28} {text}\n");
    }
    let props: Vec<_> = of("prop")
        .chain(of("inverted-prop"))
        .chain(of("surface"))
        .chain(of("record"))
        .chain(of("check"))
        .collect();
    out += &format!("\nprop attributes ({}): name  type\n", props.len());
    for (name, a) in props {
        let mut text = match a {
            AttrTarget::Prop(p) => prop_type(*p),
            AttrTarget::InvertedBoolProp(p) => format!("bool (inverse of {})", p.name()),
            AttrTarget::DataTransfer => TRANSFER.into(),
            AttrTarget::RequiredLayout => REQUIRES.into(),
            AttrTarget::FallbackTitle => "string".into(),
            AttrTarget::MediaMetadata => METADATA.into(),
            _ => "surface=name(args), on `canvas`".into(),
        };
        if let Some(only) = only_on(name) {
            text += &format!("; only on {only}");
        }
        out += &format!("  {name:<28} {text}\n");
    }
    out += &format!("\nhandlers ({}):\n", of("handler").count());
    wrapped(&mut out, of("handler").map(|(n, _)| n.to_string()));
    out += "\ncompile-time attributes: name  accepted value; rule\n";
    for a in vocab::COMPILE_ATTRS {
        out += &format!(
            "  {:<28} {}; {}; only on {}\n",
            a.name, a.accepts, a.note, a.only
        );
    }
    out += "\nrenamed (refused, with the name to write):\n";
    wrapped(
        &mut out,
        vocab::renamed().iter().map(|(n, r)| format!("{n} -> {r}")),
    );
    out += "\nHTML elements Contract spells differently:\n";
    for (name, hint) in vocab::html_tags() {
        out += &format!("  {name:<8} {hint}\n");
    }
    out += &format!(
        "\nonly on `head`: {}\nonly on some tags:\n",
        tags::HEAD_FIELDS.join(", ")
    );
    for (name, on) in vocab::CONTEXTUAL {
        out += &format!("  {name:<16} {on}\n");
    }
    out += &format!(
        "\nhost commands ({}), action statements:\n",
        HOST_COMMANDS.len()
    );
    wrapped(&mut out, HOST_COMMANDS.iter().map(|c| c.to_string()));
    let (mut standard, intrinsic): (Vec<Function>, Vec<Function>) = functions::functions()
        .into_iter()
        .partition(|f| f.signature.is_some());
    standard.sort_by_key(|f| f.name.to_lowercase());
    out += &format!(
        "\nstandard functions ({}): the roster's signature; `contract vocab <name>` gives its rules and an example\n",
        standard.len()
    );
    for f in &standard {
        out += &format!("  {}\n", f.signature.as_deref().unwrap_or_default());
    }
    out += "\ncompiler intrinsics:\n";
    wrapped(&mut out, intrinsic.into_iter().map(|f| f.name));
    out += &format!(
        "\nopen sets:\n  {}\n  {}\n",
        vocab::MODULE_NOTE,
        vocab::DATA_NOTE
    );
    let concepts = concepts::concepts();
    out += &format!(
        "\nconcepts ({}): `contract vocab <name>` answers with the whole idiom, its code and its recipe\n",
        concepts.len()
    );
    for c in &concepts {
        out += &format!("  {:<10} {}\n", c.name, c.title);
    }
    out
}
