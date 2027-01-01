//! The carried columns' link (LLP 1190 C4): every property of the kernel schema without
//! a row of its own in the admission table is carried as a column of the schema's kind.
//! A product names [`COLUMNS`] only when its plan sets such a property, so the table of
//! kinds, the store, the value rules and admission's part are in no other product.
use crate::{catalog, panels, support, support::Lower, Admission};
use alloc::{format, string::String};
use exact_core::scene_delta::columns::{link, Kind, Link, Value};
use exact_plan::{BindingKind, BindingsRow, Plan};

#[derive(Default)]
pub struct ColumnState {
    pub authored: (u32, u32),
    #[cfg(exact_mac_meter)]
    pub range: Option<[f32; 3]>,
}

#[derive(Clone, Copy)]
pub struct ColumnLink {
    /// Only the Windows pointer presenter mounts a cursor outside AppKit.
    #[cfg(feature = "windows-cursor")]
    pub windows_cursor: bool,
    /// The store and each kind's value rule.
    pub store: &'static Link,
    /// The kind a property of this ordinal is carried as, where it is.
    pub kind: fn(u16) -> Option<Kind>,
    /// What a host reads of a node's columns beside its authored state: the node's
    /// flags with a carried `focusable` and `disabled` applied, given the flags it has
    /// and the two bits, as the current engine's walk reads the properties.
    pub flags: fn(&exact_core::scene_delta::Properties, u32, [u32; 2]) -> u32,
    /// The accessibility state bits a node's columns author, by the scene's table of
    /// states, and a range's value in millionths of its range: what a host is given of
    /// them in the node's authored row.
    pub state: fn(&exact_core::scene_delta::Properties) -> ColumnState,
    /// Admission's part: a carried property is not missing, and a shape the carried
    /// properties select that the core does not mount is.
    pub admit: fn(&Plan, &mut Admission),
    /// Write one node's column from a binding's value through the store given; `false`
    /// where the value was of another kind and the column is unset.
    pub publish: Publish,
    /// What a name of a field's `decorationStyles` table paints.
    #[cfg(any(exact_field_decorations, feature = "field-decorations"))]
    pub decoration: fn(&Plan, &str, &str) -> Option<[u32; 6]>,
    #[cfg(exact_inline_atoms)]
    pub atoms: crate::AtomLink,
    /// An authored test leaves a style at its initial value while the core cannot read
    /// the value that the app gives it.
    #[cfg(not(exact_core_product))]
    pub lenient: bool,
    /// An authored test ignores what only a host shows or performs.
    #[cfg(not(exact_core_product))]
    pub authored: bool,
    /// Every node carries the `visibility` that it declares.
    #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
    pub visibility: bool,
    /// Publish hidden nodes as empty boxes while keeping independently visible children.
    #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
    pub project_visibility: bool,
}

impl ColumnLink {
    pub(crate) fn authored(&self) -> bool {
        #[cfg(not(exact_core_product))]
        return self.authored;
        #[cfg(exact_core_product)]
        false
    }

    pub fn projects_visibility(&self) -> bool {
        #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
        return self.project_visibility;
        #[cfg(all(exact_core_product, not(exact_canvas_visibility)))]
        false
    }

    pub fn visibility(&self) -> bool {
        #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
        return self.visibility;
        #[cfg(all(exact_core_product, not(exact_canvas_visibility)))]
        false
    }

