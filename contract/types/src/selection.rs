//! The positional event payloads shared with the runner: `select`'s
//! (LLP 1045 D6), a file input's `change` (LLP 1069.002 D3), the
//! pointer's (LLP 1056 §3 stage 3), `key`'s and `keyup`'s optional `KeyboardEvent`,
//! `scroll`'s optional `ScrollEvent`, `reorderdrop`'s optional
//! `ReorderEvent` (LLP 1094 D2), and the `InputEvent` of `input`, `change`
//! and a text field's `select`, with the
//! `setSelectionRange` command's arguments, and the media session's
//! two (LLP 1098 D1, D2).
use super::{err, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Component, Expr, File, Node, Span, TypeExpr};
use std::sync::atomic::{AtomicBool, Ordering};

/// HTML's range replacement, with the field's id first (LLP 1069.001).
pub(super) fn range_text_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    let types: Vec<Ty> = args
        .iter()
        .map(|a| infer(a, scope, shapes))
        .collect::<Result<_, _>>()?;
    let fits = match types.as_slice() {
        [id, text] | [id, text, Ty::Number, Ty::Number] => id.is_string() && text.is_string(),
        [id, text, Ty::Number, Ty::Number, mode] => {
            id.is_string() && text.is_string() && mode.is_string()
        }
        _ => false,
    };
    if fits {
        return Ok(());
    }
    err(
        "type-set-range-text",
        "`setRangeText(id, text[, start, end[, selectionMode]])`: the field's id and replacement strings, optional UTF-16 offsets, and optionally `select`, `start`, `end` or `preserve` (default)",
        span,
    )
}

/// `setSelectionRange("id", start, end[, direction][, then=action(values)])`: HTML's method, its
/// field named first by `id`. `then=` runs once with what the field has selected.
pub(super) fn selection_range_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    const ID: &str = "type-set-selection-range";
    let usage = || {
        err(
            ID,
            r#"Use `setSelectionRange("id", start, end)` with UTF-16 offsets. An optional direction is `"forward"`, `"backward"` or `"none"`. For a textarea caret on iOS and macOS, give equal offsets and use `affinity="upstream"` or `affinity="downstream"` in place of the direction. Put `then=action` last."#,
            span,
        )
    };
    let args = match args {
        [args @ .., Expr::NamedArg(name, value, at)] if name == "then" => {
            crate::checks::commands::then_option(ID, value, *at, scope, shapes)?;
            args
        }
        _ => args,
    };
    let args = match args {
        [positional @ .., Expr::NamedArg(name, side, at)] if name == "affinity" => {
            if positional.len() != 3
                || matches!(positional, [_, Expr::Number(a, _), Expr::Number(b, _)] if a != b)
                || matches!(side.as_ref(), Expr::Str(s, _) if !matches!(s.as_str(), "upstream" | "downstream"))
                || !infer(side, scope, shapes)?.is_string()
            {
                return err(
                    ID,
                    r#"Use `affinity="upstream"` or `affinity="downstream"` with equal offsets and no direction. Omit affinity for automatic placement."#,
                    *at,
                );
            }
            positional
        }
        _ => args,
    };
    if args.iter().any(|a| matches!(a, Expr::NamedArg(..))) {
        return usage();
    }
    let types: Vec<Ty> = args
        .iter()
        .map(|a| infer(a, scope, shapes))
        .collect::<Result<_, _>>()?;
    if matches!(types.as_slice(), [id, Ty::Number, Ty::Number] if id.is_string())
        || matches!(types.as_slice(), [id, Ty::Number, Ty::Number, direction] if id.is_string() && direction.is_string())
    {
        return Ok(());
    }
    usage()
}

