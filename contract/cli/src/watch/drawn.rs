//! What the iPhone build's watch app draws (LLP 1126.002 D9). The general admission also serves
//! a deployed plan, whose driver draws more.
use super::*;

const TAGS: [&str; 15] = [
    "view", "box", "row", "column", "main", "section", "header", "footer", "article", "aside",
    "text", "button", "list", "image", "progress",
];

/// Rows that the engine resolves into layout boxes.
fn places(row: StyleId) -> bool {
    let name = row.name();
    [
        "padding_", "margin_", "flex_", "justify_", "align_", "grid_",
    ]
    .iter()
    .any(|group| name.starts_with(group))
        || [
            "width",
            "height",
            "min_width",
            "min_height",
            "max_width",
            "max_height",
            "row_gap",
            "column_gap",
            "aspect_ratio",
            "display",
            "box_sizing",
            "direction",
        ]
        .contains(&name)
}

/// The edit that replaces an element without a drawing.
pub(super) fn replacement(tag: &str) -> &'static str {
    match tag {
        "scroll" => "use a `column`; the watch app scrolls the whole view",
        "input" => "use a `button` for each choice",
        "link" => "use a `button` that sets a state, and `if` to show the page",
        "hr" => "use `gap` on the `column`",
        "time" => "format the time in a `text`",
        _ => "use `column`, `row`, `text` or `button`",
    }
}

/// Whether a button always has one text.
fn label(children: &[Node]) -> bool {
    match children {
        [Node::Element { tag, .. }] => tag == "text",
        [Node::When {
            then, otherwise, ..
        }] => label(then) && label(otherwise),
        [Node::Match { some, none, .. }] => label(&some.1) && label(none),
        _ => false,
    }
}

/// The edit that an attribute needs, if the driver does not draw it on `tag`.
fn edit(tag: &str, name: &str, value: &Expr) -> Option<&'static str> {
    let name = contract_syntax::state::state_of(name).map_or(name, |(_, row)| row);
    match attr_valued(name, value) {
        Some(AttrTarget::Handler("press")) if tag == "button" => None,
        Some(AttrTarget::Handler("press")) => Some("put `press` on a `button`"),
        Some(AttrTarget::Handler(_)) => Some("the watch app sends only `press`; remove it"),
        Some(AttrTarget::Prop(prop) | AttrTarget::InvertedBoolProp(prop)) => {
            let known = tag == "image" && prop.name() == "src"
                || tag == "progress" && matches!(prop.name(), "value" | "max")
                || ["text", "id", "accessibilityLabel", "disabled"].contains(&prop.name());
            (!known).then_some("the watch app does not use it; remove it")
        }
        Some(AttrTarget::Styles(_) | AttrTarget::Shorthand | AttrTarget::Flex) => {
            let rows = contract_lower::style_values(name, value).ok()?;
            rows.iter().find_map(|(row, value)| match row.name() {
                "font_size" if tag == "button" => {
                    Some("the watch app sets the size of a button's label; remove it")
                }
                "font_size" => None,
                "text_color" if tag == "text" || tag == "image" => None,
                "font_weight" if tag == "text" => None,
                "display" if !matches!(value, Expr::Str(s, _) if s != "none") => {
                    Some("use `if` to leave an element out")
                }
                name if tag == "text" && name.starts_with("padding_") => {
                    Some("put the padding on a `column` around the text")
                }
                _ if places(*row) => None,
                _ => Some("the watch app does not draw this style here; remove it"),
            })
        }
        _ => None,
    }
}

/// Compile the watch entry, and refuse at its place in the source what the watch app does not draw.
pub fn compile_drawn(app: &Path, entry: &WatchEntry) -> Result<Plan, Vec<CompileError>> {
    compile_with_queries(app, entry, |_| Err::<(), _>(String::new())).map(|(plan, _)| plan)
}

/// Select a local provider only for a watch that calls app resources.
pub fn compile_with_queries<T>(
    app: &Path,
    entry: &WatchEntry,
    select: impl FnOnce(&Plan) -> Result<T, String>,
) -> Result<(Plan, Option<T>), Vec<CompileError>> {
    compile_with_providers(app, entry, select, |_, _| Err(String::new()))
}

