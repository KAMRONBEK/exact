//! Form controls by their HTML names (LLP 1069.001, LLP 1069.002): which
//! control an element is, the tag it lowers with, HTML's content model for
//! `select` and `option`, and the bare words and derived rows a control
//! carries.

mod face;
pub(crate) mod multiple;
mod native_rows;
mod text_axis;
use face::{badges, sizing_titles_edit};
pub(crate) use face::{face_counts, is_badge, shown};
use multiple::{check_multiple, MULTIPLE_OWNER};
pub(crate) use native_rows::{always_empty, literals, native_row};
use native_rows::{button_line_clamp_ok, may_be_empty, native_motion, NATIVE_ROWS};

use crate::tags::Tag;
use crate::{err, LowerError, Lowerer};
use contract_syntax::{Expr, Span};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{BindingKind, BindingsRow, Value};

pub(crate) fn check_title_editor(
    tag: &str,
    parent: Option<&str>,
    attrs: &[contract_syntax::Attr],
    placement: &contract_syntax::Attr,
) -> Result<(), LowerError> {
    let value = |key: &str| attrs.iter().find(|a| a.name == key).map(|a| &a.value);
    if tag == "input"
        && parent == Some("header")
        && matches!(value("type"), Some(Expr::Str(t, _)) if t == "text")
        && matches!(placement.value, Expr::Str(..))
        && value("value").is_some()
        && value("change").is_some()
        && value("aria-label")
            .is_some_and(|label| !matches!(label, Expr::Str(s, _) if s.trim().is_empty()))
    {
        return Ok(());
    }
    err(
        "lower-attr-tag",
        r#"Use toolbarPlacement="title" on an input type="text" with value, change and a nonblank aria-label directly in a route header, or remove toolbarPlacement and put the input in the page."#,
        placement.span,
    )
}

pub(crate) fn labelable(tag: &str) -> bool {
    matches!(tag, "input" | "textarea" | "select")
}

/// HTML's `input type` is ASCII-case-insensitive. Keep the prop every host
/// reads in its canonical lowercase spelling as well as classifying it that
/// way, including the literal arms of the admitted text-field choice.
pub(crate) fn canonical_type_attrs(
    tag: &str,
    attrs: &[contract_syntax::Attr],
) -> Option<Vec<contract_syntax::Attr>> {
    if tag != "input" {
        return None;
    }
    let type_attr = attrs.iter().find(|a| a.name == "type")?;
    if !needs_type_lowercase(&type_attr.value) {
        return None;
    }
    let value = canonical_type_expr(&type_attr.value)?;
    Some(
        attrs
            .iter()
            .map(|a| {
                if a.name == "type" {
                    contract_syntax::Attr {
                        name: a.name.clone(),
                        value: value.clone(),
                        span: a.span,
                        written: a.written,
                    }
                } else {
                    a.clone()
                }
            })
            .collect(),
    )
}

fn needs_type_lowercase(value: &Expr) -> bool {
    match value {
        Expr::Str(kind, _) => kind.bytes().any(|b| b.is_ascii_uppercase()),
        Expr::Ternary(_, yes, no, _) => needs_type_lowercase(yes) || needs_type_lowercase(no),
        Expr::Let { body, .. } => needs_type_lowercase(body),
        _ => false,
    }
}

fn canonical_type_expr(value: &Expr) -> Option<Expr> {
    match value {
        Expr::Str(kind, span) => Some(Expr::Str(kind.to_ascii_lowercase(), *span)),
        Expr::Ternary(cond, yes, no, span) => Some(Expr::Ternary(
            cond.clone(),
            Box::new(canonical_type_expr(yes)?),
            Box::new(canonical_type_expr(no)?),
            *span,
        )),
        Expr::Let {
            name,
            value,
            body,
            span,
        } => Some(Expr::Let {
            name: name.clone(),
            value: value.clone(),
            body: Box::new(canonical_type_expr(body)?),
            span: *span,
        }),
        _ => None,
    }
}

fn material_attribute(name: &str) -> bool {
    matches!(
        name,
        "backgroundMaterial" | "glassGroup" | "glassInteractive" | "-exact-glass-tint"
    )
}

/// A backdrop sits behind a box's children. A leaf paints on its own layer,
/// beneath any backdrop inserted as a child (LLP 1053.000).
pub(crate) fn check_material_placement(
    tag: &str,
    kind: NodeType,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    if matches!(
        kind,
        NodeType::Text | NodeType::Image | NodeType::Canvas | NodeType::Video
    ) {
        if let Some(attr) = attrs.iter().find(|a| material_attribute(&a.name)) {
            let id = if attr.name == "glassGroup" {
                "lower-glass-group"
            } else {
                "lower-material-placement"
            };
            return err(
                id,
                format!(
                    "Move `{}` from `{tag}` to an enclosing `box`, `row` or `column`.",
                    attr.name
                ),
                attr.span,
            );
        }
    }
    if let Some(union) = attrs.iter().find(|a| a.name == "-exact-glass-union") {
        let style = attrs.iter().find(|a| a.name == "buttonStyle");
        let glass = style.and_then(|a| literals(&a.value)).is_some_and(|names| {
            names
                .iter()
                .all(|name| matches!(*name, "glass" | "clear-glass"))
        });
        if tag != "button" || !glass {
            return err(
                "lower-glass-union",
                "`-exact-glass-union` joins the glass of sibling buttons: write it on a `button` with `buttonStyle=\"glass\"` or `\"clear-glass\"`",
                union.span,
            );
        }
    }
    let Some(group) = attrs.iter().find(|a| a.name == "glassGroup") else {
        return Ok(());
    };
    let refuse = |why: &str| {
        err(
            "lower-glass-group",
            format!("`glassGroup` {why}"),
            group.span,
        )
    };
    if let Some(m) = attrs
        .iter()
        .find(|a| a.name == "backgroundMaterial" || a.name == "backdrop-filter")
    {
        return refuse(&format!(
            "and `{}` on one element: the group's glass would fuse with the element's own; put the group on the parent",
            m.name
        ));
    }
    let scrolls = super::overflow::Overflow::of(attrs, "visible").may_scroll();
    if kind.scrolls_by_default() || scrolls {
        return refuse("on an element that scrolls: put the group on a child inside the scroll");
    }
    Ok(())
}