/// The DOM event record a handler's event offers its action as an optional
/// last parameter, after whatever the event always carries (`key`'s name):
/// the action takes it by declaring one more parameter, or leaves it. One
/// rule for every such event:
/// analysis counts it (`contract_analyze::handler_arity`), the view's
/// handlers type it here, the runner appends it (`Event::record`), and the
/// JS target passes it as a trailing argument a shorter action ignores.
pub fn event_record(attr: &str) -> Option<&'static str> {
    match attr {
        // A `contextmenu` is DOM's `PointerEvent` too (UI Events): where the secondary click
        // was.
        "pointerdowncapture" | "pointerdown" | "pointerup" | "pointercancel" | "pointermove"
        | "contextmenu" => Some("PointerEvent"),
        "dblclick" => Some("TapEvent"),
        "panrelease" => Some("PanEvent"),
        "hover" => Some("HoverEvent"),
        "wheel" => Some("WheelEvent"),
        "drop" | "dragenter" | "dragover" | "dragleave" | "dragend" => Some("DragEvent"),
        "atompress" => Some("AtomEvent"),
        "keydown" | "key" | "keycapture" | "keyup" => Some("KeyboardEvent"),
        "scroll" => Some("ScrollEvent"),
        "keyboardgeometrychange" => Some("KeyboardGeometryEvent"),
        // A scroll drag's release, as UIKit's `scrollViewWillEndDragging` gives it (:value`).
        "scrolldragend" => Some("ScrollDragEvent"),
        "scrollsnapchange" => Some("SnapEvent"),
        "toggle" => Some("ToggleEvent"),
        // @ref LLP 1115.000 D5.5 — the history swipe the host tracks.
        "historyswipe" => Some("HistorySwipeEvent"),
        "press" | "selectionpress" => Some("MouseEvent"),
        // An image's `load` (`contract_syntax::typed_event`).
        "imageload" => Some("ImageLoadEvent"),
        "copy" | "cut" | "paste" => Some("ClipboardEvent"),
        "selectionchange" => Some("Selection"),
        // The target as HTML's `input` and `change` leave it: its value, checked state and selection.
        "input" | "change" | "beforeinput" | "fieldselection" => Some("InputEvent"),
        "compositionstart" | "compositionend" => Some("CompositionEvent"),
        "focus" | "blur" | "focusin" | "focusout" => Some("FocusEvent"),
        "resize" => Some("DOMRectReadOnly"),
        "intersect" => Some("IntersectionObserverEntry"),
        "reorderdrop" => Some("ReorderEvent"),
        // @ref LLP 1125 D8 — Web MIDI's `MIDIMessageEvent`, with the input,
        // runner time and the transport's beat.
        "midimessage" => Some("MIDIMessageEvent"),
        // @ref LLP 1098 D2 — the Media Session's actions, as
        // `setActionHandler` hands them.
        "seekbackward" | "seekforward" | "seekto" | "previoustrack" | "nexttrack" | "stop" => {
            Some("MediaSessionActionDetails")
        }
        // @ref LLP 1020.002 D2 — what an iframe's guest shows, seen from
        // outside; `framenavigate` is an iframe's `navigate`
        // (`contract_syntax::typed_event`).
        "framenavigate" | "currententrychange" | "navigatesuccess" | "navigateerror" => {
            Some("FrameNavigation")
        }
        // An iframe's `message` with `messageOrigins`.
        "framemessage" => Some("FrameMessage"),
        // @ref LLP 1020.002 D5 — a guest's request for a window, by Chrome's `<webview>`
        // event and disposition names; and a download it started, by `DownloadItem` states.
        "newwindow" => Some("FrameNewWindow"),
        "download" => Some("FrameDownload"),
        // @ref LLP 1020.002 D7 — the answer to `captureScreenshot`: the file
        // and its size, or why there is none.
        "capture" => Some("FrameCapture"),
        // @ref LLP 1020.002 D9 — an agent-controlled frame's dialog, by WebDriver
        // BiDi's `browsingContext.userPromptOpened`.
        "userpromptopened" => Some("FrameUserPrompt"),
        _ => None,
    }
}

/// Whether `attr` can hand its action a `record` ([`event_record`]). A field's selection can
/// come as a `TextRange`, which `commitTextRange` takes back (LLP 1258.001 D3.2).
pub fn event_hands(attr: &str, record: &str) -> bool {
    event_record(attr) == Some(record) || alternate_event_record(attr) == Some(record)
}

/// A second record that an action can request by type.
pub fn alternate_event_record(attr: &str) -> Option<&'static str> {
    match attr {
        "hover" => Some("PointerEvent"),
        "fieldselection" | "selectionpress" => Some(exact_plan::TEXT_RANGE),
        _ => None,
    }
}

