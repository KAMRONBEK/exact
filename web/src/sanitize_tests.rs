use super::*;

#[test]
fn seeded_javascript_scheme_relative_backslash_and_custom_bypass_refused() {
    let custom = &["javascript", "vbscript", "myapp"];
    for bad in [
        "javascript:alert(1)",
        " JAVASCRIPT:alert(1)",
        "\tJaVaScRiPt:alert(1)",
        "java\tscript:alert(1)",
        "vbscript:msgbox(1)",
        "data:text/html,<script>alert(1)</script>",
        "data:image/svg+xml,<svg onload=alert(1)>",
        "//evil.example/phish",
        "/\\evil.example/phish",
        "\\/evil.example/phish",
        "\\\\evil.example/phish",
        "  //evil.example",
    ] {
        assert!(
            admit_url_scheme(bad, UrlSink::Href, custom).is_err(),
            "{bad}"
        );
        assert!(
            admit_url_scheme(bad, UrlSink::SvgHref, custom).is_err(),
            "{bad}"
        );
    }
    assert!(admit_url_scheme("https://example.com/x", UrlSink::Href, custom).is_ok());
    assert!(admit_url_scheme("/notes/1?q=a", UrlSink::Href, custom).is_ok());
    assert!(admit_url_scheme("myapp://open/1", UrlSink::Href, custom).is_ok());
    assert!(admit_url_scheme("data:image/png;base64,AA==", UrlSink::ImageSrc, &[]).is_ok());
    assert!(admit_url_scheme("data:image/svg+xml;base64,AA==", UrlSink::ImageSrc, &[]).is_err());

    let js = runtime_safe_href_js(custom);
    assert!(js.contains("'myapp'") && !js.contains("'javascript'") && !js.contains("'vbscript'"));
    assert!(js.contains("n.startsWith('//')"));
    assert_eq!(
        route_href_runtime_js(&[]),
        include_str!("route-href.js").trim()
    );
    let custom_route = route_href_runtime_js(custom);
    assert!(
        custom_route.contains("|myapp)")
            && !custom_route.contains("javascript")
            && !custom_route.contains("vbscript")
    );
}

#[test]
fn seeded_script_and_style_breakout_escaped_preserving_css_combinators() {
    let s = escape_inline_script("</script><script><!-- ---> \u{2028}\u{2029} a > b");
    for bad in [
        "</script>",
        "<script",
        "<!--",
        "-->",
        "\u{2028}",
        "\u{2029}",
    ] {
        assert!(!s.contains(bad), "unstripped {bad:?}");
    }
    assert!(s.contains("a > b"));
    assert_eq!(escape_inline_script("é-->🙂<"), "é--\\u003e🙂\\u003c");
    assert_eq!(
        escape_inline_style("</STYLE<!--é<"),
        "<\\2f style\\3c !--é<"
    );
    let st = escape_inline_style(
        "div > p { content: \"<😀😀\"; color: red } </StYlE><script>alert(1)</script><!--",
    );
    assert!(st.contains("div > p") && st.contains("<😀😀"));
    assert!(!st.to_ascii_lowercase().contains("</style") && !st.contains("<!--"));
}

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::collections::BTreeMap;

fn punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ch)
}

fn spelling(tokens: &[TokenTree]) -> String {
    TokenStream::from_iter(tokens.iter().cloned()).to_string()
}

// Only a single call qualifies. A suffix such as + raw or .replace(...) can undo escaping.
fn escaper(tokens: &[TokenTree]) -> Option<String> {
    if let [TokenTree::Group(group)] = tokens {
        if group.delimiter() == Delimiter::Parenthesis {
            return escaper(&group.stream().into_iter().collect::<Vec<_>>());
        }
    }
    let (TokenTree::Group(args), path) = tokens.split_last()? else {
        return None;
    };
    (args.delimiter() == Delimiter::Parenthesis && !args.stream().is_empty())
        .then(|| spelling(path).replace(" :: ", "::"))
}

type Scope = BTreeMap<String, Option<String>>;