pub(crate) fn check_link_interactions(
    tag: &str,
    kind: NodeType,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    let (mut drag_first, mut drop_first, mut springload) = (None, None, None);
    for a in attrs {
        match a.name.as_str() {
            "dataTransfer" if attrs.iter().any(|a| a.name == "reorderFor") => {}
            "draggable"
            | "dataTransfer"
            | "dragstart"
            | "dragend"
            | "-exact-lift-shape"
            | "-exact-lift-background"
                if drag_first.is_none() =>
            {
                drag_first = Some(a);
            }
            "dropAccept" | "dropReject" if drop_first.is_none() => drop_first = Some(a),
            "springload" if springload.is_none() => springload = Some(a),
            _ => {}
        }
    }
    if let Some(a) = drag_first {
        if tag != "link"
            || !["href", "draggable", "dataTransfer"]
                .iter()
                .all(|name| attrs.iter().filter(|a| a.name == *name).count() == 1)
        {
            return err(
                "lower-attr-tag",
                "use draggable and dataTransfer together on a link with an href",
                a.span,
            );
        }
    }
    if let Some(first) = drop_first {
        if !matches!(
            kind,
            NodeType::View | NodeType::Pressable | NodeType::ScrollView | NodeType::List
        ) {
            return err(
                "lower-attr-tag",
                "put dropAccept on a container, link, scroll view or list",
                first.span,
            );
        }
        let count = |name: &str| attrs.iter().filter(|a| a.name == name).count();
        if count("drop") != 1 || count("dropAccept") != 1 || count("dropReject") > 1 {
            return err(
                "lower-attr-tag",
                "use dropAccept with one drop handler and at most one dropReject list",
                first.span,
            );
        }
        let accept = attrs.iter().find(|a| a.name == "dropAccept").unwrap();
        let wrong = match &accept.value {
            Expr::Str(list, _)
                if count("dropReject") == 1
                    && (list.contains(',') || !list.starts_with("x-exact/")) =>
            {
                Some("`dropReject` excludes items of one type of your app.".into())
            }
            Expr::Str(list, _) => (list.split(',').map(str::trim).find(|t| !drop_token(t)))
                .map(|token| format!("`dropAccept` cannot name `{token}`.")),
            _ => Some("Write `dropAccept` as a literal.".into()),
        };
        if let Some(wrong) = wrong {
            return err(
                "lower-attr-value",
                format!("{wrong} {DROP_ADMISSION}"),
                accept.span,
            );
        }
    }
    if let Some(request) = springload {
        if tag != "link" || !attrs.iter().any(|a| a.name == "href") {
            return err(
                "lower-attr-tag",
                "use springload on a link with an href",
                request.span,
            );
        }
    }
    Ok(())
}

const NEUTRAL_VALUE: &str = "-exact-neutral-value";

pub(crate) fn check_slider_values(
    control: Option<&str>,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    for a in attrs.iter().filter(|a| {
        matches!(
            a.name.as_str(),
            NEUTRAL_VALUE | "-exact-enabled-min" | "-exact-enabled-max"
        )
    }) {
        if control != Some("range") {
            return err(
                "lower-attr-tag",
                format!("use `{}` on an `input type=\"range\"`", a.name),
                a.span,
            );
        }
        let number = |s: &str| s.trim().parse::<f64>().is_ok_and(f64::is_finite);
        if matches!(&a.value, Expr::Str(s, _) if !number(s)) || matches!(a.value, Expr::Bool(..)) {
            return err(
                "lower-attr-value",
                format!("`{}` takes a number", a.name),
                a.span,
            );
        }
    }
    Ok(())
}

/// A `select` that asks for the pushed list, without the request where no host pushes one.
pub(crate) fn pushed_select(
    tag: &str,
    attrs: &[contract_syntax::Attr],
    ios_target: bool,
) -> Result<Option<Vec<contract_syntax::Attr>>, LowerError> {
    const REQUEST: &str = "navigationPresentation";
    let Some(a) = attrs.iter().find(|a| tag == "select" && a.name == REQUEST) else {
        return Ok(None);
    };
    if !matches!(&a.value, Expr::Str(word, _) if word == "push") {
        return err(
            "lower-attr-value",
            "`navigationPresentation` on a `select` is `\"push\"`, which opens its options as a page of the navigation stack on iOS; leave it out for the pop-up menu",
            a.span,
        );
    }
    if let Some(bar) = attrs.iter().find(|a| a.name == "toolbarPlacement") {
        return err(
            "lower-attr-value",
            "a `select` in the search bar shows its options as segments; remove `navigationPresentation` or `toolbarPlacement`",
            bar.span,
        );
    }
    Ok((!ios_target).then(|| {
        attrs
            .iter()
            .filter(|a| a.name != REQUEST)
            .cloned()
            .collect()
    }))
}

/// HTML's `list` does not apply to a password, a hidden input or a checkbox
/// (<https://html.spec.whatwg.org/multipage/input.html#attr-input-list>).
pub(crate) fn check_suggestions(
    tag: &str,
    control: Option<&str>,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    // `control` has no name for these: the compiler reads each as a text field.
    fn without(value: &Expr) -> Option<&str> {
        match value {
            Expr::Str(kind, _) => ["password", "hidden"]
                .iter()
                .any(|k| kind.eq_ignore_ascii_case(k))
                .then_some(kind),
            Expr::Ternary(_, yes, no, _) => without(yes).or_else(|| without(no)),
            Expr::Let { body, .. } => without(body),
            _ => None,
        }
    }
    let Some(a) = attrs.iter().find(|a| a.name == "list") else {
        return Ok(());
    };
    let kind = attrs.iter().find(|a| a.name == "type");
    let why = match control.or_else(|| without(&kind?.value)) {
        _ if crate::native::is_module_tag(tag) => return Ok(()),
        _ if tag != "input" => {
            format!("`list` names the `datalist` of an `input`, not of `{tag}`")
        }
        Some("range" | "date" | "time" | "datetime-local") => return Ok(()),
        Some("stepper") => "a stepper has no track to mark. Remove `list`, or remove `appearance=\"-exact-stepper\"` to show a slider".into(),
        Some(kind) => format!("`list` works on a text, range, date, time or colour field, not on `type=\"{kind}\"`"),
        None => return Ok(()),
    };
    err("lower-attr-tag", why, a.span)
}