pub(super) fn declare(file: &File, shapes: &mut Shapes) {
    // @ref LLP 1020.002 D2 — the Navigation API's names for what an iframe's
    // guest shows; the runner's `FrameNavigation::value` is in this order.
    shapes.map.insert(
        "FrameNavigation".into(),
        vec![
            ("url".into(), Ty::String),
            ("destination".into(), Ty::String),
            ("navigationId".into(), Ty::Number),
            ("navigationType".into(), Ty::String),
            ("title".into(), Ty::String),
            ("icons".into(), Ty::List(Box::new(Ty::String))),
            ("canGoBack".into(), Ty::Bool),
            ("canGoForward".into(), Ty::Bool),
            ("loading".into(), Ty::Bool),
            ("partitioned".into(), Ty::Bool),
            ("controller".into(), Ty::String),
            ("error".into(), Ty::String),
            ("message".into(), Ty::String),
            ("recovering".into(), Ty::Bool),
        ],
    );
    // The engine's `input::frames::message` builds it in this order.
    shapes.map.insert(
        "FrameMessage".into(),
        ["data", "origin", "id"]
            .map(|f| (f.into(), Ty::String))
            .to_vec(),
    );
    // @ref LLP 1020.002 D7 — the runner's `frame_navigation::other` builds it
    // in this order: the `app:/` path the command named, the PNG's size in
    // pixels, and on failure a DOMException name and the platform's words.
    shapes.map.insert(
        "FrameCapture".into(),
        vec![
            ("path".into(), Ty::String),
            ("width".into(), Ty::Number),
            ("height".into(), Ty::Number),
            ("error".into(), Ty::String),
            ("message".into(), Ty::String),
        ],
    );
    // @ref LLP 1020.002 D9 — the runner's `frame_navigation::other` builds it
    // in this order: BiDi's `userPromptOpened` fields.
    shapes.map.insert(
        "FrameUserPrompt".into(),
        vec![
            ("type".into(), Ty::String),
            ("message".into(), Ty::String),
            ("defaultValue".into(), Ty::String),
        ],
    );
    // @ref LLP 1020.002 D7 — Geometry's `DOMRect`, by its constructor's fields:
    // what `getBoundingClientRect()` gives, and a capture's `clip=`.
    shapes.map.insert(
        "DOMRect".into(),
        ["x", "y", "width", "height"]
            .map(|f| (f.into(), Ty::Number))
            .to_vec(),
    );
    // @ref LLP 1020.002 D5 — the runner's `frame_navigation::new_window` and
    // `download` build these in this order.
    shapes.map.insert(
        "FrameNewWindow".into(),
        vec![
            ("url".into(), Ty::String),
            ("disposition".into(), Ty::String),
        ],
    );
    shapes.map.insert(
        "FrameDownload".into(),
        vec![
            ("url".into(), Ty::String),
            ("suggestedFilename".into(), Ty::String),
            ("state".into(), Ty::String),
            ("path".into(), Ty::String),
        ],
    );
    // `exact_runner::midi`'s order (LLP 1125 D8): the input's `id`, the
    // message's bytes, when it arrived in runner time, and the transport's
    // beat then (−1 while stopped).
    shapes.map.insert(
        "MIDIMessageEvent".into(),
        vec![
            ("input".into(), Ty::String),
            ("data".into(), Ty::List(Box::new(Ty::Number))),
            ("timeStamp".into(), Ty::Number),
            ("beat".into(), Ty::Number),
        ],
    );
    shapes.map.insert(
        "IntersectionObserverEntry".into(),
        vec![
            ("isIntersecting".into(), Ty::Bool),
            ("intersectionRatio".into(), Ty::Number),
        ],
    );
    shapes.map.insert(
        "FocusEvent".into(),
        vec![
            ("target".into(), Ty::String),
            ("relatedTarget".into(), Ty::Option(Box::new(Ty::String))),
            ("within".into(), Ty::Bool),
        ],
    );
    shapes.map.insert(
        "ToggleEvent".into(),
        vec![
            ("oldState".into(), Ty::String),
            ("newState".into(), Ty::String),
        ],
    );
    // @ref LLP 1115.000 D5.5 — the runner's `HistorySwipe::value` builds it
    // in this order: AppKit's phase of the swipe it tracks, the way it would
    // step, its `gestureAmount` along that way, and where the pointer was
    // as it began, in the viewport.
    shapes.map.insert(
        "HistorySwipeEvent".into(),
        vec![
            ("phase".into(), Ty::String),
            ("direction".into(), Ty::String),
            ("amount".into(), Ty::Number),
            ("clientX".into(), Ty::Number),
            ("clientY".into(), Ty::Number),
        ],
    );
    // The engine builds it in this order: the release velocity, in CSS pixels per millisecond
    // and signed as `scrollLeft` and `scrollTop` grow, then the offsets where the scroller stops,
    // where the host knows them, then whether it still moves after the release.
    let target = || Ty::Option(Box::new(Ty::Number));
    shapes.map.insert(
        "ScrollDragEvent".into(),
        vec![
            ("velocityX".into(), Ty::Number),
            ("velocityY".into(), Ty::Number),
            ("targetLeft".into(), target()),
            ("targetTop".into(), target()),
            ("settling".into(), Ty::Bool),
        ],
    );
    // The snapped element's authored `id`, empty without one as the DOM's is, and the key of the
    // innermost loop row around it.
    shapes.map.insert(
        "SnapTarget".into(),
        vec![
            ("id".into(), Ty::String),
            ("key".into(), Ty::Option(Box::new(Ty::String))),
        ],
    );
    let snapped = || Ty::Option(Box::new(Ty::Record("SnapTarget".into())));
    shapes.map.insert(
        "SnapEvent".into(),
        vec![
            ("snapTargetBlock".into(), snapped()),
            ("snapTargetInline".into(), snapped()),
        ],
    );
    shapes.map.insert(
        "MarkdownSelection".into(),
        vec![
            ("formats".into(), Ty::String),
            ("mixed".into(), Ty::Bool),
            ("link".into(), Ty::String),
            ("unavailable".into(), Ty::String),
            // The selected atom's source when the selection is exactly one
            // atom, else "" (LLP 1045.000 D3).
            ("atom".into(), Ty::String),
        ],
    );
    // What a `key` or `keyup` handler's action hears after the key when it
    // takes one more parameter, in the order `exact_runner::KeyboardEvent`
    // writes it: the DOM's `KeyboardEvent` fields by their names, then the physical key (`code`: `KeyB`, `Digit1`,
    // `MetaLeft`, whatever the layout types there; "" where the host cannot
    // tell) and whether a keydown is the platform's auto-repeat (`repeat`), then whether it came while an input method composed text
    // (`isComposing`, false where the host hands handlers no composing key).
    shapes.map.insert(
        "KeyboardEvent".into(),
        vec![
            ("key".into(), Ty::String),
            ("shiftKey".into(), Ty::Bool),
            ("ctrlKey".into(), Ty::Bool),
            ("altKey".into(), Ty::Bool),
            ("metaKey".into(), Ty::Bool),
            ("code".into(), Ty::String),
            ("repeat".into(), Ty::Bool),
            ("isComposing".into(), Ty::Bool),
        ],
    );
    add_optional(shapes, "KeyboardEvent");
    shapes
        .map
        .insert("CompositionEvent".into(), vec![("data".into(), Ty::String)]);
    // What `input` and `change` hand an action that takes one more
    // parameter, and a text field's `select` its payload: the target's own fields as the event fires, by the
    // DOM's names, as `ScrollEvent` carries the scroller's — its `value`
    // (a checkbox's or a radio's `value`, `on` when it has none), whether it
    // is `checked`, and a text field's selection in UTF-16 units with its
    // direction (`forward`, `backward` or `none`); a control that has no
    // text selection reports 0, 0 and `none`. In the order
    // `exact_runner::Event::record` writes it.
    shapes.map.insert(
        "InputEvent".into(),
        vec![
            ("value".into(), Ty::String),
            ("checked".into(), Ty::Bool),
            ("selectionStart".into(), Ty::Number),
            ("selectionEnd".into(), Ty::Number),
            ("selectionDirection".into(), Ty::String),
            ("inputType".into(), Ty::String),
            ("data".into(), Ty::Option(Box::new(Ty::String))),
            ("cancelable".into(), Ty::Bool),
            ("isComposing".into(), Ty::Bool),
            ("selectionAffinity".into(), Ty::String),
        ],
    );
    // Reuse the package record when imported. A reader alone needs no clipboard grant.
    let fields = ["data", "text", "type"];
    let item = match file.shapes.iter().find(|s| s.name == "ClipboardItem") {
        Some(shape)
            if shape.fields.len() == fields.len()
                && shape.fields.iter().zip(fields).all(|(f, name)| {
                    f.name == name && matches!(&f.ty, TypeExpr::Named(t, _) if t == "string")
                }) =>
        {
            "ClipboardItem"
        }
        _ => {
            shapes.map.insert(
                "@ClipboardItem".into(),
                fields.map(|name| (name.into(), Ty::String)).into(),
            );
            "@ClipboardItem"
        }
    };
    // Paste carries plain text and the same records as a file input. Copy and cut
    // start empty because the action provides the contents with `copyText`.
    // `html` is `getData("text/html")`. It stays last: lowering leaves it out
    // of an app that does not read it.
    shapes.map.insert(
        "ClipboardEvent".into(),
        vec![
            ("text".into(), Ty::String),
            (
                "files".into(),
                Ty::List(Box::new(Ty::Record("Picked".into()))),
            ),
            (
                "items".into(),
                Ty::BoundedList(Box::new(Ty::Record(item.into())), 256),
            ),
            ("html".into(), Ty::Option(Box::new(Ty::String))),
        ],
    );
    // The part of the reader's selection inside one `text`, what `selectionchange` hands its
    // action, in the order `exact_runner::Event::SelectionChange` writes it: the selected
    // text (DOM `Range.toString()`) and its UTF-16 start and end in the node's own text, as
    // written, followed by viewport rectangle snapshots. Nothing selected there is "" with
    // equal offsets and no rectangles.
    shapes.map.insert(
        "Selection".into(),
        vec![
            ("text".into(), Ty::String),
            ("start".into(), Ty::Number),
            ("end".into(), Ty::Number),
            (
                "rects".into(),
                Ty::List(Box::new(Ty::Record("Geometry".into()))),
            ),
        ],
    );
    // DOM's `PointerEvent`, the subset every host measures, in the order
    // `exact_runner::PointerEvent` writes it: the point from the node's
    // content box, the button that changed and the buttons' bits (3 and 8
    // back, 4 and 16 forward), the pressure, the device, its id, the point
    // from the viewport (`frame()`'s space, LLP 1094 D11), and the modifiers
    // held (a `MouseEvent`'s). `OPTIONAL_EVENT_FIELDS` come last: lowering leaves out the ones that the
    // app does not read.
    shapes.map.insert(
        "PointerEvent".into(),
        vec![
            ("offsetX".into(), Ty::Number),
            ("offsetY".into(), Ty::Number),
            ("button".into(), Ty::Number),
            ("buttons".into(), Ty::Number),
            ("pressure".into(), Ty::Number),
            ("pointerType".into(), Ty::String),
            ("pointerId".into(), Ty::Number),
            ("clientX".into(), Ty::Number),
            ("clientY".into(), Ty::Number),
            ("shiftKey".into(), Ty::Bool),
            ("ctrlKey".into(), Ty::Bool),
            ("altKey".into(), Ty::Bool),
            ("metaKey".into(), Ty::Bool),
            (PRIMARY_FIELD.into(), Ty::Bool),
        ],
    );
    let declared = |name: &str| {
        file.shapes.iter().any(|s| s.name == name) || file.enums.iter().any(|e| e.name == name)
    };
    if !declared(CHARACTER_RANGE) {
        // The character under the pointer in a `text`: UTF-16 offsets of the grapheme cluster in
        // the written string, end exclusive, as `Selection` counts them.
        shapes.map.insert(
            CHARACTER_RANGE.into(),
            vec![("start".into(), Ty::Number), ("end".into(), Ty::Number)],
        );
        let range = Ty::Option(Box::new(Ty::Record(CHARACTER_RANGE.into())));
        let pointer = shapes.map.get_mut("PointerEvent").expect("declared above");
        pointer.push((CHARACTER_FIELD.into(), range));
    }
    if !declared("PointerSample") {
        shapes.map.insert(
            "PointerSample".into(),
            ["offsetX", "offsetY", "timeStamp"]
                .map(|f| (f.into(), Ty::Number))
                .into(),
        );
        let pointer = shapes.map.get_mut("PointerEvent").expect("declared above");
        pointer.push((
            "samples".into(),
            Ty::List(Box::new(Ty::Record("PointerSample".into()))),
        ));
    }
    add_optional(shapes, "PointerEvent");
    // What a `reorderdrop` action hears after the row's key and the key it
    // lands before, when it takes one more parameter (LLP 1094 D2): the
    // source list's `id` and the target's, SortableJS's `from` and `to`.
    // Within one list they are equal.
    shapes.map.insert(
        "ReorderEvent".into(),
        vec![
            ("from".into(), Ty::String),
            ("to".into(), Ty::String),
            ("dropEffect".into(), Ty::String),
        ],
    );
    shapes.map.insert(
        "ListActionEvent".into(),
        vec![("keys".into(), Ty::List(Box::new(Ty::String)))],
    );
    // Press carries the viewport point and click count in Core's field order (LLP 1190 C10).
    shapes.map.insert(
        "MouseEvent".into(),
        vec![
            ("shiftKey".into(), Ty::Bool),
            ("ctrlKey".into(), Ty::Bool),
            ("altKey".into(), Ty::Bool),
            ("metaKey".into(), Ty::Bool),
            ("clientX".into(), Ty::Number),
            ("clientY".into(), Ty::Number),
            ("detail".into(), Ty::Number),
            ("offsetX".into(), Ty::Number),
            ("offsetY".into(), Ty::Number),
        ],
    );
    add_optional(shapes, "MouseEvent");
    // DOM's `WheelEvent`, in the order `exact_runner::WheelEvent` writes it: the point from
    // the node's content box, the deltas, `deltaMode` (0 pixels, 1 lines, 2 pages) and the
    // modifiers; a trackpad's pinch is a wheel with `ctrlKey`, as browsers deliver one.
    let modifiers = ["shiftKey", "ctrlKey", "altKey", "metaKey"].map(|f| (f.into(), Ty::Bool));
    shapes.map.insert(
        "WheelEvent".into(),
        ["offsetX", "offsetY", "deltaX", "deltaY", "deltaMode"]
            .map(|f| (f.into(), Ty::Number))
            .into_iter()
            .chain(modifiers.clone())
            .chain([("phase".into(), Ty::String), ("momentum".into(), Ty::Bool)])
            .collect(),
    );
    shapes.map.insert(
        "DragDataItem".into(),
        vec![
            ("index".into(), Ty::Number),
            ("type".into(), Ty::String),
            ("data".into(), Ty::String),
        ],
    );
    // DOM's `DragEvent`. A `drop` of files has the record a file input hands for each file.
    // A `dragenter` or `dragleave` has none: the DOM protects a drag's files until it drops.
    shapes.map.insert(
        "DragEvent".into(),
        [
            ("offsetX".into(), Ty::Number),
            ("offsetY".into(), Ty::Number),
            (
                "files".into(),
                Ty::List(Box::new(Ty::Record("Picked".into()))),
            ),
        ]
        .into_iter()
        .chain(modifiers)
        .chain([
            ("clientX".into(), Ty::Number),
            ("clientY".into(), Ty::Number),
            ("types".into(), Ty::List(Box::new(Ty::String))),
            (
                "items".into(),
                Ty::List(Box::new(Ty::Record("DragDataItem".into()))),
            ),
            // DOM's `dataTransfer.dropEffect`: what the drag does here, or did at its end.
            ("dropEffect".into(), Ty::String),
        ])
        .collect(),
    );
    shapes.map.insert(
        "KeyboardGeometryEvent".into(),
        vec![("height".into(), Ty::Number)],
    );
    // What a `scroll` handler's action hears after the offsets when it takes
    // one more parameter, in the order `exact_runner::ScrollEvent` writes it:
    // the scroller's own `Element` fields as the event fires, so "at the
    // end" is the web's `scrollHeight - scrollTop - clientHeight`.
    shapes.map.insert(
        "ScrollEvent".into(),
        [
            "scrollLeft",
            "scrollTop",
            "scrollWidth",
            "scrollHeight",
            "clientWidth",
            "clientHeight",
        ]
        .map(|f| (f.into(), Ty::Number))
        .into_iter()
        .chain([
            ("firstVisibleKey".into(), Ty::Option(Box::new(Ty::String))),
            ("firstVisibleOffset".into(), Ty::Number),
        ])
        .collect(),
    );
    // What a `resize` handler's action hears after the content box's width
    // and height when it takes one more parameter, in the order
    // `exact_runner::ResizeRect` writes it: ResizeObserverEntry's
    // `contentRect`, DOM's `DOMRectReadOnly` (x and y are the padding's left
    // and top, the content box's place in the padding box).
    shapes.map.insert(
        "DOMRectReadOnly".into(),
        [
            "x", "y", "width", "height", "top", "right", "bottom", "left",
        ]
        .map(|f| (f.into(), Ty::Number))
        .to_vec(),
    );
    // @ref LLP 1098 D1 — the Media Session's `MediaMetadata`, by its
    // constructor's name and fields: the one compiler shape an app builds
    // (`records::COMPILER_RECORDS`), on `audio` or `video`'s `metadata=`.
    // `artwork` is one image's source, not a list of `MediaImage`s.
    shapes.map.insert(
        "MediaMetadata".into(),
        ["title", "artist", "album", "artwork"]
            .map(|f| (f.into(), Ty::String))
            .to_vec(),
    );
    // @ref LLP 1098 D2 — `MediaSessionActionDetails`, what a media session
    // action hears, in the order `exact_runner`'s `media_session` writes it:
    // the action's name, the seek's offset (the platform's, else the
    // element's own), `seekto`'s time and whether it is a fast seek.
    shapes.map.insert(
        "MediaSessionActionDetails".into(),
        vec![
            ("action".into(), Ty::String),
            ("seekOffset".into(), Ty::Number),
            ("seekTime".into(), Ty::Number),
            ("fastSeek".into(), Ty::Bool),
        ],
    );
    // One picked file, in the order `exact_runner::Picked` writes it: the
    // `app:/tmp/picked/…` path, the original name, the MIME type and size
    // of what is at the path, and for media the pixel size (orientation
    // applied) and a video's duration in seconds, `none` when unread.
    let maybe = || Ty::Option(Box::new(Ty::Number));
    shapes.map.insert(
        "Picked".into(),
        vec![
            ("path".into(), Ty::String),
            ("name".into(), Ty::String),
            ("type".into(), Ty::String),
            ("size".into(), Ty::Number),
            ("width".into(), maybe()),
            ("height".into(), maybe()),
            ("duration".into(), maybe()),
            (RELATIVE_PATH.into(), Ty::String),
        ],
    );
}

