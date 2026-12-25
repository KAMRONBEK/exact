//! The arguments of host commands that take named options, files or a view.

use super::{err, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Expr, Span};
use std::collections::BTreeSet;

/// The three pickers' positional arguments (LLP 1069.010 D2): an element
/// id, then `multiple` (a bool) for `showOpenFilePicker` or
/// `suggestedName` (a string) for `showSaveFilePicker`.
pub(super) fn picker_args(
    name: &str,
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    let (usage, second) = match name {
        "showOpenFilePicker" => (
            "showOpenFilePicker(id) or showOpenFilePicker(id, multiple)",
            Some((Ty::Bool, false)),
        ),
        "showSaveFilePicker" => (
            "showSaveFilePicker(id, suggestedName)",
            Some((Ty::String, true)),
        ),
        _ => ("showDirectoryPicker(id)", None),
    };
    let wrong = |at| {
        err(
            "type-file-picker-argument",
            format!("`{name}` takes `{usage}`"),
            at,
        )
    };
    let most = if second.is_some() { 2 } else { 1 };
    let least = match second {
        Some((_, true)) => 2,
        _ => 1,
    };
    if args.len() < least
        || args.len() > most
        || args.iter().any(|a| matches!(a, Expr::NamedArg(..)))
    {
        return wrong(span);
    }
    for (i, arg) in args.iter().enumerate() {
        let want = if i == 0 {
            Ty::String
        } else {
            second.as_ref().map_or(Ty::String, |(t, _)| t.clone())
        };
        let t = infer(arg, scope, shapes)?;
        if want.unify(&t).is_none() {
            return wrong(arg.span());
        }
    }
    Ok(())
}

/// `saveFile(id, from, suggestedName)` (LLP 1069.010 D3): three strings,
/// positional. Whether `from` is granted is the host's to refuse. Or the
/// file's text itself, `saveFile(id, text=…, suggestedName=…)`, so
/// exporting what is on screen is one press: the names
/// are `share`'s `text` and `showSaveFilePicker`'s `suggestedName`.
pub(super) fn save_file_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    let named = |want: &str| {
        args.iter()
            .filter(|a| matches!(a, Expr::NamedArg(n, ..) if n == want))
            .count()
    };
    let positional = args
        .iter()
        .filter(|a| !matches!(a, Expr::NamedArg(..)))
        .count();
    let file = args.len() == 3 && positional == 3;
    let text = args.len() == 3
        && positional == 1
        && named("text") == 1
        && named("suggestedName") == 1
        && !matches!(args[0], Expr::NamedArg(..));
    if !file && !text {
        return err(
            "type-save-file-argument",
            "`saveFile` takes three strings, `saveFile(\"export-file\", \"app:/data/export.json\", \"export.json\")`, or the text to save, `saveFile(\"export-file\", text=body, suggestedName=\"note.md\")`",
            span,
        );
    }
    for arg in args {
        let arg = match arg {
            Expr::NamedArg(_, value, _) => value.as_ref(),
            arg => arg,
        };
        let t = infer(arg, scope, shapes)?;
        if Ty::String.unify(&t).is_none() {
            return err(
                "type-save-file-argument",
                format!("`saveFile`'s arguments are strings, not `{t}`"),
                arg.span(),
            );
        }
    }
    Ok(())
}

/// `share(title=, text=, html=, url=, files=)` (LLP 1069.003 D1; LLP 1125 D12):
/// the Web Share API's member names, named only, at least one of `text`,
/// `url` and `files`; each a string but `files`, a list of strings. `html` is
/// a second version of `text`, which a receiver of plain text gets. A
/// literal file is an `app:/` path or an element's `"#id"`. Whether `url`
/// is absolute and whether the grants cover a path are the host's to
/// refuse: a value is not known here.
pub(super) fn share_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    const NAMES: [&str; 5] = ["title", "text", "html", "url", "files"];
    let mut seen = BTreeSet::new();
    for arg in args {
        let Expr::NamedArg(name, value, at) = arg else {
            return err(
                "type-share-argument",
                "`share` takes named arguments: `share(title=…, text=…, url=…)`",
                arg.span(),
            );
        };
        if !NAMES.contains(&name.as_str()) {
            return err(
                "type-share-argument",
                format!(
                    "`share` has no argument `{name}`; it takes title=, text=, html=, url= and files="
                ),
                *at,
            );
        }
        if !seen.insert(name.as_str()) {
            return err(
                "type-share-argument",
                format!("`{name}=` is given twice"),
                *at,
            );
        }
        let t = infer(value, scope, shapes)?;
        if name == "files" {
            share_files(value, &t)?;
            continue;
        }
        if Ty::String.unify(&t).is_none() {
            return err(
                "type-share-argument",
                format!("`{name}=` is a string, not `{t}`"),
                value.span(),
            );
        }
    }
    if seen.contains("html") && !seen.contains("text") {
        return err(
            "type-share-argument",
            "`html=` needs `text=` beside it, for a receiver of plain text",
            span,
        );
    }
    if !seen.contains("text") && !seen.contains("url") && !seen.contains("files") {
        return err(
            "type-share-argument",
            "`share` needs `text=`, `url=` or `files=`",
            span,
        );
    }
    Ok(())
}