/// @ref LLP 1141.002 D1 — a search tab keeps its tab role. Links and forms
/// use `rel` for HTML link types.
pub(crate) fn check_rel_and_tab_role(
    tag: &str,
    in_text: bool,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    let role = attrs
        .iter()
        .find(|a| a.name == "role")
        .and_then(|a| match &a.value {
            Expr::Str(s, _) => Some(s.as_str()),
            _ => None,
        });
    if role == Some("search") && attrs.iter().any(|a| a.name == "aria-controls") {
        let a = attrs
            .iter()
            .find(|a| a.name == "role")
            .expect("found above");
        return err(
            "lower-attr-value",
            "a tablist owns only tabs (WAI-ARIA), so keep `role=\"tab\"`; write `rel=\"search\"` to make this the app's search tab",
            a.span,
        );
    }
    if let Some(a) = attrs.iter().find(|a| a.name == "rel") {
        let inline_link = in_text && tag == "text" && attrs.iter().any(|a| a.name == "href");
        if !matches!(tag, "link" | "form") && !inline_link && role != Some("tab") {
            return err(
                "lower-attr-tag",
                "`rel` belongs to `link` and `form`, to inline `text` with `href`, or to a root tab with `role=\"tab\"`. Use `rel=\"search\"` for the app's search tab.",
                a.span,
            );
        }
    }
    Ok(())
}

/// The `tabPlacement` of a search tab. UIKit throws when a bar gives up its separate tab and takes
/// it again, so the word is a literal.
pub(crate) fn separate_tab(
    attrs: &[contract_syntax::Attr],
) -> Result<Option<&contract_syntax::Attr>, LowerError> {
    let Some(a) = attrs.iter().rev().find(|a| a.name == "tabPlacement") else {
        return Ok(None);
    };
    let word = |name: &str| {
        (attrs.iter().rev().find(|a| a.name == name)).and_then(|a| match &a.value {
            Expr::Str(s, _) => Some(s.as_str()),
            _ => None,
        })
    };
    if !word("role").is_some_and(|role| exact_kernel_style::bars::rel_has(role, "tab"))
        || !word("rel").is_some_and(|rel| exact_kernel_style::bars::rel_has(rel, "search"))
    {
        return err(
            "lower-attr-tag",
            "`tabPlacement` belongs on the app's search tab. Write `role=\"tab\" rel=\"search\"` beside it, or remove it",
            a.span,
        );
    }
    if word("tabPlacement").is_none() {
        return err(
            "lower-attr-value",
            "Write `tabPlacement=\"separate\"` as a literal, because the placement lasts as long as the tab bar. For another platform, put a tab without it in the other arm of `if page.platform == \"ios\"`",
            a.span,
        );
    }
    Ok(Some(a))
}

pub(crate) fn sized_input(tag: &str, attrs: &[contract_syntax::Attr]) -> bool {
    tag == "select"
        || tag == "input"
            && matches!(
                contract_syntax::input_control(tag, attrs),
                None | Some("checkbox")
            )
            && !crate::menu_rows::literal(attrs, "type")
                .is_some_and(|kind| kind.eq_ignore_ascii_case("color"))
}