/// The watch build supplies the module providers that it can link.
pub fn compile_with_providers<T>(
    app: &Path,
    entry: &WatchEntry,
    select: impl FnOnce(&Plan) -> Result<T, String>,
    mut module: impl FnMut(&Plan, &str) -> Result<(), String>,
) -> Result<(Plan, Option<T>), Vec<CompileError>> {
    let (file, sources) = load(app, entry)?;
    let drawn = sources.selected.as_deref().unwrap_or(&file);
    let mut errors = Vec::new();
    let nodes = drawn.components.iter().flat_map(|c| Node::walk(&c.view));
    for node in nodes {
        let Node::Element {
            tag,
            attrs,
            positional,
            children,
            span,
            ..
        } = node
        else {
            continue;
        };
        if !TAGS.contains(&tag.as_str()) {
            let edit = replacement(tag);
            errors.push(refusal(
                "watch-undrawn",
                format!("the watch app does not draw `{tag}`; {edit}"),
                *span,
            ));
            continue;
        }
        if tag == "image" {
            let src = attrs
                .iter()
                .find(|a| a.name == "src")
                .map(|a| &a.value)
                .or(positional.first());
            if !matches!(src, Some(Expr::Str(name, _)) if name.strip_prefix("symbol:").is_some_and(|s| !s.trim().is_empty()))
            {
                errors.push(refusal("watch-image", "Use a literal system symbol on the watch, such as `image \"symbol:heart.fill\" alt=\"Heart\" width=20 height=20`.".into(), *span));
            }
        }
        if tag == "progress" && !attrs.iter().any(|a| a.name == "value") {
            errors.push(refusal(
                "watch-undrawn",
                "Give watch progress a value, such as `progress value=1 max=2`.".into(),
                *span,
            ));
        }
        if tag == "button" && !(positional.len() == 1 && children.is_empty() || label(children)) {
            errors.push(refusal(
                "watch-undrawn",
                "the watch app draws a button's label alone; give this `button` one `text`, alone or in an `if`".into(),
                *span,
            ));
        }
        let classes = attrs.iter().filter(|a| a.name == "class");
        // The general admission reports a class that it cannot read.
        let names = classes.filter_map(|a| contract_syntax::class::alternatives(&a.value).ok());
        let styles = names.flat_map(|names| class_rows(drawn, attrs, names));
        for a in attrs.iter().chain(styles.flat_map(|(_, rows)| rows)) {
            if let Some(edit) = edit(tag, &a.name, &a.value) {
                errors.push(refusal(
                    "watch-undrawn",
                    format!("`{}` on `{tag}`: {edit}", a.name),
                    a.span,
                ));
            }
        }
    }
    // A style that several elements use is refused once.
    let mut seen = HashSet::new();
    errors.retain(|e| seen.insert((e.span, e.message.clone())));
    if !errors.is_empty() {
        return Err(errors.into_iter().map(|e| sources.resolve(e)).collect());
    }
    let capture = contract_lower::CaptureSites::Mapped;
    let (plan, map) = compile_loaded_watch(app, entry, capture, file, sources)?;
    // Lowering decides which buttons are the platform's; the driver draws no other.
    let mut errors: Vec<_> = map
        .iter()
        .flat_map(crate::SourceMap::bare_buttons)
        .map(|(file, span, reason)| CompileError {
            file: Some(file.into()),
            ..refusal("watch-undrawn", bare(reason), span)
        })
        .filter(|e| seen.insert((e.span, e.message.clone())))
        .collect();
    let sources = plan.sources.iter().map(|source| plan.str(source.name));
    let provider = exact_core_plan::has_app_sources(&plan).then(|| select(&plan));
    for name in sources.filter(|name| !exact_plan::host_owned_source(name)) {
        let mut reason = String::new();
        if let Some(row) = plan.module_named(name) {
            match module(&plan, plan.str(row.package)) {
                Ok(()) => continue,
                Err(why) if !why.is_empty() => reason = format!(" {why}"),
                _ => {}
            }
        } else if plan.fetch_named(name).is_none() {
            match &provider {
                Some(Ok(_)) => continue,
                Some(Err(why)) if !why.is_empty() => reason = format!(" {why}"),
                _ => {}
            }
        }
        let asks = |row: &exact_plan::ResourcesRow| plan.str(row.source) == name;
        let row = plan.resources.iter().position(asks);
        let place = row.and_then(|row| {
            map.as_ref()?
                .resource_source(exact_plan::ResourcesId(row as u32))
        });
        let entry = app.join(&entry.source);
        let (file, span) = place.unwrap_or((&entry, Span::default()));
        errors.push(CompileError {
            file: Some(file.into()),
            ..refusal(
                "watch-unanswered",
                unanswered(name, &reason, plan.module_named(name).is_some()),
                span,
            )
        });
    }
    if errors.is_empty() {
        Ok((plan, provider.and_then(Result::ok)))
    } else {
        Err(errors)
    }
}