/// Whether a load handler on an image in the expanded view takes its dimensions.
pub fn takes_image_load_size(root: &Component) -> bool {
    takes_record(std::slice::from_ref(root), "load", 0, Some("image"))
}

/// Whether a handler of `event` takes its record after `scalars` other values. In an app where no
/// action names that record, one that names the event's second record does not count.
fn takes_record(components: &[Component], event: &str, scalars: usize, only: Option<&str>) -> bool {
    let mut params = components
        .iter()
        .flat_map(|c| c.actions.iter().flat_map(|a| &a.params));
    let names = |ty: &Option<TypeExpr>| matches!(ty, Some(TypeExpr::Named(name, _)) if event_record(event) == Some(name.as_str()));
    let other = alternate_event_record(event).filter(|_| !params.any(|p| names(&p.ty)));
    let named = |ty: Option<&TypeExpr>| match ty {
        Some(TypeExpr::Named(name, _)) => other != Some(name.as_str()),
        _ => true,
    };
    components.iter().any(|c| {
        Node::walk(&c.view).any(|node| {
            let Node::Element { tag, attrs, .. } = node else { return false };
            if only.is_some_and(|expected| tag != expected) {
                return false;
            }
            attrs.iter().any(|a| {
                if a.name != event {
                    return false;
                }
                let (name, bound) = match &a.value {
                    Expr::Ident(name, _) => (name, 0),
                    Expr::Call(name, args, _) => (name, args.len()),
                    _ => return false,
                };
                if let Some(action) = c.actions.iter().find(|action| action.name == *name) {
                    return action.params.len() == bound + scalars + 1
                        && named(action.params.last().and_then(|p| p.ty.as_ref()));
                }
                c.props.iter().any(|p| p.name == *name &&
                    matches!(&p.ty, Some(TypeExpr::Action(Some(params), _)) if params.len() == bound + scalars + 1 && named(params.last())))
            })
        })
    })
}

