//! A large page, where equal calls of a component hold the same nodes for the checks.

/// A page with enough text that its later calls are shared. They start at line `FIRST`.
fn page(calls: &str, components: &str) -> String {
    let text = "      text \"\"\n".repeat(FIRST as usize - 5);
    format!("component App\n  view\n    column\n      text \"a\"\n{text}{calls}{components}")
}

const FIRST: u32 = 8_200;

/// The nodes of a shared call have the spans of the first one. What is wrong with an argument is
/// still said at every call that writes it.
#[test]
fn a_finding_at_an_argument_is_reported_at_each_call() {
    let photo = "component Photo(from: string)
  view
    image from alt=\"\"
";
    let calls = "      Photo(from=\"a.png\")\n".repeat(3);
    let app = std::path::Path::new("App.contract");
    let result = contract::compile_path_source_all(app, &page(&calls, photo), false);
    let errors = result.err().unwrap();
    let found: Vec<_> = errors.iter().map(|e| (&*e.id, e.span.line)).collect();
    assert_eq!(
        found,
        [0, 1, 2].map(|at| ("lower-asset-path", FIRST + at)),
        "{errors:?}"
    );
}

/// Each instance has its own state in the plan, although the checks read one declaration. The
/// `role` reads the place of the component, so its calls cannot share a body there.
#[test]
fn shared_calls_keep_a_state_for_each_instance() {
    let calls = "      Flip()\n".repeat(3);
    let flip = "component Flip
  state on = false
  action flip
    on = !on
  view
    column role=\"group\" aria-label=\"switch\"
      button appearance=\"none\" press=flip aria-label=\"flip\"
        if on
          text \"on\"
";
    let (plan, warnings) = contract::compile_warned(&page(&calls, flip));
    let plan = plan.unwrap();
    assert_eq!(warnings, []);
    assert!(plan.component_uses.is_empty());
    let names = plan.slots.iter().map(|slot| plan.str(slot.name));
    assert_eq!(names.filter(|name| name.starts_with("on#")).count(), 3);
}

