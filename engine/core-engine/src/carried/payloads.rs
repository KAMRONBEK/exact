//! The text payloads of native views, hatches and keyboard events.
use super::*;

#[cfg(exact_native)]
const ARRANGEMENTS: bool = cfg!(any(not(exact_core_product), exact_arrangement));

#[cfg(exact_native)]
pub(in super::super) fn controller_child(scene: &exact_scene::Snapshot, node: u32) -> bool {
    if node == 0 {
        return false;
    }
    let arranged = ARRANGEMENTS
        && scene.parent(node).is_some_and(|id| {
            scene
                .row::<exact_scene::NativeViewData>(id)
                .is_some_and(|(_, p)| p.starts_with("arranged-panes\0"))
                && scene.item(id).is_some_and(|item| {
                    item.children.len() == 2
                        && item.children.iter().all(|&c| {
                            scene
                                .item(c)
                                .is_some_and(|r| r.node.kind == exact_scene::Kind::Scroll as u32)
                        })
                })
        });
    arranged
        || scene
            .rows::<exact_scene::ChromeItem>()
            .values()
            .any(|(item, _)| item.results == node)
}

/// Read `<native-view>` module tag and serialized props JSON packed as `"{tag}\0{props_json}"` (`LLP 1024`).
#[cfg(exact_native)]
pub(in super::super) fn native_view_payload(
    kind: exact_scene::Kind,
    properties: &Properties,
) -> Option<String> {
    if kind != exact_scene::Kind::NativeView {
        if !ARRANGEMENTS || kind != exact_scene::Kind::Box {
            return None;
        }
        let set = properties.carried()?;
        let hatch = column_text(set.as_ref(), PropId::Hatch)?;
        let data = column_text(set.as_ref(), PropId::Dataset);
        if *hatch == "navigation-bar" {
            return data?.with_str(|dataset| Some(format!("navigation-bar\0{dataset}")));
        }
        if *hatch != "arranged-panes" {
            return None;
        }
        let panes = |dataset: &str| {
            exact_core_plan::presentation::uses_native_panes(dataset)
                .then(|| format!("arranged-panes\0{dataset}"))
        };
        return data.map_or_else(|| panes("{}"), |data| data.with_str(panes));
    }
    let set = properties.carried()?;
    let tag = column_text(set.as_ref(), PropId::NativeViewModuleName)?
        .try_string()
        .ok()?;
    if tag.is_empty() {
        return None;
    }
    let props =
        column_text(set.as_ref(), PropId::NativeViewProps).and_then(|s| s.try_string().ok());
    Some(format!("{tag}\0{}", props.as_deref().unwrap_or("{}")))
}

/// Read a declared UIKit element hatch and its serialized dataset JSON packed as
/// `"{hatch}\0{dataset_json}"` (`LLP 1075.003.000`).
#[cfg(all(exact_native, exact_hatches))]
pub(in super::super) fn hatch_payload(
    kind: exact_scene::Kind,
    properties: &Properties,
    plan: &exact_plan::Plan,
    uikit: bool,
) -> Option<String> {
    if !uikit || kind == exact_scene::Kind::NativeView {
        return None;
    }
    let set = properties.carried()?;
    let hatch = column_text(set.as_ref(), PropId::Hatch)?;
    if *hatch == "arranged-panes" {
        return None;
    }
    let ios = exact_plan::Plan::hatch_platform_bit("ios");
    let declared = hatch.with_str(|word| {
        !word.is_empty()
            && plan
                .hatches
                .iter()
                .any(|h| plan.str(h.word) == word && (h.platforms & ios) != 0)
    });
    if !declared {
        return None;
    }
    let tag = hatch.try_string().ok()?;
    let props = column_text(set.as_ref(), PropId::Dataset).and_then(|s| s.try_string().ok());
    Some(format!("{tag}\0{}", props.as_deref().unwrap_or("{}")))
}

/// The terminal supplies a decoded chord. Only the native wire format uses
/// line feeds to separate the chord from the other fields.
#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(in super::super) fn keyboard_event<'a>(
    chord: &'a str,
    native: Option<(&str, bool, bool)>,
) -> (&'a str, exact_plan::Value) {
    let (mut shift, mut ctrl, mut alt, mut meta) = (false, false, false, false);
    let mut rest = chord;
    while let Some((name, key)) = rest.split_once('+').filter(|(_, k)| !k.is_empty()) {
        match name {
            "Shift" => shift = true,
            "Control" => ctrl = true,
            "Alt" => alt = true,
            "Meta" => meta = true,
            _ => break,
        }
        rest = key;
    }
    if native.is_none() && rest == "Space" {
        rest = " ";
    }
    let record = keyboard_record(rest, [shift, ctrl, alt, meta], native.unwrap_or_default());
    (rest, record)
}

#[cfg(any(exact_native, not(exact_core_no_std)))]
pub(in super::super) fn keyboard_record(
    key: &str,
    [shift, ctrl, alt, meta]: [bool; 4],
    (code, repeat, is_composing): (&str, bool, bool),
) -> exact_plan::Value {
    use exact_plan::Value;
    Value::record(vec![
        Value::str(key),
        Value::Bool(shift),
        Value::Bool(ctrl),
        Value::Bool(alt),
        Value::Bool(meta),
        Value::str(code),
        Value::Bool(repeat),
        Value::Bool(is_composing),
    ])
}

/// Parse the wire keyboard record (`chord[\ncode\nrepeat[\nisComposing]]`).
#[cfg(exact_native)]
pub(in super::super) fn parse_keyboard_event(payload: &str) -> Option<(String, exact_plan::Value)> {
    let mut lines = payload.split('\n');
    let chord = lines.next().filter(|s| !s.is_empty())?;
    let (mut code, mut repeat, mut is_composing) = ("", false, false);
    if let Some(c) = lines.next() {
        if !c.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        code = c;
        let flag = |line: Option<&str>| match line? {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
        repeat = flag(lines.next())?;
        if let Some(comp) = lines.next() {
            is_composing = flag(Some(comp))?;
        }
        if lines.next().is_some() {
            return None;
        }
    }
    let (key, record) = keyboard_event(chord, Some((code, repeat, is_composing)));
    Some((key.to_owned(), record))
}
