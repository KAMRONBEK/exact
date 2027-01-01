//! The vocabulary as JSON: one name's entry, or everything.

use super::{
    concepts, entry, event, family, frames, hosts, idiom, kind, means, only_on, prop_type, recipes,
    refusal, routed, rows_of, Concept, Entry, APPEARANCE, AUTOCAPITALIZE, COLOR_SCHEME,
    CONTEXTMENU, DETENT, GRID_TRACKS, KEEP_MOUNTED, METADATA, NAVIGATE, OVERFLOW_WRAP,
    REACH_MARGIN, REQUIRES, SEARCH_TYPE, SHEET_RADIUS, TEXT_PX_WIDTH, TRANSCRIPT_END, TRANSFER,
};
use contract::functions::{self, Function};
use contract_lower::tags::{self, AttrTarget, Tag};
use contract_lower::vocab;
use contract_syntax::HOST_COMMANDS;
use exact_kernel_style::{PropId, StyleId};
use serde_json::{json, Value};

/// One name as JSON, and whether it was known.
pub(super) fn one_json(name: &str) -> (Value, bool) {
    if let Some(e) = event(name) {
        let fields: Vec<Value> = e
            .fields
            .iter()
            .map(|(f, t)| json!({ "name": f, "type": t }))
            .collect();
        let handlers: Vec<Value> = e
            .handlers
            .iter()
            .map(|(h, calls)| json!({ "name": h, "calls": calls }))
            .collect();
        return (
            json!({ "name": name, "event": { "fields": fields, "handlers": handlers } }),
            true,
        );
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
        return (json!({ "name": name, "refused": refusal(name) }), false);
    };
    let mut doc = json!({ "name": name });
    if let Some(tag) = tag {
        doc["tag"] = tag;
    }
    if name == "symbol" {
        doc["roles"] = exact_kernel_style::generated::SYMBOL_ROLES.to_vec().into();
    }
    if let Some(attr) = attr {
        doc["attribute"] = attr;
    }
    if !value_of.is_empty() {
        doc["valueOf"] = value_of.into();
    }
    if let Some(open) = open {
        doc["note"] = open.into();
    }
    if let Some(command) = command {
        doc["command"] = command.into();
        refused_by(&mut doc, hosts::of_command(name));
    }
    if let Some(f) = &function {
        doc["function"] = function_json(f);
    }
    if let Some(p) = part {
        doc["part"] =
            json!({ "module": p.module, "props": p.props, "about": p.about, "call": p.call });
    }
    if let Some(c) = concept {
        // A name the web has and Contract refuses (`every`) says so beside it.
        if function.is_none() {
            if let Some(note) = idiom(name) {
                doc["refusal"] = note.into();
            }
        }
        doc["concept"] = concept_json(&c);
    }
    if let Some((recipe, text)) = recipe {
        doc["recipe"] = json!({ "name": recipe, "path": recipes::page(recipe), "text": text });
    }
    if let Some((pattern, about)) = pattern {
        doc["pattern"] = json!({ "name": pattern, "about": about, "write": format!("contract/reference/docs/patterns/{pattern}/app.contract") });
    }
    (doc, true)
}

fn concept_json(c: &Concept) -> Value {
    json!({
        "name": c.name,
        "title": c.title,
        "names": c.names,
        "answer": c.answer,
        "contract": c.contract(),
    })
}

fn function_json(f: &Function) -> Value {
    let mut doc = json!({
        "name": f.name,
        "kind": if f.signature.is_some() { "standard function" } else { "intrinsic" },
        "signature": f.signature,
        "rules": f.rows.iter().map(|r| json!({"call": r.call, "rule": r.rule, "example": r.example})).collect::<Vec<_>>(),
    });
    if let Some(note) = idiom(&f.name) {
        doc["note"] = note.into();
    }
    if let Some(means) = means(&f.name) {
        doc["means"] = means.into();
    }
    if routed(f) {
        doc["routes"] = true.into();
    }
    refused_by(&mut doc, hosts::of_function(&f.name));
    doc
}

fn refused_by(doc: &mut Value, hosts: Vec<&str>) {
    if !hosts.is_empty() {
        doc["refusedBy"] = hosts.into();
    }
}