    pub(crate) fn lenient(&self) -> bool {
        #[cfg(not(exact_core_product))]
        return self.lenient;
        #[cfg(exact_core_product)]
        false
    }
}
pub type Publish = fn(
    &'static Link,
    &mut exact_core::Turn<'_>,
    exact_core::SlotId,
    u16,
    Kind,
    Option<&exact_plan::Value>,
) -> Result<bool, exact_core::CoreFault>;
pub const COLUMNS: ColumnLink = ColumnLink {
    #[cfg(feature = "windows-cursor")]
    windows_cursor: false,
    store: &Link {
        line: unset_line,
        ..link(exact_num::push_js)
    },
    #[cfg(any(exact_field_decorations, feature = "field-decorations"))]
    decoration: |_, _, _| None,
    #[cfg(exact_inline_atoms)]
    atoms: crate::AtomLink::NONE,
    #[cfg(not(exact_core_product))]
    lenient: false,
    #[cfg(not(exact_core_product))]
    authored: false,
    #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
    visibility: false,
    #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
    project_visibility: false,
    kind: if cfg!(exact_confirm_leave)
        || support::FIELD_PAINT
        || support::INLINE_ATOMS
        || support::VIDEO_POLICY
        || support::WAKE_ROWS
        || support::ORIENTATION_ROWS
        || support::KEYBOARD_CONTEXT
        || support::WINDOW_REQUESTS
        || support::KEYBOARD_ACCESSORY
        || support::WRITING_SUGGESTIONS
        || (support::WHEEL_ROWS && cfg!(exact_host_appkit))
    {
        support::held_kind
    } else {
        assert!(!cfg!(exact_confirm_leave));
        support::carried
    },
    flags,
    state,
    admit,
    publish,
};

// Validate before JSON encoding can turn a non-finite offset into null.
// A bad record unsets just this column and leaves the editor's value intact.
#[cfg(any(test, exact_field_decorations, feature = "field-decorations"))]
fn decoration_json(record: &exact_plan::Value) -> Option<String> {
    use core::fmt::Write;
    use exact_plan::{value::quote_json, Value};
    use exact_schema::decorations::offset;
    let Value::Record(fields) = record else {
        return None;
    };
    let [text, Value::List(spans)] = fields.as_slice() else {
        return None;
    };
    let mut json = String::from("[");
    quote_json(text.as_str()?, &mut json);
    json.push_str(",[");
    for (i, span) in spans.iter().enumerate() {
        let Value::Record(fields) = span else {
            return None;
        };
        let [name, start, end] = fields.as_slice() else {
            return None;
        };
        let start = offset(start.as_number()?)?;
        let end = offset(end.as_number()?)?;
        if i != 0 {
            json.push(',');
        }
        json.push('[');
        quote_json(name.as_str()?, &mut json);
        write!(json, ",{start},{end}]").unwrap();
    }
    json.push_str("]]");
    Some(json)
}