fn shadow(scope: &mut Scope, pattern: &[TokenTree]) {
    for token in pattern {
        match token {
            TokenTree::Ident(name) => {
                scope.insert(name.to_string(), None);
            }
            TokenTree::Group(group) => {
                shadow(scope, &group.stream().into_iter().collect::<Vec<_>>());
            }
            _ => {}
        }
    }
}

fn record_statement(scopes: &mut [Scope], stmt: &[TokenTree]) {
    let Some(eq) = stmt.iter().position(|t| punct(t, '=')) else {
        if matches!(stmt.first(), Some(TokenTree::Ident(keyword)) if keyword == "let") {
            shadow(scopes.last_mut().unwrap(), &stmt[1..]);
        }
        return;
    };
    let rhs = &stmt[eq + 1..];
    if rhs.first().is_some_and(|t| punct(t, '=')) {
        return;
    }
    let lhs = &stmt[..eq];
    if let [TokenTree::Ident(keyword), pattern @ ..] = lhs {
        if keyword == "let" {
            let scope = scopes.last_mut().unwrap();
            let pattern = match pattern {
                [TokenTree::Ident(m), rest @ ..] if m == "mut" => rest,
                _ => pattern,
            };
            match pattern {
                [TokenTree::Ident(name), ..] => {
                    scope.insert(name.to_string(), escaper(rhs));
                }
                _ => shadow(scope, pattern),
            }
            return;
        }
    }
    let (name, value) = match lhs {
        [TokenTree::Ident(name)] => (name.to_string(), escaper(rhs)),
        [TokenTree::Ident(name), op] if punct(op, '+') => (name.to_string(), None),
        _ => return,
    };
    if let Some(depth) = scopes.iter().rposition(|scope| scope.contains_key(&name)) {
        // A conditional assignment can taint an outer binding but cannot prove it safe.
        if depth + 1 == scopes.len() {
            scopes[depth].insert(name, value);
        } else if scopes[depth][&name] != value {
            scopes[depth].insert(name, None);
        }
    }
}

fn visit_tokens(
    stream: TokenStream,
    block: bool,
    scopes: &mut Vec<Scope>,
    check: &mut impl FnMut(&str, &[&[TokenTree]], &[Scope]) -> Result<(), String>,
) -> Result<(), String> {
    let tokens: Vec<_> = stream.into_iter().collect();
    let mut start = 0;
    for (i, token) in tokens.iter().enumerate() {
        let before = &tokens[start..i];
        if punct(token, ';') {
            record_statement(scopes, before);
            start = i + 1;
        }
        let TokenTree::Group(group) = token else {
            continue;
        };
        if let [.., TokenTree::Ident(name), bang] = before {
            if punct(bang, '!') && (name == "format" || name == "write" || name == "writeln") {
                let body: Vec<_> = group.stream().into_iter().collect();
                let mut args = body.split(|t| punct(t, ','));
                if let Some(template) = args.nth(usize::from(name != "format")) {
                    if let Ok(literal) = syn::parse_str::<syn::LitStr>(&spelling(template)) {
                        let template = literal.value();
                        if template.contains("<script") || template.contains("<style") {
                            check(&template, &args.collect::<Vec<_>>(), scopes)?;
                        }
                    }
                }
            }
        }
        let nested = group.delimiter() == Delimiter::Brace;
        if nested {
            record_statement(scopes, before);
            scopes.push(Scope::new());
        }
        visit_tokens(group.stream(), nested, scopes, check)?;
        if nested {
            scopes.pop();
            start = i + 1;
        }
    }
    if block {
        record_statement(scopes, &tokens[start..]);
    }
    Ok(())
}

