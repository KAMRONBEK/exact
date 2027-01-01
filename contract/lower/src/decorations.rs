//! Literal declaration rows and the typed ranges (LLP 1114.007).
use super::*;
use exact_kernel_style::{PropId, StyleValue};
use serde_json::{json, Map, Value};

/// The `type` of an `input` whose text a decoration can range over, as `rangeFrame` reads it.
const TEXT_TYPES: [&str; 5] = ["text", "search", "email", "url", "tel"];

pub(super) fn check_target(tag: &str, attrs: &[Attr], standalone: bool) -> Result<(), LowerError> {
    let Some(decoration) = attrs.iter().find(|a| a.name == "decorations") else {
        return Ok(());
    };
    let only = |name: &str, words: &[&str]| {
        attrs.iter().all(|a| {
            a.name != name || matches!(&a.value, Expr::Str(word, _) if words.contains(&&**word))
        })
    };
    let supported = match tag {
        "text" => standalone,
        "textarea" => only("markup", &["none"]),
        "input" => only("type", &TEXT_TYPES),
        _ => false,
    };
    if !supported {
        return err(
            "lower-decoration-field",
            "`decorations` paints a `text` with its own string outside an inline run or SVG, a plain `textarea` or an `input` whose `type` is `text`, `search`, `email`, `url` or `tel`. A `markup=\"markdown\"` field's paint is its Markdown editor's",
            decoration.span,
        );
    }
    if let Some(atoms) = attrs.iter().find(|a| a.name == "atoms") {
        return err(
            "lower-decoration-field",
            "Remove either `atoms` or `decorations`",
            atoms.span,
        );
    }
    Ok(())
}