/// A binding's value as the operand a column's rule reads: a boolean, a number, a
/// string, or a value that is none of them and so of no column's kind.
fn publish(
    store: &'static Link,
    turn: &mut exact_core::Turn<'_>,
    id: exact_core::SlotId,
    column: u16,
    kind: Kind,
    value: Option<&exact_plan::Value>,
) -> Result<bool, exact_core::CoreFault> {
    use exact_core::scene_delta::Operand;
    use exact_plan::Value;
    let value = match value {
        Some(Value::Option(Some(inner))) => Some(inner.as_ref()),
        Some(Value::Option(None)) => None,
        other => other,
    };
    #[cfg(any(exact_field_decorations, feature = "field-decorations"))]
    if column == crate::vocab::PropId::Decorations as u16 {
        let json = value.and_then(decoration_json);
        let paint = value.map(|_| json.as_deref().map_or(Operand::Other, Operand::Text));
        return turn.set_column(store, id, column, kind, paint);
    }
    #[cfg(exact_inline_atoms)]
    if column == crate::vocab::PropId::AtomFaces as u16 {
        let json = value.and_then(crate::atoms::faces_json);
        turn.set_atoms(id, true, json.as_deref())?;
        let faces = value.map(|_| json.as_deref().map_or(Operand::Other, Operand::Text));
        return turn.set_column(store, id, column, kind, faces);
    }
    let operand = value.map(|value| match value {
        Value::Bool(on) => Operand::Bool(*on),
        Value::Number(n) => Operand::Number(*n),
        other => other.as_str().map_or(Operand::Other, Operand::Text),
    });
    // A computed screen request outside its grammar is unset and journaled.
    // The compiler refuses such a literal (LLP 1172.008.001).
    let operand = match operand {
        Some(Operand::Text(word))
            if support::WAKE_ROWS
                && column == crate::vocab::PropId::Wakelock as u16
                && !matches!(word, "screen" | "none") =>
        {
            Some(Operand::Other)
        }
        Some(Operand::Text(word))
            if support::ORIENTATION_ROWS
                && column == crate::vocab::PropId::Orientationlock as u16
                && !exact_plan::orientation::WORDS.contains(&word) =>
        {
            Some(Operand::Other)
        }
        Some(Operand::Text(word))
            if support::WINDOW_REQUESTS
                && column == crate::vocab::PropId::Screencapture as u16
                && word != "none" =>
        {
            Some(Operand::Other)
        }
        Some(Operand::Number(level))
            if support::WINDOW_REQUESTS
                && column == crate::vocab::PropId::Screenbrightness as u16
                && !(0.0..=1.0).contains(&level) =>
        {
            Some(Operand::Other)
        }
        operand => operand,
    };
    let ok = turn.set_column(store, id, column, kind, operand)?;
    #[cfg(all(
        exact_native,
        any(not(exact_core_product), all(exact_hint_size, exact_field_sizing))
    ))]
    if column == crate::vocab::PropId::Dataset as u16 {
        turn.set_hint_size(
            id,
            value
                .and_then(Value::as_str)
                .and_then(crate::native_tables::placeholder_size),
        )?;
    }
    #[cfg(exact_native_measure)]
    {
        use crate::vocab::PropId;
        let tag = column == PropId::NativeViewModuleName as u16;
        if tag || column == PropId::NativeViewProps as u16 {
            turn.native_measure_input(id, tag, value.and_then(Value::as_str))?;
        }
    }
    if column == crate::vocab::PropId::ButtonStyle as u16 {
        use exact_core::style_ir::{StyleOperand, StylePropId, StyleValue};
        let ordinal = value
            .and_then(Value::as_str)
            .and_then(|word| exact_schema::BUTTON_STYLES.iter().position(|&s| s == word));
        turn.set_style_value(
            id,
            StylePropId::BUTTON_STYLE,
            ordinal.map(|i| StyleOperand::Value(StyleValue::Keyword(i as u16 + 1))),
        )?;
    }
    if exact_core::style_ir::TEXT_LANGUAGE && column == crate::vocab::PropId::Lang as u16 {
        use exact_core::style_ir::{Language, StyleOperand, StylePropId, StyleValue};
        let language = value.and_then(Value::as_str).map(|tag| {
            let language = exact_schema::Language::parse(tag).bytes();
            StyleOperand::Value(StyleValue::Language(Language::new(language)))
        });
        turn.set_style_value(id, StylePropId::LANGUAGE, language)?;
    }
    // A box takes the popover's own layout kind, at mount where the plan holds the value and here
    // where it is computed. Text keeps its kind and leaves the flow. Without the start edges, its
    // place beside the button would limit its width.
    if cfg!(any(
        not(exact_core_product),
        exact_text_popover,
        exact_popovers,
        target_os = "linux"
    )) && column == crate::vocab::PropId::Popover as u16
    {
        if turn.is_text(id) {
            leave_flow(turn, id, value.is_some())?;
        } else {
            turn.popover_present(id, value.is_some())?;
        }
    }
    if exact_core::layout_seam::SIZING_TITLES
        && column == crate::vocab::PropId::TextReservation as u16
    {
        let titles = value.and_then(Value::as_str).filter(|t| !t.is_empty());
        turn.set_sizing_titles(id, titles)?;
    }
    if column == crate::vocab::PropId::Markup as u16 {
        let markdown = ok
            && value
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("markdown"));
        turn.set_markdown(id, markdown)?;
    }
    #[cfg(exact_inline_atoms)]
    if column == crate::vocab::PropId::Atoms as u16 {
        turn.set_atoms(id, false, value.and_then(Value::as_str))?;
    }
    if column == crate::vocab::PropId::ViewBox as u16 {
        let size = if ok {
            value.and_then(Value::as_str).and_then(view_box_size)
        } else {
            None
        };
        turn.set_svg_view_box(id, size)?;
    }
    if column == crate::vocab::PropId::Rows as u16 {
        let rows = if ok {
            value.and_then(|v| match v {
                Value::Number(n)
                    if n.is_finite() && crate::vocab::f64_fract_is_zero(*n) && *n >= 1.0 =>
                {
                    Some((*n as i64).clamp(1, 1024) as u32)
                }
                _ => None,
            })
        } else {
            None
        };
        turn.set_textarea_rows(id, rows)?;
    }
    if column == crate::vocab::PropId::ColSpan as u16
        || column == crate::vocab::PropId::RowSpan as u16
    {
        let is_row = column == crate::vocab::PropId::RowSpan as u16;
        let span = if ok {
            value.and_then(|v| match v {
                Value::Number(n) if n.is_finite() => {
                    let n = *n as i64;
                    Some(if n < 0 {
                        1
                    } else if is_row {
                        n.clamp(0, 65534) as u32
                    } else {
                        n.clamp(1, 1000) as u32
                    })
                }
                _ => None,
            })
        } else {
            None
        };
        turn.set_table_span(id, is_row, span)?;
    }
    Ok(ok)
}