/// `files=`: a list of strings; a literal list shares something, and each
/// literal entry is an `app:/` path or an `"#id"` (LLP 1125 D12).
fn share_files(value: &Expr, t: &Ty) -> Result<(), TypeError> {
    if Ty::List(Box::new(Ty::String)).unify(t).is_none() {
        return err(
            "type-share-argument",
            format!(
                "`files=` is a list of strings, `app:/` paths and `\"#id\"` entries, not `{t}`"
            ),
            value.span(),
        );
    }
    let Expr::List(items, at) = value else {
        return Ok(());
    };
    if items.is_empty() {
        return err("type-share-argument", "`files=[]` shares nothing", *at);
    }
    for item in items {
        let Expr::Str(s, at) = item else { continue };
        let id = s.strip_prefix('#');
        if id.is_some_and(str::is_empty) || (id.is_none() && !s.starts_with("app:/")) {
            return err(
                "type-share-argument",
                format!("`files=` takes `app:/` paths and an element's `\"#id\"`, not \"{s}\""),
                *at,
            );
        }
    }
    Ok(())
}

/// `scrollIntoView("list-id", key, block=, inline=, behavior=, row=)` (LLP
/// 1070.000 §1): a virtualized list's `id`, any string, a row key, and the
/// web's `ScrollIntoViewOptions` by name with literal values; `row=` names an
/// inner list's outer row. Lowering checks literal targets in the expanded view, and the
/// host finds a computed one.
/// With one positional argument, `scrollIntoView("element-id", block=,
/// inline=, behavior=)` is `Element.scrollIntoView()` on any element by its
/// HTML `id`, as `focus("id")` names one: its scroll
/// containers, innermost first, then the page; the host finds it.
pub(super) fn into_view_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    const USAGE: &str = "`scrollIntoView(\"element-id\", block=\"start\", inline=\"nearest\", behavior=\"auto\")`, or a virtualized list's row by key: `scrollIntoView(\"list-id\", key, …, row=outerKey)`";
    let positional: Vec<_> = args
        .iter()
        .filter(|a| !matches!(a, Expr::NamedArg(..)))
        .collect();
    let (list, key) = match positional.as_slice() {
        [element] => (element, None),
        [list, key] => (list, Some(key)),
        _ => {
            return err(
                "type-scroll-into-view",
                format!("{USAGE}: an element's `id`, or a list's `id` and a row's key, then options by name"),
                span,
            )
        }
    };
    let Some(key) = key else {
        // Any string names the element, as `focus` takes one.
        if !infer(list, scope, shapes)?.is_string() {
            return err(
                "type-scroll-into-view",
                format!("the element is named by its `id`, a string: {USAGE}"),
                list.span(),
            );
        }
        if let Some(Expr::NamedArg(_, _, at)) = args
            .iter()
            .find(|a| matches!(a, Expr::NamedArg(name, ..) if name == "row" || name == "offset"))
        {
            return err(
                "type-scroll-into-view",
                "`row=` and `offset=` go with a list's `id` and a row's key",
                *at,
            );
        }
        return into_view_options(args, scope, shapes, USAGE);
    };
    if !infer(list, scope, shapes)?.is_string() {
        return err(
            "type-scroll-into-view",
            format!("the list is named by its `id`, a string: {USAGE}"),
            list.span(),
        );
    }
    infer(key, scope, shapes)?;
    into_view_options(args, scope, shapes, USAGE)
}

/// The web's `ScrollIntoViewOptions` by name, literal values, each once.
fn into_view_options(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    usage: &str,
) -> Result<(), TypeError> {
    let mut seen = BTreeSet::new();
    for arg in args {
        let Expr::NamedArg(name, value, at) = arg else {
            continue;
        };
        if !seen.insert(name.as_str()) {
            return err(
                "type-scroll-into-view",
                format!("`{name}` is given twice"),
                *at,
            );
        }
        let allowed: &[&str] = match name.as_str() {
            "block" | "inline" => &["start", "center", "end", "nearest"],
            "behavior" => &["auto", "instant", "smooth"],
            "offset" => {
                if infer(value, scope, shapes)? != Ty::Number {
                    return err(
                        "type-scroll-into-view",
                        "`offset` is a number of CSS pixels into the row",
                        *at,
                    );
                }
                continue;
            }
            "row" => {
                infer(value, scope, shapes)?;
                continue;
            }
            _ => {
                return err(
                    "type-scroll-into-view",
                    format!("`scrollIntoView` has no option `{name}`: {usage}"),
                    *at,
                )
            }
        };
        match value.as_ref() {
            Expr::Str(s, _) if allowed.contains(&s.as_str()) => {}
            _ => {
                return err(
                    "type-scroll-into-view",
                    format!("`{name}` is one of {}", allowed.join(", ")),
                    *at,
                )
            }
        }
    }
    Ok(())
}

/// A positive pixel size is fixed. A percentage follows the host's size
/// (LLP 1121 D6) and `medium` restores it (LLP 1069.000 D3).
/// Check literals and every enum member here. The runtime checks computed sizes.
pub(super) fn root_font_size_args(
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    let size = |s: &str| s == "medium" || exact_num::css_percent(s).is_some();
    let fits = match args {
        [Expr::Str(s, _)] => size(s),
        [Expr::Number(n, _)] => *n > 0.0,
        [arg] => match infer(arg, scope, shapes)? {
            Ty::Enum(members) => members.iter().all(|m| size(m)),
            ty => matches!(ty, Ty::Number | Ty::String),
        },
        _ => false,
    };
    if fits {
        return Ok(());
    }
    err(
        "type-root-font-size",
        "`setRootFontSize(px)` takes the root font size in px, above 0 (`rem` follows it, as `:root { font-size }`), `setRootFontSize(\"125%\")` a percentage of the host's size above 0, which keeps following it, or `setRootFontSize(\"medium\")` for the host's own size",
        span,
    )
}
