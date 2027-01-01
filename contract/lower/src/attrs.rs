//! Attribute-to-binding/handler lowering for [`Lowerer`].

use crate::{
    err, expr, fields, lint, native, prop_row, shorthands, sites::DragPath, style_row, svg,
    symbols, tags, values, FontUse, LowerError, Lowerer,
};
use contract_syntax::{Attr, BinOp, Expr, TemplatePart};
use contract_types::{Scope, Ty};
use exact_kernel_style::StyleId;
use exact_plan::{asm::Asm, BindingsRow, Code, EventKind};

/// Compile a positional `PropId` expression into `Code`, emitting `Stdlib::ToString` when
/// `PropId::Text` receives a `Ty::Number` (`LLP 1259.001`).
pub(super) fn compile_positional_prop(
    l: &mut Lowerer<'_>,
    tag: &str,
    expr: &Expr,
    prop: exact_kernel_style::PropId,
    scope: &Scope,
    locals: u16,
) -> Result<exact_plan::Code, LowerError> {
    let (mut asm, mut depth) = (Asm::new(), locals);
    let ty = if prop == exact_kernel_style::PropId::Text {
        l.sharing_general(|l| expr::compile(l, &mut asm, expr, scope, &mut depth))?
    } else {
        expr::compile(l, &mut asm, expr, scope, &mut depth)?
    };
    values::check_prop_value(&l.cx, tag, expr, expr.span(), prop, &ty)?;
    if prop == exact_kernel_style::PropId::Text && ty == Ty::Number {
        asm.call(exact_plan::Stdlib::ToString);
    }
    Ok(l.b.code(asm))
}

// A uniform inset and radius can both vary with the card. Bind the two
// numbers directly so a live update never constructs or parses CSS.
fn lift_geometry(a: &Attr) -> Option<(Expr, Expr)> {
    use contract_syntax::TemplatePart;
    let mut values = Vec::new();
    let mut shape = String::new();
    match &a.value {
        Expr::Str(s, _) if !s.contains('@') => shape.push_str(s),
        Expr::Template(parts, _) => {
            for part in parts {
                match part {
                    TemplatePart::Text(text) if !text.contains('@') => shape.push_str(text),
                    TemplatePart::Expr(expr) => {
                        shape.push('@');
                        values.push(expr);
                    }
                    _ => return None,
                }
            }
        }
        _ => return None,
    }
    let mut values = values.into_iter();
    let mut pixels = |word: &str| {
        let raw = if word == "0" {
            word
        } else {
            word.strip_suffix("px")?
        };
        if raw == "@" {
            return values.next().cloned();
        }
        let n = raw.parse::<f32>().ok()?;
        n.is_finite().then_some(Expr::Number(f64::from(n), a.span))
    };
    let body = shape.trim().strip_prefix("inset(")?.strip_suffix(')')?;
    let mut words = body.split_ascii_whitespace();
    let inset = pixels(words.next()?)?;
    let radius = match words.next() {
        None => Expr::Number(0., a.span),
        Some("round") => pixels(words.next()?)?,
        _ => return None,
    };
    if words.next().is_some() || matches!(radius, Expr::Number(n, _) if n < 0.) {
        return None;
    }
    Some((inset, radius))
}

pub(crate) mod sizing;

/// `-exact-control-size` with `regular` written as `medium`, which it means.
pub(crate) fn control_size(a: &Attr) -> Result<Attr, LowerError> {
    let mut attr = a.clone();
    result_arms(&mut attr.value, false, &mut |value| {
        if let Expr::Str(word, _) = value {
            if word == "regular" {
                *word = "medium".into();
            }
        }
        Ok(())
    })?;
    Ok(attr)
}

// A condition or match subject can use the same string for a different purpose.
pub(crate) fn result_arms(
    value: &mut Expr,
    strip_types: bool,
    rewrite: &mut impl FnMut(&mut Expr) -> Result<(), LowerError>,
) -> Result<(), LowerError> {
    match value {
        Expr::Ternary(_, yes, no, _)
        | Expr::Match {
            some: yes,
            none: no,
            ..
        } => {
            result_arms(yes, strip_types, rewrite)?;
            result_arms(no, strip_types, rewrite)?;
        }
        Expr::EnumMatch { arms, .. } => {
            for arm in arms {
                result_arms(&mut arm.body, strip_types, rewrite)?;
            }
        }
        Expr::Let { body, .. } => result_arms(body, strip_types, rewrite)?,
        Expr::Typed(body, _, span) => {
            result_arms(body, strip_types, rewrite)?;
            // The caller’s type applies only to the original result.
            if strip_types {
                *value = std::mem::replace(body, Expr::None(*span));
            }
        }
        _ => rewrite(value)?,
    }
    Ok(())
}

mod appearance;
mod checks;
use appearance::slider_thumbless;
use appearance::supplied_appearance;
use appearance::THUMBLESS;
pub(super) use appearance::*;
pub(super) use checks::{check_gesture_offset, check_layout_pan, check_owner_clearance};

// Inlining leaves a typed `none` where an optional prop was omitted. Emit
// the literal fallback alone for `??` and for a match that clears the row.
// Keep the original attribute for validation and source locations.
fn style_fallback(value: &Expr) -> Option<&Expr> {
    let Expr::Match {
        subject,
        var,
        some,
        none,
        ..
    } = value
    else {
        return None;
    };
    let absent = matches!(&**subject, Expr::Typed(e, ..) if matches!(**e, Expr::None(_)));
    let identity = matches!(&**some, Expr::Ident(name, _) if name == var);
    let clear = matches!(**some, Expr::None(_));
    (absent && (identity || clear) && matches!(**none, Expr::Str(..))).then_some(none)
}

// UIKit uses physical edges even when the writing direction changes.
fn gesture_edges(value: &Expr) -> Option<u8> {
    let Expr::Str(value, _) = value else {
        return None;
    };
    if value.trim() == "none" {
        return Some(0);
    }
    let mut mask = 0;
    for edge in value.split_ascii_whitespace() {
        let bit = match edge {
            "top" => 1,
            "left" => 2,
            "bottom" => 4,
            "right" => 8,
            _ => return None,
        };
        if mask & bit != 0 {
            return None;
        }
        mask |= bit;
    }
    (mask != 0).then_some(mask)
}

fn is_string_list(ty: &Ty) -> bool {
    matches!(ty, Ty::List(t) | Ty::BoundedList(t, _) if matches!(**t, Ty::String | Ty::Unknown))
}

/// Whether an author writes this element as a button in every state, so that no other role
/// gives it a value of its own.
fn is_button(tag: &str, attrs: &[Attr]) -> bool {
    match attrs.iter().find(|a| a.name == "role") {
        Some(role) => matches!(&role.value, Expr::Str(word, _) if word == "button"),
        None => tag == "button",
    }
}