/// The box takes no room among its siblings and keeps its own size.
fn leave_flow(
    turn: &mut exact_core::Turn<'_>,
    id: exact_core::SlotId,
    leaves: bool,
) -> Result<(), exact_core::CoreFault> {
    use exact_core::style_ir::{StyleOperand, StylePropId as P, StyleValue as V};
    const ABSOLUTE: V = V::Keyword(2);
    for (property, edge) in [
        (P::POSITION, ABSOLUTE),
        (P::TOP, V::Length(0)),
        (P::LEFT, V::Length(0)),
    ] {
        let edge = leaves.then_some(StyleOperand::Implied(edge));
        turn.set_style_value(id, property, edge)?;
    }
    Ok(())
}

/// The size of a `viewBox` that has an area.
fn view_box_size(text: &str) -> Option<(f32, f32)> {
    let numbers = exact_num::number_list(text)?.map(|n| n as f32);
    let [_, _, width, height] = numbers;
    (width > 0.0 && height > 0.0 && numbers.into_iter().all(f32::is_finite))
        .then_some((width, height))
}

/// The journal line for a column given a value of another kind: the column is unset and
/// the rest of its turn stands.
fn unset_line(column: u16) -> String {
    let name = catalog::name(catalog::PROPS, column).unwrap_or("property");
    format!("invalid {name} value; unset")
}

fn flags(
    properties: &exact_core::scene_delta::Properties,
    flags: u32,
    [focusable, disabled]: [u32; 2],
) -> u32 {
    let Some(set) = properties.carried() else {
        return flags;
    };
    let [focus, off] = catalog::FLAGS.map(|prop| set.get(prop));
    // A negative tabindex still allows explicit focus. An authored
    // focusable setting wins over the implication from tabindex.
    let has_index = || {
        matches!(
            set.get(exact_schema::PropId::TabIndex as u16),
            Some(Value::Int(_))
        )
    };
    let flags = match focus {
        Some(Value::Bool(true)) => flags | focusable,
        Some(Value::Bool(false)) => flags & !focusable,
        None if has_index() => flags | focusable,
        _ => flags,
    };
    match off {
        Some(Value::Bool(true)) => flags | disabled,
        _ => flags,
    }
}