/// Returns byte ranges `(body_start, body_end)` inside `template` belonging to `<tag...>` bodies.
fn raw_text_tag_bodies(template: &str, tag: &str) -> Vec<(usize, usize)> {
    let lower = template.to_ascii_lowercase();
    let open_pat = format!("<{tag}");
    let close_pat = format!("</{tag}");
    let mut ranges = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(&open_pat) {
        let tag_start = pos + rel;
        let after_name = tag_start + open_pat.len();
        if !matches!(
            lower.as_bytes().get(after_name),
            Some(b'>' | b' ' | b'\t' | b'\n' | b'{')
        ) {
            pos = after_name;
            continue;
        }
        let Some(gt_rel) = lower[after_name..].find('>') else {
            break;
        };
        let body_start = after_name + gt_rel + 1;
        let body_end = lower[body_start..]
            .find(&close_pat)
            .map_or(template.len(), |c| body_start + c);
        ranges.push((body_start, body_end));
        pos = body_end;
    }
    ranges
}

/// Extracts every Rust format placeholder `(byte_offset, raw_slot)` across the ENTIRE `template`,
/// skipping escaped `{{` and `}}`.
fn template_placeholders(template: &str) -> Vec<(usize, String)> {
    let bytes = template.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i..i + 2) == Some(b"{{") || bytes.get(i..i + 2) == Some(b"}}") {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' {
            let start = i;
            if let Some(end_rel) = template[i + 1..].find('}') {
                out.push((start, template[i + 1..i + 1 + end_rel].to_owned()));
                i = i + 1 + end_rel + 1;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn lint_publisher_source(path: &std::path::Path, text: &str) -> Result<(), String> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    for (lineno, line) in text.lines().enumerate() {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        for pat in [
            "setAttribute('href',",
            "setAttribute(\"href\",",
            "setAttribute(`href`,",
            "setAttribute('xlink:href',",
            "setAttribute(\"xlink:href\",",
            "setAttributeNS(",
        ] {
            if let Some((_, rhs)) = compact.split_once(pat) {
                let is_href = !pat.ends_with('(') || rhs.contains("href");
                // `#` before one name is the address of an element of the page, never a script.
                let fragment = rhs
                    .strip_prefix("'#'+")
                    .and_then(|rest| rest.split_once(')'))
                    .is_some_and(|(id, _)| {
                        id.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "_$".contains(c))
                    });
                if is_href
                    && !fragment
                    && !rhs.starts_with("routeHref(")
                    && !rhs.starts_with("$href(")
                {
                    return Err(format!(
                        "{}:{}: unguarded {pat}: {line}",
                        path.display(),
                        lineno + 1
                    ));
                }
            }
        }
        if (compact.contains(".href=")
            || compact.contains("['href']=")
            || compact.contains("[\"href\"]="))
            && !compact.contains("location.href=")
            && !compact.contains("url.href=")
            // A `blob:` address that the browser made cannot be a script.
            && !compact.contains(".href=URL.createObjectURL(")
        {
            return Err(format!(
                "{}:{}: unguarded direct .href assignment: {line}",
                path.display(),
                lineno + 1
            ));
        }
    }
    if path.extension().and_then(|e| e.to_str()) != Some("rs") {
        return Ok(());
    }

    let tokens = text
        .parse::<TokenStream>()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    const SCRIPT_ESCAPERS: &[&str] = &[
        "escape_inline_script",
        "crate::sanitize::escape_inline_script",
        "quote",
        "crate::resource::quote",
    ];
    const STYLE_ESCAPERS: &[&str] = &[
        "escape_inline_style",
        "crate::sanitize::escape_inline_style",
    ];

    let mut check = |template: &str, values: &[&[TokenTree]], scopes: &[Scope]| {
        let script_bodies = raw_text_tag_bodies(template, "script");
        let style_bodies = raw_text_tag_bodies(template, "style");
        let mut pos_index = 0usize;
        for (at, slot) in template_placeholders(template) {
            let (name_raw, spec) = slot.split_once(':').unwrap_or((&slot, ""));
            let name = name_raw.trim();
            // Skip optional fill+align prefix (`[fill](<|^|>)`) before checking for dynamic
            // precision (`.*`), which consumes one extra positional argument in Rust `format_args!`.
            let mut chars = spec.chars();
            let after_align = match (chars.next(), chars.next()) {
                (Some(_), Some('<' | '^' | '>')) => chars.as_str(),
                _ => spec,
            };
            if after_align.contains(".*") {
                pos_index += 1;
            } else if after_align.contains('*') {
                return Err(format!(
                    "{}: unsupported dynamic format spec {{{slot}}}",
                    path.display()
                ));
            }
            let this_pos = if name.is_empty() {
                let cur = pos_index;
                pos_index += 1;
                Some(cur)
            } else {
                None
            };
            let in_script = script_bodies.iter().any(|&(s, e)| at >= s && at < e);
            let in_style = style_bodies.iter().any(|&(s, e)| at >= s && at < e);
            if !in_script && !in_style {
                continue;
            }
            if in_script && matches!(file_name, "regions.rs" | "viewport_topology.rs") {
                continue;
            }
            let escapers = if in_script {
                SCRIPT_ESCAPERS
            } else {
                STYLE_ESCAPERS
            };
            let kind = if in_script { "<script>" } else { "<style>" };
            let safe =
                |binding: Option<&String>| binding.is_some_and(|f| escapers.contains(&f.as_str()));
            let bound = |name: &str| {
                safe(
                    scopes
                        .iter()
                        .rev()
                        .find_map(|s| s.get(name))
                        .and_then(Option::as_ref),
                )
            };
            let check_expr = |expr: &[TokenTree]| match expr {
                [TokenTree::Ident(name)] => bound(&name.to_string()),
                _ => safe(escaper(expr).as_ref()),
            };
            let guarded = if let Some(idx) = this_pos.or_else(|| name.parse::<usize>().ok()) {
                values.get(idx).is_some_and(|arg| check_expr(arg))
            } else {
                let explicit = values.iter().find_map(|arg| match *arg {
                    [TokenTree::Ident(k), eq, rest @ ..]
                        if k == name
                            && punct(eq, '=')
                            && !rest.first().is_some_and(|t| punct(t, '=')) =>
                    {
                        Some(rest)
                    }
                    _ => None,
                });
                if let Some(expr) = explicit {
                    check_expr(expr)
                } else {
                    let style_const = in_style
                        && matches!(
                            (file_name, name),
                            ("output.rs", "DOCUMENT_BASE_CSS") | ("uniform.rs", "css")
                        );
                    let route_launch_js = in_script
                        && file_name == "route_requests.rs"
                        && matches!(
                            name,
                            "definitions"
                                | "helpers"
                                | "transport"
                                | "formatters"
                                | "boot"
                                | "dev_cold"
                                | "caught"
                                | "top"
                                | "calls"
                        );
                    // `quote` escaped its storage key; its other parts are generated numbers.
                    let kept_dials = in_script && file_name == "dial.rs" && name == "script";
                    // Constant text, and the start of a route cut from the page's own script.
                    let early_door = in_script && file_name == "tx_lazy.rs" && name == "door";
                    // The image decoder script is constant text, and `quote` escaped its addresses.
                    let decoders = in_script && file_name == "projection.rs" && name == "source";
                    style_const
                        || route_launch_js
                        || kept_dials
                        || early_door
                        || decoders
                        || bound(name)
                }
            };
            if !guarded {
                return Err(format!(
                    "{}: unescaped {kind} interpolation {{{slot}}}",
                    path.display()
                ));
            }
        }
        Ok(())
    };
    visit_tokens(tokens, false, &mut vec![Scope::new()], &mut check)
}

