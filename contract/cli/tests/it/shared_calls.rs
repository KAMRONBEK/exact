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