fn state(properties: &exact_core::scene_delta::Properties) -> ColumnState {
    let Some(set) = properties.carried() else {
        return ColumnState::default();
    };
    let held = |value: &Value, word: &str| match value {
        Value::Bool(on) => (*on && word.is_empty()) || (!*on && word == "false"),
        Value::Str(text) => !word.is_empty() && *text == word,
        _ => false,
    };
    // Both lists are in property order. A column can supply more than one state rule.
    let mut states = catalog::STATES;
    let mut bits = 0;
    for (column, value) in set.rows() {
        while let Some((&(prop, bit, word), rest)) = states.split_first() {
            if prop > *column {
                break;
            }
            if prop == *column && held(value, word) {
                bits |= bit;
            }
            states = rest;
        }
    }
    // A range's `aria-valuenow` within `aria-valuemin` (0) and `aria-valuemax` (100), as
    // the current engine's reader of accessibility reads them: a string that is no
    // finite number is the default, and a range that is empty has no value.
    let number = |prop: u16| match set.get(prop) {
        Some(Value::Str(text)) => {
            Some(text.with_str(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite())))
        }
        _ => None,
    };
    let [now, min, max] = catalog::RANGE;
    let Some(now) = number(now) else {
        return ColumnState {
            authored: (bits, 0),
            ..Default::default()
        };
    };
    let min = number(min).flatten().unwrap_or(0.);
    let max = number(max).flatten().unwrap_or(100.);
    if max <= min {
        return ColumnState {
            authored: (bits | catalog::VALUED, 0),
            ..Default::default()
        };
    }
    let value = now.unwrap_or(min).clamp(min, max);
    let fraction = (value - min) / (max - min);
    ColumnState {
        authored: (
            bits | catalog::VALUED,
            crate::vocab::f64_round(f64::from(fraction * 1e6)) as u32,
        ),
        #[cfg(exact_mac_meter)]
        range: Some([min, max, value]),
    }
}

/// The column kind for a property, including selected screen requests.
pub fn carried_kind(prop: u16) -> Option<Kind> {
    (COLUMNS.kind)(prop)
}

/// A range or a stepper publishes a form-control row even when all its bounds are implicit.
pub fn needs_columns(p: &Plan) -> bool {
    crate::lists::uses_window(p)
        || authored_columns(p)
        || (crate::sites::BUTTON_METRICS && crate::needs_button_metrics(p))
        || crate::range_inputs(p).next().is_some()
        || crate::needs_stepper(p)
}

fn authored_columns(p: &Plan) -> bool {
    p.bindings.unique_iter().any(|b| {
        rule_of(&b, Some(&COLUMNS))
            .is_some_and(|r| r.column() || crate::theme::dynamic_text_input_type(p, &b))
    })
}

/// The column the link carries a binding's property as.
#[inline(always)]
pub(crate) fn column(b: &BindingsRow, columns: Option<&'static ColumnLink>) -> Option<Lower> {
    match (b.kind, columns) {
        #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
        (BindingKind::Style, Some(c)) if c.visibility && crate::visibility::declaration(b) => Some(
            Lower::Column(crate::visibility::VISIBILITY_COLUMN, Kind::Str),
        ),
        (BindingKind::Prop, Some(c)) => (c.kind)(b.id).map(|kind| Lower::Column(b.id, kind)),
        _ => None,
    }
}

/// A binding's lowering: its row in the admission table, else its column.
#[inline(always)]
pub(crate) fn rule_of(b: &BindingsRow, columns: Option<&'static ColumnLink>) -> Option<Lower> {
    #[cfg(feature = "windows-cursor")]
    if b.kind == BindingKind::Style
        && b.id == exact_schema::StyleId::Cursor as u16
        && columns.is_some_and(|c| c.windows_cursor)
    {
        return Some(Lower::Paint(b.id));
    }
    if !cfg!(exact_host_appkit) && crate::implicit_control_size(b) {
        return Some(Lower::Metadata);
    }
    support::binding(b.kind, b.id).or_else(|| match b.kind {
        BindingKind::Style => {
            column(b, columns).or_else(|| crate::terminal_style(&crate::binding_name(b)))
        }
        BindingKind::Prop => column(b, columns),
    })
}