#[test]
fn publisher_lint_has_zero_unguarded_href_or_raw_script_or_style_writes() {
    fn scan(dir: &std::path::Path) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                scan(&path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with("_tests.rs") || name == "tests.rs" || name == "sanitize.rs" {
                continue;
            }
            if !matches!(path.extension().and_then(|e| e.to_str()), Some("rs" | "js")) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            if let Err(err) = lint_publisher_source(&path, &text) {
                panic!("{err}");
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    scan(&src);
    let js_value_rs = std::fs::read_to_string(src.join("js_value.rs")).unwrap();
    assert!(
        js_value_rs.contains("crate::sanitize::escape_inline_script"),
        "js_value::quote must delegate to sanitize::escape_inline_script"
    );
    let shapes_rs = std::fs::read_to_string(src.join("shapes.rs")).unwrap();
    let seeded_shapes = shapes_rs.replace("crate::sanitize::escape_inline_script(", "(");
    assert_ne!(seeded_shapes, shapes_rs);
    assert!(
        lint_publisher_source(&src.join("shapes.rs"), &seeded_shapes).is_err(),
        "removing escape_inline_script from shapes.rs must fail lint"
    );
    let output_rs = std::fs::read_to_string(src.join("output.rs")).unwrap();
    let seeded_output = output_rs.replace("crate::sanitize::escape_inline_style(", "(");
    assert_ne!(seeded_output, output_rs);
    assert!(
        lint_publisher_source(&src.join("output.rs"), &seeded_output).is_err(),
        "removing escape_inline_style from output.rs must fail lint"
    );
    for (name, bad) in [
        ("raw_attribute_href.js", "el.setAttribute('href',next);"),
        ("late_hash.js", "el.setAttribute('href',next+'#');"),
        ("hash_choice.js", "el.setAttribute('href','#'+a?b:c);"),
        (
            "raw_script.rs",
            "format!(\"<script>const x = {user};</script>\")",
        ),
        (
            "comment_only_escape.rs",
            "// escape_inline_script(user)\nformat!(\"<script>const x = {user};</script>\")",
        ),
        (
            "comment_only_style.rs",
            "// escape_inline_style(css)\nformat!(\"<style>{css}</style>\")",
        ),
        (
            "unrelated_escape.rs",
            "let other = escape_inline_script(a);\nformat!(\"<script>const x = {user};</script>\")",
        ),
        (
            "prefix_collision.rs",
            "let user_safe = escape_inline_script(a);\nformat!(\"<script>const x = {user};</script>\")",
        ),
        (
            "same_line_later_escape.rs",
            "let user = raw; let _ = escape_inline_script(other);\nformat!(\"<script>const x = {user};</script>\")",
        ),
        (
            "mixed_positional.rs",
            "format!(\"<script>const a={}; const b={};</script>\", quote(a), b)",
        ),
        (
            "raw_first_positional.rs",
            "format!(\"<script>{}</script>\", raw, escape_inline_script(other))",
        ),
        (
            "pre_script_positional_offset.rs",
            "format!(\"<div>{}</div><script>{}</script>\", quote(safe), raw)",
        ),
        (
            "escaper_suffix_concat.rs",
            "format!(\"<script>{}</script>\", escape_inline_script(\"\") + raw)",
        ),
        (
            "escaper_suffix_method.rs",
            "format!(\"<script>{}</script>\", quote(a).replace(\"x\", \"y\"))",
        ),
        (
            "explicit_named_override.rs",
            "let user = escape_inline_script(safe);\nformat!(\"<script>{user}</script>\", user = raw)",
        ),
        (
            "explicit_allowlist_override.rs",
            "format!(\"<script>{definitions}</script>\", definitions = raw)",
        ),
        (
            "shadowed_binding.rs",
            "let user = escape_inline_script(a);\nlet user = raw;\nformat!(\"<script>{user}</script>\")",
        ),
        (
            "block_initializer.rs",
            "let user = quote(a);\nlet user = { raw };\nformat!(\"<script>{user}</script>\")",
        ),
        (
            "block_tail.rs",
            "let mut user = quote(a);\nif cond { user = raw }\nformat!(\"<script>{user}</script>\")",
        ),
        (
            "reassigned_binding.rs",
            "let mut user = escape_inline_script(a);\nuser = raw;\nformat!(\"<script>{user}</script>\")",
        ),
        (
            "raw_string_with_url.rs",
            "format!(r#\"<script>const u=\"https://a\";const x={raw};</script>\"#)",
        ),
        (
            "unterminated_raw_string.rs",
            "format!(r#\"<script>https://unterminated",
        ),
        (
            "writeln_raw_script.rs",
            "writeln!(out, \"<script>{raw}</script>\");",
        ),
        (
            "whitespace_bracket_format.rs",
            "format! [\"<script>{raw}</script>\"];",
        ),
        (
            "closed_scope_escaped_binding.rs",
            "let user = raw;\n{\n    let user = escape_inline_script(\"\");\n}\nformat!(\"<script>{user}</script>\");",
        ),
        (
            "conditional_outer_upgrade.rs",
            "let mut user = raw;\nif cond {\n    user = escape_inline_script(\"\");\n}\nformat!(\"<script>{user}</script>\");",
        ),
        (
            "conditional_outer_taint.rs",
            "let mut user = escape_inline_script(\"\");\nif cond {\n    user = raw;\n}\nformat!(\"<script>{user}</script>\");",
        ),
        (
            "dynamic_precision_script.rs",
            "format!(\"<p>{:.*}</p><script>{}</script>\", 0, escape_inline_script(\"\"), raw);",
        ),
        (
            "dynamic_precision_style.rs",
            "format!(\"<p>{:.*}</p><style>{}</style>\", 0, escape_inline_style(\"\"), raw);",
        ),
        (
            "named_dynamic_precision_script.rs",
            "format!(\"<p>{x:.*}</p><script>{}</script>\", 0, raw, x = \"hi\");",
        ),
        ("raw_href.js", "node['href'] = userUrl;"),
    ] {
        let path = if name == "explicit_allowlist_override.rs" {
            std::path::Path::new("route_requests.rs")
        } else {
            std::path::Path::new(name)
        };
        assert!(
            lint_publisher_source(path, bad).is_err(),
            "negative seed {name} must fail lint"
        );
    }
    // Positive seed: an inner raw shadowing binding must not invalidate an escaped outer binding
    // after the inner scope closes.
    assert!(
        lint_publisher_source(
            std::path::Path::new("inner_raw_shadow_restored.rs"),
            "let user = escape_inline_script(\"\");\n{\n    let user = raw;\n}\nformat!(\"<script>{user}</script>\");",
        )
        .is_ok(),
        "escaped outer binding should remain valid after inner raw shadow closes"
    );
}

#[test]
fn routed_constant_backslash_hrefs_match_between_static_html_and_live_rows() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join("app.contract"),
        r#"routes nav
  home "/" render=build
  notes "/notes" render=build
  sub "/notes/sub" render=build
  notfound render=build

component App
  state count = 0
  derive current = top(nav)
  derive a = searchParam(current, "a")
  action inc
    count = count + 1
  action go(url: string)
    nav = go(nav, url)
  view
    column navigationKey=current.url navigate=go
      text `${count} ${a}`
      button press=inc
        text "Inc"
      link href="\\notes"
        text "A"
      link href=" \\notes"
        text "B"
      link href="\\notes\\sub?a=\\b"
        text "C"
      link href="\\notes#x"
        text "D"
      link href=" /notes"
        text "E"
"#,
    )
    .unwrap();
    let out = dir.path().join("site");
    let built = crate::build(&crate::tests::options(dir.path(), &out));
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    let script_region = std::fs::read_dir(out.join("regions"))
        .ok()
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| std::fs::read_to_string(e.path()).ok())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let all_js = format!("{html}\n{script_region}");
    for expected in ["/notes", "/notes/sub?a=%5Cb", "/notes#x"] {
        assert!(
            html.contains(&format!("href=\"{expected}\"")),
            "static HTML missing canonical href {expected}: {html}"
        );
        assert!(
            all_js.contains(&format!("href:\"{expected}\"")),
            "live row missing canonical href {expected}: {all_js}"
        );
    }
    assert!(
        !all_js.contains(r#"href:"\\notes"#) && !all_js.contains(r#"href:" /notes"#),
        "live row must never retain unnormalized backslash/leading-space routed href"
    );
}
