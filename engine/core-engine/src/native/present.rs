//! The scene rows of a field, a press and a presentation.
use super::*;

pub(in super::super) fn field(
    sides: &mut Sides,
    node: u32,
    margins: [f32; 2],
    site: Site,
    control: Option<&str>,
    source: &TextNode,
    linked: Option<NativeTables>,
    _plan: &Plan,
) -> Result<(), String> {
    use exact_scene::{field_capitalization, field_content, field_keyboard, field_returnkey};
    let raw_ty = control.unwrap_or("text").to_ascii_lowercase();
    let is_textarea = source
        .properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "textarea");
    let ty = if is_textarea { "text" } else { raw_ty.as_str() };
    let special = matches!(ty, "email" | "url" | "password");
    let (keyboard, content, returnkey) = match ty {
        _ if is_textarea => ("text", "on", "enter"),
        "email" => ("email", "email", "done"),
        "password" => ("text", "current-password", "done"),
        "search" => ("search", "on", "search"),
        _ => (ty, "on", "done"),
    };
    let keyboard = field_keyboard(keyboard).or_else(|_| field_keyboard("text"))?;
    let [light, dark] = site.placeholder_colour.unwrap_or_default();
    let mut row = FieldHints {
        node,
        capitalization: field_capitalization(if special { "none" } else { "sentences" })?,
        keyboard,
        returnkey: field_returnkey(returnkey)?,
        content: field_content(content)?,
        correction_off: special.into(),
        search: u32::from(ty == "search"),
        secure: u32::from(ty == "password"),
        editor_events: u32::from((is_textarea || Site::SELECTION) && site.selection_change)
            | (u32::from(site.composition_end) << 1)
            | (u32::from(site.paste) << 2)
            | (u32::from(site.composition_start) << 3),
        content_sizing: site.content_sizing.into(),
        coloured: site.placeholder_colour.is_some().into(),
        light,
        dark,
        scroll_margin_top: margins[0],
        scroll_margin_bottom: margins[1],
        ..FieldHints::default()
    };
    #[cfg(all(
        exact_selection_events,
        not(any(exact_host_appkit, exact_android_canvas)),
        any(not(exact_core_product), exact_composition)
    ))]
    if exact_core_plan::native_tables::takes_input_record(
        _plan,
        &_plan.node(exact_plan::NodesId(site.declaration)),
    ) {
        row.editor_events |= 1 << 16;
    }
    #[cfg(any(not(exact_core_product), exact_inline_cancel))]
    if row.search != 0
        && exact_core_plan::handles(
            _plan,
            &_plan.node(exact_plan::NodesId(site.declaration)),
            EventKind::Cancel,
        )
    {
        row.editor_events |= 256;
    }
    if let Some(read) = linked.and_then(|rows| rows.field) {
        read(&source.properties, ty, &mut row)?;
    }
    #[cfg(all(target_os = "ios", any(not(exact_core_product), exact_number_field)))]
    if ty == "number" {
        let props = source.properties.carried();
        let set = props.as_deref();
        if set
            .and_then(|s| crate::carried::column_text(s, PropId::InputMode))
            .is_none()
        {
            row.keyboard = field_keyboard("decimal")?;
            if set
                .and_then(|s| crate::carried::range_number(s, PropId::Min))
                .is_none_or(|min| min < 0.)
            {
                row.editor_events |= 64;
            }
        }
    }
    let placeholder = source
        .properties
        .owned(StringProperty::Placeholder)
        .map_err(|e| format!("{e:?}"))?
        .unwrap_or_default();
    insert(sides, row, placeholder);
    Ok(())
}

pub(in super::super) fn press_feedback(
    sides: &mut Sides,
    node: u32,
    flags: u32,
    paint: Option<&PaintInputs<'_>>,
) {
    if flags & (exact_scene::flag::PRESSABLE | exact_scene::flag::EDITABLE) != 0 {
        if let Some(cue) = paint.map(|p| p.press_haptic).filter(|&cue| cue != 0) {
            side(sides, exact_scene::PressCue::new(node, cue));
        }
    }
}