const PICTURE: &str = "Image";

fn declares_picture(ty: &TypeExpr) -> bool {
    match ty {
        TypeExpr::Named(name, _) => name == PICTURE,
        TypeExpr::Option(t, _) | TypeExpr::List(t, _) | TypeExpr::BoundedList(t, ..) => {
            declares_picture(t)
        }
        _ => false,
    }
}

impl Shapes {
    /// Whether `ty` is the built-in `Image`, and not an app's own type of that name.
    pub fn is_picture(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Record(name) if name == PICTURE) && !self.declared.contains(PICTURE)
    }
}

const CHARACTER_RANGE: &str = "CharacterRange";
const CHARACTER_FIELD: &str = "characterRange";
const PRIMARY_FIELD: &str = "isPrimary";
/// The event fields that only an app that reads them has, in the order of each record.
/// `getModifierState` of a lock key is one field for each name (`contract_syntax`'s parser).
pub const OPTIONAL_EVENT_FIELDS: [&str; 22] = [
    "ClipboardEvent.items",
    "PointerEvent.isPrimary",
    "PointerEvent.characterRange",
    "PointerEvent.samples",
    "KeyboardEvent.target",
    "KeyboardEvent.defaultPrevented",
    r#"KeyboardEvent.getModifierState("CapsLock")"#,
    r#"KeyboardEvent.getModifierState("NumLock")"#,
    "MouseEvent.pointerType",
    "MouseEvent.target",
    "MouseEvent.defaultPrevented",
    "MouseEvent.isTrusted",
    r#"MouseEvent.getModifierState("CapsLock")"#,
    r#"MouseEvent.getModifierState("NumLock")"#,
    "PointerEvent.target",
    "PointerEvent.width",
    "PointerEvent.height",
    "PointerEvent.movementX",
    "PointerEvent.movementY",
    r#"PointerEvent.getModifierState("CapsLock")"#,
    r#"PointerEvent.getModifierState("NumLock")"#,
    r#"PointerEvent.getModifierState("ScrollLock")"#,
];