fn row_json(row: StyleId) -> Value {
    let mut doc = json!({
        "row": row.name(),
        "codec": vocab::codec(row),
        "values": vocab::authored_names(row),
        "default": vocab::default(row),
    });
    // LLP 1043.000 §3 D1: keywords the wire keeps and the compiler refuses.
    if !row.refused_enum_names().is_empty() {
        doc["refused"] = row.refused_enum_names().into();
    }
    // Only a row with entries has the key: none recorded is not "every host draws it".
    let hosts = vocab::style_hosts(row);
    if !hosts.is_empty() {
        doc["hosts"] = hosts
            .iter()
            .map(|e| json!({ "host": e.host, "on": e.on, "fidelity": if e.none { "none" } else { "best-effort" }, "why": e.why }))
            .collect();
    }
    doc
}

pub(super) fn tag_json(name: &str, t: &Tag) -> Value {
    let mut doc = json!({
        "name": name,
        "node": t.node_type.name(),
        "family": family(t),
        "fixedStyles": t.fixed_styles.iter().map(|(row, v)| json!({"row": row.name(), "value": v})).collect::<Vec<_>>(),
        "fixedProps": t.fixed_props.iter().map(|(p, v)| json!({"prop": p.name(), "value": v})).collect::<Vec<_>>(),
        "positional": t.positional.map(PropId::name),
    });
    if let Some(note) = vocab::tag_note(name) {
        doc["note"] = note.into();
    }
    doc
}

// LLP 1116.017 D1: the parser consumes these before the tag lookup.
pub(super) const HEADINGS: &[&str] = &["h1", "h2", "h3", "h4", "h5", "h6"];

pub(super) fn heading_json(name: &str) -> Option<Value> {
    let level = HEADINGS.iter().position(|n| *n == name)? + 1;
    let mut doc = tag_json(name, &tags::tag("text").unwrap());
    doc["fixedProps"] = json!([
        { "prop": PropId::AccessibilityRole.name(), "value": "heading" },
        { "prop": PropId::AccessibilityHeadingLevel.name(), "value": level.to_string() },
    ]);
    doc["note"] = format!("a heading of level {level}: `{name} \"Title\"` is `text \"Title\" role=\"heading\" aria-level={level}`; a level the app computes is written that way").into();
    Some(doc)
}

pub(super) fn compile_attr_json(a: &vocab::CompileAttr) -> Value {
    json!({
        "name": a.name,
        "kind": "compile-time",
        "accepts": a.accepts,
        "only": a.only,
        "note": a.note,
    })
}