/// Why the watch app cannot ask for `name`.
fn unanswered(name: &str, reason: &str, module: bool) -> String {
    if module && !reason.is_empty() {
        return format!("nothing answers `{name}` on the watch.{reason}");
    }
    format!("nothing answers `{name}` on the watch. Keep the value in a `state` and name it in `watch.sync` to send it from the iPhone.{reason}")
}

/// Why the platform does not draw this button, without lowering's advice to draw a custom one.
fn bare(reason: &str) -> String {
    let ends = ["; ", ": write a custom `button`"];
    let end = ends.iter().filter_map(|end| reason.find(end)).min();
    let reason = &reason[..end.unwrap_or(reason.len())];
    format!("the watch app draws only the platform's button: {reason}. Remove that, or put the layout on a `column` around the button; a label always has words")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::tests::App;

    /// Check `view`, whose first line is line 10 of the file.
    fn refusals(view: &str) -> Vec<(u32, String)> {
        let view = view.replace('\n', "\n    ");
        let source = format!("style Loud\n  color=\"red\"\ncomponent A\n  state on = false\n  state note: string? = none\n  state kind: Kind = \"rest\"\n  action go\n    on = true\n  view\n    {view}\nstyle Wraps\n  flex-wrap=\"wrap\"\nenum Kind = \"rest\" | \"work\"\n");
        let app = App::new(&[("watch.contract", &source)]);
        let entry = WatchEntry {
            source: "watch.contract".into(),
            component: "A".into(),
            sync: Vec::new(),
            independent: true,
            watch_state: Vec::new(),
            secrets: Vec::new(),
        };
        let errors = compile_drawn(&app.0, &entry).err().unwrap_or_default();
        errors
            .into_iter()
            .map(|e| (e.span.line, e.message))
            .collect()
    }

    #[test]
    fn what_the_driver_draws_is_admitted() {
        for view in [
            "list gap=4\n  text \"Sets\" class=Loud font-weight=700\n  image \"symbol:heart.fill\" alt=\"Heart\" width=20 height=20 class=Loud\n  progress value=1 max=2",
            "column gap=8 padding=6 align-items=\"center\"\n  row justify-content=\"center\"\n    text \"a\" font-size=30 width=20",
            "column display=\"grid\" grid-template-columns=\"1fr 1fr\"\n  text \"a\"\n  text \"b\"",
            "button press=go disabled=on height=44 aria-label=\"Go\"\n  if on\n    text \"a\"\n  else\n    text \"b\"",
            "button \"Go\" press=go padding=4",
            "button press=go\n  match note\n    case some(set)\n      text set\n    case none\n      text \"Rest\"",
        ] {
            assert_eq!(refusals(view), [], "{view}");
        }
    }

    #[test]
    fn watch_draws_only_its_platform_arm() {
        let source = r#"type Page = { platform: string }
component A:
  resource page = exactPage() as shape Page
  state seen = ""
  action show:
    seen = page.platform
  view:
    column:
      if page.platform == "watchos":
        text "Wrist"
        button `${seen} ${page.platform}` press=show
      else:
        image "symbol:heart"
"#;
        let app = App::new(&[("watch.contract", source)]);
        let entry = WatchEntry {
            source: "watch.contract".into(),
            component: "A".into(),
            sync: vec![],
            independent: true,
            watch_state: vec![],
            secrets: Vec::new(),
        };
        let plan = compile_drawn(&app.0, &entry).unwrap();
        assert_eq!(plan.page_platform(), Some("watchos"));
        assert!(plan.strings.iter().any(|s| s == "Wrist"));
        assert!(!plan.strings.iter().any(|s| s == "symbol:heart"));
    }

    #[test]
    fn fetches_and_module_calls_do_not_suggest_a_rust_crate() {
        let entry = WatchEntry {
            source: "watch.contract".into(),
            component: "A".into(),
            sync: Vec::new(),
            independent: true,
            watch_state: Vec::new(),
            secrets: Vec::new(),
        };
        for (name, declaration) in [
            (
                "level",
                r#"source level() -> number:
  url "https://example.com/level"
"#,
            ),
            (
                "audioLevel",
                r#"use audioLevel from "@exact/media"
"#,
            ),
        ] {
            let source = format!("{declaration}component A:\n  resource value = {name}() as shape number\n  view:\n    text `Level ${{value}}`\n");
            let app = App::new(&[
                ("watch.contract", &source),
                (
                    "app.json",
                    r#"{"app":{"id":"dev.exact.w","name":"W"},"packages":["@exact/media"]}"#,
                ),
            ]);
            let errors = compile_with_queries(&app.0, &entry, |_| {
                Err::<(), _>("rust.module.package".into())
            })
            .err()
            .unwrap();
            assert!(
                errors.iter().any(|e| e.id == "watch-unanswered"
                    && e.message.contains(name)
                    && !e.message.contains("rust.module.package")),
                "{errors:?}"
            );
        }
    }

    #[test]
    fn a_value_that_nothing_on_the_watch_answers_is_refused_at_its_line() {
        let refused = |call: &str| {
            let source = format!("type Clock = {{ epochAtZero: number }}\ncomponent A\n  resource clock = {call} as shape Clock\n  view\n    text `${{clock.epochAtZero}}`\n");
            let app = App::new(&[("watch.contract", &source)]);
            let entry = WatchEntry {
                source: "watch.contract".into(),
                component: "A".into(),
                sync: Vec::new(),
                independent: true,
                watch_state: Vec::new(),
                secrets: Vec::new(),
            };
            let errors = compile_drawn(&app.0, &entry).err().unwrap_or_default();
            let errors = errors.into_iter().map(|e| (e.id, e.span.line, e.message));
            errors.collect::<Vec<_>>()
        };
        let found = refused("trains(1)");
        let [(id, 3, message)] = &found[..] else {
            panic!("{found:?}");
        };
        assert_eq!(id, "watch-unanswered");
        assert!(message.contains("nothing answers `trains`"), "{message}");
        assert_eq!(refused("exactTime()"), []);
    }

    #[test]
    fn what_the_driver_does_not_draw_is_refused_at_its_line() {
        for (view, line, said) in [
            ("progress", 10, "value"),
            ("image \"assets/heart.png\" width=9 height=9", 10, "symbol:heart.fill"),
            ("image \"https://example.com/a.png\"", 10, "symbol:heart.fill"),
            ("image \"symbol:\"", 10, "symbol:heart.fill"),
            ("scroll\n  text \"a\"", 10, "scrolls the whole view"),
            ("column class=Loud", 2, "`color` on `column`"),
            (
                "view -exact-view-that-fits=\"horizontal\"\n  text \"a\"\n  text \"b\"",
                10,
                "`-exact-view-that-fits` on `view`",
            ),
            ("text \"a\" padding=4", 10, "on a `column` around the text"),
            (
                "text \"a\" display=(on ? \"none\" : \"block\")",
                10,
                "use `if`",
            ),
            (
                "column press=go\n  text \"a\"",
                10,
                "put `press` on a `button`",
            ),
            (
                "column role=\"group\"\n  text \"a\"",
                10,
                "`role` on `column`",
            ),
            (
                "button \"Go\" press=go font-size=20",
                10,
                "size of a button's label",
            ),
            (
                "button press=go\n  text \"a\"\n  text \"b\"",
                10,
                "one `text`",
            ),
            ("button press=go\n  if on\n    text \"a\"", 10, "one `text`"),
            ("button \"Go\" press=go display=\"block\"", 10, "`display`"),
            (
                "button \"Go\" press=go align-items=\"flex-start\"",
                10,
                "`align-items`",
            ),
            ("button \"Go\" press=go class=Wraps", 10, "`flex-wrap`"),
            (
                "column\n  button press=go\n    text \"a\" width=20",
                11,
                "`text` takes no `width`",
            ),
            (
                "button press=go\n  match kind\n    case \"rest\"\n      text \"a\"\n    case \"work\"\n      text \"b\"",
                10,
                "in an `if`",
            ),
            (
                "button (on ? \"Go\" : \"\") press=go",
                10,
                "always has words",
            ),
        ] {
            let found = refusals(view);
            let one =
                matches!(&found[..], [(at, message)] if *at == line && message.contains(said));
            assert!(one, "{view}: {found:?}");
        }
    }
}