/// The form control an element is (LLP 1069.001 D1), refusing a bound
/// `type` that could name a control: the node type is chosen when the view
/// compiles, from the literal. A choice between text fields' types stays a
/// text field and is bound. A `select` is one; it takes no `type`. A button that Exact `drawn`s
/// is none, and is as wide as the titles it names.
pub(crate) fn control(
    tag: &str,
    attrs: &[contract_syntax::Attr],
    native_button: bool,
    drawn: bool,
) -> Result<Option<&'static str>, LowerError> {
    text_axis::vertical(tag, attrs)?;
    if tag != "textarea" {
        if let Some(a) = attrs.iter().find(|a| a.name == "rows") {
            return err("lower-attr-tag", "HTML rows belongs to textarea", a.span);
        }
    }
    if !matches!(tag, "input" | "textarea") {
        if let Some(a) = attrs.iter().find(|a| a.name == "maxlength") {
            return err(
                "lower-attr-tag",
                "HTML maxlength belongs to input or textarea",
                a.span,
            );
        }
    }
    // @ref LLP 1069.011 D1, D2.
    if tag == "button" && native_button {
        if let Some(a) = attrs.iter().find(|a| a.name == "checked") {
            return err(
                "lower-attr-tag",
                "`checked` belongs to `input type=\"checkbox\"`, not `button`",
                a.span,
            );
        }
        return Ok(Some("button"));
    }
    // An author's: the grouped sheet sizes a row's switch by the platform's
    // metric (LLP 1115.002 D6), which is the compiler's row and not theirs.
    if let Some(a) = attrs.iter().find(|a| {
        a.written
            && match a.name.as_str() {
                "-exact-control-size" => !sized_input(tag, attrs),
                "-exact-sizing-titles" => !drawn,
                "-exact-corner-style" => true,
                _ => false,
            }
    }) {
        if a.name == "-exact-control-size" {
            return err(
                "lower-button-style-attr",
                "Set `-exact-control-size` on a container, a native button, a single-line text input, a checkbox, a switch or a select.",
                a.span,
            );
        }
        return err(
            "lower-button-style-attr",
            format!(
                "`{}` belongs to a native button: `button appearance=\"auto\"`",
                a.name
            ),
            a.span,
        );
    }
    if let Some(a) = attrs.iter().find(|a| a.name == "buttonStyle") {
        return err(
            "lower-button-style",
            "`buttonStyle` styles a native button: `button appearance=\"auto\"`",
            a.span,
        );
    }
    if tag == "select" {
        if let Some(a) = attrs.iter().find(|a| a.name == "select") {
            return err(
                "lower-attr-tag",
                "`select` uses `change=handler` when an option is chosen; `select=` is text selection",
                a.span,
            );
        }
        if let Some(a) = attrs
            .iter()
            .find(|a| matches!(a.name.as_str(), "type" | "checked" | "name"))
        {
            return err(
                "lower-attr-tag",
                format!(
                    "`select` takes no `{}`: its options are its choices",
                    a.name
                ),
                a.span,
            );
        }
        if contract_syntax::select_multiple(tag, attrs) {
            check_multiple(attrs)?;
        }
        return Ok(Some("select"));
    }
    if tag != "input" {
        // (An `iframe`'s `name` is HTML's: its frame's browsing context name,
        // the target a page names it by, never in its URL.)
        if let Some(a) = attrs
            .iter()
            .find(|a| a.name == "checked" || (a.name == "name" && tag != "iframe"))
        {
            return err(
                "lower-attr-tag",
                format!(
                    "`{}` belongs to `input type=\"{}\"`, not `{tag}`",
                    a.name,
                    if a.name == "name" {
                        "radio"
                    } else {
                        "checkbox"
                    }
                ),
                a.span,
            );
        }
        return Ok(None);
    }
    if let Some(a) = attrs.iter().find(|a| a.name == "type") {
        if let Some(kind) = contract_syntax::unsupported_input_type(&a.value) {
            return err(
                "lower-input-type",
                format!(
                    "`input type=\"{kind}\"` is a non-text control Exact does not support; use `button` for an action"
                ),
                a.span,
            );
        }
        if !matches!(a.value, Expr::Str(..)) && !contract_syntax::text_input_type(&a.value) {
            return err(
                "lower-input-type",
                "`input`'s `type` is a literal (`type=\"text\"`, `\"password\"`, `\"checkbox\"`, …), or a choice between text fields' (`type=shown ? \"text\" : \"password\"`): it picks the kind of node when the view compiles",
                a.span,
            );
        }
    }
    let control = contract_syntax::input_control(tag, attrs);
    if !matches!(control, Some("checkbox" | "radio")) {
        if let Some(a) = attrs.iter().find(|a| a.name == "checked") {
            return err(
                "lower-attr-tag",
                "`checked` belongs to `input type=\"checkbox\"` and `\"radio\"`; a text field's is `value`",
                a.span,
            );
        }
    }
    if control != Some("radio") {
        if let Some(a) = attrs.iter().find(|a| a.name == "name") {
            return err(
                "lower-attr-tag",
                "`name` groups `input type=\"radio\"`s: the radios of one name are exclusive",
                a.span,
            );
        }
    }
    if control == Some("file") {
        file_input(attrs)?;
    } else if let Some(a) = attrs.iter().find(|a| {
        matches!(a.name.as_str(), "accept" | "capture" | "webkitdirectory")
            || (a.name == "multiple" && control != Some("date") && !email_input(attrs))
    }) {
        return err(
            "lower-attr-tag",
            if a.name == "multiple" {
                MULTIPLE_OWNER.to_owned()
            } else {
                format!("`{}` belongs to `input type=\"file\"`", a.name)
            },
            a.span,
        );
    }
    if control == Some("date") {
        if let Some(word) = attrs.iter().find(|a| a.name == "multiple") {
            if !matches!(word.value, Expr::Bool(true, _)) || attrs.iter().any(|a| a.name == "list")
            {
                return err("lower-attr-tag", "Use literal `multiple=true` on a date input without `list`, or remove `multiple` to pick one day.", word.span);
            }
        }
    }
    Ok(control)
}

fn email_input(attrs: &[contract_syntax::Attr]) -> bool {
    attrs.iter().any(|a| {
        a.name == "type" && matches!(&a.value, Expr::Str(ty, _) if ty.eq_ignore_ascii_case("email"))
    })
}

/// A filter for this input only (LLP 1069.002 D1).
pub const PICKER_ADMISSION: &str = "Use a comma-separated list of extensions (.zip), MIME types (application/zip), image/*, audio/* or video/*. Omit `accept` for any file.";

const DROP_ADMISSION: &str = "Name one type of your app, such as `x-exact/landmark`. On iOS, macOS, Linux, Windows and the web, list extensions (`.zip`), MIME types (`application/zip`), `image/*`, `audio/*`, `video/*` or `files` for any file, separated by commas. Only Windows and the web take `text/plain` and `text/uri-list`.";

use exact_kernel_style::control::file_filter;

pub(crate) fn drop_token(token: &str) -> bool {
    let token = token.to_ascii_lowercase();
    match token.strip_prefix("x-exact/") {
        Some(name) => {
            !name.is_empty()
                && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-._+".contains(&b))
        }
        None => token == "files" || file_filter(&token),
    }
}

fn file_input(attrs: &[contract_syntax::Attr]) -> Result<(), LowerError> {
    if let Some(a) = attrs.iter().find(|a| a.name == "capture") {
        return err(
            "lower-picker-capture",
            "`capture` is not admitted on the picker; take a photo with an app native module behind the `device.camera` grant, as `apps/recorder` is for the microphone".to_owned(),
            a.span,
        );
    }
    Ok(())
}

type Functions<'a> = std::collections::BTreeMap<&'a str, (&'a contract_syntax::FnDecl, &'a Expr)>;

/// Checks the list of a file input when the source gives all of it, and returns the list that the
/// source only composes. A host reads any other list when the picker opens (LLP 1069.002 D1).
pub(crate) fn accept(value: &Expr, fns: &Functions) -> Result<Option<Expr>, LowerError> {
    let folded = crate::keyframes::computed_string(value, &|name| fns.get(name).copied())
        .map(|list| Expr::Str(list, value.span()));
    let Expr::Str(list, span) = folded.as_ref().unwrap_or(value) else {
        return Ok(None);
    };
    let mut start = span.col + 1;
    for part in list.split(',') {
        let token = part.trim();
        if !token.is_empty() && !file_filter(token) {
            let col = start + (part.len() - part.trim_start().len()) as u32;
            return err(
                "lower-picker-accept",
                format!("Invalid file filter `{token}`. {PICKER_ADMISSION}"),
                // Escapes change the byte offsets in the decoded string.
                if folded.is_none() && span.end_col == span.col + list.len() as u32 + 2 {
                    Span::at(span.line, col, col + token.len() as u32, span.source_id)
                } else {
                    *span
                },
            );
        }
        start += part.len() as u32 + 1;
    }
    Ok(folded)
}