impl Lowerer<'_> {
    pub(super) fn declare_decorations(&mut self, file: &File) -> Result<(), LowerError> {
        for declaration in &file.decorations {
            let mut rows = Vec::new();
            for attr in &declaration.attrs {
                if attr.name == "border-radius" {
                    let radius = match &attr.value {
                        Expr::Number(n, _) => Some(*n),
                        Expr::Str(text, _) if text.trim() == "0" => Some(0.),
                        Expr::Str(text, _) => text
                            .trim()
                            .to_ascii_lowercase()
                            .strip_suffix("px")
                            .and_then(exact_num::css_f64),
                        _ => None,
                    };
                    let Some(radius) = radius.filter(|n| (0.0..=f64::from(f32::MAX)).contains(n))
                    else {
                        return err("lower-decoration-style", format!(
                            "The `border-radius` of `decoration {}` takes one nonnegative length in points. Use `border-radius=6`",
                            declaration.name
                        ), attr.span);
                    };
                    rows.push(json!([StyleId::BorderRadiusTopLeft as u16, radius.abs()]));
                    continue;
                }
                if !PAINT.contains(&attr.name.as_str()) && !FONTS.contains(&attr.name.as_str()) {
                    return unsupported(attr);
                }
                let expanded: Vec<(StyleId, Expr)> = match tags::attr(&attr.name) {
                    Some(tags::AttrTarget::Styles(ids)) => {
                        ids.iter().map(|&id| (id, attr.value.clone())).collect()
                    }
                    Some(tags::AttrTarget::Shorthand) if shorthands::decoration_inks(&attr.value) => {
                        return err(
                            "lower-decoration-style",
                            format!(
                                "`decoration {}`'s line takes no colour of its own. Write `{}` without the colour, and the line is drawn in the decoration's `color`",
                                declaration.name, attr.name
                            ),
                            attr.span,
                        )
                    }
                    Some(tags::AttrTarget::Shorthand) => shorthands::rows(&attr.name)
                        .iter()
                        .enumerate()
                        .filter(|(_, &id)| id != StyleId::TextDecorationColor)
                        .map(|(index, &id)| {
                            shorthands::component(&attr.value, &attr.name, index)
                                .map(|value| (id, value))
                        })
                        .collect::<Result<_, _>>()?,
                    _ => return unsupported(attr),
                };
                for (id, value) in expanded {
                    let ty = match value {
                        Expr::Number(..) => Ty::Number,
                        Expr::Str(..) => Ty::String,
                        _ => {
                            return err(
                                "lower-decoration-style",
                                format!(
                                    "`decoration {}`'s `{}` takes a literal value",
                                    declaration.name, attr.name
                                ),
                                attr.span,
                            )
                        }
                    };
                    let component = Attr {
                        value: value.clone(),
                        ..attr.clone()
                    };
                    self.check_style(&component, &[id], &ty, &[], &Scope::default())?;
                    if matches!(&value, Expr::Str(text, _) if StyleValue::text_unsets(text, id)) {
                        continue;
                    }
                    let literal = match value {
                        Expr::Number(number, _) => json!(number),
                        Expr::Str(text, _) => json!(text),
                        _ => unreachable!("checked literal"),
                    };
                    rows.push(json!([id as u16, literal]));
                }
            }
            if self
                .decorations
                .insert(declaration.name.clone(), Value::Array(rows))
                .is_some()
            {
                return err(
                    "lower-decoration-duplicate",
                    format!("`decoration {}` is declared twice", declaration.name),
                    declaration.span,
                );
            }
        }
        Ok(())
    }

    pub(super) fn bind_decorations(
        &mut self,
        tag: &str,
        attr: &Attr,
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<(), LowerError> {
        let (code, ty) = self.typed_code(&attr.value, scope, locals)?;
        if ty != Ty::Record("TextDecorations".into()) {
            return err(
                "lower-attr-type",
                "`decorations` takes a `TextDecorations` record",
                attr.span,
            );
        }
        bindings.push(prop_row(PropId::Decorations, code, attr.written));
        let mut table = Map::new();
        match self.decoration_scopes.get(&attr.span.source_id) {
            Some(aliases) => {
                for (alias, target) in aliases {
                    if let Some(rows) = self.decorations.get(target) {
                        table.insert(alias.clone(), rows.clone());
                    }
                }
            }
            None if self.decoration_scopes.is_empty() => {
                table.extend(
                    self.decorations
                        .iter()
                        .map(|(name, rows)| (name.clone(), rows.clone())),
                );
            }
            None => {}
        }
        if tag != "textarea" {
            if let Some((name, _)) = table.iter().find(|(_, rows)| {
                rows.as_array().is_some_and(|rows| {
                    rows.iter()
                        .any(|r| r[0] == StyleId::BorderRadiusTopLeft as u16)
                })
            }) {
                return err(
                    "lower-decoration-field",
                    format!("Only a `textarea` can round the background of `decoration {name}`. Remove `border-radius` or keep that decoration in a separate file"),
                    attr.span,
                );
            }
        }
        if let Some((name, font)) = table.iter().find_map(|(name, rows)| {
            let set = |id: StyleId| rows.as_array()?.iter().find(|row| row[0] == id as u16);
            let ids = [StyleId::FontStyle, StyleId::FontWeight];
            let at = ids.iter().position(|&id| set(id).is_some())?;
            Some((name, FONTS[at]))
        }) {
            if tag == "text" {
                return err(
                    "lower-decoration-field",
                    format!("The `{font}` of `decoration {name}` can change line breaks on `text`. Remove `{font}` or keep that decoration in a separate file"),
                    attr.span,
                );
            }
            if tag == "input" {
                return err(
                    "lower-decoration-field",
                    format!("An `input` has one font, so it cannot draw the `{font}` of `decoration {name}`. Use a `textarea`, or remove `{font}`"),
                    attr.span,
                );
            }
            if let Some(sites) = &mut self.sites {
                (sites.decoration_font).get_or_insert_with(|| (attr.span, name.clone(), font));
            }
        }
        let value = Expr::Str(Value::Object(table).to_string(), attr.span);
        let (code, _) = self.typed_code(&value, scope, locals)?;
        bindings.push(prop_row(PropId::DecorationStyles, code, false));
        Ok(())
    }
}

/// What CSS's `::highlight()` admits (CSS Pseudo-Elements 4 §3.2) and the
/// kernel has rows for: nothing that moves a line break.
const PAINT: [&str; 5] = [
    "color",
    "background-color",
    "text-decoration",
    "text-decoration-line",
    "text-shadow",
];

/// What also changes the letters of a range, and with them the line breaks of a `textarea`.
const FONTS: [&str; 2] = ["font-style", "font-weight"];

fn unsupported<T>(attr: &Attr) -> Result<T, LowerError> {
    err(
        "lower-decoration-style",
        format!(
            "`{}` cannot style a decoration. Use `color`, `background-color`, `border-radius`, `text-decoration`, `text-decoration-line`, `font-style` or `font-weight`",
            attr.name
        ),
        attr.span,
    )
}