/// Declare the optional fields of `record` after the ones it has.
fn add_optional(shapes: &mut Shapes, record: &str) {
    let fields = shapes.map.get_mut(record).expect("declared above");
    for name in OPTIONAL_EVENT_FIELDS {
        let (shape, field) = name.split_once('.').expect("a record and its field");
        if shape != record || [PRIMARY_FIELD, CHARACTER_FIELD, "samples"].contains(&field) {
            continue;
        }
        let ty = match field {
            "target" | "pointerType" => Ty::String,
            "width" | "height" | "movementX" | "movementY" => Ty::Number,
            _ => Ty::Bool,
        };
        fields.push((field.into(), ty));
    }
}

/// The field of a pointer event that takes a measurement of the text.
pub(super) fn is_character(shape: &str, field: &str) -> bool {
    shape == "PointerEvent" && field == CHARACTER_FIELD
}

/// The place in [`OPTIONAL_EVENT_FIELDS`] of a field of an event.
pub fn optional_field(shape: &str, field: &str) -> Option<usize> {
    // Every read of a record comes here, and few are of an event.
    if !matches!(
        shape,
        "KeyboardEvent" | "MouseEvent" | "PointerEvent" | "ClipboardEvent"
    ) {
        return None;
    }
    OPTIONAL_EVENT_FIELDS
        .iter()
        .position(|name| name.split_once('.') == Some((shape, field)))
}

