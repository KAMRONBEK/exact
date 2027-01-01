//! URL commands report to the named element’s `change` (LLP 1258.001 D3).

use super::{err, infer, Scope, Shapes, Ty, TypeError};
use contract_syntax::{Expr, Span};

/// One or two strings, positional. `openURL` can also name its `target`.
pub(super) fn args(
    name: &str,
    args: &[Expr],
    scope: &Scope,
    shapes: &Shapes,
    span: Span,
) -> Result<(), TypeError> {
    const USAGE: &str = "`openURL` takes the URL, then optionally the `id` of the element whose `change` hears `opened` or `failed`: `openURL(url)`, `openURL(url, \"opened\")`. Add `target=\"_self\"` to open it in the current tab on the web. `target=\"_blank\"` is the default";
    let query = name == "canOpenURL";
    let usage = if query {
        "`canOpenURL` takes a URL and the id of the element whose `change` hears `available` or `unavailable`. Call `canOpenURL(url, \"link\")`."
    } else {
        USAGE
    };
    let (named, positional): (Vec<_>, Vec<_>) =
        (args.iter()).partition(|a| matches!(a, Expr::NamedArg(..)));
    if !(1 + usize::from(query)..=2).contains(&positional.len())
        || named.len() > usize::from(!query)
    {
        return err("type-open-url-argument", usage, span);
    }
    for arg in named {
        let target = matches!(arg, Expr::NamedArg(name, value, _)
            if name == "target" && matches!(&**value, Expr::Str(word, _) if matches!(word.as_str(), "_self" | "_blank")));
        if !target {
            return err("type-open-url-argument", usage, arg.span());
        }
    }
    for arg in positional {
        if Ty::String.unify(&infer(arg, scope, shapes)?).is_none() {
            return err("type-open-url-argument", usage, arg.span());
        }
    }
    Ok(())
}
