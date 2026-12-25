//! A `fn` that a page prints more than once is one function, and every value stays the engine's.
use crate::expr_tests::{build, engine, pages, repository, starts};
use contract_difftest::gen::{case, Size};
use serde_json::json;
use std::{cell::Cell, collections::BTreeMap};

thread_local! {
    /// Whether this test's builds print every call in place.
    pub(super) static IN_PLACE: Cell<bool> = const { Cell::new(false) };
}

fn in_place(source: &str) -> Result<String, String> {
    IN_PLACE.set(true);
    let html = build(source);
    IN_PLACE.set(false);
    html
}

/// The names and bodies of the functions a page shares.
fn shared(html: &str) -> Vec<&str> {
    let starts = html.match_indices("const ").filter(|(at, _)| {
        let name = html[at + 6..].split('=').next().unwrap();
        name.len() > 1
            && name.starts_with(['f', 'g'])
            && name[1..].bytes().all(|b| b.is_ascii_digit())
    });
    starts.map(|(at, _)| &html[at + 6..]).collect()
}

const SOURCES: &str = r#"type Row = { id: string }
source load() -> Row[]:
  url "https://expr.example/rows"
source save() -> string:
  url "https://expr.example/save"
  method "POST"
"#;

/// A mutation and its button, which make a page's reads ordered.
const MUTATION: (&str, &str) = (
    "  mutation saved as shape string\n  action submit:\n    send saved = save()\n",
    "      button \"Save\" press=submit\n",
);

struct Page {
    html: String,
    source: String,
    /// What the engine shows for each test id.
    engine: BTreeMap<String, String>,
}