/// A row keeps the state of each call in it, also of one that an earlier call outside the list
/// declares for the checks.
#[test]
fn a_position_key_is_reported_for_the_state_of_a_shared_call() {
    let parts = "component Box
  view
    column
      Note()
component Note
  state on = false
  view
    text (on ? \"on\" : \"off\")
";
    for call in ["Note()", "Box()"] {
        let row = format!("      for item, i in items key=i\n        {call}\n");
        let source = page(&format!("      {call}\n{row}"), parts);
        let state = "component App\n  state items = [\"a\", \"b\"]\n";
        let (plan, warnings) =
            contract::compile_warned(&source.replacen("component App\n", state, 1));
        plan.unwrap();
        let keys = warnings.iter().filter(|w| w.id == "lower-key-position");
        assert_eq!(keys.count(), 1, "{call}: {warnings:?}");
    }
}

/// A warning at an argument is said at every call that writes it, and the page is checked once:
/// only these calls are expanded again. `Photo` passes children, as a labelled button does.
#[test]
fn a_warning_at_an_argument_checks_the_page_once() {
    let parts = "component Photo(from: string)
  view
    Frame(from=from)
      text \"caption\"
component Frame(from: string)
  slot
  view
    column
      image from alt=\"\"
      children
";
    let photo = |name: &str| format!("      Photo(from=\"assets/{name}.svg\")\n");
    let calls = photo("scripted").repeat(3) + &photo("plain").repeat(2);
    let (found, said) = check_app(page(&calls, parts), &["scripted"]);
    let lines: Vec<_> = (found.iter())
        .filter(|f| f["id"] == "lower-image-svg")
        .map(|f| f["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [0, 1, 2].map(|at| u64::from(FIRST) + at), "{said}");
    let phases = |name: &str| said.matches(&format!("\"ended\":\"{name}\"")).count();
    assert_eq!((phases("check"), phases("apart")), (1, 1), "{said}");
}

/// The line for the warnings past the limit counts one at each call, as on a small page.
#[test]
fn a_warning_past_the_limit_counts_at_each_call() {
    let part = "component Photo(from: string)
  view
    row
      image from alt=\"\"
";
    let names: Vec<_> = (0..25).map(|at| format!("a{at}")).collect();
    let mut calls: String = (names.iter())
        .map(|name| format!("      image \"assets/{name}.svg\" alt=\"\"\n"))
        .collect();
    calls += &"      Photo(from=\"assets/z.svg\")\n".repeat(3);
    let mut scripted: Vec<_> = names.iter().map(String::as_str).collect();
    scripted.push("z");
    let (found, said) = check_app(page(&calls, part), &scripted);
    let more = found.iter().find(|w| w["id"] == "lower-more-warnings");
    let text = more.expect(&said)["message"].as_str().unwrap();
    assert!(text.contains("(8 `lower-image-svg`)"), "{text}");
}

/// What `contract check` finds in an app whose images of these names have a script, and what it
/// says of its progress.
fn check_app(source: String, scripted: &[&str]) -> (Vec<serde_json::Value>, String) {
    let app = tempfile::tempdir().unwrap();
    let manifest =
        r#"{"app":{"id":"dev.test.svg","name":"SVG"},"deploy":{"binaries":{"android":{}}}}"#;
    std::fs::create_dir(app.path().join("assets")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(app.path().join(file), text).unwrap();
    write("app.contract", &source);
    write("app.json", manifest);
    write("assets/plain.svg", "<svg/>");
    for name in scripted {
        write(&format!("assets/{name}.svg"), "<svg><script/></svg>");
    }
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["check", "app.contract", "--json", "--progress"])
        .current_dir(app.path())
        .output()
        .unwrap();
    let said = String::from_utf8(run.stderr).unwrap();
    let mut found: serde_json::Value = serde_json::from_slice(&run.stdout).expect(&said);
    let found = found["diagnostics"].as_array_mut().map(std::mem::take);
    (found.expect(&said), said)
}

/// The warnings of a large page with `calls`, as id, message and line after the first call. A page
/// that is too small to share a call must have the same ones.
fn found(calls: &str, parts: &str) -> Vec<(String, String, u32)> {
    let large = page(calls, parts);
    let small = large.replacen("      text \"\"\n", "", FIRST as usize - 5);
    let [large, small] = [(large, FIRST), (small, 5)].map(|(source, first)| {
        let (plan, warnings) = contract::compile_warned(&source);
        plan.unwrap();
        let found = warnings.into_iter();
        let found = found.map(|w| (w.id.to_string(), w.message, w.span.line - first));
        found.collect::<Vec<_>>()
    });
    assert_eq!(large, small);
    large
}

/// The warnings that count places in the source count those of each shared call.
#[test]
fn a_size_at_an_argument_counts_at_each_call() {
    let parts = "component Note(size: number)
  view
    row
      text \"note\" font-size=size
component Gap(size: number)
  view
    row
      column width=size
component Both(size: number)
  view
    column
      Note(size=size)
      Gap(size=size)
component Pair(a: number, b: number)
  view
    row
      column
        Note(size=a)
        Note(size=b)
component Same(size: number)
  view
    row
      Pair(a=size, b=size)
";
    let notes = |count| "      Note(size=13)\n".repeat(count);
    for (calls, said) in [
        // The first place is not shared, and the others are.
        (
            "      text \"a\" font-size=14\n".to_owned() + &notes(11),
            Some("12 of this app's 12"),
        ),
        // An equal `Gap` is given a width, which is no text size.
        (
            notes(8) + "      Both(size=13)\n" + &"      Gap(size=13)\n".repeat(3),
            None,
        ),
        // One place of the first `Pair` stands for two of the second.
        (
            notes(7) + "      Same(size=13)\n      Pair(a=13, b=13)\n",
            Some("10 of this app's 10"),
        ),
    ] {
        let found = found(&calls, parts);
        let sizes = found.iter().find(|w| w.0 == "lower-fixed-text");
        let text = sizes.map(|w| &*w.1);
        assert_eq!(text.is_some(), said.is_some(), "{calls}: {text:?}");
        assert!(
            text.unwrap_or_default()
                .starts_with(said.unwrap_or_default()),
            "{text:?}"
        );
    }
}

#[test]
fn a_height_at_an_argument_counts_at_each_call() {
    let parts = "component Tap(height: number)
  state on = false
  action flip
    on = !on
  view
    row
      button appearance=\"none\" press=flip height=height
        text (on ? \"Stop\" : \"Start\")
component Rule(height: number)
  view
    row
      column height=height
component Bar(height: number)
  view
    column
      Tap(height=height)
      Rule(height=height)
";
    // Only the calls that are shared stand for others, and an equal `Rule` is no button.
    let calls = [
        (40, "Tap", 1),
        (44, "Bar", 1),
        (44, "Tap", 3),
        (44, "Rule", 3),
    ]
    .map(|(height, name, times)| format!("      {name}(height={height})\n").repeat(times));
    let found = found(&calls.concat(), parts);
    let heights = found.iter().find(|w| w.0 == "lower-fixed-height");
    let text = &heights.expect("the heights are plain numbers").1;
    assert!(text.starts_with("5 buttons of this app"), "{text}");
}

/// Some warnings read what lowering made of an element, such as the heading in the header of a
/// section. They still find it in the view that another warning makes the compiler read again.
#[test]
fn a_view_with_calls_apart_keeps_what_lowering_made_of_it() {
    let parts = "component Cell(name: string, height: number)
  view
    row
      column width=42
        text name font-size=\"1rem\" line-height=height
";
    let section = "      list listStyle=\"inset-grouped\"
        section
          header
            row
              text \"Books\" aria-level=3
              box flex=1
              text \"3 of 8\"
          row
            text \"One\"
";
    let calls = section.repeat(2) + &"      Cell(name=\"Mon\", height=20)\n".repeat(3);
    let (found, said) = check_app(page(&calls, parts), &[]);
    assert!(said.contains("\"ended\":\"apart\""), "{said}");
    let count = |id: &str| found.iter().filter(|w| w["id"] == id).count();
    assert_eq!(count("lower-level-without-heading"), 0, "{found:?}");
    assert_eq!(count("lower-text-px-width"), 1, "{found:?}");
}

/// The warning for the `var()` fallbacks that a design does not read counts one at each call.
#[test]
fn a_fallback_at_an_argument_counts_at_each_call() {
    let parts = "component Line(edge: string)
  view
    row
      column border=edge
component Word(word: string)
  view
    row
      column
        text word
component Cell(name: string)
  view
    row
      column
        text name
theme
  ink=\"#123456\"
";
    let line = |edge: &str| format!("      Line(edge=\"{edge} solid var(--ink, #000)\")\n");
    let shared = line("1px").repeat(3);
    let alone = line("2px");
    let words = "      Word(word=\"1px solid var(--ink, #000)\")\n".repeat(2);
    // The compiler shares the body of so many cells, and then the warnings read the checked view.
    // Otherwise they read the view that lowering expanded for itself.
    let cells = "      Cell(name=\"Mon\")\n".repeat(30);
    for (calls, others) in [
        (shared.clone(), "; 2 other `var()`s"),
        (shared.clone() + &cells, "; 2 other `var()`s"),
        (alone.clone() + &shared, "; 3 other `var()`s"),
        (alone.clone() + &shared + &cells, "; 3 other `var()`s"),
        // A text keeps its `var()`.
        (shared + &words + &cells, "; 2 other `var()`s"),
    ] {
        let found = found(&calls, parts);
        let fallbacks: Vec<_> = (found.iter())
            .filter(|w| w.0 == "forma-var-fallback")
            .collect();
        assert_eq!(fallbacks.len(), 1, "{found:?}");
        assert!(fallbacks[0].1.contains(others), "{}", fallbacks[0].1);
    }
}