/// The path of a picked file from the folder that the person chose, empty for any other file. It
/// comes last: lowering leaves it out of an app that neither names it nor takes a folder.
const RELATIVE_PATH: &str = "relativePath";

/// Whether `Picked(…)` may leave out `field`, which is then empty.
pub fn defaults_to_empty(shape: &str, field: &str) -> bool {
    shape == "Picked" && field == RELATIVE_PATH
}

pub(super) fn name_path(shapes: &Shapes, shape: &str, field: &str) {
    if defaults_to_empty(shape, field) {
        shapes.keeps_paths.store(true, Ordering::Relaxed);
    }
}

/// Without a read the event has no such field, so the plan needs nothing new of a host.
pub(super) fn drop_unread_fields(shapes: &mut Shapes) {
    if !shapes.keeps_paths.load(Ordering::Relaxed) {
        if let Some(fields) = shapes.map.get_mut("Picked") {
            fields.retain(|(name, _)| !defaults_to_empty("Picked", name));
        }
    }
    let reads = shapes.reads_optional.clone();
    for (name, read) in OPTIONAL_EVENT_FIELDS.iter().zip(reads.iter()) {
        let (shape, field) = name.split_once('.').expect("a record and its field");
        if !read.load(Ordering::Relaxed) {
            if let Some(fields) = shapes.map.get_mut(shape) {
                fields.retain(|(name, _)| name != field);
            }
        }
    }
}

/// The fields of the built-in clock record that cost an app something only when it reads them.
const CLOCK_EXTRAS: [(&str, Ty); 2] = [("firstDayOfWeek", Ty::Number), ("direction", Ty::String)];

/// One mark for each of [`CLOCK_EXTRAS`].
pub(crate) type ClockReads = [AtomicBool; CLOCK_EXTRAS.len()];

pub(super) fn read_clock(shapes: &Shapes, shape: &str, field: &str) {
    let Some(reads) = shapes.reads_clock.as_ref().filter(|_| shape == "ExactTime") else {
        return;
    };
    if let Some(i) = CLOCK_EXTRAS.iter().position(|(name, _)| *name == field) {
        reads[i].store(true, Ordering::Relaxed);
    }
}

/// Without a read the clock has no such field, as with [`drop_unread_fields`].
pub(super) fn drop_unread_clock(shapes: &mut Shapes) {
    let Some(reads) = &shapes.reads_clock else {
        return;
    };
    if let Some(fields) = shapes.map.get_mut("ExactTime") {
        for ((extra, _), read) in CLOCK_EXTRAS.iter().zip(reads.iter()) {
            if !read.load(Ordering::Relaxed) {
                fields.retain(|(name, _)| name != extra);
            }
        }
    }
}