/// Pages that call generated `fn`s from three derives each, for the first `count` seeds whose page
/// shares one. A resource answers `on`, so no value is known when the page is built.
fn generated(count: usize) -> Vec<Page> {
    const THREADS: usize = 4;
    let mut found = vec![];
    for batch in 0..4 * count.div_ceil(32) as u64 {
        let seeds: Vec<_> = (batch * 32..(batch + 1) * 32).collect();
        let pages: Vec<_> = std::thread::scope(|scope| {
            let threads: Vec<_> = seeds
                .chunks(seeds.len().div_ceil(THREADS))
                .map(|seeds| {
                    scope.spawn(|| seeds.iter().filter_map(|s| page(*s)).collect::<Vec<_>>())
                })
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        found.extend(pages);
        if found.len() >= count {
            found.truncate(count);
            return found;
        }
    }
    panic!("too few generated programs build");
}

/// The fields of each generated type, by its name.
type Shapes<'a> = BTreeMap<&'a str, Vec<(&'a str, &'a str)>>;

/// A value of `ty`. Another `n` gives another value.
fn value(shapes: &Shapes, ty: &str, n: usize) -> String {
    if let Some(item) = ty.strip_suffix("[]") {
        let items: Vec<_> = (0..1 + n % 3).map(|k| value(shapes, item, n + k)).collect();
        return format!("[{}]", items.join(", "));
    }
    if let Some(held) = option(ty) {
        return format!("some({})", value(shapes, held, n));
    }
    match ty {
        "number" => ["2.5", "-7", "0.1", "1e21", "3"][n % 5].into(),
        "string" => ["\"a,b\"", "\" padded  \"", "\"émoji 😀\"", "\"12.5\""][n % 4].into(),
        "bool" => (n % 2 == 0).to_string(),
        shape => {
            let fields = shapes[shape].iter().enumerate();
            let fields =
                fields.map(|(k, (name, ty))| format!("{name}={}", value(shapes, ty, n + k)));
            format!("{shape}({})", fields.collect::<Vec<_>>().join(", "))
        }
    }
}

fn option(ty: &str) -> Option<&str> {
    ty.strip_prefix("option<")?.strip_suffix('>')
}

/// The text of `read`, a value of `ty`.
fn shown(shapes: &Shapes, ty: &str, read: &str, depth: usize) -> String {
    let inner = format!("x{depth}");
    if let Some(item) = ty.strip_suffix("[]") {
        let item = shown(shapes, item, &inner, depth + 1);
        return format!("(\"[\" + {read}.map({inner} => {item}).join(\",\") + \"]\")");
    }
    if let Some(held) = option(ty) {
        let held = shown(shapes, held, &inner, depth + 1);
        return format!(
            "(match {read} {{ case some({inner}) => \"some \" + {held}, case none => \"none\" }})"
        );
    }
    match shapes.get(ty) {
        Some(fields) => {
            let fields = fields
                .iter()
                .map(|(name, ty)| shown(shapes, ty, &format!("{read}.{name}"), depth));
            format!("({})", fields.collect::<Vec<_>>().join(" + \"|\" + "))
        }
        None => format!("`${{{read}}}`"),
    }
}

/// The types and `fn`s of a generated program, the derives that call each `fn` in three places,
/// and the text of each call's value.
fn calls(seed: u64) -> (String, String, Vec<String>) {
    let size = Size {
        depth: 4,
        ..Size::default()
    };
    let source = case(seed, &size).source;
    let end = source
        .find("routes ")
        .into_iter()
        .chain(source.find("component "));
    // One reading of the clock is never the next one.
    let items = source[..end.min().unwrap()].replace("performanceNow()", "1");
    let mut shapes = Shapes::new();
    for shape in items.split("type ").skip(1) {
        let (name, fields) = shape.split_once(" = {\n").unwrap();
        let fields = fields.split("\n}").next().unwrap().lines();
        let fields = fields.map(|f| f.trim().trim_end_matches(',').split_once(": ").unwrap());
        shapes.insert(name, fields.collect());
    }
    let (mut derives, mut texts) = (String::new(), vec![]);
    for function in items.lines().filter_map(|line| line.strip_prefix("fn ")) {
        let (head, _) = function.split_once(" = ").unwrap();
        let (head, result) = head.split_once(") -> ").unwrap();
        let (name, params) = head.split_once('(').unwrap();
        for call in 0..3 {
            let mut args = vec![];
            for (k, param) in params.split(", ").filter(|p| !p.is_empty()).enumerate() {
                let ty = param.split_once(": ").unwrap().1;
                let arg = format!("{name}_{call}_{k}");
                let [yes, no] = [1, 2].map(|n| value(&shapes, ty, n + call + k));
                derives.push_str(&format!("  derive {arg} = on ? {yes} : {no}\n"));
                args.push(arg);
            }
            let read = format!("{name}_{call}");
            derives.push_str(&format!("  derive {read} = {name}({})\n", args.join(", ")));
            texts.push(shown(&shapes, result, &read, 0));
        }
    }
    (items, derives, texts)
}

/// Every second page reads in order.
fn page(seed: u64) -> Option<Page> {
    let (items, derives, texts) = calls(seed);
    if texts.is_empty() {
        return None;
    }
    let (mutation, send) = if seed % 2 == 0 { ("", "") } else { MUTATION };
    let mut source = format!(
        r#"{items}
{SOURCES}
component App:
  resource rows = load() as shape Row[] else empty()
{mutation}  derive on = rows.length > 1
{derives}  view:
    column:
{send}      if on:
"#
    );
    for (k, text) in texts.iter().enumerate() {
        source.push_str(&format!("        text {text} testId=\"v{k}\"\n"));
    }
    contract::compile(&source).unwrap();
    if !starts(&source) {
        return None;
    }
    let html = build(&source);
    assert_eq!(
        in_place(&source).is_ok(),
        html.is_ok(),
        "{html:?}\n{source}"
    );
    let html = html.ok().filter(|html| !shared(html).is_empty())?;
    let ids: Vec<_> = (0..texts.len()).map(|k| format!("v{k}")).collect();
    let engine = engine(&source, &ids);
    // The engine keeps no answer that makes a derive infinite.
    let kept = engine.values().all(|text| text != "missing");
    kept.then_some(Page {
        html,
        source,
        engine,
    })
}

const APP: &str = r##"component App:
  state text = "#ff8800"
  derive shown = SHOWN
  view:
    column:
      input value=text input=edit aria-label="Colour" testId="field"
      text shown testId="shown"
  action edit(value: string):
    text = value
"##;

/// Parse, convert to OKLCH, map into sRGB, and mix, map and print.
const SHOWN: [&str; 4] = [
    "css(parse(text))",
    "`${hue(parse(text)).toFixed(2)} ${css(parse(text))}`",
    "css(gamut(parse(text)))",
    "hex(gamut(mix(parse(text), parse(\"#3366cc\"), 0.4)))",
];

fn colors(shown: &str) -> String {
    let module = repository().join("web/tests/fn-colors.contract");
    let module = std::fs::read_to_string(module).unwrap();
    format!("{module}\n{}", APP.replace("SHOWN", shown))
}

/// What `web/tests/expr-browser.test.mjs` compares in Chromium.
pub(crate) fn browser_cases() -> serde_json::Value {
    let generated: Vec<_> = generated(200)
        .iter()
        .map(|p| json!({"html": p.html, "engine": p.engine}))
        .collect();
    let pages: Vec<_> = SHOWN
        .iter()
        .map(|shown| {
            let source = colors(shown);
            let shown = ["shown".to_string()];
            let typed: Vec<_> = ["#000", "#3366cc", "#0f08", "#ff00ff80", "#fefefe", "no"]
                .iter()
                .map(|text| {
                    let source = source.replace("\"#ff8800\"", &format!("{text:?}"));
                    json!([text, engine(&source, &shown)["shown"]])
                })
                .collect();
            json!({"html": build(&source).unwrap(), "typed": typed})
        })
        .collect();
    let seeded = swapped(&build(&colors(SHOWN[0])).unwrap());
    json!({"generated": generated, "colors": pages, "seeded": seeded.unwrap()})
}

/// `html` with the first two parameters of one shared function swapped.
fn swapped(html: &str) -> Option<String> {
    shared(html).into_iter().find_map(|function| {
        let (name, rest) = function.split_once("=(")?;
        let params = rest.split(')').next()?;
        let mut names: Vec<&str> = params.split(',').collect();
        (names.len() > 1).then(|| {
            names.swap(0, 1);
            html.replace(
                &format!("const {name}=({params})"),
                &format!("const {name}=({})", names.join(",")),
            )
        })
    })
}

/// Each value that a generated page shows and the engine does not.
fn differences(cases: &[Page], html: &[String]) -> Vec<String> {
    let mut out = vec![];
    for (case, found) in cases.iter().zip(pages(html, &[])) {
        for (id, wanted) in &case.engine {
            // The page run marks the ids that it was not told to expect.
            let text = found.get(id).or(found.get("error"));
            let text = text.map(|t| t.trim_start_matches("unexpected: "));
            if text != Some(wanted) {
                let source = &case.source;
                out.push(format!("{id}: page {text:?}, engine {wanted:?}\n{source}"));
            }
        }
    }
    out
}

#[test]
fn generated_functions_keep_the_engines_values() {
    let cases = generated(200);
    let html: Vec<_> = cases.iter().map(|p| p.html.clone()).collect();
    let wrong = differences(&cases, &html);
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong[0]);
    for name in ['f', 'g'] {
        let named = |html: &String| shared(html).iter().any(|f| f.starts_with(name));
        assert!(html.iter().any(named), "{name}");
    }
}

#[test]
fn swapped_parameters_of_a_shared_function_are_refused() {
    let mut cases = generated(40);
    let kept: Vec<_> = cases.iter().map(|p| p.html.clone()).collect();
    assert!(differences(&cases, &kept).is_empty());
    let seeds: Vec<_> = cases.iter().map(|p| swapped(&p.html)).collect();
    let mut seeded = seeds.iter();
    cases.retain(|_| seeded.next().unwrap().is_some());
    let seeds: Vec<_> = seeds.into_iter().flatten().collect();
    assert!(!differences(&cases, &seeds).is_empty());
}

/// A fractional `range` throws inside the body, and the page keeps what it showed before the answer.
#[test]
fn a_refusal_leaves_a_shared_function_as_it_leaves_the_body() {
    for (mutation, send) in [("", ""), MUTATION] {
        let source = format!(
            r#"fn list(n: number) -> string = range(n).map(i => `item ${{i}} of the list`).join(", ")
{SOURCES}
component App:
  resource rows = load() as shape Row[] else empty()
{mutation}  derive half = rows.length > 1 ? 0.5 : 0
  derive one = list(rows.length + half)
  derive two = list(rows.length * 2)
  derive three = list(rows.length * 3)
  view:
    column:
{send}      text `one ${{one}}` testId="one"
      text `${{two}} ${{three}}` testId="more"
"#
        );
        let refused = build(&source).unwrap();
        assert_eq!(shared(&refused).len(), 1);
        let kept = source.replace("0.5 : 0", "1 : 0");
        let all = [refused, in_place(&source).unwrap(), build(&kept).unwrap()];
        let [refused, in_place, kept] = pages(&all, &[]).try_into().unwrap();
        assert_eq!(refused, in_place);
        assert_ne!(refused, kept);
        assert!(kept["one"].contains("item 1 of the list"));
    }
}

#[test]
fn an_inlined_call_reads_its_resource_argument_once() {
    let source = format!(
        r#"{SOURCES}
fn describe(items: Row[]) -> string =
  `The list has ${{items.length}} entries and ${{items.length}} rows in total`
component App:
  resource rows = load() as shape Row[] else empty()
  derive one = describe(rows.length > 10 ? rows : [Row(id="fallback")])
  derive two = describe([Row(id=rows.length.toString())])
  derive three = describe([Row(id=(rows.length + 1).toString())])
  view:
    column:
      text one
      text two
      text three
"#
    );
    let html = build(&source).unwrap();
    assert_eq!(shared(&html).len(), 1);
    let (_, script) = html.split_once("<script").unwrap();
    assert_eq!(script.matches("fallback").count(), 1);
}

#[test]
fn a_function_called_from_three_derives_is_printed_once() {
    let source = r#"fn label(name: string, n: number) -> string =
  n > 10 ? `${name} has more than ten items in the list` : `${name} has ${n.toFixed(2)} items in the list`

component App:
  state text = ""
  derive one = label(text, 1)
  derive two = label(text, text.length)
  derive three = label("all", text.length * 2)
  view:
    column:
      input value=text input=edit aria-label="Text"
      text one
      text two
      text three
  action edit(value: string):
    text = value
"#;
    let count = |html: &str| {
        let scripts = html.split("<script").skip(1);
        scripts
            .map(|s| s.matches("more than ten items").count())
            .sum::<usize>()
    };
    assert_eq!(count(&in_place(source).unwrap()), 3);
    let html = build(source).unwrap();
    assert_eq!(count(&html), 1);
    assert_eq!(shared(&html).len(), 1);
}

/// An action that joins lists counts every step of its turn, also those of a function it calls.
#[test]
fn an_action_that_counts_its_steps_prints_the_body_in_place() {
    let source = r#"fn marks(n: number) -> number[] = range(n).map(i => i * 7919).filter(i => i >= 0)

component App:
  state samples: number[] = []
  state n = 2
  derive one = marks(samples.length).length
  derive two = marks(samples.length + n).length
  derive three = marks(samples.length * n).length
  view:
    column:
      button "Add" press=add
      text `${one} ${two} ${three}`
  action add:
    samples = JOIN
"#;
    for (join, called) in [("marks(n)", true), ("samples.concat(marks(n))", false)] {
        let html = build(&source.replace("JOIN", join)).unwrap();
        // An action refuses what a derive does not, so it calls a function of its own.
        assert_eq!(html.contains("f0("), called, "{join}");
        assert_eq!(html.matches("7919").count(), 2, "{join}");
    }
}

#[test]
fn a_page_that_calls_each_function_once_keeps_its_bytes() {
    let source = r#"fn long(name: string, n: number) -> string =
  n > 10 ? `${name} has more than ten items in the list` : `${name} has ${n.toFixed(2)} items`
fn half(n: number) -> number = n / 2

component App:
  state text = ""
  derive one = long(text, half(text.length))
  view:
    column:
      input value=text input=edit aria-label="Text"
      text one
  action edit(value: string):
    text = value
"#;
    let html = build(source).unwrap();
    assert!(shared(&html).is_empty());
    assert!(html == in_place(source).unwrap());
}

#[test]
fn a_colour_page_prints_each_long_function_once() {
    let sizes: Vec<_> = SHOWN
        .iter()
        .map(|shown| {
            let source = colors(shown);
            let (before, after) = (in_place(&source).unwrap(), build(&source).unwrap());
            println!("{shown}: {} to {} bytes", before.len(), after.len());
            assert!(after.len() < before.len(), "{shown}");
            (before.len(), after.len())
        })
        .collect();
    let (before, after) = sizes[2];
    assert!(after * 3 <= before * 2, "{after} of {before} bytes");
}
