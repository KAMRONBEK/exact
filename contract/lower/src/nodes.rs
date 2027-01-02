//! Element lowering keeps its large per-tag temporaries off the recursive view path.

use super::*;

mod checks;
mod origins;

use crate::button_spinner::is_progress;
use crate::class::omitted_style_rows;
use crate::state_looks::StateLooks;
use origins::WrittenRows;

/// [`ElementStep::rows`] of a grouped list: its sections stand between it and its rows.
pub(super) const GROUPED: u8 = 3;

pub(super) struct ElementStep<'n> {
    pub(super) id: NodesId,
    pub(super) first_child: usize,
    pub(super) radio_group: bool,
    /// The rows that its children take where they have none: a group's control size, or how the
    /// caption of a button that Exact draws fits.
    pub(super) carried: Vec<Attr>,
    pub(super) group: Option<Box<fieldset::Group>>,
    pub(super) children: std::borrow::Cow<'n, [Node]>,
    pub(super) tag: &'n str,
    pub(super) enters: bool,
    pub(super) positioned: bool,
    pub(super) button_context: Option<&'static str>,
    pub(super) menu_parent: Option<menu_rows::Parent>,
    pub(super) parents: scroll_bounds::Parents,
    pub(super) horizontal_flex: Option<bool>,
    pub(super) nav_place: routes::NavPlace,
    /// How many element levels below this one a list's rows are (LLP 1121
    /// D8's `lower-state-target`): 1 a cell list's, 3 a grouped list's
    /// (its sections' group's); 0 none.
    pub(super) rows: u8,
}