/// Built-in host resource shapes (`LLP 1259.004`), registered after authored `file.shapes` so
/// user declarations shadow cleanly without hitting `type-duplicate-shape`.
pub(super) fn declare_host_shapes(file: &File, shapes: &mut Shapes) {
    for (event, scalars, record, fields) in [
        ("dblclick", 0, "TapEvent", &["offsetX", "offsetY"][..]),
        // The order of `GestureCommitKind::PanRelease`'s wire payload.
        ("panrelease", 2, "PanEvent", &["dx", "dy", "clause"]),
        // The box under the pointer, from the viewport as `clientX` is, and DOM's `pointerType`.
        (
            "hover",
            1,
            "HoverEvent",
            &["x", "y", "width", "height", "pointerType"],
        ),
        // The image's own `naturalWidth` and `naturalHeight`, in CSS pixels.
        (
            "load",
            0,
            "ImageLoadEvent",
            &["naturalWidth", "naturalHeight"],
        ),
    ] {
        if !shapes.map.contains_key(record)
            && !shapes.tagged_enums.contains_key(record)
            && takes_record(&file.components, event, scalars, None)
        {
            let fields = fields.iter().map(|&field| {
                let text = field == "pointerType";
                (field.into(), if text { Ty::String } else { Ty::Number })
            });
            shapes.map.insert(record.into(), fields.collect());
        }
    }
    // A declared source that answers `Image` replies with a picture's bytes.
    if (file.sources.iter()).any(|s| declares_picture(&s.shape))
        && !shapes.tagged_enums.contains_key(PICTURE)
    {
        shapes.map.entry(PICTURE.into()).or_insert_with(|| {
            vec![
                ("src".into(), Ty::String),
                ("width".into(), Ty::Number),
                ("height".into(), Ty::Number),
            ]
        });
    }
    shapes.map.entry("ExactTime".into()).or_insert_with(|| {
        shapes.reads_clock = Some(Default::default());
        let mut fields = vec![
            ("epochAtZero".into(), Ty::Number),
            ("utcOffset".into(), Ty::Number),
            ("locale".into(), Ty::String),
            ("formatLocale".into(), Ty::String),
            ("resolvedLocale".into(), Ty::String),
            ("timeZone".into(), Ty::String),
            ("seed".into(), Ty::Number),
        ];
        fields.extend(CLOCK_EXTRAS.map(|(name, ty)| (name.into(), ty)));
        fields
    });
    shapes.map.entry("ExactAccount".into()).or_insert_with(|| {
        vec![
            ("state".into(), Ty::String),
            ("subject".into(), Ty::String),
            ("error".into(), Ty::String),
        ]
    });
}

/// HTML's popover methods, with an explicit source element for opening.
pub(super) fn popover_args(
    name: &str,
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    let valid = match args {
        [id] => infer(id, scope, shapes)?.is_string(),
        [id, Expr::NamedArg(option, source, _), tail @ ..]
            if name != "hidePopover" && option == "source" =>
        {
            infer(id, scope, shapes)?.is_string()
                && infer(source, scope, shapes)?.is_string()
                && match tail {
                    [] => true,
                    [Expr::NamedArg(a, start, _), Expr::NamedArg(b, end, _)]
                        if name == "showPopover"
                            && matches!(
                                (a.as_str(), b.as_str()),
                                ("selectionStart", "selectionEnd")
                                    | ("selectionEnd", "selectionStart")
                            ) =>
                    {
                        let (start, end) = if a == "selectionStart" {
                            (start, end)
                        } else {
                            (end, start)
                        };
                        let offset = |e: &Expr| match e {
                            Expr::Number(n, _) => {
                                n.fract() == 0. && (0.0..=u32::MAX as f64).contains(n)
                            }
                            Expr::Unary(contract_syntax::UnOp::Neg, n, _) => {
                                !matches!(n.as_ref(), Expr::Number(..))
                            }
                            _ => true,
                        };
                        matches!(source.as_ref(), Expr::Str(id, _) if !id.is_empty())
                            && infer(start, scope, shapes)? == Ty::Number
                            && infer(end, scope, shapes)? == Ty::Number
                            && offset(start)
                            && offset(end)
                            && !matches!((start.as_ref(), end.as_ref()), (Expr::Number(a, _), Expr::Number(b, _)) if a > b)
                    }
                    [Expr::NamedArg(key, rect, _)] if key == "sourceRect" => {
                        super::frame_commands::is_dom_rect(infer(rect, scope, shapes)?)
                    }
                    _ => false,
                }
        }
        _ => false,
    };
    if valid {
        return Ok(());
    }
    err(
        "type-popover-command",
        r#"Use showPopover("definition"), togglePopover("definition") or hidePopover("definition"). To point at part of a source, use showPopover("definition", source="page", sourceRect=DOMRect(x=20, y=32, width=64, height=18)). Both showPopover and togglePopover accept source= alone or with sourceRect=. For a plain text editor, use showPopover("reading", source="sentence", selectionStart=start, selectionEnd=end) with integer UTF-16 offsets 0 <= start <= end <= text length. Equal offsets point at the caret on Windows, and iOS and macOS need start < end."#,
        span,
    )
}