/// A range and a determinate `progress` are full width (LLP 1115.000 D10.2).
/// Neither platform control has a width of its own (`UISlider`,
/// `UIProgressView` and `NSSlider` take the width they are given), so each is
/// lowered `width: 100%`: an ordinary row the compiler implies, not the
/// author's (LLP 1115.000 D2), and CSS decides the rest on every host. An
/// authored `width` replaces it; `flex=1` takes what a row's other children
/// leave; and where a percentage has nothing to resolve against (a
/// shrink-to-fit box), or the author writes `width="auto"`, the control
/// falls back to its intrinsic size: 129 for a range, `10em` by `1em` for a
/// progress (`kernel/src/control.rs`). No host widens either itself.
pub(crate) const FULL_WIDTH: &[(StyleId, &str)] = &[(StyleId::Width, "100%")];

/// A stepper's attributes without its `appearance`, which the control's kind replaces.
pub(crate) fn stepper_attrs(
    control: Option<&str>,
    attrs: &[contract_syntax::Attr],
) -> Result<Option<(Vec<contract_syntax::Attr>, Span)>, LowerError> {
    let Some(at) = contract_syntax::stepper(attrs).map(|a| a.span) else {
        return Ok(None);
    };
    if control != Some("range") {
        return err(
            "lower-appearance",
            "`appearance=\"-exact-stepper\"` is for an `input type=\"range\"`, whose value is always a number from `min` to `max`",
            at,
        );
    }
    let rest = attrs.iter().filter(|a| a.name != "appearance");
    Ok(Some((rest.cloned().collect(), at)))
}

/// Whether the element is a range, or a `progress` that shows how far it is.
pub(crate) fn full_width(tag: &str, attrs: &[contract_syntax::Attr]) -> bool {
    let shows = |a: &contract_syntax::Attr| matches!(a.name.as_str(), "value" | "start");
    contract_syntax::input_control(tag, attrs) == Some("range")
        && contract_syntax::stepper(attrs).is_none()
        || tag == "progress" && attrs.iter().any(shows)
}

/// A `select` is no wider than what holds it (LLP 1115.000 D10.4).
pub(crate) const CONTAINED: &[(StyleId, &str)] = &[(StyleId::MaxWidth, "100%")];

/// The tag an `input` control lowers with (a `select` keeps its own).
pub(crate) fn tag(kind: &str, t: Tag) -> Tag {
    match kind {
        "button" => native_tag(),
        // ARIA's role for a select of several values.
        "select multiple" => Tag {
            fixed_props: &[
                (PropId::Type, "select"),
                (PropId::AccessibilityRole, "listbox"),
            ],
            ..t
        },
        // A file input (LLP 1069.002 D1): the kernel's `Control`, a measured
        // leaf the host presents as its own control (the browser's "Choose
        // File"). No control has a margin of its own (below).
        "file" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        // A checkbox: ARIA's role; `switch` or `role="switch"` replaces it
        // (LLP 1069.001 D1, D3). No margin of its own, on any host (LLP
        // 1115.000 D10.1): Chrome's UA sheet gives a checkbox `3px 3px 3px
        // 4px`, a radio `3px 3px 0 5px` and a range `2px`, which no platform
        // control has and the common resets zero (the web's sheet does too,
        // `host/web/index.html`). The space beside a label is the author's
        // `gap`; a native control's alignment inset is inside its
        // presentation and is not layout.
        "checkbox" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[(PropId::AccessibilityRole, "checkbox")],
            positional: None,
        },
        // A radio: ARIA's role.
        "radio" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[(PropId::AccessibilityRole, "radio")],
            positional: None,
        },
        // A range: ARIA's role, and the width of what holds it
        // ([`FULL_WIDTH`]).
        "range" => Tag {
            node_type: NodeType::Control,
            fixed_styles: FULL_WIDTH,
            fixed_props: &[(PropId::AccessibilityRole, "slider")],
            positional: None,
        },
        "stepper" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[(PropId::AccessibilityRole, "spinbutton")],
            positional: None,
        },
        // A date, time or local date and time: no ARIA role (HTML-AAM maps
        // none).
        "date" | "time" | "datetime-local" => Tag {
            node_type: NodeType::Control,
            fixed_styles: &[],
            fixed_props: &[],
            positional: None,
        },
        _ => t,
    }
}

/// A range's `value`, `min`, `max` and `step` as HTML's strings, and a text
/// or number field's `min`, `max` and `step`: a number literal, `-40` as `40`,
/// is written as one, a bound number through `toString` (LLP
/// 1069.001 D4: the props are strings on the wire, typed per control); so
/// too a determinate `progress`'s `value` and `max`, and ARIA's range
/// values on any element (LLP 1116 D8). `None` when nothing needs rewriting.
pub(crate) fn range_attrs(
    tag: &str,
    control: Option<&str>,
    attrs: &[contract_syntax::Attr],
) -> Option<Vec<contract_syntax::Attr>> {
    // A text field's bounds take numbers as a range's do (LLP 1102 §3.12), a
    // number field's and a decimal pad's alike (`type="text" inputmode="decimal"
    // min=-1000`, whose negative bound gives the pad its ± key): `min`, `max`
    // and `step` are HTML's strings, and a number written for one is its text,
    // negative or positive. Its `value` stays its text: the field edits text,
    // and `1.` is on the way to `1.5`.
    let names: &[&str] = match control {
        Some("range") => &[
            "value",
            "min",
            "max",
            "step",
            NEUTRAL_VALUE,
            "-exact-enabled-min",
            "-exact-enabled-max",
        ],
        None if tag == "input" => &["min", "max", "step"],
        None if tag == "progress" => &["value", "max"],
        _ => &[],
    };
    let aria = ["aria-valuenow", "aria-valuemin", "aria-valuemax"];
    let numeric = |a: &contract_syntax::Attr| {
        (names.contains(&a.name.as_str()) || aria.contains(&a.name.as_str()))
            && !matches!(a.value, Expr::Str(..))
    };
    if !attrs.iter().any(numeric) {
        return None;
    }
    Some(
        attrs
            .iter()
            .map(|a| {
                if !numeric(a) {
                    return a.clone();
                }
                // A literal, negative or not, is its text at compile time; any
                // other number is written at run time.
                let value = match super::values::numeric_literal(&a.value) {
                    Some(n) => Expr::Str(exact_num::js(n), a.value.span()),
                    None => Expr::Template(
                        vec![contract_syntax::TemplatePart::Expr(a.value.clone())],
                        a.value.span(),
                    ),
                };
                contract_syntax::Attr { value, ..a.clone() }
            })
            .collect(),
    )
}