impl Lowerer<'_> {
    pub(super) fn swiped_rows(
        &self,
        children: &[Node],
        cells: bool,
        cards: impl FnOnce() -> bool,
    ) -> Option<Vec<Node>> {
        if !children.iter().any(swipe_rows::says) {
            None
        } else if cells {
            Some(swipe_rows::in_swipes(children, &swipe_rows::cell))
        } else if cards() {
            let class =
                |attrs: &[Attr], fixed: &[_]| Some(self.class_rows_over(attrs, fixed).ok()??.1);
            let card = |node: &Node| swipe_rows::card(node, &class);
            Some(swipe_rows::in_swipes(children, &card))
        } else {
            None
        }
    }

    /// The sections of a grouped list with its sheet, written in the list or supplied by a call.
    pub(super) fn sections_in(
        &self,
        list: grouped::Sheet,
        children: &[Node],
    ) -> Result<Vec<Node>, LowerError> {
        let class = grouped::ClassRows {
            inspect: self.sites.is_some(),
            rows: &|a| self.class_rows(a),
            without_inherited: &|a| self.without_inherited(a),
            cx: Some(&self.cx),
            follow: grouped::Follow::Never,
        };
        grouped::sections(list, children, class, &self.declaration_arms)
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(super) fn prepare_element<'n>(
        &mut self,
        n: &'n Node,
        parent: Option<NodesId>,
        arm: Option<ArmsId>,
        order: u32,
        scope: &Scope,
        locals: u16,
        parent_tag: Option<&str>,
    ) -> Result<ElementStep<'n>, LowerError> {
        let Node::Element {
            tag,
            positional,
            attrs,
            children,
            span,
            instance,
        } = n
        else {
            unreachable!("prepare_element only receives elements")
        };
        let Some(mut t) = tags::tag(tag).or_else(|| native::tag(tag)) else {
            return Err(unknown_tag(tag, *span));
        };
        if matches!(tag.as_str(), "fieldset" | "legend") && self.profile == Profile::Terminal {
            return err(
                "lower-attr-tag",
                format!("This host does not support `{tag}`. Put `disabled` on each control and combine conditions with `||`."),
                *span,
            );
        }
        if tag == "legend" && parent_tag != Some("fieldset") {
            return err(
                "lower-attr-tag",
                "Place `legend` directly inside a `fieldset`.",
                *span,
            );
        }
        let picture = (tag == "template")
            .then(|| checks::picture_template(attrs, children, *span, &mut t))
            .transpose()?;
        let attrs = picture.as_ref().unwrap_or(attrs);
        let (player_attrs, player_children) = media::sources(
            (tag, parent_tag),
            !positional.is_empty() || attrs.iter().any(|a| a.name == "src"),
            attrs,
            children,
            self.cx.shortcut_platform,
            *span,
        )?
        .unzip();
        let attrs = player_attrs.as_ref().unwrap_or(attrs);
        let written_children = children;
        let children = player_children.as_ref().unwrap_or(children);
        let capture_omissions = self
            .sites
            .as_ref()
            .is_some_and(|sites| sites.capture_omissions);
        let mut omitted_readers: Vec<_> = if capture_omissions {
            attrs
                .iter()
                .filter(|a| self.inherited_attr(a))
                .flat_map(omitted_style_rows)
                .collect()
        } else {
            Vec::new()
        };
        let placed_row = attrs.iter().any(|a| a.name == grouped::ROW);
        let grouped_row = self.sites.is_some() && placed_row;
        let omitted = self.without_inherited(attrs);
        let attrs = omitted.as_ref().unwrap_or(attrs);
        let named = self.split_named(attrs, *instance);
        let attrs = named.own.as_ref().unwrap_or(attrs);
        let (bar_attrs, bar_children) = self
            .bar_words(
                (tag, parent_tag),
                attrs,
                children,
                scope,
                (*span, *instance),
            )?
            .unzip();
        let attrs = bar_attrs.as_ref().unwrap_or(attrs);
        let children = bar_children.as_ref().unwrap_or(children);
        let (menu_attrs, menu_children) =
            self.menu_look(tag, attrs, children, *span, scope).unzip();
        let attrs = menu_attrs.as_ref().unwrap_or(attrs);
        let children = menu_children.as_ref().unwrap_or(children);
        // Two layout refusals the compiler can make without measuring
        // (LLP 1017 P1c; the measured ones are bake's). Conservative:
        // only the case nothing on the path can bound is refused.
        // `class=` expands its style's rows first; the node's own
        // attribute of the same name replaces the style's (LLP 1017 P6).
        // @ref LLP 1084 D7 — a grouped list's sheet, under its classes.
        let (mut button_context, mut separated, mut acting, mut shadow_part) =
            (None, None, None, None);
        let (mut sheet, mut unmarked) = (Vec::new(), None);
        let mut grouped_heading = false;
        let mut wrapper = false;
        if attrs
            .iter()
            .any(|a| a.name.starts_with(grouped::MARK) || a.name.starts_with('$'))
        {
            wrapper = attrs
                .iter()
                .any(|a| a.name == crate::system_spacing::WRAPPER);
            grouped_heading = attrs.iter().any(|a| a.name == grouped::HEADING);
            if grouped_heading {
                // The section supplies the font even when the title is a heading.
                match tag.as_str() {
                    "strong" => t.fixed_styles = &[],
                    "text" => {
                        t.fixed_props =
                            &[(exact_kernel_style::PropId::AccessibilityRole, "heading")]
                    }
                    _ => {}
                }
            }
            button_context = grouped::button_context(attrs);
            separated = grouped::row_separator(attrs);
            acting = grouped::actions::said(attrs);
            shadow_part = grouped::shadow::part(attrs);
            (sheet, unmarked) = grouped::split(attrs);
            sheet.retain(|a| grouped::shadow::part(std::slice::from_ref(a)).is_none());
        }
        let attrs = unmarked.as_ref().unwrap_or(attrs);
        // A `delete=` that nothing expanded does nothing (`lower-delete-row`).
        let kept = swipe_rows::stray(tag, attrs);
        let attrs = kept.as_ref().unwrap_or(attrs);
        // The props the tag's package declares, written on the tag, are the
        // module's; nothing below sees them, so a class's rows of the same
        // names stay its box's (LLP 1024 D1).
        let split = native::split_declared(self, tag, attrs);
        let (declared, attrs) = match &split {
            Some((declared, rest)) => (declared.as_slice(), rest),
            None => (&[][..], attrs),
        };
        let (prepared, mut optional) =
            crate::media_rows::declarations(attrs, scope, &self.types.shapes, &|f| {
                self.fns.get(f).map(|(_, body)| *body)
            })?;
        let attrs = prepared.as_ref().unwrap_or(attrs);
        let styles = |name: &str| self.styles.get(name).map(Vec::as_slice);
        let primary = tag == "scroll" && self.nav_place.primary_scroll(attrs);
        let cover = (tag == "list" || primary) && self.nav_place.may_cover(&self.root.view);
        let mut class_choices = std::collections::BTreeMap::new();
        let first = parent_tag.is_none() && arm.is_none() && order == 0;
        let accent = first.then(|| self.root_accent()).flatten();
        // A choice between a colour and bare `none` can infer as a string. Its empty
        // arm still reveals the accent underneath, just as an option does.
        if accent.is_some()
            && attrs.iter().any(|a| {
                a.name == "accent-color" && a.value.walk().any(|e| matches!(e, Expr::None(_)))
            })
        {
            optional.push("accent-color".into());
        }
        // A class choice's side or a media query that sets no row leaves it as the node has
        // it unwritten: its tag's fixed rows, the width of a range or a determinate
        // `progress`, then a link's colour.
        let unwritten = || -> Vec<(exact_kernel_style::StyleId, Expr)> {
            let full = controls::full_width(tag, attrs).then_some(controls::FULL_WIDTH);
            t.fixed_styles
                .iter()
                .chain(accent)
                .chain(full.into_iter().flatten())
                .map(|(id, v)| (*id, Expr::Str(v.to_string(), *span)))
                .chain(
                    self.link_colour(tag, parent_tag, attrs, children)
                        .map(|e| (exact_kernel_style::StyleId::TextColor, e)),
                )
                .chain(
                    (grouped::looks(tag, attrs).ok().flatten().into_iter())
                        .flat_map(|look| grouped::list_space(look, children, *span)),
                )
                .collect()
        };
        let (class_label, mut expanded) = if attrs.iter().any(|a| a.name == "class") {
            let unwritten = unwritten();
            crate::class::rows_mapped(
                attrs,
                children,
                &styles,
                &unwritten,
                &optional,
                cover.then_some((&*self, tag.as_str())),
                self.sites.is_some().then_some(&mut class_choices),
            )?
            .unzip()
        } else {
            (None, None)
        };
        let filled = crate::media_rows::fill(&mut expanded, attrs, &unwritten, &optional);
        let attrs = filled.as_ref().unwrap_or(attrs);
        if primary && cover {
            sheet.extend(crate::class::scroll_sheet(
                attrs,
                expanded.as_deref().unwrap_or_default(),
                *span,
            ));
        }
        if let (Some(rows), Some(card)) = (&mut expanded, shadow_part) {
            grouped::shadow::class_rows(rows, card);
        }
        // The class's rows by their places: a rewrite below (an animation's
        // longhands composed, a grouped list's rows inserted) moves rows
        // across `class_len`, never their spans (LLP 1122 D6's address).
        let class_spans: std::collections::BTreeSet<contract_syntax::Span> = if self.sites.is_some()
        {
            expanded
                .iter()
                .flatten()
                .filter(|a| a.written)
                .map(|a| a.span)
                .collect()
        } else {
            std::collections::BTreeSet::new()
        };
        if capture_omissions && !self.omitted_styles.is_empty() {
            if let Some(Expr::Ident(name, _)) =
                attrs.iter().find(|a| a.name == "class").map(|a| &a.value)
            {
                if let Some(rows) = self.omitted_styles.get(name) {
                    let mut shared_omissions = Vec::new();
                    for a in rows {
                        if a.written
                            && !attrs.iter().any(|o| o.name == a.name)
                            && shadow_part.is_none_or(|card| grouped::shadow::keeps(a, card))
                        {
                            shared_omissions.extend(omitted_style_rows(a));
                        }
                    }
                    if !shared_omissions.is_empty() {
                        // The table visits shared rows before the element's own rows, which win.
                        shared_omissions.append(&mut omitted_readers);
                        omitted_readers = shared_omissions;
                    }
                }
            }
        }
        let class = expanded.as_deref().unwrap_or(&[]);
        crate::attrs::check_control_appearance(tag, class, attrs)?;
        let (mut button, symbol) =
            self.button_appearance(tag, class, attrs, children, button_context, *span)?;
        let drawn_here = self.cx.drawn_controls && !self.platform_presents();
        let drawn_here = drawn_here && !class.iter().chain(attrs).any(crate::drawn::takes_no_box);
        let ours = |b: &&mut ButtonSite| b.native && drawn_here;
        let drawn = button
            .as_mut()
            .filter(ours)
            .map(|b| b.native = false)
            .is_some();
        let native_button = button.as_ref().is_some_and(|b| b.native);
        let symbol = symbol.filter(|_| native_button);
        let children = symbol.as_ref().unwrap_or(children);
        let painted_group = if tag == "list" {
            None
        } else {
            self.painted_radio_group(attrs, class, children, *span)?
        };
        // A `button` part as the platform draws it (LLP 1139 D6).
        if let Some(b) = button.as_ref() {
            self.button_part(*span, b.native, b.bare_reason.as_deref());
        }
        if native_button {
            self.subtitle_site(class, attrs, children)?;
            let margins = grouped::margins_said(attrs)
                || expanded.as_deref().is_some_and(grouped::margins_said);
            grouped::native_rows(&mut sheet, margins);
        }
        let undrawn;
        let (mut carried, mut drawn_children) = (Vec::new(), None);
        let attrs = if drawn {
            let said: Vec<_> = class.iter().chain(attrs).collect();
            let look = self.drawn_button(&said, children, *span)?;
            (carried, drawn_children) = (look.caption, look.children);
            sheet.splice(0..0, look.rows);
            let face = |a: &Attr| crate::drawn::FACE.contains(&&*a.name);
            expanded
                .iter_mut()
                .for_each(|rows| rows.retain(|a| !face(a)));
            undrawn = attrs.iter().filter(|a| !face(a)).cloned().collect();
            &undrawn
        } else {
            if self.cx.drawn_controls {
                let said: Vec<_> = class.iter().chain(attrs).collect();
                if let Some(track) = self.track(tag, &said, children, *span)? {
                    sheet.splice(0..0, track);
                    carried.push(crate::drawn::in_track(*span));
                }
            }
            attrs
        };
        // @ref LLP 1084 D7 — the platform's separator under a grouped row; a
        // native button row is the platform's control, under none.
        let separated = separated.filter(|_| !native_button);
        let sheet_len = sheet.len();
        let class_len = expanded.as_ref().map_or(0, Vec::len) + sheet_len;
        match &mut expanded {
            Some(rows) => {
                rows.splice(0..0, sheet);
                rows.extend(attrs.iter().filter(|a| a.name != "class").cloned());
            }
            None if !sheet.is_empty() => {
                sheet.reserve(attrs.len());
                sheet.extend(attrs.iter().cloned());
                expanded = Some(sheet);
            }
            None => {}
        }
        if tag == "section" && sheet_len > 0 {
            let rows = expanded.as_mut().expect("section sheet");
            let (sheet, authored) = rows.split_at_mut(sheet_len);
            // A fallback to a sheet metric clears the written bit on an optional margin.
            if let Some(error) = crate::lint::inset_conflict(authored) {
                return Err(error);
            }
            grouped::section_margin(sheet, authored);
        }
        let expanded = expanded.as_deref().unwrap_or(attrs.as_slice());
        let face = self.button_context == Some("a native button");
        let inked = crate::symbols::symbol_ink(
            tag,
            positional,
            &expanded[sheet_len..],
            face,
            !self.fns.contains_key("startsWith")
                && !contract_types::records::is_record_call("startsWith", &self.types.shapes),
        );
        crate::popover_surface::check_authored(expanded)?;
        let surfaced = crate::popover_surface::implied(attrs, *span, &|name| {
            self.styles.get(name).map(Vec::as_slice)
        });
        let inherited_ws = self.with_style_defaults(tag, parent_tag, expanded);
        self.check_carried(&inherited_ws, tag)?;
        let extra_len = inked.len()
            + usize::from(painted_group.is_some())
            + usize::from(surfaced.is_some())
            + inherited_ws.len();
        let mut expanded = if extra_len == 0 {
            std::borrow::Cow::Borrowed(expanded)
        } else {
            let mut merged = Vec::with_capacity(expanded.len() + extra_len);
            merged.extend_from_slice(expanded);
            merged.extend(inked);
            merged.extend(painted_group);
            merged.extend(surfaced);
            merged.extend(inherited_ws);
            std::borrow::Cow::Owned(merged)
        };
        if let Some((_, design)) =
            accent.filter(|_| expanded.iter().any(|a| a.name == "accent-color"))
        {
            let rows = expanded.to_mut().iter_mut();
            rows.filter(|a| a.name == "accent-color")
                .for_each(|a| crate::theme::dials::inherit_accent(&mut a.value, design));
        }
        self.check_dialog_bind(tag, &mut expanded, arm)?;
        let bindings = self.resolve_properties(tag, &mut expanded, scope)?;
        let scope = bindings.as_deref().unwrap_or(scope);
        let mut class_len = class_len;
        let actions = swipe_rows::actions(
            tag,
            &mut expanded,
            children,
            (self.row_depth == 1 && parent_tag == Some("list")).then_some((&*self, &mut class_len)),
            self.swipe_items(*span, *instance),
        )?;
        let control_size =
            self.apply_control_size(tag, native_button, &mut expanded, &mut class_len)?;
        let expanded = &*expanded;
        if matches!(self.cx.shortcut_platform, Some("ios" | "macos")) {
            if let Some(dir) = expanded.iter().rev().find(|a| a.name == "direction") {
                self.shortcut_direction =
                    Some(std::rc::Rc::new((dir.value.clone(), scope.clone())));
            }
        }
        if matches!(tag.as_str(), "column" | "row" | "view" | "box") {
            if let Some(attr) = expanded.iter().find(|a| a.name == "disabled") {
                if self.has_form_controls(children) {
                    return err(
                        "lower-attr-tag",
                        format!("A `{tag}` does not disable its controls. Use `fieldset disabled=…` to disable the group."),
                        attr.span,
                    );
                }
            }
        }
        let inherited = fieldset::inherit(self.cx.native_scene, tag, expanded, scope, *span);
        let expanded = inherited.as_deref().unwrap_or(expanded);
        let disclosed = self.disclosure(
            (tag, parent_tag),
            expanded,
            children,
            scope,
            (*span, *instance),
        )?;
        self.check_field_and_menu(tag, parent_tag, expanded, span, &t)?;
        let in_text = matches!(parent_tag, Some("text" | "p" | "strong" | "em" | "time"));
        // @ref LLP 1121 D3 — a motion token an expansion carried in (a
        // component's prop, a sheet) is written in before the longhands
        // compose with their shorthand.
        let timed = crate::motion::attrs(expanded, crate::theme::motion_tokens(&self.cx));
        let expanded = timed.as_deref().unwrap_or(expanded);
        self.check_longhands(expanded, scope)?;
        let composed = self.compose_animation(expanded)?;
        if shadow_part == Some(false) {
            grouped::shadow::check_animations(expanded, &self.keyframes)?;
        }
        let expanded = composed.as_deref().unwrap_or(expanded);
        let mut segments = None;
        if let Some(required) = attrs.iter().find(|a| a.name == grouped::REQUIRES) {
            if matches!(&required.value, Expr::Str(value, _) if value == "segmented-control") {
                self.require_segments(n, expanded, control_size.as_deref(), required.span)?;
                segments = Some(required.span);
            } else {
                self.check_required_row(n, required, expanded, placed_row, native_button)?;
            }
        }
        let in_svg = svg::in_svg(self.svg_depth > 0, parent_tag);
        decorations::check_target(tag, expanded, !in_text && !in_svg && children.is_empty())?;
        svg::check_authored_names(tag, in_svg, expanded)?;
        let lengths = svg::coerce_lengths(tag, in_svg, expanded);
        let expanded = lengths.as_deref().unwrap_or(expanded);
        svg::check_svg_content(tag, in_svg, parent_tag, *span)?;
        // Keep a rejected transform out of the remaining attribute checks,
        // including containing-block validation, while preserving its refusal.
        let (boxed, class_len) = match crate::box_transform::lower(
            tag,
            in_svg,
            expanded,
            self.animates_transform(expanded),
        ) {
            Ok(rows) => {
                if rows.is_some() {
                    if let Some(a) = expanded.iter().find(|a| a.name == "transform") {
                        self.check_slot_transform(a, *span);
                    }
                }
                (rows, class_len)
            }
            Err(error) => {
                self.errors.push(native::name_the_fix(n, error));
                let refused = |a: &Attr| a.name == "transform" && !native::leftover(tag, a);
                let removed = expanded
                    .iter()
                    .take(class_len)
                    .filter(|a| refused(a))
                    .count();
                let kept = expanded.iter().filter(|a| !refused(a)).cloned().collect();
                (Some(kept), class_len - removed)
            }
        };
        let expanded = boxed.as_deref().unwrap_or(expanded);
        if let Some(a) = (boxed.iter().flatten()).find(|a| a.name == "transform") {
            self.note_transform(&a.value, a.span);
        }
        self.check_svg(tag, parent_tag, expanded, scope)?;
        self.check_video_cuts(tag, positional, expanded)?;
        let vertical =
            self.check_inline_content(tag, parent_tag, attrs, expanded, in_text, in_svg)?;
        // @ref LLP 1055.000 D4 — an `svg` inside an `svg` is a viewport.
        // Inside an `svg`, `svg` is a viewport and `text` is SVG text
        // (LLP 1055.000 D4, D11).
        let t = match tag.as_str() {
            "svg" if svg::in_svg(self.svg_depth > 0, parent_tag) => tags::Tag {
                node_type: NodeType::SvgViewport,
                ..t
            },
            "text" if svg::in_svg(self.svg_depth > 0, parent_tag) => tags::Tag {
                node_type: NodeType::SvgText,
                ..t
            },
            // A native button is as wide as its label in a block, and a `summary` is as wide
            // as its `details`.
            "details" if self.cx.native_scene => tags::Tag {
                fixed_styles: tags::COLUMN,
                ..t
            },
            _ => t,
        };
        // @ref LLP 1069.001 D1 — `input`'s `type` is a literal: a text
        // type is a text field, `checkbox` a form control.
        let canonical_type = controls::canonical_type_attrs(tag, expanded);
        let expanded = canonical_type.as_deref().unwrap_or(expanded);
        if let Some(a) = controls::separate_tab(expanded)? {
            if let Some(sites) = &mut self.sites {
                sites.tab_placement.get_or_insert(a.span);
            }
        } else {
            controls::check_rel_and_tab_role(tag, in_text, expanded)?;
        }
        let control = controls::control(tag, expanded, native_button, drawn)?;
        let wheel = options::wheel(tag, expanded, children)?;
        let expanded = wheel.as_ref().map_or(expanded, |(rest, _)| rest);
        let stepper = controls::stepper_attrs(control, expanded)?;
        if let (Some((_, at)), Some(sites)) = (&stepper, &mut self.sites) {
            sites.stepper.get_or_insert(*at);
        }
        let expanded = stepper.as_ref().map_or(expanded, |(rest, _)| rest);
        let kind = if stepper.is_some() {
            Some("stepper")
        } else if contract_syntax::select_multiple(tag, expanded) {
            Some("select multiple")
        } else {
            control
        };
        let t = kind.map_or(t.clone(), |kind| controls::tag(kind, t.clone()));
        crate::roles::check_widgets(tag, &t, expanded)?;
        let face = drawn_children.or(self.control_children(tag, control, children, *span)?);
        let face = if let Some(a) = expanded.iter().find(|a| a.name == menu_rows::INDICATOR) {
            self.menu_indicator(
                a,
                expanded,
                native_button || drawn,
                face.as_deref().unwrap_or(children),
                *instance,
            )?
            .or(face)
        } else {
            face
        };
        let authored_children = children;
        let children: &[Node] = face.as_deref().unwrap_or(authored_children.as_slice());
        if let (Some("button"), Some(sites)) = (control, &mut self.sites) {
            // The children of a browser's button still hold the element, which it shows.
            if face.is_some() && !Node::walk(children).any(is_progress) {
                let spinner = Node::walk(authored_children).find(|n| is_progress(n));
                sites.button_spinner = sites.button_spinner.or(spinner.map(Node::span));
            }
        }
        options::check_nesting(tag, parent_tag, *span)?;
        // As written: the refusal of a `class` names it, not the rows it expands to.
        options::check_optgroup(tag, attrs, *span)?;
        options::check_datalist(tag, parent_tag, positional, attrs, children, *span)?;
        controls::multiple::check_options(tag, expanded, children)?;
        let option_text = options::held_text(tag, positional, attrs, children, *span)?;
        let (positional, children) = match &option_text {
            Some((text, _)) => (std::slice::from_ref(text), &[][..]),
            None => (positional.as_slice(), children),
        };
        self.check_control_attributes(tag, parent_tag, expanded, kind)?;
        let popup = controls::pushed_select(tag, expanded, self.cx.ios_target)?;
        let expanded = popup.as_deref().unwrap_or(expanded);
        controls::check_link_interactions(tag, t.node_type, expanded)?;
        crate::tables::check(tag, parent_tag, self.in_dl_group, expanded, children, *span)?;
        controls::check_progress(tag, expanded, children)?;
        crate::live_time::check(tag, expanded, *span)?;
        let (dialog, buttons) = menus::alert_cancel(tag, expanded, children)?.unzip();
        let expanded = dialog.as_deref().unwrap_or(expanded);
        let children = buttons.as_deref().unwrap_or(children);
        let alert = self.check_menu_shapes(tag, parent_tag, expanded, children, *span)?;
        let parted = self.alert_parts(tag, expanded, children, alert, *span, *instance);
        // The page refers to a title that lowering marks. A native alert shows its first text as
        // its title, however the alert is laid out.
        if parted.is_some() || alert && self.cx.shortcut_platform != Some("web") {
            self.cx.titled_alerts.insert(*span);
        }
        let children: &[Node] = parted.as_deref().unwrap_or(children);
        let closedby = menus::implied_closedby(tag, expanded, *span, alert);
        let expanded = closedby.as_deref().unwrap_or(expanded);
        let menu_only = menus::menu_only(self, tag, expanded, *span, scope)?;
        let expanded = menu_only.as_deref().unwrap_or(expanded);
        let sheet =
            scroll_bounds::sheet_column((tag, expanded), children, &self.file.components, *span);
        let expanded = sheet.as_deref().unwrap_or(expanded);
        let version = self.parents.scroll_version(tag, expanded, *span);
        let expanded = version.as_deref().unwrap_or(expanded);
        let numeric = controls::range_attrs(tag, control, expanded);
        let expanded = numeric.as_deref().unwrap_or(expanded);
        // @ref LLP 1084 D1, D3 — a grouped list's sheet, before its
        // author's rows, and its sections' shape.
        let grouped = grouped::sheet(tag, expanded, self.cx.shortcut_platform)?;
        let listed;
        let mut sections = None;
        let (expanded, children) = match grouped {
            Some(list) => {
                if list.look.sidebar {
                    let split = self
                        .route_arm_name
                        .as_ref()
                        .is_some_and(|route| self.types.shapes.route_splits.contains_key(route));
                    if !split {
                        return err(
                            "lower-grouped-list",
                            r#"Use `listStyle="sidebar"` on the list named by an iOS or macOS split primary's `navigationScroll`. Elsewhere use `listStyle="inset-grouped"`."#,
                            *span,
                        );
                    }
                }
                let reorder = self.reorder_sections(expanded, children, scope)?;
                let given = reorder.as_deref().unwrap_or(children);
                listed = grouped::list_rows(list, *span, cover, expanded, given);
                sections = Some(self.sections_in(list, given)?);
                (
                    listed.as_slice(),
                    sections.as_deref().expect("sections just set"),
                )
            }
            None => (expanded, children),
        };
        let estimated = self.derived_estimate(tag, expanded, children);
        let expanded = estimated.as_deref().unwrap_or(expanded);
        tags::validate_list(tag, expanded, *span)?;
        let grouped_list = grouped.is_some();
        self.check_collection(tag, expanded, children, *span, scope, grouped_list)?;
        if let Some(origin) = &mut self.origin {
            origin.list_pitch(expanded, children);
        }
        // @ref LLP 1115.000 D16 — whether this list's rows are cells.
        let cells = cells::rows(tag, expanded, children, grouped_list)
            && !(self.components.sectioned_fill && matches!(children, [Node::Children { .. }]));
        // A cell's row is no state part's target (LLP 1121 D8).
        // @ref LLP 1116.020 D1 — a cell's `delete=`, its swipe.
        // A grouped list's section, and the column that holds the section's rows.
        let holds_rows = self.row_depth == GROUPED || self.row_depth == 2 && tag == "column";
        let swiped = self.swiped_rows(children, cells, || {
            !holds_rows && cells::cards(tag, expanded)
        });
        // A row list is a flex item of its column like any carousel;
        // CSS's own fix keeps its spacers' extent from widening that
        // column: `min-width: 0`, unless the author set one (LLP 1070
        // §3.1).
        let row_list = (tag == "list"
            && collection::row_list(expanded)
            && expanded
                .iter()
                .any(|a| a.name == "virtualized" && matches!(a.value, Expr::Bool(true, _)))
            && !expanded.iter().any(|a| a.name == "min-width"))
        .then(|| {
            let mut attrs = expanded.to_vec();
            attrs.push(contract_syntax::Attr {
                name: "min-width".into(),
                value: Expr::Number(0.0, *span),
                span: *span,
                written: IMPLIED,
            });
            attrs
        });
        let expanded = row_list.as_deref().unwrap_or(expanded);
        media::check_session(tag, expanded)?;
        media::check_part(tag, expanded)?;
        crate::frames::check(tag, positional, expanded)?;
        let audio = media::audio_rows(tag, expanded, *span)?;
        let expanded = audio.as_deref().unwrap_or(expanded);
        // @ref LLP 1074 T1 — a box that contains its absolutely positioned
        // descendants on every host is lowered `position: relative`.
        let relative = contain::positioned(
            &t,
            expanded,
            in_svg,
            *span,
            self.host_transforms.contains(&(*span, *instance)),
            || !self.may_hold_absolute(children),
        )?;
        let expanded = relative.as_deref().unwrap_or(expanded);
        let back = self.nav_place.unnamed(first, expanded, *span);
        let expanded = back.as_deref().unwrap_or(expanded);
        let keyed = self.keyed_by_visit(first, expanded, scope)?;
        let expanded = keyed.as_deref().unwrap_or(expanded);
        controls::check_material_placement(tag, t.node_type, expanded)?;
        let has = |names: &[&str]| expanded.iter().any(|a| names.contains(&a.name.as_str()));
        if has(&["keyboardgeometrychange"]) && !(first && tag == "main") {
            return err(
                "lower-keyboardgeometrychange-root",
                "`keyboardgeometrychange` belongs to the root `main`".to_string(),
                *span,
            );
        }
        if tag == "scroll" {
            let named =
                (positional.iter()).any(|word| contract_syntax::is_scroll_document(tag, word));
            scroll_bounds::check(expanded, named, self.parents, *span)?;
        }
        crate::scroll_zoom::check(tag, expanded, children, *span)?;
        crate::image_fade::check(tag, positional.first(), expanded)?;
        controls::check_zero_size(tag, expanded, children, *span)?;
        let defaults = self.stack_default(tag, *span, wrapper, expanded, &mut carried)?;
        let expanded = defaults.as_deref().unwrap_or(expanded);
        let site = self.sites.as_mut().map(|s| &mut s.system_spacing);
        let spaced = crate::system_spacing::lower(tag, expanded, self.cx.shortcut_platform, site)?;
        let expanded = spaced.as_deref().unwrap_or(expanded);
        // @ref LLP 1116.007 D5 — a route that scrolls a grouped list is on
        // the grouped background, unless its author said otherwise.
        let style = |name: &str| self.styles.get(name).map(Vec::as_slice);
        let components = (
            &self.file.components[..],
            &style as &dyn Fn(&str) -> _,
            &self.scrolling,
        );
        let page = &self.nav_place;
        let grouped_page = page.grouped_page(tag, expanded, children, components, *span);
        let expanded = grouped_page.as_deref().unwrap_or(expanded);
        // @ref LLP 1116.009 D3 — and a sheet is never transparent.
        let sheet_page = self.nav_place.sheet_page(expanded, *span);
        let expanded = sheet_page.as_deref().unwrap_or(expanded);
        self.nav_place.sheet_edge(self.b.plan(), expanded)?;
        let mut nav_place = self
            .nav_place
            .enter(first, tag, expanded, children, *span)?;
        if self.cx.shortcut_platform == Some("macos") {
            if let routes::NavPlace::InRoute {
                in_toolbar: true,
                header_tabs,
                ..
            } = &mut nav_place
            {
                *header_tabs = header_tabs.enter(tag, children, *span, *instance);
            }
        }
        let is_route = self.nav_place.is_route(expanded);
        self.check_route_parts(is_route, tag, expanded)?;
        let root = parent_tag.is_none() && arm.is_none() && order == 0;
        checks::check_navigation_root(tag, root, expanded, *span)?;
        // @ref LLP 1121 D8 — the state parts, folded or recorded.
        let target = if native_button {
            Some(crate::states::StateTarget::NativeButton)
        } else if matches!(control, Some("select" | "checkbox" | "range")) {
            Some(crate::states::StateTarget::NativeFocusOutline)
        } else if control.is_some() || t.node_type == NodeType::Control {
            Some(crate::states::StateTarget::NativeControl)
        } else if self.row_depth == 1 {
            Some(crate::states::StateTarget::ListRow)
        } else {
            None
        };
        let run = t.node_type == NodeType::Text
            && parent_tag
                .and_then(tags::tag)
                .is_some_and(|p| p.node_type == NodeType::Text);
        let from_around = self.child_looks(
            tag,
            &named,
            (parent, arm),
            *instance,
            (target, run),
            scope,
            locals,
        )?;
        let has_state_part = expanded
            .iter()
            .any(|a| contract_syntax::state::state_of(&a.name).is_some());
        checks::check_state_parts(run, has_state_part, expanded, &named.rows)?;
        self.list_actions.instance = *instance;
        let list_button = if tag == "button" && !self.list_actions.actions.is_empty() {
            self.list_button_attrs(expanded)
        } else {
            None
        };
        let expanded = list_button.as_deref().unwrap_or(expanded);
        let states = if has_state_part {
            let mut implied: Vec<(&str, Expr)> = t
                .fixed_styles
                .iter()
                .chain(accent)
                .filter_map(|(id, v)| {
                    Some((
                        crate::states::row_name(*id)?,
                        Expr::Str(v.to_string(), *span),
                    ))
                })
                .collect();
            implied.extend(
                self.link_colour(tag, parent_tag, expanded, children)
                    .map(|e| ("color", e)),
            );
            self.fold_states(
                tag,
                expanded,
                target,
                &implied,
                class_len,
                scope,
                locals,
                &class_choices,
            )?
        } else {
            None
        };
        let expanded = states.as_ref().map_or(expanded, |s| s.attrs.as_slice());
        if let Some(error) = crate::lint::inset_conflict(expanded) {
            return Err(error);
        }
        let mut bindings: Vec<BindingsRow> =
            Vec::with_capacity(t.fixed_styles.len() + t.fixed_props.len() + expanded.len());
        let mut handlers: Vec<(EventKind, exact_plan::ActionsId, Vec<Code>)> = Vec::new();
        if let Some((action, origin)) = self.list_actions.captures.get_mut(&(*span, *instance)) {
            *origin = arm;
            handlers.push((EventKind::Contextmenu, *action, vec![]));
        }
        // Return and menu commands are available only with a selection.
        if tag == "list" && !expanded.iter().any(|a| a.name == "delete") {
            let menu = self.list_actions.captures.contains_key(&(*span, *instance));

            if let Some(reader) = expanded.iter().find(|a| {
                (menu && a.name == "contextPopover")
                    || (a.name == "press"
                        && self
                            .handler_target(a)
                            .is_ok_and(|(_, _, _, tys)| Ty::list_action(tys)))
            }) {
                bindings.push(self.selection_binding(reader, expanded, scope, locals)?);
            }
        }
        let mut surface: Option<exact_plan::SurfacesId> = None;
        for (style, value) in t.fixed_styles.iter().chain(accent) {
            bindings.push(style_row(*style, self.fixed(true, value), IMPLIED));
        }
        for (prop, value) in t.fixed_props {
            bindings.push(prop_row(*prop, self.fixed(false, value), IMPLIED));
        }
        // A window without routes still needs a native bar owner.
        if parent.is_none()
            && !expanded
                .iter()
                .any(|a| matches!(a.name.as_str(), "navigationBar" | "navigationKey"))
            && children
                .iter()
                .any(|n| button_spinner::toolbar(n, "window"))
        {
            bindings.push(prop_row(
                exact_kernel_style::PropId::NavigationBar,
                self.fixed(false, "auto"),
                IMPLIED,
            ));
        }
        if tag == "text" && parent_tag == Some("button") {
            if let Some(titles) = self.sizing_titles(scope, locals)? {
                bindings.push(prop_row(
                    exact_kernel_style::PropId::TextReservation,
                    titles,
                    IMPLIED,
                ));
            }
        }
        let payload_control = contract_syntax::payload_control(tag, attrs);
        if payload_control == Some("date multiple") {
            bindings.push(style_row(
                StyleId::Height,
                self.fixed(true, "360px"),
                IMPLIED,
            ));
        }
        if let Some((_, at)) = wheel.as_ref() {
            if let Some(sites) = &mut self.sites {
                sites.select_wheel.get_or_insert(*at);
            }
            let on = self.b.constant(&Value::Bool(true));
            bindings.push(prop_row(exact_kernel_style::PropId::SelectWheel, on, true));
            for (style, value) in [(StyleId::Width, "100%"), (StyleId::Height, "216px")] {
                bindings.push(style_row(style, self.fixed(true, value), IMPLIED));
            }
        }
        if let Some((_, true)) = option_text {
            // The menu of a host splits the text. HTML has `rows` on a `textarea` only, so a page
            // prints nothing for it here.
            let rows = self.b.constant(&Value::Number(2.0));
            bindings.push(prop_row(exact_kernel_style::PropId::Rows, rows, IMPLIED));
        }
        if cells {
            let rows = self.b.constant(&Value::Bool(true));
            bindings.push(prop_row(
                exact_kernel_style::PropId::ListRows,
                rows,
                IMPLIED,
            ));
        }
        if let Some(acting) = acting {
            let said = self.b.constant(&Value::Bool(acting));
            bindings.push(prop_row(
                exact_kernel_style::PropId::GroupedAction,
                said,
                IMPLIED,
            ));
        }
        // Only Count writes a grouped edge. The sheet implies both the row and its title.
        let count = self.cx.native_scene
            && !self.cx.android_target
            && !self.cx.web_target
            && grouped::count::text(n);
        if let Some(row) = separated.or(count.then_some(false)) {
            let on = self.b.constant(&Value::Bool(row));
            bindings.push(prop_row(
                exact_kernel_style::PropId::GroupedRowSeparator,
                on,
                count,
            ));
        }
        // @ref LLP 1115.000 D6 — the author's own disabled look: no default dim.
        let styled = states.as_ref().map_or_else(
            || self.styles_disabled(expanded, scope),
            |s| s.disabled_look,
        );
        if styled {
            let styled = self.b.constant(&Value::Bool(true));
            bindings.push(prop_row(
                exact_kernel_style::PropId::DisabledStyled,
                styled,
                IMPLIED,
            ));
        }
        self.link_color(
            tag,
            parent_tag,
            expanded,
            children,
            *span,
            scope,
            locals,
            &mut bindings,
        );
        if !grouped_heading {
            self.heading_style(tag, expanded, scope, locals, &mut bindings)?;
        }
        // UIKit presents the options inside the field. Keep their control out of the flow.
        if self.cx.ios_target && kind == Some("select multiple") {
            use exact_kernel_style::StyleId;
            for (style, value) in [
                (StyleId::PositionType, "absolute"),
                (StyleId::Width, "0"),
                (StyleId::Height, "0"),
            ] {
                bindings.push(style_row(style, self.fixed(true, value), IMPLIED));
            }
        }
        // CSS Overflow 4 §5.1.1: a clamped text ends in an ellipsis. A browser draws it, and a
        // native host reads it from this row.
        if self.cx.native_scene && crate::shorthands::clamped(tag, expanded) {
            let end = self.fixed(true, "ellipsis");
            bindings.push(style_row(
                exact_kernel_style::StyleId::TextOverflow,
                end,
                IMPLIED,
            ));
        }
        if tag == "time" && expanded.iter().any(|a| a.name == "format" && matches!(&a.value, Expr::Str(v, _) if matches!(v.as_str(), "relative" | "timer" | "countdown"))) {
            bindings.push(style_row(exact_kernel_style::StyleId::FontVariantNumeric, self.fixed(true, "tabular-nums"), IMPLIED));
        }

        // @ref LLP 1069.001 — an indeterminate
        // `progress` (no `value`, LLP 1116 D8) is busy, as ARIA's
        // `aria-busy`: a bool, which a fixed prop (text) cannot be.
        // @ref LLP 1115.000 D10.2 — a determinate one is full width, as a
        // range is; the indicator keeps its 20 by 20.
        if tag == "progress" {
            if controls::full_width(tag, expanded) {
                for (style, value) in controls::FULL_WIDTH {
                    bindings.push(style_row(*style, self.fixed(true, value), IMPLIED));
                }
            } else {
                let busy = self.b.constant(&Value::Bool(true));
                bindings.push(prop_row(
                    exact_kernel_style::PropId::AccessibilityBusy,
                    busy,
                    IMPLIED,
                ));
            }
        }
        // @ref LLP 1048.003 D4 — the page scrolls where this does.
        let positional = match positional {
            [word] if contract_syntax::is_scroll_document(tag, word) => {
                if let Some(bound) = attrs.iter().find(|a| a.name == "document") {
                    return err(
                        "lower-attr-tag",
                        "`scroll` takes `document` or `document=(…)`, not both",
                        bound.span,
                    );
                }
                let document = self.b.constant(&Value::Bool(true));
                bindings.push(prop_row(
                    exact_kernel_style::PropId::ScrollDocument,
                    document,
                    true,
                ));
                &[][..]
            }
            [word] if self.control_word(tag, word, control, expanded, &mut bindings)? => &[][..],
            all => all,
        };
        if let Some(first) = positional.first() {
            let Some(prop) = t.positional else {
                return err(
                    "lower-positional",
                    if tag == "scroll" {
                        "`scroll` takes one word, `document`: `scroll document`".to_owned()
                    } else {
                        format!("`{tag}` takes no positional argument")
                    },
                    first.span(),
                );
            };
            // @ref LLP 1116.007 D3.1 — a symbol by another spelling is its role.
            let role = (values::prop_syntax(tag, prop) == values::PropSyntax::Symbol)
                .then(|| crate::symbols::roles(&mut self.cx, first))
                .flatten();
            let first = role.as_ref().unwrap_or(first);
            let code = attrs::compile_positional_prop(self, tag, first, prop, scope, locals)?;
            bindings.push(prop_row(prop, code, true));
        }
        if positional.len() > 1 {
            return err(
                "lower-positional",
                format!("`{tag}` takes at most one positional argument"),
                positional[1].span(),
            );
        }
        let mut origins = self
            .sites
            .as_ref()
            .map(|_| vec![Origin::Tag; bindings.len()]);
        let font = self.font_use(expanded)?;
        // @ref LLP 1024 D1 — a module tag's own attribute named like
        // a row its box never uses is refused, not bound to nothing;
        // a class's rows are the style's, never a prop. By name over
        // the authored list: `expanded` is rewritten above (an
        // animation shorthand and its longhands compose), so a
        // position in it does not say whose an attribute is.
        let is_module = native::is_module_tag(tag);
        let mut refused: Vec<&str> = Vec::new();
        if is_module {
            for a in attrs.iter().filter(|a| a.name != "class") {
                if let Some(err) = native::refused(&self.cx, tag, a) {
                    refused.push(a.name.as_str());
                    self.errors.push(err);
                }
            }
        }
        let flex = tags::flex_container(tag, expanded);
        self.element_children = !children.is_empty();
        let mut row_choices = std::collections::BTreeMap::new();
        let written = WrittenRows {
            states: states.as_ref(),
            sheet_len,
            class_len,
            class_label: class_label.as_deref(),
            class_spans: &class_spans,
            class_choices: &class_choices,
        };
        for (index, a) in expanded.iter().enumerate() {
            let first_binding = bindings.len();
            if let Some(e) = flex.and_then(|f| tags::multicol_on_flex(f, a).err()) {
                self.errors.push(e);
                continue;
            }
            if let Err(e) = crate::containment::check_view_that_fits(tag, a, expanded) {
                self.errors.push(e);
                continue;
            }
            if (is_module && native::leftover(tag, a))
                || refused.contains(&a.name.as_str())
                || a.name == menu_rows::INDICATOR
                || a.name == "gesture"
                || dataset::paint_part(&a.name)
                || dataset::authored(tag, &a.name)
            {
                continue;
            }
            if let Some(value) = crate::a11y_merge::replaced_hidden(a) {
                let prop = exact_kernel_style::PropId::AccessibilityElementsHidden;
                let ty = scope
                    .probe(value, &self.types.shapes)
                    .unwrap_or(Ty::Unknown);
                let checked =
                    values::check_prop_value(&self.cx, "aria-hidden", value, a.span, prop, &ty);
                self.errors.extend(checked.err());
                continue;
            }
            let own;
            let native = self.cx.native_scene;
            let a = match disclosure::own(tag, a, native)
                .or_else(|| crate::a11y_merge::details(a, native))
            {
                Some(None) => continue,
                Some(Some(renamed)) => {
                    own = renamed;
                    &own
                }
                None => a,
            };
            if let Some(e) = crate::handlers::unheard_toggle(tag, expanded, a, self.in_header) {
                self.errors.push(e);
                continue;
            }
            let choices = self.placeholder_choices(tag, expanded, a, scope)?;
            let a = choices.as_ref().unwrap_or(a);
            let scoped = self.hint_ids.scoped(a, *instance, arm);
            if let Err(e) = self.attr(
                tag,
                payload_control,
                (scoped.as_ref().unwrap_or(a), expanded),
                scope,
                locals,
                &mut bindings,
                &mut handlers,
                &mut surface,
                Some(*instance),
                &font,
            ) {
                if e.id != "forma-unknown-token" || !self.cx.refused_colors.contains(&e.span) {
                    self.errors.push(native::name_the_fix(n, e));
                }
            }
            if let Some(origins) = &mut origins {
                written.record(
                    index,
                    a,
                    (first_binding, &bindings),
                    &mut row_choices,
                    origins,
                );
            }
        }
        // @ref LLP 1116.006 D2 — no box where no split shows it (the web shell shows it).
        if routes::split_placeholder(expanded).is_some() {
            let none = self.fixed(true, "none");
            bindings.push(style_row(StyleId::Display, none, IMPLIED));
            if let Some(origins) = &mut origins {
                origins.resize(bindings.len(), Origin::Tag);
            }
        }
        if button.as_ref().is_some_and(|b| !b.native)
            && !bindings
                .iter()
                .any(|b| b.kind == BindingKind::Style && b.id == StyleId::Appearance as u16)
        {
            let none = self.fixed(true, "none");
            bindings.push(style_row(StyleId::Appearance, none, IMPLIED));
            if let Some(origins) = &mut origins {
                origins.resize(bindings.len(), Origin::Tag);
            }
        }
        let mut native_font = button.as_ref().map(|b| b.native);
        if t.node_type == NodeType::TextInput {
            native_font = Some(self.field_appearance(tag, expanded, *span, &mut bindings)?);
            if let Some(origins) = &mut origins {
                origins.resize(bindings.len(), Origin::Tag);
            }
        } else if let Some(a) = crate::fields::textfield_elsewhere(expanded) {
            // @ref LLP 1116.007 D4
            return err(
                "lower-appearance",
                "`appearance=\"textfield\"` is for a text field (an `input`, a `textarea`): it drops a number input's stepper and changes nothing else. Write `\"auto\"` or `\"none\"` here",
                a.span,
            );
        }
        checks::check_hit_slop(tag, &t, native_button, expanded)?;
        crate::attrs::check_owner_clearance(expanded)?;
        crate::attrs::check_layout_pan(
            expanded,
            native_button || matches!(t.node_type, NodeType::View | NodeType::Pressable),
        )?;
        crate::attrs::check_gesture_offset(expanded)?;
        self.check_gesture_handlers(expanded, span, &handlers);
        // @ref LLP 1069.001 D8 — rows a control derives.
        if control.is_some() && controls::derived_rows(&mut bindings) {
            if let Some(origins) = &mut origins {
                origins.resize(bindings.len(), Origin::Own(None));
            }
        }
        if t.node_type == NodeType::NativeView {
            let rest: Vec<&Attr> = expanded
                .iter()
                .filter(|a| native::leftover(tag, a))
                .chain(declared)
                .collect();
            let made =
                self.native_bindings(tag, &rest, scope, locals, &mut bindings, &mut handlers);
            if let Err(e) = made {
                self.errors.push(e);
            }
            if let Some(origins) = &mut origins {
                origins.resize(bindings.len(), Origin::Own(None));
            }
        }
        if tag == "scroll" && !self.list_actions.actions.is_empty() {
            if let Some(binding) = self.list_binding(expanded, children, scope, locals)? {
                bindings.push(binding);
                if let Some(origins) = &mut origins {
                    origins.push(Origin::Own(None));
                }
            }
        }
        self.data_row(
            tag,
            expanded,
            class_len,
            scope,
            locals,
            &mut bindings,
            &mut origins,
        );
        // Two bindings for one row — a style's and the node's own, a
        // tag's fixed row and an attribute — the last one wins.
        let competing = crate::class::dedup_bindings(
            &mut bindings,
            &mut origins,
            self.authored_choices.is_some(),
        );
        self.check_holds_children(tag, &t, children)?;
        if t.node_type.is_text_leaf() {
            text_children::check(
                tag,
                positional,
                expanded,
                vertical,
                children,
                &self.components,
            )?;
        }
        self.record_text_style(
            tag,
            native_font,
            t.fixed_props
                .contains(&(exact_kernel_style::PropId::AccessibilityRole, "heading")),
            expanded,
            *span,
            *instance,
        );
        // Before the node is made: a refusal leaves no node behind.
        let looks = states.as_ref().map_or(&[][..], |s| s.looks.as_slice());
        let class = class_label.as_deref().map(|label| (label, &class_spans));
        let StateLooks {
            rows: mut look_rows,
            sites: look_sites,
            omissions: mut look_omissions,
        } = self.state_looks(tag, looks, class, scope, locals, &font)?;
        look_rows.extend(from_around);
        self.bind_navigation(first, *span, scope, locals, &mut bindings, &mut origins)?;
        let group = if tag == "fieldset" {
            self.group_scope(children, scope, arm, *span, &mut bindings, &mut origins)?
        } else {
            None
        };
        let container = self.text_container(
            (tag, t.node_type),
            run,
            expanded,
            &mut bindings,
            &mut origins,
            (scope, locals),
        )?;
        let has_words = container.as_ref().is_some_and(|c| c.words.is_some());
        let (word_handlers, handler_refs): (Vec<_>, Vec<_>) = handlers
            .iter()
            .map(|(e, a, c)| (*e, *a, c.as_slice()))
            .partition(|(e, _, _)| has_words && text_children::observes_words(*e));
        let items = container.as_ref().is_some_and(|c| c.items);
        let id = self.b.node(
            container.as_ref().map_or(t.node_type, |c| c.kind) as u8,
            parent,
            arm,
            order,
            &bindings,
            &handler_refs,
            surface,
        );
        if !look_rows.is_empty() {
            self.b.set_looks(id, &look_rows);
        }
        if let Some(sites) = &mut self.sites {
            if let Some(authored) = &self.authored_choices {
                authored.record(
                    sites,
                    id,
                    self.b.plan(),
                    &bindings,
                    origins.as_deref().expect("site origins"),
                    &competing,
                    &look_rows,
                    attrs.iter().find(|attr| attr.name == "class"),
                    &self.styles,
                );
            }
            let origins = origins.as_deref().expect("site origins");
            crate::overflow::record_scroll_box(sites, id, (tag, &t), expanded);
            sites.record_filter(&t, *span);
            sites.record_bindings(id, self.b.plan(), attrs, &bindings, origins);
            debug_assert_eq!(sites.nodes.len(), id.0 as usize);
            let mut site = sites::node_site(
                *span,
                self.components.active_instance.unwrap_or(0) + *instance,
                parent.map(|p| p.0).or(self.site_parent),
                button,
                &bindings,
                origins,
                look_sites,
            );
            site.presentation = match tag.as_str() {
                _ if grouped_row => Some(Presentation::Grouped(
                    if native_button {
                        Err((*span, "the platform draws this button"))
                    } else {
                        grouped::value_row(&self.cx, n, expanded)
                    },
                    grouped::actions::disclosure_source(&self.cx, children, *span),
                )),
                "header" => Some(Presentation::Header),
                _ => (grouped.and_then(|list| list.look.variant())).map(Presentation::List),
            };
            site.component_def = self.components.active_def;
            site.slot_hosts = self.site_slot_hosts.clone();
            site.omitted = if look_omissions.is_empty() {
                omitted_readers
            } else {
                // A base omission explains a default before a state-only omission.
                look_omissions.extend(omitted_readers);
                look_omissions
            };
            site.end = sites.extents.get(span).copied().unwrap_or(*span);
            site.part = self
                .part_names
                .iter()
                .find(|(node, _)| node == span)
                .map(|(_, part)| part.clone());
            site.library = self
                .library_nodes
                .iter()
                .find(|(node, _)| node == span)
                .map(|(_, identity)| identity.clone());
            if let Some(at) = segments {
                sites.required_segments.push((id.0, at));
            }
            sites.nodes.push(site);
        }
        let child = container.and_then(|c| c.words).map(|w| {
            self.word_node(
                id,
                arm,
                w,
                &word_handlers,
                attrs,
                *span,
                *instance,
                &competing,
            )
        });
        if let Some(sites) = &mut self.sites {
            for (row, choice) in row_choices {
                let owner = child
                    .filter(|_| {
                        !bindings
                            .iter()
                            .any(|b| b.kind == BindingKind::Style && b.id == row)
                    })
                    .unwrap_or(id);
                sites.pending.push(crate::selection::Pending {
                    key: (u64::from(owner.0) << 32) | row as u64,
                    choice,
                    scope: scope.clone(),
                    locals,
                    def: self.components.active_def,
                });
            }
        }
        if !named.rows.is_empty() {
            if let Some(sites) = &mut self.sites {
                sites
                    .pressed_children
                    .extend(child_looks::pressed(&named.rows));
            }
            self.name_children(id, *instance, named.rows);
        }
        let children = if let Some(actions) = actions {
            std::borrow::Cow::Owned(actions)
        } else if let Some(sections) = sections {
            std::borrow::Cow::Owned(sections)
        } else if let Some(rows) = swiped {
            std::borrow::Cow::Owned(rows)
        } else if let Some(face) = face {
            std::borrow::Cow::Owned(face)
        } else if let Some(parts) = parted.or(buttons).or(disclosed) {
            std::borrow::Cow::Owned(parts)
        } else if let Some(bodies) =
            crate::tables::implied_bodies(tag, authored_children, *span, *instance)
        {
            std::borrow::Cow::Owned(bodies)
        } else if let Some(children) = symbol.or(menu_children).or(bar_children) {
            std::borrow::Cow::Owned(children)
        } else if option_text.is_some() {
            std::borrow::Cow::Borrowed(&[][..])
        } else if let Some(children) = player_children {
            std::borrow::Cow::Owned(children)
        } else {
            std::borrow::Cow::Borrowed(written_children.as_slice())
        };
        let is_button = native_button || t.node_type == NodeType::Pressable;
        let (menu_parent, button_context) =
            menu_rows::Parent::step(self.menu_parent, tag, control, is_button, expanded);
        let radio_group = self.radio_picker(expanded, &children, control_size.as_deref());
        carried.extend(control_size.map(|size| *size));
        Ok(ElementStep {
            id: if items { id } else { child.unwrap_or(id) },
            first_child: usize::from(items && child.is_some()),
            radio_group,
            carried,
            group,
            children,
            tag: if items { "view" } else { tag },
            enters: tag == "svg",
            positioned: parent_tag.is_none()
                || expanded
                    .iter()
                    .rev()
                    .find(|a| a.name == "position")
                    .is_some_and(|a| !matches!(&a.value, Expr::Str(v, _) if v == "static"))
                || t.fixed_styles
                    .iter()
                    .any(|(id, v)| *id == StyleId::PositionType && *v != "static"),
            button_context,
            menu_parent,
            parents: self.parents.inside(tag, t.fixed_styles, expanded),
            horizontal_flex: (!attrs
                .iter()
                .any(|a| a.name == "class" && !matches!(a.value, Expr::Ident(..))))
            .then(|| {
                warnings::horizontal_flex(t.fixed_styles, |name| {
                    expanded.iter().rfind(|a| a.name == name)
                })
            })
            .flatten(),
            nav_place,
            // A row that says `delete=` is its swipe's `scroll` (swipe_rows.rs):
            // the author's row is the scroll's content, a row still.
            rows: if grouped_list {
                GROUPED
            } else if cells
                || self.row_depth == 1 && expanded.iter().any(|a| a.name == "swipeTrailing")
            {
                1
            } else {
                0
            },
        })
    }
}
