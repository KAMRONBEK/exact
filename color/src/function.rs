//! A CSS function call's text: its name in any ASCII case, as CSS matches
//! every function's name, and its `(` right after the name (CSS Syntax 3
//! §4.3.4). The kernel, motion and Forma read CSS text through these, so
//! `LIGHT-DARK(…)` means in each what it means in a browser.

/// The text inside `name(…)` when `text` is that one call, its name in any
/// ASCII case: `function_args("LIGHT-DARK(#000, #fff)", "light-dark")` is
/// `Some("#000, #fff")`. `text` is not trimmed.
pub fn function_args<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let rest = text
        .get(..name.len())
        .filter(|head| head.eq_ignore_ascii_case(name))
        .map(|_| &text[name.len()..])?;
    rest.strip_prefix('(')?.strip_suffix(')')
}

/// The light and dark sides of `light-dark(<light>, <dark>)` as written,
/// trimmed: the text either side of its first comma outside parentheses.
/// Whether each side is a colour is the caller's to say.
pub fn light_dark(text: &str) -> Option<(&str, &str)> {
    let inner = function_args(text, "light-dark")?;
    let mut depth = 0;
    let comma = inner.find(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => return true,
            _ => {}
        }
        false
    })?;
    Some((inner[..comma].trim(), inner[comma + 1..].trim()))
}