/// `progress` is HTML's (LLP 1069.001; LLP 1116 D8):
/// with a `value`, the determinate bar, `max` its top (1 unsaid); without
/// one, the indeterminate activity indicator, where a `max` means nothing
/// and is refused. No `type`, which is the kind it is; no ARIA range
/// values, which its `value` and `max` are (`aria-valuetext` stays: the
/// words a reader speaks); and no children, since every host draws the
/// control HTML's fallback content stands in for.
pub(crate) fn check_progress(
    tag: &str,
    attrs: &[contract_syntax::Attr],
    children: &[contract_syntax::Node],
) -> Result<(), LowerError> {
    if tag != "progress" {
        return Ok(());
    }
    let valued = attrs
        .iter()
        .any(|a| matches!(a.name.as_str(), "value" | "start"));
    if let Some(a) = attrs.iter().find(|a| match a.name.as_str() {
        "type" | "aria-valuenow" | "aria-valuemin" | "aria-valuemax" => true,
        "max" => !valued,
        _ => false,
    }) {
        let why = match a.name.as_str() {
            "type" => "it is the platform's progress bar with a `value` and its activity indicator without one".to_string(),
            "max" => "`max` is the top of the bar a `value` makes; without one it is the platform's activity indicator".to_string(),
            name => format!("its `value` and `max` are its range, which every platform reads (`{name}` is for a drawn `role=\"progressbar\"`)"),
        };
        return err(
            "lower-attr-tag",
            format!("`progress` takes no `{}`: {why}", a.name),
            a.span,
        );
    }
    if let Some(child) = children.first() {
        return err(
            "lower-void",
            "`progress` takes no children: it is the platform's own control (name it with `aria-label`)",
            child.span(),
        );
    }
    Ok(())
}

impl Lowerer<'_> {
    /// A control's bare word — HTML's boolean `switch` on a checkbox (LLP
    /// 1069.001 D1), `multiple` on a file or email input — as its
    /// prop; `false` when `word` is not one.
    pub(crate) fn control_word(
        &mut self,
        tag: &str,
        word: &Expr,
        control: Option<&str>,
        attrs: &[contract_syntax::Attr],
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<bool, LowerError> {
        let (id, expr) = if contract_syntax::is_input_switch(tag, word) {
            if control != Some("checkbox") {
                return err(
                    "lower-attr-tag",
                    "`switch` belongs to `input type=\"checkbox\"`",
                    word.span(),
                );
            }
            (PropId::AccessibilityRole, self.fixed(false, "switch"))
        } else if contract_syntax::is_input_multiple(tag, word) {
            if control != Some("file") && !email_input(attrs) {
                return err("lower-attr-tag", MULTIPLE_OWNER, word.span());
            }
            (PropId::Multiple, self.b.constant(&Value::Bool(true)))
        } else {
            return Ok(false);
        };
        // The word is the author's.
        bindings.push(crate::prop_row(id, expr, true));
        Ok(true)
    }
}

/// A control's derived rows: a checkbox's checked state is its
/// accessibility state on every host (LLP 1069.001 D8). Whether a row was
/// added.
pub(crate) fn derived_rows(bindings: &mut Vec<BindingsRow>) -> bool {
    let checked = PropId::Checked as u16;
    let Some(expr) = bindings
        .iter()
        .rev()
        .find(|b| b.kind == BindingKind::Prop && b.id == checked)
        .map(|b| b.expr)
    else {
        return false;
    };
    let checked = PropId::AccessibilityChecked;
    bindings.push(crate::prop_row(checked, expr, crate::IMPLIED));
    true
}

/// The native button lowering's tag (LLP 1069.011 D3): a `Control` of type
/// `button`, a block-level flex item whose box is `border-box` with the
/// platform's chrome inside it (D6).
pub(crate) fn native_tag() -> Tag {
    Tag {
        node_type: NodeType::Control,
        fixed_styles: &[
            (StyleId::Appearance, "auto"),
            (StyleId::Display, "flex"),
            (StyleId::BoxSizing, "border-box"),
        ],
        fixed_props: &[
            (PropId::AccessibilityRole, "button"),
            (PropId::Type, "button"),
        ],
        positional: None,
    }
}

/// What makes a place one a native button may not be (LLP 1069.011.000
/// D9), for the children of the element being lowered; `None` when it adds
/// nothing. A menu row may itself be a native button. Its children form the
/// item's face.
pub(crate) fn button_context(
    tag: &str,
    control: Option<&str>,
    menu_row: bool,
) -> Option<&'static str> {
    if tag == "canvas" {
        return Some("a `canvas`");
    }
    if control == Some("button") {
        return Some("a native button");
    }
    // A projection makes one item of a custom button, whatever it holds (a
    // toolbar's, a tab bar's): a native button inside one would be dropped.
    if tag == "button" {
        return Some("a custom `button`");
    }
    if menu_row {
        return Some("a menu row (put the button directly in the popover or its section)");
    }
    None
}

pub(crate) fn button_labelled(attrs: &[contract_syntax::Attr]) -> bool {
    attrs
        .iter()
        .any(|a| a.name == "aria-label" && !may_be_empty(&a.value))
}

