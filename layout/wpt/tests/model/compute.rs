//! The computed styles of a document: each element's, from its declarations and its parent.
use super::*;

pub(super) fn compute(
    doc: &Document<'_>,
    doc_path: &str,
    files: &Files,
    overrides: &BTreeMap<usize, BTreeMap<String, String>>,
    anchors: &mut crate::anchors::Queries,
) -> Result<Vec<Resolved>, String> {
    let mut styles: Vec<Resolved> = vec![];
    let mut root_overflow = [Overflow::Visible; 2];
    let mut zoomed = false;
    for (index, cascade) in doc.cascades().enumerate() {
        let element = &doc.elements[index];
        let name = element.name.as_str();
        let parent = element.parent.map(|id| &styles[id]);
        if element
            .parent
            .is_some_and(|p| styles[p].unboxed || doc.elements[p].name == "svg")
        {
            if name == "svg"
                || !doc.actions.is_empty()
                || !cascade?.physical(Writing::default()).is_empty()
            {
                return Err("SVG content".into());
            }
            styles.push(Resolved::unboxed(parent));
            continue;
        }
        if name == "option" {
            if !element.parent.is_some_and(|p| {
                doc.elements[p].name == "select" && styles[p].intrinsic_box.is_some()
            }) || !element.attrs.is_empty()
                || !element.children.iter().all(|c| matches!(c, Child::Text(_)))
                || !cascade?.physical(Writing::default()).is_empty()
            {
                return Err("select option".into());
            }
            styles.push(Resolved::unboxed(parent));
            continue;
        }
        let cascade = cascade?;
        let direction = match cascade
            .get("direction")
            .or_else(|| element.attrs.get("dir").map(String::as_str))
        {
            Some("ltr") => Direction::Ltr,
            Some("rtl") => Direction::Rtl,
            _ => parent.map_or(Direction::Ltr, |style| style.writing.direction),
        };
        let mode = cascade
            .get("writing-mode")
            .and_then(values::writing_mode)
            .unwrap_or_else(|| {
                parent.map_or(WritingMode::HorizontalTb, |style| style.writing.mode)
            });
        let writing = Writing { mode, direction };
        let mut rules = cascade.physical_with_overrides(writing, overrides.get(&index))?;
        let nested_grid_box = first_line::NestedGridBox::from_rules(name, &rules);
        let button_item = element
            .parent
            .is_some_and(|i| doc.elements[i].name == "button");
        let native_font = crate::document::form_control(name) || button_item;
        let intrinsic_box = containment::intrinsic_box(element, &rules)?;
        if native_font && intrinsic_box.is_none() {
            // Inline-block controls require authored edges before defaults fill any gaps.
            controls::declarations(name, button_item, parent, &rules, nested_grid_box)?;
        }
        crate::model_names::element_defaults(name, writing, &mut rules)?;
        let br_clear_attr = if name == "br" {
            element
                .attrs
                .get("clear")
                .map(|v| match v.to_ascii_lowercase().as_str() {
                    "left" => ClearSide::Left,
                    "right" => ClearSide::Right,
                    "all" | "both" => ClearSide::Both,
                    _ => ClearSide::None,
                })
        } else {
            None
        };
        if name == "br" && rules.keys().any(|k| k != "clear") {
            return Err("br style".into());
        }
        if rules.contains_key("content") {
            return Err("property content".into());
        }
        let get = |key: &str| rules.get(key).map(String::as_str);
        let inherited = parent.map_or(FontStyle::default(), |style| style.font);
        let (family, weight) = font_face(
            name,
            get("font-family"),
            get("font-weight"),
            (inherited.family, inherited.weight),
        );
        let monospace = family == Family::Monospace;
        let heading = heading(name);
        let initial_rem = styles.first().map_or(16., |root| root.font.size);
        let authored_size = get("font-size");
        let absolute_size = inherited.absolute_size
            || authored_size.is_some_and(|v| v.ends_with("px") || v.ends_with("rem") || v == "0");
        let size = match authored_size {
            Some(value) => values::font_size(
                value,
                Units {
                    em: Some(inherited.size),
                    rem: initial_rem,
                    ahem: inherited.ready(doc),
                },
            )?,
            None => inherited.size * heading.map_or(1., |(size, _)| size),
        };
        // The browser profile uses 16px proportional and 13px fixed defaults.
        let size = match (absolute_size, inherited.monospace(), monospace) {
            (false, false, true) => size * (13. / 16.),
            (false, true, false) => size * (16. / 13.),
            _ => size,
        };
        let units = Units {
            em: (!native_font).then_some(size),
            rem: if index == 0 { size } else { initial_rem },
            ahem: family == Family::Ahem && weight == 400 && doc.ahem != AhemLoad::Unavailable,
        };
        let line_height = get("line-height")
            .map(|v| LineHeight::compute(v, units))
            .transpose()?
            .unwrap_or(inherited.line_height);
        let font = FontStyle {
            family,
            absolute_size,
            size,
            weight,
            line_height,
        };
        let digit_style = digits::style(name, &rules, font, writing);
        let default = default_display(name).expect("admitted element");
        let mut display = get("display").map(display_from).unwrap_or(default);
        let table = tables::resolve(name, default, display, &rules, units, parent)?;
        if metadata(name) && display != Display::None {
            return Err("visible metadata element".into());
        }
        let positioned = matches!(get("position"), Some("fixed" | "absolute"));
        let float = match get("float") {
            Some("left") => FloatSide::Left,
            Some("right") => FloatSide::Right,
            Some("inline-start") => FloatSide::InlineStart,
            Some("inline-end") => FloatSide::InlineEnd,
            _ => FloatSide::None,
        };
        let clear = match get("clear") {
            Some("left") => ClearSide::Left,
            Some("right") => ClearSide::Right,
            Some("both") => ClearSide::Both,
            Some("inline-start") => ClearSide::InlineStart,
            Some("inline-end") => ClearSide::InlineEnd,
            _ => br_clear_attr.unwrap_or(ClearSide::None),
        };
        let formatting_parent = element.parent;
        let atomic_parent = formatting_parent.is_some_and(|id| atomic(styles[id].display));
        let float = if positioned || atomic_parent {
            FloatSide::None
        } else {
            float
        };
        let clear = if atomic_parent {
            ClearSide::None
        } else {
            clear
        };
        // CSS 2.2 §10.3.7 takes the static position from the display before blockification.
        let hypothetical_inline = (positioned && inline(display)).then_some(display);
        if index == 0 || positioned || atomic_parent || float != FloatSide::None {
            display = blockify(display);
        }
        if name == "label" && (display != Display::Inline || !doc.single_static_check()) {
            return Err("inline label".into());
        }
        if display == Display::Contents {
            return Err("display contents".into());
        }
        if name == "body"
            && !matches!(
                display,
                Display::Block | Display::FlowRoot | Display::Flex | Display::None
            )
        {
            return Err("body box".into());
        }
        let bidi = match get("unicode-bidi") {
            Some("normal") => UnicodeBidi::Normal,
            Some("embed") => UnicodeBidi::Embed,
            Some("isolate") => UnicodeBidi::Isolate,
            Some("bidi-override") => UnicodeBidi::BidiOverride,
            Some("isolate-override") => UnicodeBidi::IsolateOverride,
            Some("plaintext") => UnicodeBidi::Plaintext,
            _ if element.attrs.contains_key("dir")
                || (default_display(name) == Some(Display::Block)
                    && !matches!(name, "html" | "body")) =>
            {
                UnicodeBidi::Isolate
            }
            _ => UnicodeBidi::Normal,
        };
        let text_align = get("text-align")
            .and_then(TextAlign::parse)
            .or_else(|| parent.map(|style| style.text_align))
            .filter(|align| name != "table" || !align.legacy())
            .unwrap_or(TextAlign::Start);
        if get("text-wrap-mode").is_some()
            && (display != Display::InlineBlock
                || get("white-space").is_some()
                || element.children.is_empty()
                || !element.children.iter().all(|child| match child {
                    Child::Element(i) => {
                        let child = &doc.elements[*i];
                        child.name == "img" && !child.attrs.contains_key("src")
                    }
                    Child::Text(_) => false,
                }))
        {
            return Err("text-wrap-mode".into());
        }
        let hidden = display == Display::None || parent.is_some_and(|p| p.hidden);
        let mut css = String::new();
        let mut emit = |name: &str, value: &str| {
            css.push_str(name);
            css.push(':');
            css.push_str(value);
            css.push(';');
        };
        // Read the shared block properties through the parity adapter.
        // The solver and the browser keep the original formatting context.
        let adapter_display = match display {
            Display::Block
            | Display::FlowRoot
            | Display::Table
            | Display::TableRow
            | Display::TableCell => "block",
            _ => display_name(name, display),
        };
        emit("display", adapter_display);
        if matches!(name, "table" | "button" | "select") && get("box-sizing").is_none() {
            emit("box-sizing", "border-box");
        }
        tables::emit_defaults(name, &rules, &mut emit);
        if !native_font {
            emit("font-size", &size.to_string());
            emit("line-height", &font.line_height.css(font.size)?);
        }
        emit(
            "direction",
            if direction == Direction::Ltr {
                "ltr"
            } else {
                "rtl"
            },
        );
        emit(
            "writing-mode",
            match mode {
                WritingMode::HorizontalTb => "horizontal-tb",
                WritingMode::VerticalRl => "vertical-rl",
                WritingMode::VerticalLr => "vertical-lr",
                _ => unreachable!(),
            },
        );
        flow::default_margins(name, doc.quirks, size, &rules, &mut emit);
        if name == "pre" && get("white-space").is_none() {
            emit("white-space", "pre");
        }
        let replaced = if replaced::is_replaced_tag(name) && display != Display::None {
            Some(replaced::resolve_replaced(doc, index, doc_path, files)?)
        } else {
            None
        };
        let authored_aspect_ratio = get("aspect-ratio").map(str::to_owned);
        let mut overflow = match name {
            "input" => [Overflow::Clip; 2],
            "textarea" => [Overflow::Auto; 2],
            _ => [Overflow::Visible; 2],
        };
        if let Some(ref rep) = replaced {
            overflow = if name == "svg" {
                [Overflow::Hidden; 2]
            } else {
                [Overflow::Clip; 2]
            };
            // Presentational HTML/SVG width & height attributes apply when CSS does not override them.
            for (axis, prop) in [(0, "width"), (1, "height")] {
                if !rules.contains_key(prop) {
                    if let Some(ref val) = rep.presentational_size[axis] {
                        emit(prop, val);
                    }
                }
            }
        }
        let mut margin_trim = None;
        let mut flex_item_keywords = FlexItemKeywords::default();
        let mut basis_keyword = None;
        let mut size_keywords: [Option<SizeKeyword>; 2] = [None; 2];
        let mut min_size_keywords: [Option<SizeKeyword>; 2] = [None; 2];
        let mut max_size_keywords: [Option<SizeKeyword>; 2] = [None; 2];
        let mut grid_areas: Option<Vec<String>> = None;
        let mut grid_placement_raw = [
            ["auto".to_owned(), "auto".to_owned()],
            ["auto".to_owned(), "auto".to_owned()],
        ];
        let mut track_lists: [Option<String>; 4] = [None, None, None, None];
        let mut abspos_align_self = None;
        let mut abspos_justify_self = None;
        let mut reading_extras = table.reading(display, &rules);
        let mut vertical_align = VerticalAlign::Baseline;
        let viewport =
            name == "html" || (name == "body" && root_overflow == [Overflow::Visible; 2]);
        let flex_parent = formatting_parent.is_some_and(|id| flex(styles[id].display));
        let grid_parent = formatting_parent.is_some_and(|id| grid(styles[id].display));
        let subgrid = subgrid::shared_tracks(&rules, grid_parent && grid(display))?;
        let block_parent = formatting_parent.is_some_and(|id| {
            matches!(
                styles[id].display,
                Display::Block | Display::FlowRoot | Display::InlineBlock
            )
        });
        let block_self = matches!(
            display,
            Display::Block | Display::FlowRoot | Display::InlineBlock
        );
        let in_flow_flex_item = flex_parent && !positioned && display != Display::None;
        let column_part = columns::part(parent, &rules)?;
        let size_containment = if column_part.is_some() {
            (get("contain") == Some("size")).then(SizeContainment::default)
        } else {
            containment::resolve(&rules, display, in_flow_flex_item, intrinsic_box)?
        };
        let flex_column = matches!(get("flex-direction"), Some("column" | "column-reverse"));
        for (name, value) in &rules {
            if crate::anchors::handles(name, value) {
                if name == "transform" {
                    if hidden
                        || matches!(element.name.as_str(), "html" | "body")
                        || !matches!(get("position"), None | Some("static"))
                        || !matches!(display, Display::Block | Display::FlowRoot)
                    {
                        return Err("property transform".into());
                    }
                    anchors.identity_transforms.push(index);
                } else if !hidden {
                    anchors.record(index, name, value, writing)?;
                } else if name != "anchor-name" {
                    // A boxless element can still expose a query's fallback in getComputedStyle.
                    return Err(crate::anchors::refusal(value).into());
                }
                reading_extras.push_str(&format!("{name}:{value};"));
                continue;
            }
            match name.as_str() {
                "display" | "border-spacing" | "direction" | "writing-mode" | "font-family"
                | "font-size" | "font-weight" | "line-height" | "float" | "clear"
                | "text-align" | "background" | "background-color" | "color" | "outline"
                | "outline-offset" | "unicode-bidi" | "z-index" => continue,
                "visibility"
                | "content-visibility"
                | "contain"
                | "contain-intrinsic-width"
                | "contain-intrinsic-height" => {
                    reading_extras.push_str(&format!("{name}:{value};"));
                    continue;
                }
                "zoom" => {
                    zoomed = true;
                    // The solvers keep unscaled pixels. A box with a width in px scales as a whole,
                    // and a checked zero is zero at every scale.
                    let zero = |(key, value): (&String, &String)| {
                        !key.starts_with("data-") || value == "0"
                    };
                    let mut attributes = doc.elements.iter().flat_map(|node| &node.attrs);
                    if !get("width").is_some_and(|width| width.ends_with("px"))
                        || !doc.actions.is_empty()
                        || !attributes.all(zero)
                    {
                        return Err("zoom geometry".into());
                    }
                    reading_extras.push_str(&format!("zoom:{value};"));
                    continue;
                }
                "margin-trim" => {
                    margin_trim = values::margin_trim(value)?;
                    reading_extras.push_str(&format!("margin-trim:{value};"));
                    continue;
                }
                "caption-side" => continue,
                "vertical-align" if table.baseline => continue,
                "vertical-align" => {
                    if !inline(display) || display == Display::Inline {
                        return Err("vertical-align context".into());
                    }
                    vertical_align = match value.as_str() {
                        "top" => VerticalAlign::Top,
                        "bottom" => VerticalAlign::Bottom,
                        "baseline" => VerticalAlign::Baseline,
                        _ => return Err("value vertical-align".into()),
                    };
                    reading_extras.push_str(&format!("vertical-align:{value};"));
                    continue;
                }
                "scrollbar-gutter" | "scrollbar-width" => {
                    if name == "scrollbar-gutter"
                        && value != "auto"
                        && index != 0
                        && get("scrollbar-width") != Some("none")
                        && !(value == "stable"
                            && size_containment.is_some()
                            && get("overflow-x") == Some("auto")
                            && get("overflow-y") == Some("auto"))
                    {
                        return Err("scrollbar geometry".into());
                    }
                    reading_extras.push_str(&format!("{name}:{value};"));
                    continue;
                }
                "grid-template-areas" => {
                    let rows = values::parse_grid_template_areas(value)
                        .ok_or_else(|| "value grid-template-areas".to_owned())?;
                    if !rows.is_empty() {
                        grid_areas = Some(rows);
                    }
                    continue;
                }
                "grid-template-rows" | "grid-template-columns" if value == "subgrid" => {
                    reading_extras.push_str(&format!("{name}:{value};"));
                    continue;
                }
                "row-gap" | "column-gap" if subgrid.is_some() && value == "normal" => continue,
                "overflow-x" | "overflow-y" => {
                    overflow[usize::from(name == "overflow-y")] = match value.as_str() {
                        "hidden" => Overflow::Hidden,
                        "clip" => Overflow::Clip,
                        "auto" => Overflow::Auto,
                        "scroll" => Overflow::Scroll,
                        _ => Overflow::Visible,
                    };
                    continue;
                }
                "justify-items" if !grid(display) && !block_self => {
                    if value != "normal" && !flex(display) {
                        return Err("property justify-items".into());
                    }
                    continue;
                }
                "justify-self" if !grid_parent && !block_parent && !positioned => {
                    if !matches!(value.as_str(), "auto" | "normal") && !flex_parent {
                        return Err("property justify-self".into());
                    }
                    continue;
                }
                "width" | "height" | "min-width" | "min-height" | "max-width" | "max-height"
                | "flex-basis" => {
                    if let ("width", digits::Style::WidthInCh(count)) = (name.as_str(), digit_style)
                    {
                        let px = units.px(count * crate::ahem::SERIF_DIGIT_EM, "em")?;
                        emit("width", &format!("{px}px"));
                        continue;
                    }
                    if let Some(keyword) = size_keyword(value) {
                        let axis =
                            usize::from(name.ends_with("height")) ^ usize::from(mode.is_vertical());
                        if name == "flex-basis" {
                            if !in_flow_flex_item {
                                return Err(format!("value {name}"));
                            }
                            basis_keyword = (!keyword.is_intrinsic()).then_some(keyword);
                            flex_item_keywords.set_basis(intrinsic_keyword(keyword));
                        } else if name.starts_with("min-") {
                            min_size_keywords[axis] = Some(keyword);
                        } else if name.starts_with("max-") {
                            max_size_keywords[axis] = Some(keyword);
                        } else if in_flow_flex_item && keyword.is_intrinsic() {
                            flex_item_keywords.set_preferred(axis, intrinsic_keyword(keyword));
                        } else {
                            size_keywords[axis] = Some(keyword);
                        }
                        reading_extras.push_str(&format!("{name}:{value};"));
                        continue;
                    }
                }
                "grid-column-start" | "grid-column-end" | "grid-row-start" | "grid-row-end" => {
                    let axis = usize::from(name.starts_with("grid-row"));
                    let side = usize::from(name.ends_with("-end"));
                    grid_placement_raw[axis][side] = value.clone();
                    reading_extras.push_str(&format!("{name}:{value};"));
                    continue;
                }
                "grid-template-columns"
                | "grid-template-rows"
                | "grid-auto-columns"
                | "grid-auto-rows"
                    if value.contains("fit-content(") || value.contains('[') =>
                {
                    let canonical = units.tracks(value)?;
                    let slot = match name.as_str() {
                        "grid-template-columns" => 0,
                        "grid-template-rows" => 1,
                        "grid-auto-columns" => 2,
                        _ => 3,
                    };
                    track_lists[slot] = Some(canonical.clone());
                    reading_extras.push_str(&format!("{name}:{canonical};"));
                    continue;
                }
                "align-self" | "justify-self" if positioned => {
                    let canonical = values::alignment_keyword(value);
                    let alignment = positioned::alignment(canonical)?;
                    let flex_align = flex_parent
                        && name == "align-self"
                        && (matches!(alignment, GridAlignment::Standard(_))
                            || matches!(canonical, "self-start" | "self-end"));
                    if grid_parent || flex_align {
                        emit(name, canonical);
                        continue;
                    }
                    if name == "align-self" {
                        abspos_align_self = Some(alignment);
                    } else {
                        abspos_justify_self = Some(alignment);
                    }
                    reading_extras.push_str(&format!("{name}:{canonical};"));
                    continue;
                }
                _ => (),
            }
            if name.starts_with("border-") && name.ends_with("-color") {
                continue;
            }
            let grid_alignment = (matches!(name.as_str(), "justify-self" | "align-self")
                && (grid_parent || block_parent))
                || (matches!(name.as_str(), "justify-items" | "align-items")
                    && (grid(display) || (name == "justify-items" && block_self)));
            let canonical = match name.as_str() {
                "grid-template-rows"
                | "grid-template-columns"
                | "grid-auto-rows"
                | "grid-auto-columns" => units.tracks(value)?,
                "column-gap" if value == "normal" && get("column-count").is_some() => {
                    reading_extras.push_str("column-gap:normal;");
                    continue;
                }
                "row-gap" | "column-gap" if value == "normal" => "0px".into(),
                "max-width" | "max-height" if value == "none" => "auto".into(),
                "justify-content" | "align-content" | "align-items" | "align-self"
                | "justify-self" | "justify-items"
                    if grid_alignment =>
                {
                    values::alignment_keyword(value).to_owned()
                }
                "justify-content" | "align-content" | "align-items" | "align-self"
                | "justify-items" | "justify-self" => {
                    let value = values::alignment_keyword(value);
                    let position = value.strip_prefix("unsafe ").unwrap_or(value);
                    if position.starts_with("safe ") {
                        return Err(format!("value {name}"));
                    }
                    match name.as_str() {
                        "justify-content"
                            if flex(display) && matches!(position, "left" | "right") =>
                        {
                            let main_physical =
                                usize::from(flex_column) ^ usize::from(mode.is_vertical());
                            if main_physical != 0 {
                                // CSS Box Alignment 3 §5.2: `left`/`right` only operate on a
                                // horizontal axis; in vertical-rl/vertical-lr `flex-direction: row`
                                // (inline main axis = vertical), Chrome 156 still maps `justify-content: left|right`
                                // to `start`/`end` in the flex inline axis (`top`/`bottom` in ltr)!
                                if !flex_column {
                                    let rev = direction == Direction::Rtl;
                                    let is_start = (position == "left") ^ rev;
                                    if is_start { "start" } else { "end" }.to_owned()
                                } else {
                                    "start".to_owned()
                                }
                            } else {
                                let rev = writing.reversed_physical_axes()[0];
                                let is_start = (position == "left") ^ rev;
                                if is_start { "start" } else { "end" }.to_owned()
                            }
                        }
                        "justify-content"
                            if grid(display) && matches!(position, "left" | "right") =>
                        {
                            if mode.is_vertical() {
                                "start".to_owned()
                            } else {
                                let is_start = (position == "left") ^ (direction == Direction::Rtl);
                                if is_start { "start" } else { "end" }.to_owned()
                            }
                        }
                        "align-items"
                            if flex(display) && matches!(position, "self-start" | "self-end") =>
                        {
                            position.to_owned()
                        }
                        "align-self"
                            if flex_parent && matches!(position, "self-start" | "self-end") =>
                        {
                            position.to_owned()
                        }
                        _ if matches!(position, "self-start" | "self-end" | "left" | "right") => {
                            return Err(format!("value {name}"));
                        }
                        _ => position.to_owned(),
                    }
                }
                "flex-grow" | "flex-shrink" | "order" | "aspect-ratio" | "text-wrap-mode" => {
                    value.clone()
                }
                "top" | "right" | "bottom" | "left" => units.translate_length(value, true)?,
                _ if name.starts_with("margin-") => units.translate_length(value, true)?,
                // An absolutely positioned box has a definite percentage
                // basis. Box sizing clamps the resolved result.
                "width" | "height"
                    if get("position") == Some("absolute") && value.contains('%') =>
                {
                    units.translate_length(value, true)?
                }
                _ => units.translate(value)?,
            };
            let canonical_name = match name
                .strip_prefix("border-")
                .and_then(|rest| rest.rsplit_once('-'))
            {
                Some((side, kind)) => format!("border-{kind}-{side}"),
                None => name.clone(),
            };
            emit(&canonical_name, &canonical);
        }
        if name == "html" {
            root_overflow = overflow;
        } else if !viewport {
            let computed = Overflow::computed_pair(overflow);
            if computed[0] == computed[1] {
                if computed[0] != Overflow::Visible || name == "hr" {
                    emit("overflow", overflow_name(computed[0]));
                }
            } else {
                emit("overflow-x", overflow_name(computed[0]));
                emit("overflow-y", overflow_name(computed[1]));
            }
        }
        if name == "body" && overflow != [Overflow::Visible; 2] && display == Display::None {
            return Err("scrollbar geometry".into());
        }
        let inherits_size = authored_size.is_none()
            && heading.is_none()
            && parent.is_some()
            && monospace == inherited.monospace();
        let mut reading = browser_css(
            &css,
            inherits_size,
            display_name(name, hypothetical_inline.unwrap_or(display)),
        );
        if viewport {
            // The viewport takes this overflow; the browser propagates it the same way.
            for (axis, value) in ["overflow-x", "overflow-y"].into_iter().zip(overflow) {
                reading.push_str(&format!("{axis}:{};", overflow_name(value)));
            }
        }
        if let Some(rows) = &grid_areas {
            reading.push_str("grid-template-areas:");
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    reading.push(' ');
                }
                reading.push('"');
                reading.push_str(row);
                reading.push('"');
            }
            reading.push(';');
        }
        reading.push_str(&reading_extras);
        if !native_font {
            // An unverified face can change the strut around vertical inline
            // grids. Strict containment isolates a label's metrics, but the
            // browser still observes its scroll width, including bold text.
            let contained_label =
                in_flow_flex_item && size_containment.is_some() && family == Family::Ahem;
            let reading_font = if font.ready(doc) || contained_label {
                "Ahem"
            } else if monospace {
                "monospace"
            } else {
                "serif"
            };
            reading.push_str(&format!(
                "font-family:{reading_font};font-weight:{};float:{};clear:{};text-align:{};unicode-bidi:{};",
                font.weight,
                float_name(float),
                clear_name(clear),
                text_align.name(),
                bidi_name(bidi),
            ));
        }
        styles.push(Resolved {
            css,
            reading,
            unstyled: rules.is_empty(),
            only_margins: rules.keys().all(|key| flow::margin(key)),
            digit_style,
            normal_flow_path: flow::normal_path(name, viewport, &rules),
            nested_grid_box,
            font,
            display,
            table,
            writing,
            float,
            clear,
            text_align,
            vertical_align,
            bidi,
            hidden,
            positioned,
            hypothetical_inline: hypothetical_inline.is_some(),
            margin_trim,
            size_containment,
            column_part,
            flex_item_keywords,
            basis_keyword,
            size_keywords,
            min_size_keywords,
            max_size_keywords,
            grid_areas,
            grid_lines: Default::default(),
            grid_placement_raw,
            track_lists,
            subgrid,
            abspos_align_self,
            abspos_justify_self,
            replaced,
            authored_aspect_ratio,
            unboxed: false,
            intrinsic_box,
        });
    }
    // A scaled anchor can leave a nonzero gap between opposing insets
    // even when the unscaled lengths fill the containing block.
    if zoomed && !anchors.is_empty() {
        return Err("zoom geometry".into());
    }
    if !anchors.identity_transforms.is_empty() && anchors.is_empty() {
        return Err("property transform".into());
    }
    Ok(styles)
}