fn admit_carried(a: &mut Admission) {
    let carried = |key: &String| {
        let name = key.strip_prefix("prop.")?;
        let row = catalog::PROPS.iter().find(|row| row.1 == name)?;
        support::carried(row.0)
    };
    a.missing.retain(|key, _| carried(key).is_none());
}

fn admit(p: &Plan, a: &mut Admission) {
    admit_carried(a);
    // A panel is refused only beside a carried property: a plan that sets none is
    // admitted as it was before the columns, whichever links admission is run with.
    let panels = if authored_columns(p) {
        panels::sites::<false>(p).count()
    } else {
        0
    };
    a.count("navigation.tab-panel".into(), panels, false);
}

/// The column link for a plan with a navigation tab's panel, which the panel link
/// ([`crate::TAB_REGIONS`]) makes at its tab's first selection: the panel is admitted.
pub const TAB_COLUMNS: ColumnLink = ColumnLink {
    admit: admit_tabbed,
    ..COLUMNS
};

impl ColumnLink {
    /// This link for a host that shows a button with `-exact-menu="status"` outside each of its
    /// windows.
    pub const fn with_status_items(self) -> Self {
        Self {
            publish: publish_status,
            ..self
        }
    }

    /// This link for a host that hides any element by its `visibility`.
    #[cfg(not(exact_core_no_std))]
    pub const fn with_canvas_visibility(self) -> Self {
        Self {
            state: |properties| {
                let mut result = state(properties);
                let Some(set) = properties.carried() else {
                    return result;
                };
                let Some(Value::Str(word)) = set.get(crate::visibility::VISIBILITY_COLUMN) else {
                    return result;
                };
                // The canvas skips a covered subtree after layout.
                if word.with_str(crate::visibility::word) == Some(false) {
                    result.authored.0 |= exact_scene::state::DISPLAYNONE;
                }
                result
            },
            ..self.with_visibility()
        }
    }

    pub const fn with_apple_visibility(self) -> Self {
        Self {
            #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
            project_visibility: true,
            ..self.with_visibility()
        }
    }

    pub const fn with_visibility(self) -> Self {
        Self {
            #[cfg(any(not(exact_core_product), exact_canvas_visibility))]
            visibility: true,
            ..self
        }
    }
}

fn publish_status(
    store: &'static Link,
    turn: &mut exact_core::Turn<'_>,
    id: exact_core::SlotId,
    column: u16,
    kind: Kind,
    value: Option<&exact_plan::Value>,
) -> Result<bool, exact_core::CoreFault> {
    if column == crate::vocab::PropId::MenuPlacement as u16 {
        // The host still reads the size of the button's picture. `status` is a literal, so it
        // never changes.
        if value.and_then(exact_plan::Value::as_str).map(str::trim) == Some("status") {
            leave_flow(turn, id, true)?;
        }
    }
    publish(store, turn, id, column, kind, value)
}

/// As [`COLUMNS`] admits, with the panels admitted whose contents are the one arm the
/// expansion makes of a literal role's; any other panel is refused, whatever the plan
/// carries, since the panel link is what would run it.
#[inline]
fn admit_tabbed(p: &Plan, a: &mut Admission) {
    admit_carried(a);
    let (literals, unwrapped) = crate::tabs::panel_counts(p);
    if literals > 0 && authored_columns(p) {
        a.count_str("navigation.tab-panel", literals, true);
    }
    a.missing.remove("navigation.tab-panel");
    a.count_str("navigation.tab-panel-role", unwrapped, false);
}

#[cfg(test)]
#[path = "columns_tests.rs"]
mod tests;
