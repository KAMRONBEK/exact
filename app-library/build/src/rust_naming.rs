//! Shared Contract-to-Rust naming, type mapping, and collision checks used by both
//! `contract::rust` / `contract::module_rust` (LLP 1054.000 R4, LLP 1260.000) and compiled
//! `app.rs` `exact_types` generation (LLP 1279.000 D2).

use exact_plan::{Plan, TypeKind, TypesId};
use std::collections::BTreeMap;

pub const KEYWORDS: &[&str] = &[
    "as", "async", "await", "box", "break", "const", "continue", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "gen", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "static", "struct", "trait", "true", "try", "type", "unsafe", "use",
    "where", "while", "yield", "abstract", "become", "do", "final", "macro", "override", "priv",
    "typeof", "unsized", "virtual", "union",
];

/// Whether a plan record name is a user-visible Contract binding rather than a compiler-internal
/// `@...` or anonymous shape.
pub fn binding_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('@')
}

/// `camelCase` or `kebab-case` as a `snake_case` Rust identifier, escaped where it is a keyword.
pub fn field_name(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i != 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    match out.as_str() {
        "self" | "super" | "crate" | "Self" => format!("{out}_"),
        k if KEYWORDS.contains(&k) => format!("r#{out}"),
        _ if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) || out == "_" => {
            format!("_{out}_")
        }
        _ => out,
    }
}

/// A Contract shape or enum name as a Rust type identifier.
pub fn type_name(name: &str) -> String {
    // The loader scopes shapes with `__<file>`; module calls use the same
    // separator for their options and platform records.
    if name.contains("__") {
        let name: String = name
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .map(|part| part[..1].to_ascii_uppercase() + &part[1..])
            .collect();
        return type_name(&name);
    }
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) || out == "_" {
        out = format!("_{out}_");
    }
    match out.as_str() {
        "self" | "Self" | "super" | "crate" => format!("{out}_"),
        k if KEYWORDS.contains(&k) => format!("r#{out}"),
        _ => out,
    }
}

/// A string-enum value (such as `"featured"` or `"price-asc"`) or tagged variant name as a
/// `PascalCase` Rust enum variant identifier.
pub fn variant_name(value: &str) -> String {
    let mut out = String::new();
    for part in value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        return "Empty".into();
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'V');
    }
    match out.as_str() {
        "self" | "Self" | "super" | "crate" => format!("{out}_"),
        k if KEYWORDS.contains(&k) => format!("r#{out}"),
        _ => out,
    }
}

/// [`variant_name`] of `value` among the `values` of its string enum. Of values that share a
/// name, the one spelled as the name keeps it, and each other one takes one more `_`.
pub fn variant_in(value: &str, values: &[String]) -> String {
    let name = variant_name(value);
    let mut alike: Vec<_> = values.iter().filter(|v| variant_name(v) == name).collect();
    alike.sort_by_key(|v| **v != name);
    let place = alike.iter().position(|v| *v == value).unwrap_or(0);
    name + &"_".repeat(place)
}

/// Refuses two fields on `shape` that map to the same Rust field identifier.
pub fn check_fields<'a>(shape: &str, names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut mapped = BTreeMap::new();
    for name in names {
        let rust = field_name(name);
        if let Some(previous) = mapped.insert(rust.clone(), name) {
            return Err(format!(
                "shape `{shape}`: fields `{previous}` and `{name}` both become Rust `{rust}`"
            ));
        }
    }
    Ok(())
}

/// Refuses two exported Contract source names that map to the same Rust method name.
pub fn check_source_methods<'a>(names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut mapped = BTreeMap::new();
    for name in names {
        let rust = field_name(name);
        if let Some(previous) = mapped.insert(rust.clone(), name) {
            if previous != name {
                return Err(format!(
                    "app.rs exports `{previous}` and `{name}`, which both become Rust method `{rust}`; rename one in app.contract."
                ));
            }
        }
    }
    Ok(())
}

/// Refuses two variants of `enum_name` that map to the same Rust variant identifier.
pub fn check_variants<'a>(
    enum_name: &str,
    values: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let mut mapped = BTreeMap::new();
    for value in values {
        let rust = variant_name(value);
        if let Some(previous) = mapped.insert(rust.clone(), value) {
            return Err(format!(
                "enum `{enum_name}`: values `{previous}` and `{value}` both become Rust variant `{rust}`"
            ));
        }
    }
    Ok(())
}

/// Collects every record reachable from `ty`, keyed by its Rust type identifier, refusing two
/// distinct Contract shapes whose Rust names collide.
pub fn reach(plan: &Plan, ty: TypesId, out: &mut BTreeMap<String, TypesId>) -> Result<(), String> {
    let row = plan.types.get(ty.0 as usize).ok_or("a type out of range")?;
    match row.kind {
        TypeKind::Option | TypeKind::List => {
            reach(plan, row.elem.ok_or("a type with no element")?, out)
        }
        TypeKind::Record => {
            let name = plan.str(row.name);
            let rust = type_name(name);
            if let Some(previous) = out.get(&rust) {
                let previous = plan.str(plan.types[previous.0 as usize].name);
                return if previous == name {
                    Ok(())
                } else {
                    Err(format!(
                        "shapes `{previous}` and `{name}` both become Rust `{rust}`"
                    ))
                };
            }
            out.insert(rust, ty);
            for f in row.fields.iter().map(|id| &plan.fields[id.0 as usize]) {
                reach(plan, f.ty, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Maps a plan type id to its default Rust type spelling (using `String` for string enums).
pub fn rust_type(plan: &Plan, i: TypesId) -> Result<String, String> {
    let row = plan
        .types
        .get(i.0 as usize)
        .ok_or_else(|| format!("type {} out of range", i.0))?;
    let elem = || {
        row.elem
            .ok_or_else(|| format!("type {} has no element", i.0))
    };
    Ok(match row.kind {
        TypeKind::Number => "::core::primitive::f64".into(),
        TypeKind::Bool => "::core::primitive::bool".into(),
        TypeKind::String => "::std::string::String".into(),
        TypeKind::Unit => "()".into(),
        TypeKind::Option => format!("::core::option::Option<{}>", rust_type(plan, elem()?)?),
        TypeKind::List => format!("::std::vec::Vec<{}>", rust_type(plan, elem()?)?),
        TypeKind::Record => {
            let name = plan.str(row.name);
            if name.is_empty() {
                return Err(format!("type {} is a record with no shape name", i.0));
            }
            type_name(name)
        }
    })
}