/// The paths that `files` can hold, as far as the source says them.
fn drag_paths(files: &Expr, found: &mut Vec<DragPath>) {
    let (text, whole) = match files {
        Expr::Str(s, _) => (s, true),
        Expr::Template(parts, _) => match &parts[..] {
            [TemplatePart::Text(s), rest @ ..] => (s, rest.is_empty()),
            _ => return,
        },
        Expr::List(items, _) => return items.iter().for_each(|item| drag_paths(item, found)),
        Expr::Ternary(_, a, b, _) => {
            drag_paths(a, found);
            return drag_paths(b, found);
        }
        Expr::Match { some, none, .. } => {
            drag_paths(some, found);
            return drag_paths(none, found);
        }
        Expr::EnumMatch { arms, .. } => {
            return arms.iter().for_each(|arm| drag_paths(&arm.body, found));
        }
        // `"app:/data/" + name`
        Expr::Binary(BinOp::Add, start, ..) => {
            let first = found.len();
            drag_paths(start, found);
            return found[first..]
                .iter_mut()
                .for_each(|path| path.whole = false);
        }
        Expr::Call(name, args, _) => match (name.as_str(), &args[..]) {
            ("map", [_, Expr::Arrow { body, .. }]) => return drag_paths(body, found),
            ("filter" | "sortBy", [list, ..]) => return drag_paths(list, found),
            _ => return,
        },
        Expr::Let { body, .. } | Expr::Typed(body, ..) => return drag_paths(body, found),
        _ => return,
    };
    found.push(DragPath {
        text: text.clone(),
        whole,
        span: files.span(),
    });
}

