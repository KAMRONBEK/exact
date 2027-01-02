//! The text payloads of native views, video posters, hatches and keyboard events.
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
                .is_some_and(|(_, payload)| payload.starts_with("arranged-panes\0"))
        });
    arranged
        || scene
            .rows::<exact_scene::ChromeItem>()
            .values()
            .any(|(item, _)| item.results == node)
}

/// Read `<native-view>` module tag and serialized props JSON packed as `"{tag}\0{props_json}"` (`LLP 1024`).
#[cfg(exact_native)]
pub(in super::super) fn native_view_payload<const SELECT: u32>(
    sites: &crate::publication::Sites<SELECT>,
    core: &exact_core::CoreSession,
    kind: exact_scene::Kind,
    row: &TextNode,
) -> Option<String> {
    let properties = &row.properties;
    if kind != exact_scene::Kind::NativeView {
        if !ARRANGEMENTS || kind != exact_scene::Kind::Box {
            return None;
        }
        let set = properties.carried()?;
        let hatch = column_text(set.as_ref(), PropId::Hatch)?;
        if !hatch.with_str(|word| sites.plan.handles_hatch(word, "ios")) {
            return None;
        }
        let data = column_text(set.as_ref(), PropId::Dataset);
        if *hatch == "navigation-bar" {
            return data?.with_str(|dataset| Some(format!("navigation-bar\0{dataset}")));
        }
        if *hatch != "arranged-panes" {
            return None;
        }
        // An image can project as a box when the product omits image support.
        // Decide from the authored types before passing the pair to UIKit.
        let children = core.reader().child_order(row.id);
        if children.len() != 2 {
            return None;
        }
        let pane = |index| {
            let (kind, site) = sites.site(core, children.get(index)?)?;
            match kind {
                exact_scene::Kind::Scroll => Some(kind),
                exact_scene::Kind::Box if site.node_type == NodeType::View as u8 => Some(kind),
                _ => None,
            }
        };
        pane(0)?;
        let second = pane(1)?;
        let panes = |dataset: &str| {
            (exact_core_plan::presentation::uses_native_panes(dataset)
                && (second == exact_scene::Kind::Scroll
                    || !exact_core_plan::presentation::fits_secondary_pane(dataset)))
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

/// Takes the lock keys that are on, which a host names before the chord for an app that reads
/// them.
#[cfg(exact_native)]
pub(in super::super) fn split_locks(mut value: &str) -> (u8, &str) {
    let mut locks = 0;
    if exact_core_plan::EVENT_FACTS {
        for (name, bit) in [
            ("CapsLock+", exact_core_plan::CAPS_LOCK),
            ("NumLock+", exact_core_plan::NUM_LOCK),
        ] {
            if let Some(rest) = value.strip_prefix(name) {
                (locks, value) = (locks | bit, rest);
            }
        }
    }
    (locks, value)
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

/// The keyboard record of a release, which a host marks with a last line `up`.
#[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
pub(in super::super) fn released_key(payload: &str) -> Option<&str> {
    payload.strip_suffix("\nup")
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

/// A poster is an image of its video's node, so the host loads and keeps it as any other.
#[cfg(all(exact_native, exact_canvas_images, exact_video_poster))]
pub(in super::super) fn publish_poster(
    sides: &mut exact_scene::Sides,
    node: u32,
    properties: &Properties,
    fit: u32,
) -> Result<(), exact_core::CoreFault> {
    let Some(set) = properties.carried() else {
        return Ok(());
    };
    let Some(source) = column_text(set.as_ref(), PropId::Poster) else {
        return Ok(());
    };
    let source = source.try_string()?;
    if source.is_empty() {
        return Ok(());
    }
    let remote = source.starts_with("https://") || source.starts_with("http://");
    crate::publication::insert(
        sides,
        exact_scene::ImageSource::new(node, u32::from(!remote)),
        source,
    );
    if let Some(style) =
        exact_scene::ImageStyle::for_image(node, fit, 0, None, 0, Default::default())
    {
        crate::publication::side(sides, style);
    }
    Ok(())
}

/// The rows of the scroll and image attributes that a phone's product selects by its plan.
#[cfg(any(
    exact_scroll_zoom,
    exact_image_fade,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
pub(in super::super) fn publish_optional(
    sides: &mut exact_scene::Sides,
    node: u32,
    kind: exact_scene::Kind,
    set: &dyn Set,
    _reports_zoom: impl FnOnce() -> bool,
) -> Result<(), exact_core::CoreFault> {
    use crate::publication::{insert, side};
    #[cfg(any(
        exact_scroll_zoom,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    if let Some(max) =
        super::number(set, PropId::MaxZoom).filter(|_| kind == exact_scene::Kind::Scroll)
    {
        let max = max.clamp(1., f32::MAX as f64);
        side(
            sides,
            exact_scene::ScrollZoom::new(
                node,
                max as f32,
                super::number(set, PropId::InitialZoom)
                    .unwrap_or(1.)
                    .clamp(1., max) as f32,
                super::number(set, PropId::ZoomCenterX)
                    .unwrap_or(0.5)
                    .clamp(0., 1.) as f32,
                super::number(set, PropId::ZoomCenterY)
                    .unwrap_or(0.5)
                    .clamp(0., 1.) as f32,
                u32::from(_reports_zoom()),
            ),
        );
    }
    #[cfg(any(
        exact_image_fade,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    {
        let fade = super::number(set, PropId::FadeDuration).map_or(0., |ms| ms.max(0.) as f32);
        let source = column_text(set, PropId::ImagePlaceholder)
            .map(|text| text.try_string())
            .transpose()?
            .unwrap_or_default();
        if fade > 0. || !source.is_empty() {
            insert(sides, exact_scene::ImageStandIn::new(node, fade), source);
        }
    }
    Ok(())
}