impl Lowerer<'_> {
    /// A native button's attributes, face and place (LLP 1069.011 D2, D5,
    /// D6, D11), after class merging.
    pub(crate) fn check_native_button(
        &self,
        attrs: &[contract_syntax::Attr],
        children: &[contract_syntax::Node],
        span: Span,
    ) -> Result<(), LowerError> {
        let image_only = self.check_native_face(attrs, children, span)?;
        if !button_labelled(attrs) && image_only {
            return err(
                "lower-button-content",
                "a native button that shows only an image needs an `aria-label` that is never empty",
                span,
            );
        }
        Ok(())
    }

    /// Whether the button can show only an image, before checking its name.
    pub(crate) fn check_native_face(
        &self,
        attrs: &[contract_syntax::Attr],
        children: &[contract_syntax::Node],
        span: Span,
    ) -> Result<bool, LowerError> {
        let alternative = "write a custom `button` (without `appearance=\"auto\"`) there";
        if let Some(place) = self.button_context {
            return err(
                "lower-button-context",
                format!("a native button cannot be inside {place} in this version: {alternative}"),
                span,
            );
        }
        for a in attrs {
            let name = a.name.as_str();
            let refuse = |id: &'static str, why: String| err(id, why, a.span);
            match name {
                // A menu's invoker is a custom button in this version (LLP 1069.011.000
                // D5); a row that only closes its popover or dialog — a confirmation's
                // action or cancel — is not an invoker.
                "popovertarget" => {}
                "commandfor" if crate::menus::scan_text(attrs) => {}
                "commandfor" if attrs.iter().find(|a| a.name == "command").is_some_and(|a| {
                    literals(&a.value).is_some_and(|commands| commands.iter().all(|c| matches!(*c, "close" | "show-modal" | "show-popover" | "toggle-popover")))
                }) => {}
                "commandfor" | "href" | "action" | "swipeContent"
                | "swipeLeading" | "swipeTrailing" | "popover" => {
                    return refuse(
                        "lower-button-context",
                        format!("a native button takes no `{name}` in this version: {alternative}"),
                    )
                }
                "type" if !matches!(&a.value, Expr::Str(v, _) if v == "button") => {
                    return refuse(
                        "lower-button-context",
                        "a native button's `type` is `\"button\"`: it is what makes it one".into(),
                    )
                }
                // Its fixed role yields to a tab's, a radio's (a radio group's
                // segment, LLP 1116.004 D5.2) or a menu item's (LLP 1069.011.000 D4, D5).
                "role"
                    if !literals(&a.value).is_some_and(|roles| {
                        roles.iter().all(|r| {
                            matches!(
                                *r,
                                "button"
                                    | "tab"
                                    | "radio"
                                    | "menuitem"
                                    | "menuitemcheckbox"
                                    | "menuitemradio"
                            )
                        })
                    }) =>
                {
                    return refuse(
                        "lower-button-context",
                        format!("a native button's role is `button`, `tab`, `radio`, `menuitem`, `menuitemcheckbox` or `menuitemradio`, written as a literal or a choice: {alternative}"),
                    )
                }
                name if material_attribute(name) => {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button draws its own glass: no `{name}` on it (put a `glassGroup` on its parent); {alternative}"),
                    )
                }
                "display"
                    if !literals(&a.value)
                        .is_some_and(|ds| ds.iter().all(|d| matches!(*d, "flex" | "none"))) =>
                {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button's `display` is its own `\"flex\"` or `\"none\"` (or a choice between them): {alternative}"),
                    )
                }
                "align-items" | "justify-content" if !literals(&a.value).is_some_and(|vs| vs.iter().all(|v| *v == "center")) => {
                    return refuse("lower-button-style-attr", format!("a native button's `{name}` only accepts `center`; use `text-align` to place the face, or {alternative}"));
                }
                "flex-direction" if !literals(&a.value).is_some_and(|vs| vs.iter().all(|v| matches!(*v, "row" | "column"))) => {
                    return refuse("lower-button-style-attr", format!("a native button's `flex-direction` is `row` or `column`: {alternative}"));
                }
                "border-top-left-radius"
                | "border-top-right-radius"
                | "border-bottom-right-radius"
                | "border-bottom-left-radius" => {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button uses one uniform `border-radius` or `-exact-corner-style`, not `{name}`: {alternative}"),
                    );
                }
                "border-radius"
                    if a.value.walk().any(|e| {
                        matches!(e, Expr::Str(v, _) if exact_kernel_style::style::relative::concentric(v).is_some())
                    }) =>
                {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button has one radius for all corners, and `-exact-concentric` gives each corner its own: write the radius, or {alternative}"),
                    );
                }
                "border-radius"
                    if literals(&a.value).is_some_and(|vs| {
                        use exact_kernel_style::style::sides::{elliptical, values};
                        vs.iter().any(|v| values(v).len() > 1 || elliptical(v))
                    }) =>
                {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button requires a uniform `border-radius` (one radius for all corners): {alternative}"),
                    );
                }
                "line-clamp" | "numberOfLines" if !button_line_clamp_ok(&a.value) => {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button supports `line-clamp` of 1 (single-line truncation), not multi-line clamping: {alternative}"),
                    );
                }
                "buttonStyle" => match literals(&a.value) {
                    Some(names) => {
                        if let Some(bad) = names
                            .iter()
                            .find(|n| exact_kernel_style::generated::button_style(n).is_none())
                        {
                            return refuse(
                                "lower-button-style",
                                format!(
                                    "`buttonStyle=\"{bad}\"` is not a button style; styles: {}",
                                    exact_kernel_style::generated::BUTTON_STYLES.join(", ")
                                ),
                            );
                        }
                    }
                    None => {
                        return refuse(
                            "lower-button-style",
                            "`buttonStyle` is a style's name, or a choice between names, so each can be checked".into(),
                        )
                    }
                },
                _ => {}
            }
            match crate::tags::attr_valued(name, &a.value) {
                Some(crate::tags::AttrTarget::Styles(rows)) => {
                    if rows.iter().any(|r| !NATIVE_ROWS.contains(r)) {
                        return refuse(
                            "lower-button-style-attr",
                            format!("a native button draws its own `{name}`: {alternative}"),
                        );
                    }
                    if rows.contains(&StyleId::Transition) {
                        self.check_native_transition(a)?;
                    }
                    if rows.contains(&StyleId::Animation) || rows.contains(&StyleId::ExitAnimation)
                    {
                        self.check_native_animation(a)?;
                    }
                }
                Some(crate::tags::AttrTarget::Shorthand)
                    if crate::shorthands::rows(name)
                        .iter()
                        .any(|r| !NATIVE_ROWS.contains(r)) =>
                {
                    return refuse(
                        "lower-button-style-attr",
                        format!("a native button draws its own `{name}`: {alternative}"),
                    );
                }
                // Nothing fires `toggle` at a button: say that, not that a native one refuses it.
                Some(crate::tags::AttrTarget::Handler("toggle")) => {
                    if let Some(e) = crate::handlers::unheard_toggle("button", attrs, a, false) {
                        return Err(e);
                    }
                }
                Some(crate::tags::AttrTarget::Handler(h))
                    if !matches!(
                        h,
                        "press"
                            | "focus"
                            | "blur"
                            | "focusin"
                            | "focusout"
                            | "accessibilityfocuschange"
                            | "keycapture"
                            | "key"
                            | "keyup"
                            | "hover"
                    ) =>
                {
                    return refuse(
                        "lower-button-context",
                        format!("a native button takes `press`, `focus`, `blur`, `focusin`, `focusout`, `accessibilityfocuschange`, `keydown`, `keycapture`, `keyup` and `hover` handlers, not `{name}`: {alternative}"),
                    );
                }
                _ => {}
            }
        }
        // A tab that names its panel may hold its badge beside its face (LLP 1075.003 §9.9).
        let panel_tab = attrs.iter().any(|a| a.name == "aria-controls")
            && attrs
                .iter()
                .rev()
                .find(|a| a.name == "role")
                .and_then(|a| literals(&a.value))
                .is_some_and(|roles| roles == ["tab"]);
        if panel_tab && badges(children) > 1 {
            return err(
                "lower-button-style-attr",
                "a tab shows one badge: a filled box holding one `text`; write a custom `button` for more",
                span,
            );
        }
        let faces = face_counts(self, children, panel_tab)?;
        // Before the counts below, whose edits say nothing of the titles.
        if let Some(a) = attrs.iter().find(|a| a.name == "-exact-sizing-titles") {
            if let Some(edit) = sizing_titles_edit(children, &faces) {
                return err(
                    "lower-button-style-attr",
                    format!("{edit}; or remove `-exact-sizing-titles`, and the button is as wide as the title it shows"),
                    a.span,
                );
            }
        }
        if faces.contains(&(0, 0)) {
            return err(
                "lower-button-content",
                "a native button shows a title (`text`), a symbol (`image \"symbol:…\"`), or both: this one can show neither",
                span,
            );
        }
        if faces.iter().any(|f| f.0 > 2 || f.1 > 1) {
            return err(
                "lower-button-style-attr",
                "a native button shows at most two `text`s and one `image` at a time; write a custom `button` (without `appearance=\"auto\"`) for more",
                span,
            );
        }
        Ok(faces.contains(&(0, 1)))
    }

    /// A native button's `transition`: only its opacity and transforms.
    fn check_native_transition(&self, a: &contract_syntax::Attr) -> Result<(), LowerError> {
        let Some(texts) = literals(&a.value) else {
            return err(
                "lower-button-style-attr",
                "a native button's `transition` is a literal, so its properties can be checked; write a custom `button` for other motion",
                a.span,
            );
        };
        for text in texts {
            let Ok(ts) = exact_motion::Transitions::parse(text) else {
                continue; // the row's own check names the error
            };
            for t in &ts.0 {
                let ok = match t.property {
                    exact_motion::TransitionProperty::Property(p) => native_motion(p),
                    p => p == exact_motion::TransitionProperty::Transform,
                };
                if !ok {
                    return err(
                        "lower-button-style-attr",
                        "a native button transitions only its `opacity` and transforms (`translate`, `scale`, `rotate`, `transform`): write a custom `button` for other motion",
                        a.span,
                    );
                }
            }
        }
        Ok(())
    }

    /// A native button's `animation` or `-exact-exit-animation`: keyframes, looked
    /// up by name, that touch only its opacity and transforms.
    fn check_native_animation(&self, a: &contract_syntax::Attr) -> Result<(), LowerError> {
        let Some(texts) = literals(&a.value) else {
            return err(
                "lower-button-style-attr",
                "a native button's animation is a literal, so its keyframes can be checked; write a custom `button` for other motion",
                a.span,
            );
        };
        for text in texts {
            let Ok(anims) = exact_motion::Animations::parse(text) else {
                continue;
            };
            for anim in &anims.0 {
                let ok = anim.name == "none"
                    || self
                        .keyframes
                        .get(&anim.name)
                        .is_some_and(|ps| ps.iter().all(|p| native_motion(*p)));
                if !ok {
                    return err(
                        "lower-button-style-attr",
                        format!("a native button animates only its `opacity` and transforms; `{}` animates more (or is not declared here); write a custom `button` for other motion", anim.name),
                        a.span,
                    );
                }
            }
        }
        Ok(())
    }
}

/// A `button` or `link` with nothing to press: no children, no size and no
/// insets that size it (LLP 1017 P1c), refused before layout could find it.
pub(crate) fn check_zero_size(
    tag: &str,
    attrs: &[contract_syntax::Attr],
    children: &[contract_syntax::Node],
    span: Span,
) -> Result<(), LowerError> {
    const SIZES: &[&str] = &[
        "width",
        "height",
        "flex",
        "flex-grow",
        "flex-basis",
        "padding",
        "padding-top",
        "padding-right",
        "padding-bottom",
        "padding-left",
        "padding-inline",
        "padding-inline-start",
        "padding-inline-end",
        "padding-block",
        "min-width",
        "min-height",
    ];
    if matches!(tag, "button" | "link")
        && children.is_empty()
        && !crate::scroll_bounds::insets_bound(attrs, true)
        && !attrs
            .iter()
            .any(|a| SIZES.contains(&a.name.as_str()) || a.name == crate::menus::BUTTON_ROLE)
    {
        return err(
            "lower-zero-size",
            format!("`{tag}` has no children and no size, so it has zero area and nothing to press: give it children or a size"),
            span,
        );
    }
    Ok(())
}