impl Lowerer<'_> {
    fn encode_drag_list(
        &mut self,
        field: &str,
        span: contract_syntax::Span,
        ty: &Ty,
        asm: &mut Asm,
        depth: &mut u16,
    ) -> Result<(), LowerError> {
        if !is_string_list(ty) {
            return err(
                "lower-attr-type",
                format!("{field} takes a list of strings"),
                span,
            );
        }
        self.encode_list(asm, span, depth)
    }

    fn encode_list(
        &mut self,
        asm: &mut Asm,
        span: contract_syntax::Span,
        depth: &mut u16,
    ) -> Result<(), LowerError> {
        // Each string owns its terminator so [] and [""] stay distinct.
        let end = asm.label();
        asm.each_item(exact_plan::Opcode::Map, end);
        let base = crate::next_local(depth, span)?;
        crate::next_local(depth, span)?;
        asm.load_local(base);
        asm.call(exact_plan::Stdlib::EncodeURIComponent);
        asm.str(self.b.str("\n"));
        asm.simple(exact_plan::Opcode::Concat);
        asm.place(end);
        asm.str(self.b.str(""));
        asm.call(exact_plan::Stdlib::Join);
        Ok(())
    }

    /// The names travel as one text, each encoded and with a line of its own.
    fn input_labels(
        &mut self,
        tag: &str,
        a: &Attr,
        scope: &Scope,
        locals: u16,
    ) -> Result<Code, LowerError> {
        if tag != "button" {
            return err(
                "lower-attr-tag",
                "`-exact-input-labels` names a `button` for Voice Control. Move it to the `button`.",
                a.span,
            );
        }
        let (mut asm, mut depth) = (Asm::new(), locals);
        let ty = expr::compile(self, &mut asm, &a.value, scope, &mut depth)?;
        if !is_string_list(&ty) {
            let one = match &a.value {
                Expr::Str(name, _) => format!("{name:?}"),
                _ => "\"Listen\"".into(),
            };
            return err(
                "lower-attr-type",
                format!("`-exact-input-labels` takes a list of names. Write `-exact-input-labels=[{one}]`."),
                a.span,
            );
        }
        self.encode_list(&mut asm, a.span, &mut depth)?;
        Ok(self.b.code(asm))
    }

    fn bind_transfer(
        &mut self,
        a: &Attr,
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<(), LowerError> {
        use exact_kernel_style::PropId::*;
        const GUIDE: &str =
            "use DataTransfer(text=...) with optional html, pictures for html and paired type and data, DataTransfer(type=..., data=...) for an item that stays in the app, or DataTransfer(files=..., names=...) with optional url or text";
        let Expr::Call(name, fields, _) = &a.value else {
            return err("lower-attr-value", GUIDE, a.span);
        };
        if name != "DataTransfer" {
            return err("lower-attr-value", GUIDE, a.span);
        }
        let (mut file_list, mut public) = (None, None);
        let (mut seen, mut local_type, mut moves) = (Vec::new(), false, None);
        for field in fields {
            let Expr::NamedArg(key, value, span) = field else {
                return err("lower-attr-value", GUIDE, field.span());
            };
            let Some((field_name, prop)) = crate::vocab::TRANSFER_FIELDS
                .into_iter()
                .find(|(name, _)| *name == key)
            else {
                return err(
                    "lower-attr-value",
                    format!("unsupported transfer field `{key}`, {GUIDE}"),
                    *span,
                );
            };
            if prop == TransferText {
                if public.is_some_and(|name| name != field_name) {
                    return err(
                        "lower-attr-value",
                        "Choose either `url` or `text` for a file drag.",
                        *span,
                    );
                }
                public = Some(field_name);
            }
            if seen.contains(&prop) {
                return err(
                    "lower-attr-value",
                    format!("duplicate transfer field `{key}`"),
                    *span,
                );
            }
            seen.push(prop);
            match prop {
                TransferType => {
                    local_type = matches!(&**value, Expr::Str(s, _) if s.starts_with("x-exact/") && crate::controls::drop_token(s))
                }
                // The default needs no column.
                TransferEffect if matches!(&**value, Expr::Str(s, _) if s == "copy") => continue,
                TransferEffect => moves = Some(*span),
                _ => {}
            }
            if let (TransferFiles, Some(sites)) = (prop, &mut self.sites) {
                file_list = Some(value.span());
                drag_paths(value, &mut sites.drag_paths);
            }
            let code = if matches!(prop, TransferPictures | TransferFiles | TransferNames) {
                let (mut asm, mut depth) = (Asm::new(), locals);
                let ty = expr::compile(self, &mut asm, value, scope, &mut depth)?;
                self.encode_drag_list(key, *span, &ty, &mut asm, &mut depth)?;
                self.b.code(asm)
            } else {
                compile_positional_prop(self, &a.name, value, prop, scope, locals)?
            };
            bindings.push(prop_row(prop, code, a.written));
        }
        seen.retain(|prop| *prop != TransferEffect);
        // The absence of a public field decides, so an empty text never makes an export private.
        if seen.len() == 2 && seen.contains(&TransferType) && seen.contains(&TransferData) {
            if !local_type {
                return err(
                    "lower-attr-value",
                    "write the type of an item that stays in the app as a literal, such as type=\"x-exact/card\"",
                    a.span,
                );
            }
            return Ok(());
        }
        if let Some(span) = moves {
            return err(
                "lower-attr-value",
                "an item can move only inside the app. Remove its text, html, pictures or files and keep type and data, or remove effectAllowed",
                span,
            );
        }
        let files = seen.contains(&TransferFiles) || seen.contains(&TransferNames);
        let valid = if files {
            if let (Some(span), Some(sites)) = (file_list, &mut self.sites) {
                sites.drag_files.push((span, public));
            }
            seen.contains(&TransferFiles)
                && seen.contains(&TransferNames)
                && seen.len() == 2 + usize::from(public.is_some())
        } else {
            public == Some("text")
                && (!seen.contains(&TransferPictures) || seen.contains(&TransferHtml))
                && seen.contains(&TransferType) == seen.contains(&TransferData)
        };
        if !valid {
            return err("lower-attr-value", GUIDE, a.span);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attr(
        &mut self,
        tag: &str,
        control: Option<&str>,
        (a, siblings): (&Attr, &[Attr]),
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
        handlers: &mut Vec<(EventKind, exact_plan::ActionsId, Vec<Code>)>,
        surface: &mut Option<exact_plan::SurfacesId>,
        surface_instance: Option<u32>,
        font: &[FontUse],
    ) -> Result<(), LowerError> {
        match a.name.as_str() {
            "fetch" if tag == "iframe" => {
                bindings.push(self.reader_fetch(a, scope, locals)?);
                return Ok(());
            }
            "decorations" => return self.bind_decorations(tag, a, scope, locals, bindings),
            // `none` is the default, so no host reads it.
            "markup"
                if (tags::paragraph(tag) || tag == "textarea")
                    && matches!(&a.value, Expr::Str(m, _) if m == "none") =>
            {
                return Ok(())
            }
            "atoms" => return self.bind_atoms(a, scope, locals, bindings),
            "atomFaces" => return self.bind_atom_faces(a, scope, locals, bindings),
            "bind" if tag == "list" => {
                handlers.push((EventKind::Change, self.bind_selection(a)?, vec![]));
                return Ok(());
            }
            "bind" if crate::menus::literal(siblings, "role") == Some("menu") => {
                if !self
                    .list_actions
                    .targets
                    .contains_key(&(a.span, self.list_actions.instance))
                {
                    return err("lower-attr-tag", "Menu `bind` needs a list with `bind` and `contextPopover` naming this menu. Give a button in it a `ListActionEvent` handler.", a.span);
                }
                return Ok(());
            }
            "delete" if tag == "list" => {
                bindings.push(self.selection_binding(a, siblings, scope, locals)?);
                return self.handler(tag, "delete", None, a, scope, locals, handlers);
            }
            "keep-mounted" => return self.bind_keep_mounted(a, scope, locals, bindings),
            "-exact-sizing-titles" => {
                self.sizing_titles = Some((a.clone(), false));
                return Ok(());
            }
            "toolbarPlacement"
                if (tag == "column"
                    && matches!(self.cx.shortcut_platform, Some("ios" | "macos"))
                    && matches!(&a.value, Expr::Str(s, _) if s == "sidebar")
                    || tag == "row" && matches!(&a.value, Expr::Str(s, _) if s == "window"))
                    && !siblings.iter().any(|attr| attr.name == "position") =>
            {
                // A native bar occupies no space in the page.
                let mut position = a.clone();
                position.name = "position".into();
                position.value = Expr::Str("absolute".into(), a.span);
                self.attr(
                    tag,
                    control,
                    (&position, siblings),
                    scope,
                    locals,
                    bindings,
                    handlers,
                    surface,
                    surface_instance,
                    font,
                )?;
            }
            "navigationTabAccessory" => {
                // Bind `navigationTabAccessory=true` (or dynamic bool expression) onto the carried
                // `ToolbarPlacement` string prop (`"tab-accessory"` vs `""`) without altering the
                // kernel `SCHEMA_DIGEST` (LLP 1212).
                let expr = match &a.value {
                    Expr::Bool(true, span) => Expr::Str("tab-accessory".into(), *span),
                    Expr::Bool(false, span) => Expr::Str(String::new(), *span),
                    Expr::Str(s, span) if s == "tab-accessory" || s == "bottom" || s.is_empty() => {
                        Expr::Str(
                            if s.is_empty() {
                                String::new()
                            } else {
                                "tab-accessory".into()
                            },
                            *span,
                        )
                    }
                    Expr::Str(s, span) => {
                        return err(
                            "lower-attr-value",
                            format!(
                                "`navigationTabAccessory` takes a bool, \"tab-accessory\", \"bottom\", or \"\"; given \"{s}\""
                            ),
                            *span,
                        );
                    }
                    Expr::Number(_, span) => {
                        return err(
                            "lower-attr-value",
                            "`navigationTabAccessory` takes a bool expression or \"tab-accessory\"",
                            *span,
                        );
                    }
                    other => {
                        let (_, ty) = self.typed_code(other, scope, locals)?;
                        if ty != Ty::Bool {
                            return err(
                                "lower-attr-type",
                                format!("`navigationTabAccessory` expects a bool expression, got `{ty}`"),
                                a.span,
                            );
                        }
                        Expr::Ternary(
                            Box::new(other.clone()),
                            Box::new(Expr::Str("tab-accessory".into(), a.span)),
                            Box::new(Expr::Str(String::new(), a.span)),
                            a.span,
                        )
                    }
                };
                let (code, _) = self.typed_code(&expr, scope, locals)?;
                bindings.push(prop_row(
                    exact_kernel_style::PropId::ToolbarPlacement,
                    code,
                    a.written,
                ));
                return Ok(());
            }
            "window" if tag == "link" => {
                let sentinel = match &a.value {
                    Expr::Str(s, _) if s == "auto" => "_exact_auto",
                    Expr::Str(s, _) if s == "reuse" => "_exact_reuse",
                    Expr::Str(s, _) if s == "tab" => "_exact_tab",
                    Expr::Str(s, _) if s == "separate" => "_exact_separate",
                    Expr::Str(s, _) if s == "new" => "_exact_new",
                    _ => {
                        return err(
                            "lower-attr-value",
                            "`window` on `link` accepts \"auto\", \"reuse\", \"new\", \"tab\", or \"separate\"",
                            a.span,
                        );
                    }
                };
                let (code, _) =
                    self.typed_code(&Expr::Str(sentinel.into(), a.span), scope, locals)?;
                bindings.push(prop_row(
                    exact_kernel_style::PropId::Target,
                    code,
                    a.written,
                ));
                return Ok(());
            }
            _ => {}
        }
        // HTML's names: an `optgroup`'s heading, and an `option`'s state that CSS calls `:checked`.
        // A field's `placeholder` is a text, and an image's is a picture.
        let own = match (tag, a.name.as_str()) {
            // Field actions use the same sparse row as a selection menu (LLP 1253.001 D1).
            ("button", "commandfor") if crate::menus::scan_text(siblings) => return Ok(()),
            ("button", _) if crate::menus::editor_placement(a)? => {
                Some(exact_kernel_style::PropId::MenuPlacement)
            }
            ("optgroup", "label") => Some(exact_kernel_style::PropId::AccessibilityLabel),
            ("option", "selected") => Some(exact_kernel_style::PropId::Checked),
            ("image", "placeholder") => Some(exact_kernel_style::PropId::ImagePlaceholder),
            _ => None,
        };
        let known = own
            .map(tags::AttrTarget::Prop)
            .or_else(|| tags::attr_valued(&a.name, &a.value));
        let Some(mut target) = known else {
            return Err(lint::unknown_attr(tag, a));
        };
        // A reset that writes no row (`tags::attr_valued`).
        if matches!(target, tags::AttrTarget::Styles([])) {
            return Ok(());
        }
        if self.inherited_attr(a) {
            return Ok(());
        }
        crate::var_tokens::carried(&mut self.cx, a)?;
        let placed;
        let a = if a.name == "-exact-menu" {
            placed = crate::menus::menu_placement(tag, a, self.cx.shortcut_platform)?;
            &placed
        } else {
            a
        };
        // HTML's global `title` on any element but `head`: advisory text, the platform's
        // tooltip; `head`'s is the document's.
        if a.name == "title" && tag != "head" {
            target = tags::AttrTarget::Prop(exact_kernel_style::PropId::Title);
        }
        // @ref LLP 1024 D1 — `load` and `message` are a module's too.
        let module = native::is_module_tag(tag) && a.name != "sandbox";
        if (tag != "iframe"
            && matches!(a.name.as_str(), "sandbox" | "load" | "message")
            && !(tag == "canvas" && a.name == "message")
            && !(tag == "image" && a.name == "load")
            && !module)
            || (!matches!(tag, "iframe" | "video" | "audio" | "source") && a.name == "src")
        {
            // HTML's `img src`: an `image`'s source is its argument.
            if tag == "image" && a.name == "src" {
                return err(
                    "lower-attr-tag",
                    "write the source as the image's first argument, `image url`: an `image` takes no `src`",
                    a.span,
                );
            }
            return err(
                "lower-attr-tag",
                format!(
                    "`{}` belongs to {}, not `{tag}`",
                    a.name,
                    match a.name.as_str() {
                        "message" => "`iframe` or `canvas`",
                        "load" => "`iframe`, `image` or a native module",
                        _ => "`iframe`",
                    }
                ),
                a.span,
            );
        }
        // An SVG element's own attribute (a filter primitive's `mode`, `in`,
        // `values`…) does nothing on a box: refused by name rather than kept
        // as a prop no host reads.
        let svg_tag = svg::is_element(tag) || matches!(tag, "svg" | "text" | "tspan");
        if !svg_tag && !module && svg::svg_only_prop(&a.name) {
            return err(
                "lower-attr-tag",
                format!(
                    "`{}` is an SVG element's attribute; it does nothing on `{tag}`{}",
                    a.name,
                    lint::react_native(&a.name).unwrap_or_default()
                ),
                a.span,
            );
        }
        if let Some(why) = shorthands::text_box_trim_refusal(&a.name, tag, module)
            .or_else(|| fields::placeholder_refusal(&a.name, tag, siblings))
        {
            return err("lower-attr-tag", why, a.span);
        }
        if a.name == "alt" && tag != "image" {
            return err(
                "lower-attr-tag",
                format!("`alt` belongs to `image`, not `{tag}`; another element's accessible name is `aria-label`"),
                a.span,
            );
        }
        if !svg_tag && !module && a.name == "mask" {
            return err(
                "lower-attr-tag",
                "`mask` masks SVG elements so far; a box takes `mask-image` (a gradient)",
                a.span,
            );
        }
        // @ref LLP 1048.003 D1 — a document's metadata, and nothing else.
        let head_field = crate::style_names::contains!(tags::HEAD_FIELDS, a.name.as_str())
            && !(a.name == "title" && tag != "head");
        if head_field != (tag == "head") {
            return err(
                "lower-attr-tag",
                if head_field {
                    format!("`{}` belongs to `head`, not `{tag}`", a.name)
                } else {
                    format!(
                        "`head` takes only {}; `{}` is not one",
                        tags::HEAD_FIELDS.join(", "),
                        a.name
                    )
                },
                a.span,
            );
        }
        if let tags::AttrTarget::Prop(prop) = target {
            use exact_kernel_style::safe_area::{
                inset_value, MARGIN_PROPERTIES, SCROLL_PROPERTIES,
            };
            let scroll = SCROLL_PROPERTIES.contains(&prop);
            if prop == exact_kernel_style::PropId::ScrollContentInset
                && matches!(tag, "column" | "row" | "view")
            {
                if !checks::names_scroll_target(&a.value) {
                    return err(
                        "lower-attr-value",
                        r##"On a bottom bar, use `-exact-scroll-content-inset="bottom #books 8px"` with a unique ID on a list, scroll or native view under the bar’s parent and an optional nonnegative px gap."##,
                        a.span,
                    );
                }
                if let Some(sites) = &mut self.sites {
                    sites.bottom_bar.get_or_insert(a.span);
                }
            } else if scroll
                || MARGIN_PROPERTIES.contains(&prop)
                || prop == exact_kernel_style::PropId::RespectsSystemMinimumLayoutMargins
            {
                if scroll && !matches!(tag, "scroll" | "list") {
                    return err(
                        "lower-attr-tag",
                        format!("`{}` belongs to a scroll port", a.name),
                        a.span,
                    );
                }
                if let Expr::Str(word, _) = &a.value {
                    if inset_value(prop, word).is_none() {
                        let expected = match prop {
                            exact_kernel_style::PropId::ScrollInsetAdjustment => {
                                "automatic, scrollable-axes, always or never"
                            }
                            exact_kernel_style::PropId::ScrollIndicatorAdjustment => "auto or none",
                            exact_kernel_style::PropId::LayoutMargins
                            | exact_kernel_style::PropId::DirectionalLayoutMargins => {
                                "one to four point or px lengths"
                            }
                            _ if !scroll => "true or false",
                            _ => "one to four signed px lengths or zero",
                        };
                        return err(
                            "lower-attr-value",
                            format!("`{}` takes {expected}, or unset", a.name),
                            a.span,
                        );
                    }
                }
            }
        }
        if a.name == "document" && tag != "scroll" {
            return err(
                "lower-attr-tag",
                format!("`document` belongs to `scroll`, not `{tag}`"),
                a.span,
            );
        }
        // The page's HTTP status, known at compile time: a not-found view's
        // 404 or 410, or a view of failed data's 503 (LLP 1048.003 D1, LLP
        // 1048.000 D11).
        if a.name == "status"
            && !matches!(a.value, Expr::Number(n, _) if n == 404.0 || n == 410.0 || n == 503.0)
        {
            return err(
                "lower-attr-value",
                "`status` is 404, 410 or 503, as a literal: the page answers with it",
                a.span,
            );
        }
        // @ref LLP 1064 D6 — a native field shows its value as typed.
        if a.name == "text-transform" && matches!(tag, "input" | "textarea") {
            return err(
                "lower-attr-tag",
                format!("`text-transform` does not apply to `{tag}`: a field shows what was typed on every host (the web's form controls reset it too); transform the value instead"),
                a.span,
            );
        }
        if a.name == "selectionchange"
            && !tags::paragraph(tag)
            && !matches!(tag, "input" | "textarea")
        {
            let Some(source) = siblings
                .iter()
                .rev()
                .find(|attr| tag == "column" && attr.name == "data-markdown-source")
            else {
                return err(
                    "lower-attr-tag",
                    format!("For `selectionchange` on `{tag}`, use a text field, a `text` paragraph or a web preview `column` with `data-markdown-source`"),
                    a.span,
                );
            };
            if !self.cx.web_target || self.profile == crate::Profile::Terminal {
                return err(
                    "lower-attr-tag",
                    "Only the web reports `selectionchange` across a `column` with `data-markdown-source`. Remove the column handler or use a web entry for this preview.",
                    source.span,
                );
            }
            let ty = contract_types::infer(&source.value, scope, &self.types.shapes);
            if !matches!(ty, Ok(Ty::String | Ty::Enum(_))) {
                return err(
                    "lower-attr-type",
                    "Give `data-markdown-source` the full Markdown string for `selectionchange`",
                    source.span,
                );
            }
        }
        if a.name == "truncationchange" && !tags::paragraph(tag) {
            return err(
                "lower-attr-tag",
                format!("A `{tag}` cannot report `truncationchange`. Put it on the `text` or `p` that may lose words"),
                a.span,
            );
        }
        // @ref LLP 1045 D3 — `none` or `markdown`, styling a `text`'s or a
        // `textarea`'s own string; another word did nothing.
        if a.name == "markup" {
            if !tags::paragraph(tag) && tag != "textarea" {
                let message = format!("`markup` belongs to `text` (the reader) or `textarea` (the editor), not `{tag}`");
                return err("lower-attr-tag", message, a.span);
            }
        }
        match target {
            tags::AttrTarget::Shorthand => self.bind_shorthand(a, scope, locals, font, bindings)?,
            tags::AttrTarget::Flex => {
                let whole = self.literal_derives(&a.value, scope);
                for (index, row) in [StyleId::FlexGrow, StyleId::FlexShrink, StyleId::FlexBasis]
                    .into_iter()
                    .enumerate()
                {
                    let value = values::flex_component(&whole, index)?;
                    let component = Attr { value, ..a.clone() };
                    let (code, ty) = self.typed_code(&component.value, scope, locals)?;
                    if index < 2 && ty.is_string() {
                        return err("lower-attr-type", "a computed `flex` must be a number, a literal CSS shorthand or a choice of literal shorthands; for a computed basis write the longhands, as in `flex-grow=1 flex-shrink=1 flex-basis=w`", a.span);
                    }
                    self.check_style(&component, &[row], &ty, font, scope)
                        .map_err(|e| crate::theme::shorthand_error(a, &component, e))?;
                    bindings.push(style_row(row, code, a.written));
                }
            }
            tags::AttrTarget::Styles(rows) => {
                use values::StyleSyntax;
                if a.name == "appearance"
                    && control == Some("range")
                    && a.value
                        .walk()
                        .any(|e| matches!(e, Expr::Str(s, _) if s == THUMBLESS))
                {
                    // A supplied "auto" overrides a thumbless fallback. The plain
                    // slider needs no binding for the platform to measure.
                    if matches!(supplied_appearance(&a.value), Some(Expr::Str(s, _)) if s == "auto")
                    {
                        return Ok(());
                    }
                    if let Some(choice) = slider_thumbless(&a.value)? {
                        if let Some(sites) = &mut self.sites {
                            sites.slider_thumbless.get_or_insert(a.span);
                        }
                        let code = self.typed_code(&choice, scope, locals)?.0;
                        bindings.push(prop_row(
                            exact_kernel_style::PropId::SliderThumbless,
                            code,
                            a.written,
                        ));
                        return Ok(());
                    }
                }
                let syntax = values::style_syntax(&target);
                if syntax == StyleSyntax::FontFamily {
                    if self.family_token(a, scope, locals, bindings)? {
                        return Ok(());
                    }
                    let code = self.family_code(a, scope, locals)?;
                    bindings.push(style_row(StyleId::FontFamily, code, a.written));
                    return Ok(());
                }
                // CSS's one-to-four-value box shorthands: a binding a side.
                if syntax == StyleSyntax::Sides {
                    let fns = &self.fns;
                    shorthands::computed_list(&a.name, &a.value, &|f| fns.get(f).map(|(_, b)| *b))?;
                    if let Some(sides) = shorthands::sides(&a.name, &a.value)? {
                        for (&row, value) in rows.iter().zip(sides) {
                            let (code, ty) = self.typed_code(&value, scope, locals)?;
                            let side = Attr { value, ..a.clone() };
                            self.check_style(&side, &[row], &ty, font, scope)
                                .map_err(|e| crate::theme::shorthand_error(a, &side, e))?;
                            bindings.push(style_row(row, code, a.written));
                        }
                        return Ok(());
                    }
                }
                // @ref LLP 1121 D3 — a duration or easing token is written into its `transition` or
                // `animation` before the codec reads it (the loader wrote a literal's in; this is an
                // expansion's), and a length token into grid tracks.
                let written = match syntax {
                    StyleSyntax::Motion => crate::motion::attrs(
                        std::slice::from_ref(a),
                        crate::theme::motion_tokens(&self.cx),
                    ),
                    StyleSyntax::Grid => values::grid_tokens(&self.cx, a).map(|g| vec![g]),
                    _ if *rows == [StyleId::AllowsTightening]
                        && matches!(scope.probe(&a.value, &self.types.shapes), Ok(Ty::Bool)) =>
                    {
                        let word = |b: bool| Expr::Str(b.to_string(), a.span);
                        let value = match a.value {
                            Expr::Bool(b, _) => word(b),
                            _ => Expr::Ternary(
                                Box::new(a.value.clone()),
                                Box::new(word(true)),
                                Box::new(word(false)),
                                a.span,
                            ),
                        };
                        Some(vec![Attr { value, ..a.clone() }])
                    }
                    _ if *rows == [StyleId::LineHeight] => {
                        let mut attr = a.clone();
                        result_arms(&mut attr.value, false, &mut |value| {
                            if let Expr::Str(word, _) = value {
                                if let Some(room) = line_room(word) {
                                    *word = format!("-exact-gap({room})");
                                }
                            }
                            Ok(())
                        })?;
                        Some(vec![attr])
                    }
                    _ if *rows == [StyleId::ControlSize] => Some(vec![control_size(a)?]),
                    _ => None,
                };
                let a = written.as_ref().map_or(a, |m| &m[0]);
                let code = if a.name == "-exact-additional-safe-area" {
                    let waiver = siblings
                        .iter()
                        .find(|b| b.name == "-exact-safe-area-ignore")
                        .map(|b| values::safe_area_ignore(&b.value))
                        .transpose()?;
                    let controller = siblings.iter().any(|b| b.name == "navigationKey");
                    let wire =
                        values::additional(&a.value, waiver.as_ref().map(|w| &w.0), controller)?;
                    self.typed_code(&wire, scope, locals)?.0
                } else if a.name == "-exact-safe-area-padding" {
                    self.typed_code(&values::safe_area_padding(&a.value)?, scope, locals)?
                        .0
                } else if a.name == "-exact-safe-area-ignore" {
                    if siblings
                        .iter()
                        .any(|b| b.name == "-exact-additional-safe-area")
                    {
                        return Ok(());
                    }
                    let (wire, _) = values::safe_area_ignore(&a.value)?;
                    self.typed_code(&wire, scope, locals)?.0
                } else if syntax == StyleSyntax::IntrinsicHeight {
                    let ty = scope
                        .probe(&a.value, &self.types.shapes)
                        .unwrap_or(Ty::Unknown);
                    self.check_style(a, rows, &ty, font, scope)?;
                    let wire_value = crate::containment::contain_intrinsic_height_wire(
                        &a.value, &a.name, a.span,
                    )?;
                    self.typed_code(&wire_value, scope, locals)?.0
                } else {
                    // Preserve a shared derive when it already supplies the whole binding.
                    let value = match style_fallback(&a.value) {
                        Some(fallback) if self.shared_expression(&a.value, scope)?.is_none() => {
                            fallback
                        }
                        _ => values::style_binding(&a.value),
                    };
                    let motion = syntax == StyleSyntax::Motion;
                    let value = match value {
                        Expr::Ternary(_, yes, no, _) if motion => match (&**yes, &**no) {
                            (Expr::Str(a, _), Expr::Str(b, _)) if a == b => yes.as_ref(),
                            _ => value,
                        },
                        _ => value,
                    };
                    let (code, ty) = self.typed_value(value, scope, locals, motion)?;
                    self.check_style_binding(a, rows, &ty, font, scope)?;
                    if *rows == [StyleId::Scale] {
                        self.check_factors(a, &ty, siblings, scope)?;
                    }
                    code
                };
                for &row in rows {
                    bindings.push(style_row(row, code, a.written));
                }
            }
            tags::AttrTarget::InvertedBoolProp(prop) => {
                // `not value`, compiled from the value itself.
                let (mut asm, mut depth) = (Asm::new(), locals);
                let ty = expr::compile(self, &mut asm, &a.value, scope, &mut depth)?;
                asm.simple(exact_plan::Opcode::Not);
                let code = self.b.code(asm);
                values::check_prop_value(&self.cx, &a.name, &a.value, a.span, prop, &ty)?;
                bindings.push(prop_row(prop, code, a.written));
            }
            tags::AttrTarget::Prop(prop) => {
                use exact_kernel_style::PropId;
                if prop == PropId::DeferredGestureEdges {
                    if let Some(sites) = &mut self.sites {
                        sites.gesture_edges.get_or_insert(a.span);
                    }
                    let Some(mask) = gesture_edges(&a.value) else {
                        let grammar = crate::vocab::accepts(prop).unwrap();
                        return err("lower-attr-value", format!("`-exact-defer-system-gestures` takes a string literal containing {grammar}"), a.span);
                    };
                    let mut asm = Asm::new();
                    asm.number(f64::from(mask));
                    bindings.push(prop_row(prop, self.b.code(asm), a.written));
                    return Ok(());
                }
                if prop == PropId::KeyboardContext {
                    if !matches!(tag, "input" | "textarea") {
                        return err(
                            "lower-attr-tag",
                            "`-exact-keyboard-context` belongs on an `input` or `textarea`",
                            a.span,
                        );
                    }
                    if !matches!(&a.value, Expr::Str(value, _) if !value.trim().is_empty()) {
                        return err(
                            "lower-attr-value",
                            r#"`-exact-keyboard-context` needs a nonempty literal role such as "word""#,
                            a.span,
                        );
                    }
                }
                if prop == PropId::KeyboardAccessory {
                    if tag != "textarea" {
                        return err(
                            "lower-attr-tag",
                            "`-exact-keyboard-accessory` belongs on a `textarea`",
                            a.span,
                        );
                    }
                    if !matches!(&a.value, Expr::Str(value, _) if value == "done") {
                        return err(
                            "lower-attr-value",
                            r#"`-exact-keyboard-accessory` takes the literal "done""#,
                            a.span,
                        );
                    }
                }
                if tag == "textarea" && prop == PropId::KeyboardDismissMode {
                    if let Some(sites) = &mut self.sites {
                        sites.textarea_dismissal.get_or_insert(a.span);
                    }
                }
                if prop == PropId::AccessibilityDefaultFocus {
                    if let Some(sites) = &mut self.sites {
                        sites.default_focus.get_or_insert(a.span);
                    }
                }
                if prop == PropId::AccessibilitySpeakAs {
                    let text = tags::tag(tag)
                        .is_some_and(|t| t.node_type == exact_kernel_style::NodeType::Text);
                    if !text {
                        return err(
                            "lower-attr-tag",
                            format!("`speak-as` says how the words of a `text` are read. Write it on the `text`, not on `{tag}`."),
                            a.span,
                        );
                    }
                    if let Some(sites) = &mut self.sites {
                        sites.speak_as.get_or_insert(a.span);
                    }
                }
                if prop == PropId::AcceptsFirstClick {
                    if tag != "button" {
                        return err(
                            "lower-attr-tag",
                            "Write `-exact-accepts-first-click` on a `button` to choose whether the click that activates the window presses it.",
                            a.span,
                        );
                    }
                    let place = if self.menu_parent == Some(crate::menu_rows::Parent::Alert) {
                        Some("alert")
                    } else if matches!(
                        self.nav_place,
                        crate::routes::NavPlace::InRoute {
                            in_toolbar: true,
                            ..
                        }
                    ) {
                        Some("toolbar")
                    } else {
                        None
                    };
                    if let Some(place) = place {
                        return err(
                            "lower-attr-tag",
                            format!("A native {place} button cannot use `-exact-accepts-first-click`. Remove it or move the button into the window's content."),
                            a.span,
                        );
                    }
                    if let Some(sites) = &mut self.sites {
                        sites.accepts_first_click.get_or_insert(a.span);
                    }
                }
                if prop == PropId::AppRegion {
                    let boxed = tags::tag(tag)
                        .is_some_and(|t| t.node_type == exact_kernel_style::NodeType::View);
                    if (!boxed && tag != "button") || matches!(tag, "label" | "dialog") {
                        return err(
                            "lower-attr-tag",
                            format!("`app-region` moves the window by the empty space of a box, such as a `column`. Write it on the box around `{tag}`. A control and selectable text keep their own drag without it."),
                            a.span,
                        );
                    }
                }
                if let Some(sites) = &mut self.sites {
                    let first = match prop {
                        PropId::AppRegion => Some(&mut sites.app_region),
                        PropId::GlassUnion => Some(&mut sites.glass_unions),
                        PropId::AccessibilityDragPoints => Some(&mut sites.drag_points),
                        PropId::AccessibilityDropPoints => Some(&mut sites.drop_points),
                        PropId::AccessibilityActivationPoint => Some(&mut sites.activation_point),
                        _ => None,
                    };
                    if let Some(site) = first {
                        site.get_or_insert(a.span);
                    }
                }
                if prop == PropId::AccessibilityAction {
                    use exact_kernel_style::AccessibilityAction;
                    if tag != "button" || !siblings.iter().any(|a| a.name == "press") {
                        return err(
                            "lower-attr-tag",
                            "Put `-exact-accessibility-action` on a `button` with a `press` action.",
                            a.span,
                        );
                    }
                    let action = match &a.value {
                        Expr::Str(word, _) => AccessibilityAction::from_name(word),
                        _ => None,
                    };
                    let Some(action) = action else {
                        let words = AccessibilityAction::ALL.map(|v| v.name()).join(" or ");
                        return err(
                            "lower-attr-value",
                            format!(
                                "`-exact-accessibility-action` takes a literal string, {words}."
                            ),
                            a.span,
                        );
                    };
                    if let Some(sites) = &mut self.sites {
                        match action {
                            AccessibilityAction::MagicTap => &mut sites.magic_tap,
                            AccessibilityAction::Escape => &mut sites.escape_action,
                            AccessibilityAction::PageNext => &mut sites.page_next,
                        }
                        .get_or_insert(a.span);
                    }
                }
                if prop == PropId::ListRotor {
                    if let Some(sites) = &mut self.sites {
                        sites.list_rotors.get_or_insert(a.span);
                    }
                    if let Expr::Call(_, fields, _) = &a.value {
                        let (mut asm, mut depth) = (Asm::new(), locals);
                        expr::compile(self, &mut asm, &fields[0], scope, &mut depth)?;
                        asm.call(exact_plan::Stdlib::EncodeURIComponent);
                        asm.str(self.b.str("\n"));
                        asm.simple(exact_plan::Opcode::Concat);
                        expr::compile(self, &mut asm, &fields[1], scope, &mut depth)?;
                        self.encode_list(&mut asm, a.span, &mut depth)?;
                        asm.simple(exact_plan::Opcode::Concat);
                        // The list owns this declaration. A membership test on a row is inherited.
                        bindings.push(prop_row(prop, self.b.code(asm), true));
                        return Ok(());
                    }
                }
                if prop == PropId::AccessibilityInputLabels {
                    if let Some(sites) = &mut self.sites {
                        sites.input_labels.get_or_insert(a.span);
                    }
                    let code = self.input_labels(tag, a, scope, locals)?;
                    bindings.push(prop_row(prop, code, a.written));
                    return Ok(());
                }
                if prop == PropId::AccessibilityValueText && is_button(tag, siblings) {
                    return err(
                        "lower-attr-tag",
                        "ARIA gives a button no `aria-valuetext`. Write `-exact-accessibility-value` for iOS, macOS and Android, or put the value into `aria-label`.",
                        a.span,
                    );
                }
                if prop == PropId::AccessibilityValue {
                    if !is_button(tag, siblings) {
                        return err(
                            "lower-attr-tag",
                            "`-exact-accessibility-value` is the value of a `button`, or of an element with `role=\"button\"`. A slider or a spinbutton takes `aria-valuetext`.",
                            a.span,
                        );
                    }
                    if let Some(sites) = &mut self.sites {
                        sites.button_value.get_or_insert(a.span);
                    }
                }
                if let Some(sites) = &mut self.sites {
                    let first = match prop {
                        PropId::Lang => Some(&mut sites.text_language),
                        PropId::NavigationBarStyle => Some(&mut sites.navigation_icons),
                        PropId::ScrollerStyle => Some(&mut sites.scroller_style),
                        PropId::ScrollClipMargin => Some(&mut sites.scroll_clip_margin),
                        PropId::MaxZoom => Some(&mut sites.max_zoom),
                        PropId::ImagePlaceholder | PropId::FadeDuration => {
                            Some(&mut sites.image_fade)
                        }
                        PropId::EnabledMin | PropId::EnabledMax => Some(&mut sites.slider_limits),
                        _ => None,
                    };
                    if let Some(first) = first {
                        first.get_or_insert(a.span);
                    }
                }
                if prop == PropId::Multiple && control == Some("date multiple") {
                    if let Some(sites) = &mut self.sites {
                        sites.multiple_dates.get_or_insert(a.span);
                    }
                }
                if prop == PropId::ListOnly {
                    if control != Some("date") || !siblings.iter().any(|a| a.name == "list") {
                        return err(
                            "lower-attr-tag",
                            r#"Use `-exact-list-only` on an `input type="date"` with `list` naming a `datalist`."#,
                            a.span,
                        );
                    }
                    if let Some(sites) = &mut self.sites {
                        sites.list_only.get_or_insert(a.span);
                    }
                }
                if prop == PropId::NeutralValue {
                    if let Some(sites) = &mut self.sites {
                        sites.neutral_value.get_or_insert(a.span);
                    }
                }
                if prop == PropId::LiftInset {
                    let Some((inset, radius)) = lift_geometry(a) else {
                        return err(
                            "lower-attr-value",
                            "use inset(4px) or inset(-12px round 20px)",
                            a.span,
                        );
                    };
                    for (key, term) in [(prop, inset), (PropId::LiftRadius, radius)] {
                        let code =
                            compile_positional_prop(self, &a.name, &term, key, scope, locals)?;
                        bindings.push(prop_row(key, code, a.written));
                    }
                    return Ok(());
                }
                if prop == PropId::LiftBackground
                    && !matches!(&a.value, Expr::Str(s, _) if matches!(s.as_str(),
                    "auto" | "transparent" | "-exact-background" | "-exact-grouped-background"
                    | "-exact-secondary-grouped-background" | "-exact-tertiary-grouped-background"))
                {
                    return err(
                        "lower-attr-value",
                        "use auto, transparent or a supported background role",
                        a.span,
                    );
                }
                use values::PropSyntax;
                if matches!(
                    prop,
                    PropId::SmartQuotes
                        | PropId::SmartDashes
                        | PropId::TextReplacement
                        | PropId::SmartInsertDelete
                        | PropId::WritingSuggestions
                        | PropId::WritingTools
                ) && control != Some("field")
                    && tag != "textarea"
                {
                    return err(
                        "lower-attr-tag",
                        format!("`{}` belongs on a text input or textarea", a.name),
                        a.span,
                    );
                }
                if prop == PropId::Alpha && tag == "input" && siblings.iter().any(|s| {
                    s.name == "type"
                        && matches!(&s.value, Expr::Str(t, _) if t.eq_ignore_ascii_case("color"))
                }) {
                    let Expr::Bool(alpha, _) = a.value else {
                        return err(
                            "lower-attr-value",
                            "Use `alpha=true` to edit opacity or omit `alpha` for opaque colors.",
                            a.span,
                        );
                    };
                    if alpha {
                        if let Some(sites) = &mut self.sites {
                            sites.color_alpha.get_or_insert(a.span);
                        }
                        let mut asm = Asm::new();
                        asm.str(self.b.str("true"));
                        bindings.push(prop_row(prop, self.b.code(asm), a.written));
                    }
                    return Ok(());
                }
                if prop == PropId::Alpha && tag != "video" {
                    return err(
                        "lower-attr-tag",
                        "`alpha` belongs on a color input or a `source` in a `video`. For the opacity of an element, use `opacity`",
                        a.span,
                    );
                }
                let command_key = contract_analyze::shortcut_modifier(self.cx.shortcut_platform);
                let shortcut_host = match self.profile {
                    crate::Profile::Terminal => Some("terminal"),
                    _ => self.cx.shortcut_platform,
                };
                let mut computed_keys = None;
                let rewritten = match values::prop_syntax(&a.name, prop) {
                    _ if prop == PropId::AccessibilityKeyShortcuts => {
                        let mut value = a.value.clone();
                        result_arms(&mut value, false, &mut |v| {
                            if !matches!(v, Expr::Str(..) | Expr::None(_)) {
                                computed_keys = command_key;
                            }
                            crate::menus::shortcut(v, command_key, shortcut_host, siblings)
                        })?;
                        Some(value)
                    }
                    _ if prop == PropId::MenuKeys => match (&a.value, command_key) {
                        (Expr::Str(text, span), Some(key)) if text.contains("Mod+") => {
                            Some(Expr::Str(text.replace("Mod+", &format!("{key}+")), *span))
                        }
                        _ => None,
                    },
                    _ if prop == PropId::Accept => crate::controls::accept(&a.value, &self.fns)?,
                    PropSyntax::GlassGroup => Some(values::glass_group(&a.value)?),
                    PropSyntax::IntersectMargin => {
                        Some(crate::intersect::margin(&a.value, a.span)?)
                    }
                    PropSyntax::SplitWidth => values::split_width(&a.value),
                    PropSyntax::Symbol => symbols::roles(&mut self.cx, &a.value),
                    PropSyntax::AriaBool => values::aria_bool_literal(&a.value),
                    _ => None,
                };
                let value = rewritten.as_ref().unwrap_or(&a.value);
                let (mut asm, mut depth) = (Asm::new(), locals);
                let mut ty = expr::compile(self, &mut asm, value, scope, &mut depth)?;
                if prop == PropId::DropReject {
                    self.encode_drag_list(&a.name, a.span, &ty, &mut asm, &mut depth)?;
                    ty = Ty::String;
                }
                // @ref LLP 1125 D8 — `midiinputs=[…]` as the prop carries it, joined by newlines.
                if prop == exact_kernel_style::PropId::MidiInputs
                    && matches!(&ty, Ty::List(t) | Ty::BoundedList(t, _) if t.is_string() || **t == Ty::Unknown)
                {
                    asm.str(self.b.str("\n"));
                    asm.call(exact_plan::Stdlib::Join);
                    ty = Ty::String;
                }
                // A checked choice is a string to the host (LLP 1196 D2a).
                if prop == PropId::Value && matches!(tag, "select" | "option") {
                    if let Ty::Id(_, carrier) = ty {
                        if carrier == contract_syntax::IdCarrier::Number {
                            asm.call(exact_plan::Stdlib::ToString);
                        }
                        ty = Ty::String;
                    }
                }
                if prop == PropId::NavigationDetent
                    && matches!(value, Expr::Str(s, _) if s == "auto")
                {
                    if self.cx.named_host.is_some_and(|host| host != "ios")
                        || !siblings.iter().any(|other| other.name == "popover")
                    {
                        return err(
                            "lower-attr-value",
                            r#"`navigationDetent="auto"` belongs on a named iOS popover. Remove it here or use `navigationDetent="large"` on a sheet."#,
                            a.span,
                        );
                    }
                } else {
                    values::check_prop_value(&self.cx, &a.name, value, a.span, prop, &ty)?;
                }
                if let Some(key) = computed_keys {
                    self.computed_shortcuts(&mut asm, value, scope, depth, key)?;
                }
                // ARIA's word-valued states; a bool is written as `true`/`false`.
                if (values::aria_words(prop).is_some_and(|(_, w)| values::aria_takes_bool(w))
                    && ty == Ty::Bool)
                    || (matches!(
                        prop,
                        exact_kernel_style::PropId::Text
                            | exact_kernel_style::PropId::NavigationKey
                    ) && ty == Ty::Number)
                {
                    asm.call(exact_plan::Stdlib::ToString);
                }
                // An enumerated attribute whose IDL attribute is a bool takes one, as its
                // words.
                if let (Ty::Bool, Some((yes, no))) = (&ty, values::bool_words(prop)) {
                    let word = |w: &str| Box::new(Expr::Str(w.into(), a.span));
                    let words = Expr::Ternary(Box::new(value.clone()), word(yes), word(no), a.span);
                    (asm, depth) = (Asm::new(), locals);
                    expr::compile(self, &mut asm, &words, scope, &mut depth)?;
                }
                let code = self.b.code(asm);
                if let Some(sites) = &mut self.sites {
                    use exact_plan::bytecode::{can_be_true, computes_string};
                    let body = self.b.plan().code_at(code);
                    match prop {
                        PropId::Webkitdirectory if can_be_true(&body) => {
                            sites.folder_input.get_or_insert(a.span);
                        }
                        PropId::Accept if computes_string(&body) => {
                            sites.computed_accept.get_or_insert(a.span);
                        }
                        _ => {}
                    }
                }
                bindings.push(prop_row(prop, code, a.written));
            }
            tags::AttrTarget::Surface => {
                if tag != "canvas" {
                    return err(
                        "lower-surface-tag",
                        format!("`surface` belongs to `canvas`, not `{tag}`"),
                        a.span,
                    );
                }
                *surface = Some(self.surface(&a.value, scope, locals, a.span, surface_instance)?);
            }
            tags::AttrTarget::Handler(event) => {
                self.handler(tag, event, control, a, scope, locals, handlers)?;
            }
            tags::AttrTarget::DataTransfer if siblings.iter().any(|a| a.name == "reorderFor") => {
                let guide = r#"on a reorder grip, use dataTransfer=DataTransfer(effectAllowed="copyMove") or remove dataTransfer to move only"#;
                let Expr::Call(name, fields, _) = &a.value else {
                    return err("lower-attr-value", guide, a.span);
                };
                let [Expr::NamedArg(key, value, _)] = fields.as_slice() else {
                    return err("lower-attr-value", guide, a.span);
                };
                if name != "DataTransfer"
                    || key != "effectAllowed"
                    || !matches!(&**value, Expr::Str(s, _) if s == "copyMove")
                {
                    return err("lower-attr-value", guide, a.span);
                }
                if let Some(sites) = &mut self.sites {
                    sites.reorder_copy = Some(a.span);
                }
                let mut asm = Asm::new();
                let mut depth = locals;
                expr::compile(self, &mut asm, value, scope, &mut depth)?;
                bindings.push(prop_row(
                    exact_kernel_style::PropId::TransferEffect,
                    self.b.code(asm),
                    a.written,
                ));
            }
            tags::AttrTarget::DataTransfer => self.bind_transfer(a, scope, locals, bindings)?,
            // `check_required_row` has read it, before the row's other attributes.
            tags::AttrTarget::RequiredLayout => {}
            // `bar_words` has taken it from a header button.
            tags::AttrTarget::FallbackTitle => {
                return err("lower-attr-tag", crate::bar_words::NEEDS_ROLE, a.span)
            }
            tags::AttrTarget::MediaMetadata => self.media_metadata(a, scope, locals, bindings)?,
        }
        Ok(())
    }
}

/// Only a natural line plus a pixel length denotes space between lines.
/// Other properties keep their usual interpretation of `lh`.
fn line_room(word: &str) -> Option<&str> {
    let (name, terms) = word.trim().strip_suffix(')')?.split_once('(')?;
    let mut parts = terms.split_ascii_whitespace();
    if !name.eq_ignore_ascii_case("calc")
        || !parts.next()?.eq_ignore_ascii_case("1lh")
        || parts.next()? != "+"
    {
        return None;
    }
    let room = parts.next()?;
    (parts.next().is_none() && room.to_ascii_lowercase().ends_with("px")).then_some(room)
}