pub(in super::super) fn present<const SELECT: u32>(
    core: &exact_core_plan::paint::Reader<'_>,
    sides: &mut Sides,
    node: u32,
    kind: Kind,
    declaration: u32,
    row: &TextNode,
    style: Option<&ComputedStyle>,
    paint: Option<&PaintInputs<'_>>,
    presentation: Presentation,
) -> Result<(), String> {
    #[cfg(exact_shared_labels)]
    if let Some(name) =
        crate::carried::owned_text(&row.properties, PropId::SharedElement).filter(|s| !s.is_empty())
    {
        insert(sides, exact_scene::SharedLabel::new(node), name);
    }
    // An `iframe` opens its document there.
    if kind == Kind::Scroll || cfg!(exact_reader_place) && kind == Kind::WebView {
        use exact_core_plan::lists::scroll_offset;
        let left = scroll_offset(&row.properties, PropId::ScrollLeft);
        let top = scroll_offset(&row.properties, PropId::ScrollTop);
        let axes = u32::from(left.is_some()) | (u32::from(top.is_some()) << 1);
        // Leave the first request pending until a window has rows to position.
        if axes != 0 && (!cfg!(exact_host_appkit) || core.list_total_count(row.id) != Some(0)) {
            let (x, y) = (left.unwrap_or_default(), top.unwrap_or_default());
            let request = axes + 3 * u32::from(presentation.smooth_scroll);
            side(sides, exact_scene::ScrollPosition::new(node, request, x, y));
        }
    }
    // What controls of the app cover of a document.
    if cfg!(exact_reader_edges) && kind == Kind::WebView {
        let edges = exact_core_plan::native_tables::scroll_edges(core, row.id, false);
        if edges != [0; 4] {
            let [top, right, bottom, left] = edges.map(|units| units as f32 / 64.);
            side(
                sides,
                exact_scene::ScrollPolicy {
                    node,
                    content_top: top,
                    content_right: right,
                    content_bottom: bottom,
                    content_left: left,
                    ..Default::default()
                },
            );
        }
    }
    // A symbol-only button has no text run to carry its own foreground.
    if kind == Kind::Button {
        if let Some(l) = row.layout.filter(|l| l.text.colour()) {
            let [light, dark] = l.text.ink(l.color, l.dark);
            side(sides, exact_scene::TextColour::new(node, light, dark));
        }
    }
    if presentation.slop != [0.; 4] {
        let [top, right, bottom, left] = presentation.slop;
        side(
            sides,
            exact_scene::Slop::new(node, top, right, bottom, left),
        );
    }
    if let Some(enabled) = presentation.selection {
        // A reading scope changes selection ownership without adding an accessibility element.
        let selection = if enabled
            && !cfg!(exact_android_canvas)
            && row
                .properties
                .string(StringProperty::SemanticTag)
                .is_some_and(|tag| tag == "article")
        {
            2
        } else {
            enabled.into()
        };
        side(sides, exact_scene::TextSelection::new(node, selection));
    }
    // AppKit shares a gesture bridge for swipes and pans.
    if (!cfg!(exact_host_appkit) || cfg!(any(exact_mac_swipes, exact_pinch)))
        && (SELECT & exact_core_plan::CARRIED != 0 || presentation.depth != 0)
    {
        record_gesture(sides, node, row, style, paint, presentation);
    }
    if SELECT & exact_core_plan::STYLE_MASK != 0 && kind.flags() & exact_scene::flag::SCROLLS != 0 {
        if let Some(edge) = crate::carried::scroll_edge_row(node, paint) {
            side(sides, edge);
        }
    }
    transform(sides, node, row, paint, presentation);
    if let Some(press) = crate::carried::press_feedback_row(node, paint) {
        side(sides, press);
    }
    if let Some((animation, wire)) = crate::carried::keyframe_anim_row(
        node,
        || Some(crate::carried::exit_address(core, row.id, declaration)),
        paint,
    )? {
        insert(sides, animation, wire);
    }
    Ok(())
}

pub(in super::super) fn transform(
    sides: &mut Sides,
    node: u32,
    row: &TextNode,
    paint: Option<&PaintInputs<'_>>,
    presentation: Presentation,
) {
    // An AppKit swipe moves the box from the place that its transform gives it.
    if cfg!(any(exact_mac_swipes, all(exact_host_appkit, exact_pinch)))
        || presentation.depth != 0
        || !sides.gestures.contains_key(&u64::from(node))
    {
        #[cfg_attr(not(any(exact_layout_pan, exact_canvas_pans)), allow(unused_mut))]
        if let Some(mut tr) = crate::carried::transform_row(node, paint, presentation) {
            // Keep the row that raises a bare pan to a view, even while it is off.
            #[cfg(exact_layout_pan)]
            if tr.touch_action & 4 != 0 && crate::input::pan_off(&row.properties) {
                tr.touch_action &= !4;
            }
            #[cfg(any(exact_layout_pan, exact_canvas_pans))]
            if tr.touch_action & (4 | exact_core_plan::presentation::PAN_STOP) != 0 {
                tr.touch_action &= !exact_core_plan::presentation::PAN_STOP;
                if let Some(data) = row.properties.carried() {
                    if let Some(data) = crate::carried::column_text(data.as_ref(), PropId::Dataset)
                    {
                        let rtl = row
                            .layout
                            .is_some_and(|l| l.direction() == exact_core_plan::Direction::Rtl);
                        tr.touch_action |=
                            data.with_str(|s| exact_core_plan::presentation::pan_start(s, rtl));
                    }
                }
            }
            #[cfg(exact_box_transforms)]
            if <exact_scene::Transform as exact_scene::Side>::HAS_TEXT
                && tr.transitions & exact_core_plan::presentation::LIST_TRANSITION != 0
            {
                let list = paint.and_then(|p| p.transform_list);
                let functions = list.map_or("none", |list| list.text.as_ref());
                insert(sides, tr, functions.to_owned());
            } else {
                side(sides, tr);
            }
            #[cfg(not(exact_box_transforms))]
            side(sides, tr);
        }
    } else {
        // The gesture's row has the values of this box, except the percentages of its translation.
        // Send those and how the values change.
        const TIMED: u32 = 1 | 4 | 128;
        if let Some(tr) = crate::carried::transform_row(node, paint, presentation).filter(|tr| {
            tr.transitions & TIMED != 0
                || cfg!(exact_android_canvas) && [tr.tx_pct, tr.ty_pct] != [0.; 2]
        }) {
            side(
                sides,
                exact_scene::Transform {
                    node,
                    tx_pct: tr.tx_pct,
                    ty_pct: tr.ty_pct,
                    scale: 1.,
                    scale_y: 1.,
                    axis_z: 1.,
                    transitions: tr.transitions & TIMED,
                    scale_timing: tr.scale_timing,
                    translate_timing: tr.translate_timing,
                    rotate_timing: tr.rotate_timing,
                    ..Default::default()
                },
            );
        }
    }
}