pub(super) fn attr_json(name: &str, a: &AttrTarget) -> Value {
    let mut doc = json!({ "name": name, "kind": kind(a) });
    match a {
        AttrTarget::Styles(_) | AttrTarget::Flex | AttrTarget::Shorthand => {
            doc["rows"] = rows_of(name, a).iter().map(|r| row_json(*r)).collect();
            if rows_of(name, a).iter().any(|r| vocab::takes_roles(*r)) {
                let (exact, css) = vocab::color_roles();
                doc["roles"] = json!({ "exact": exact, "css": css });
            }
        }
        AttrTarget::Prop(p) | AttrTarget::InvertedBoolProp(p) => {
            doc["prop"] = p.name().into();
            doc["type"] = prop_type(*p).into();
            if let Some(accepts) = vocab::accepts(*p) {
                doc["accepts"] = accepts.into();
            }
        }
        AttrTarget::Handler(event) => {
            doc["event"] = (*event).into();
            if let Some(calls) = contract_types::handler_signature(name) {
                doc["calls"] = calls.into();
                // The same signature as data: what its action declares, then optionally its record.
                doc["params"] = contract_types::handler_parameters(name, None)
                    .iter()
                    .map(|(name, ty)| json!({ "name": name, "type": ty }))
                    .collect();
                if let Some(record) = contract_types::event_record(name) {
                    doc["record"] = record.into();
                }
            }
            if name == "contextmenu" {
                doc["note"] = CONTEXTMENU.into();
            }
            if name == "navigate" {
                doc["note"] = NAVIGATE.into();
            }
        }
        AttrTarget::Surface => {}
        AttrTarget::DataTransfer => {
            doc["type"] = TRANSFER.into();
            let mut props = vocab::TRANSFER_FIELDS.map(|(_, p)| p.name()).to_vec();
            props.dedup();
            doc["props"] = json!(props);
        }
        AttrTarget::RequiredLayout => {
            doc["type"] = "\"value-row\" | \"navigation-bar\" | \"segmented-control\"".into();
            doc["note"] = REQUIRES.into();
        }
        AttrTarget::FallbackTitle => doc["type"] = "string".into(),
        AttrTarget::MediaMetadata => {
            doc["type"] = METADATA.into();
            doc["props"] = json!(["mediaTitle", "mediaArtist", "mediaAlbum", "mediaArtwork"]);
        }
    }
    if let Some(only) = only_on(name) {
        doc["only"] = only.into();
    }
    refused_by(&mut doc, hosts::of_attribute(name, a));
    if let Some(note) = frames::note(name).or_else(|| vocab::host_note(name)) {
        let key = if doc.get("note").is_some() {
            "iframe"
        } else {
            "note"
        };
        doc[key] = note.into();
    }
    if name == "type" {
        doc["note"] = SEARCH_TYPE.into();
    }
    if name == "autocapitalize" {
        doc["note"] = AUTOCAPITALIZE.into();
    }
    if matches!(name, "scroll-start" | "scrollFollowEnd") {
        doc["note"] = TRANSCRIPT_END.into();
    }
    if name == "reach-margin" {
        doc["note"] = REACH_MARGIN.into();
    }
    if name == "keep-mounted" {
        doc["note"] = KEEP_MOUNTED.into();
    }
    if name == "accept" {
        doc["note"] = contract_lower::controls::PICKER_ADMISSION.into();
    }
    if matches!(name, "width" | "font-size") {
        doc["note"] = TEXT_PX_WIDTH.into();
    }
    if matches!(name, "grid-template-columns" | "grid-template-rows") {
        doc["note"] = GRID_TRACKS.into();
    }
    if name == "buttonStyle" {
        doc["values"] = exact_kernel_style::generated::BUTTON_STYLES.into();
        doc["note"] = vocab::BUTTON_DEFAULT_NOTE.into();
    }
    if name == "appearance" {
        doc["note"] = APPEARANCE.into();
    }
    if name == "color-scheme" {
        doc["note"] = COLOR_SCHEME.into();
    }
    if name == "navigationDetent" {
        doc["note"] = DETENT.into();
    }
    if name == "border-radius" {
        doc["note"] = SHEET_RADIUS.into();
    }
    if name == "overflow-wrap" {
        doc["note"] = OVERFLOW_WRAP.into();
    }
    if name == "transform" {
        doc["note"] = vocab::BOX_TRANSFORM_REFUSAL.into();
    }
    if matches!(name, "reachstart" | "reachend") {
        doc["note"] = vocab::collection_edge_refusal(name).into();
    }
    doc
}

pub(super) fn everything() -> Value {
    json!({
        "tags": vocab::tags().iter().map(|(n, t)| tag_json(n, t))
            .chain(HEADINGS.iter().filter_map(|n| heading_json(n))).collect::<Vec<_>>(),
        "attributes": vocab::attrs().iter().map(|(n, a)| attr_json(n, a))
            .chain(vocab::COMPILE_ATTRS.iter().map(compile_attr_json)).collect::<Vec<_>>(),
        "renamed": vocab::renamed().iter().map(|(n, r)| json!({"name": n, "use": r})).collect::<Vec<_>>(),
        "html": vocab::html_tags().iter().map(|(n, h)| json!({"name": n, "hint": h})).collect::<Vec<_>>(),
        "head": tags::HEAD_FIELDS,
        "contextual": vocab::CONTEXTUAL.iter().map(|(n, on)| json!({"name": n, "only": on})).collect::<Vec<_>>(),
        "commands": HOST_COMMANDS,
        "functions": functions::functions().iter().map(function_json).collect::<Vec<_>>(),
        "concepts": concepts::concepts().iter().map(concept_json).collect::<Vec<_>>(),
        "notes": { "modules": vocab::MODULE_NOTE, "data": vocab::DATA_NOTE },
    })
}
