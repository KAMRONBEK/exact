use crate::folder::Folder;
use std::path::Path;

const READER: &str = r#"source loadItem(id: string) -> string:
  url "https://notes.example/items/{id}"

routes nav:
  home "/" Home
  reader "/reader" split Reader empty=Note:
    note "/note" Note

component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet

component Home:
  view:
    text "Home"

component Reader:
  resource item = loadItem("a") when visitVisible() as shape string else empty()
  view:
    column:
      text item
      Timer()

component Timer:
  state beats = 0
  action beat:
    beats = beats + 1
  task clock when beats < 9 && visitVisible():
    every(1000, beat)
  view:
    text `${beats}`

component Note:
  view:
    text "Note"
"#;

/// The findings of `target`, with and without the source.
fn refusals(source: &str, target: &str) -> [Vec<(String, u32, String)>; 2] {
    let path = Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    [(&plan, Some(&map)), (&saved, None)].map(|(plan, map)| {
        let errors = contract::check_plan_target(plan, target, map, path);
        let errors = errors.err().unwrap_or_default().into_iter();
        errors
            .map(|e| (e.id.to_string(), e.span.line, e.message))
            .collect()
    })
}

#[test]
fn a_host_without_page_visibility_refuses_it_by_name() {
    let source = READER.replace(" split Reader empty=Note", " Reader");
    for target in ["ios", "macos", "android", "linux", "windows", "web"] {
        assert_eq!(refusals(&source, target), [vec![], vec![]], "{target}");
    }
    let [mapped, saved] = refusals(&source, "tvos");
    let [visible, task] = mapped.as_slice() else {
        panic!("{mapped:?}")
    };
    assert!(
        visible.2.contains("`visitVisible()`") && visible.1 == 19,
        "{visible:?}"
    );
    assert!(
        task.2.contains("a task in a component on a route screen") && task.1 == 23,
        "{task:?}"
    );
    assert!(saved.len() == 1 && saved[0].2 == visible.2, "{saved:?}");

    let always = source
        .replace(" when visitVisible()", "")
        .replace(" && visitVisible()", "");
    let [mapped, _] = refusals(&always, "tvos");
    assert_eq!(mapped, [task.clone()]);
    // A task of the root component runs there.
    let root = always.replace("      outlet\n", "      outlet\n      Timer()\n");
    let root = root.replace("      text item\n      Timer()\n", "      text item\n");
    assert_eq!(refusals(&root, "tvos"), [vec![], vec![]]);
}

#[test]
fn a_host_that_shows_one_screen_of_a_split_refuses_visit_visible() {
    for target in ["ios", "macos", "linux", "windows", "web"] {
        assert_eq!(refusals(READER, target), [vec![], vec![]], "{target}");
    }
    for errors in refusals(READER, "android") {
        let [(id, _, message)] = errors.as_slice() else {
            panic!("{errors:?}")
        };
        assert_eq!(id, "route-split-target");
        assert!(message.contains("`visitVisible()` cannot follow the panes"));
    }
}

#[test]
fn visit_visible_is_read_only_in_the_when_of_a_page() {
    let refused = |from: &str, to: &str| {
        let source = READER.replacen(from, to, 1);
        assert_ne!(source, READER);
        contract::compile(&source).unwrap_err()
    };
    for (from, to) in [
        ("text \"Home\"", "text (visitVisible() ? \"a\" : \"b\")"),
        ("visitVisible()", "visitVisible(1)"),
        (
            "component App:\n",
            "component App:\n  state n = 0\n  action beat:\n    n = n + 1\n  task clock when visitVisible():\n    every(1000, beat)\n",
        ),
    ] {
        assert_eq!(refused(from, to).id, "type-visit-visible", "{to}");
    }
    let outside = refused("      outlet\n", "      outlet\n      Timer()\n");
    assert_eq!(outside.id, "syntax-visit-visible");
    assert!(
        outside.message.contains("`Timer` is also used outside"),
        "{outside}"
    );
}

#[test]
fn an_app_can_have_its_own_visit_visible() {
    let source = READER.replace(
        "component App:",
        "fn visitVisible() -> bool = true\n\ncomponent App:",
    );
    let plan = contract::compile(&source).unwrap();
    assert_eq!(plan.covered_slot(), None);
    assert!(contract::compile(READER).unwrap().covered_slot().is_some());
}

#[test]
fn a_preview_shows_a_visible_page() {
    let source = format!("{READER}\npreview \"Timer\":\n  Timer()\n");
    let app = Path::new("app.contract");
    let report = contract::verify_previews_path_json(app, None, Some(&source)).unwrap();
    assert_eq!(report["ok"], true, "{report}");
}

/// In its own file, the component is the first one, as the root of an app is.
#[test]
fn a_preview_in_the_file_of_a_component_shows_a_visible_page() {
    let dir = Folder::new();
    let (app, timer) = READER.split_once("component Timer:").unwrap();
    let (timer, note) = timer.split_once("component Note:").unwrap();
    let app = format!("use Timer from \"./timer.contract\"\n\n{app}component Note:{note}\npreview \"Reader\":\n  Timer()\n");
    let timer = format!("component Timer:{timer}\npreview \"Timer\":\n  Timer()\n");
    std::fs::write(dir.join("app.contract"), app).unwrap();
    std::fs::write(dir.join("timer.contract"), timer).unwrap();
    for file in ["app.contract", "timer.contract"] {
        let path = dir.join(file);
        let report = contract::verify_previews_path_json(&path, None, None).unwrap();
        assert_eq!(report["ok"], true, "{file}: {report}");
        assert_eq!(report["previews"][0]["status"], "ok", "{file}: {report}");
    }
}

#[test]
fn the_engines_own_list_gives_no_warning() {
    let source = READER.replace(
        "  resource item = loadItem(\"a\") when visitVisible() as shape string else empty()\n",
        "",
    );
    let source = source.replace("      text item\n", "");
    let plan = contract::compile(&source).unwrap();
    let warnings = contract_lower::termination::plan_warnings(&plan);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_role_in_a_timed_component_is_named() {
    let source = READER.replace("    text `${beats}`", "    text `${beats}` role=\"timer\"");
    let refused = contract::compile(&source).unwrap_err();
    assert_eq!(refused.id, "syntax-child-request-place");
    assert!(refused.message.contains("Move `role`"), "{refused}");
    let around = READER.replace(
        "      Timer()\n",
        "      row role=\"timer\":\n        Timer()\n",
    );
    contract::compile(&around).unwrap();
}

#[test]
fn a_timed_component_can_supply_the_page_element() {
    let page = |call: &str| {
        format!(
            r#"routes nav:
  home "/" Home
component App:
  view:
    main:
      outlet
component Home:
  view:
    {call}
component Clock:
  state beats = 0
  action beat:
    beats = beats + 1
  task clock mount:
    every(1000, beat)
  view:
    text `${{beats}}`
"#
        )
    };
    let direct = contract::compile(&page("Clock()")).unwrap();
    let wrapped = contract::compile(&page("column:\n      Clock()")).unwrap();
    assert_eq!(direct.nodes.len() + 1, wrapped.nodes.len());

    let nested = page("Clock():\n      Clock():\n        text \"inside\"")
        .replace("component Clock:", "component Clock:\n  slot")
        .replace(
            "    text `${beats}`",
            "    column:\n      text `${beats}`\n      children",
        );
    let file = contract_syntax::parse(&nested).unwrap();
    let expanded = contract_syntax::expand(&file).unwrap();
    assert_eq!(expanded.visit_tasks.len(), 1);
    contract::compile(&nested).unwrap();
}

const SCREEN: &str = r#"routes nav:
  reader "/" Reader
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Reader:
  state beats = 0
  action beat:
    beats = beats + 1
  task clock when visitVisible():
    every(1000, beat)
  view:
    text `${beats}`
"#;

#[test]
fn a_route_can_run_a_task_in_its_visit_but_a_child_needs_state() {
    let reader = SCREEN;
    let path = Folder::app(&[("app.contract", &reader)]);
    let (_, map) = contract::compile_path_for_verification(&path).unwrap();
    assert_eq!(map.caller_record_count(), 0);

    let (screen, timer) = reader.split_once("  task clock").unwrap();
    let timer = timer.replace("text `${beats}`", "text \"tick\"");
    let child = format!("{screen}  view:\n    column:\n      Timer(beat=beat)\ncomponent Timer(beat: action):\n  task clock{timer}");
    let error = contract::compile(&child).unwrap_err();
    assert!(!error.message.contains("outside the web"), "{error}");
    assert_eq!(error.id, "syntax-child-request-place");
    assert!(
        error.message.contains("declare a `state` in `Timer`"),
        "{error}"
    );

    for target in ["ios", "macos", "android", "linux", "windows", "web"] {
        assert_eq!(refusals(reader, target), [vec![], vec![]], "{target}");
    }
    let always = reader.replace("when visitVisible()", "mount");
    for errors in refusals(&always, "tvos") {
        assert!(errors
            .iter()
            .any(|e| e.2.contains("a task in a component on a route screen")));
    }
}

#[test]
fn a_screen_runs_a_task_without_state_or_with_scheduling_options() {
    let empty = SCREEN
        .replace("  state beats = 0\n", "")
        .replace("    beats = beats + 1", "    nav = push(nav, \"/\")")
        .replace("text `${beats}`", "text \"Reader\"");
    assert_eq!(refusals(&empty, "ios"), [vec![], vec![]]);
    let option = |option: &str| SCREEN.replace("1000, beat", &format!("1000, beat, {option}"));
    for source in [
        empty,
        option("wait=update"),
        option("wait=idle, max=500"),
        option("tolerance=50"),
    ] {
        let plan = contract::compile(&source).unwrap();
        assert_eq!((plan.root_timers(), plan.timers.len()), (0, 1), "{source}");
        for errors in refusals(&source.replace("when visitVisible()", "mount"), "tvos") {
            let said = &errors[0].2;
            for step in ["Move the task and the state that it uses to the root component, `provide` them there", "with `inject` (`contract vocab task`)"] {
                assert!(said.contains(step), "{said}");
            }
        }
    }
}

#[test]
fn visible_visits_name_the_reader_on_hosts_without_pane_measurements() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/" Home
component App:
  resource shown = exactSurface("exact.navigation") as shape Visible
  view:
    main:
      outlet
component Home:
  view:
    text "Hello"
"#;
    for target in ["ios", "macos", "web"] {
        assert_eq!(refusals(source, target), [vec![], vec![]], "{target}");
    }
    let bare = source.replace("      outlet", "      text top(nav).name");
    for target in ["ios", "macos"] {
        for errors in refusals(&bare, target) {
            assert!(errors
                .iter()
                .any(|e| e.2.contains("exact.navigation") && e.2.contains("outlet")));
        }
    }
    let text = source.replace("width: number", "width: string");
    let loose = source.replace("width: number", "width: number?, title: string?");
    for target in ["ios", "macos"] {
        for errors in refusals(&text, target) {
            assert!(errors.iter().any(|e| e.2.contains("width: number")));
        }
        assert_eq!(refusals(&loose, target), [vec![], vec![]], "{target}");
    }
    let path = Folder::app(&[("app.contract", source)]);
    for target in ["android", "linux", "windows"] {
        let errors = contract::compile_path_ported_for_target(&path, target)
            .err()
            .unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("exact.navigation") && e.span.line == 6),
            "{target}: {errors:?}"
        );
        let [mapped, saved] = refusals(source, target);
        for errors in [&mapped, &saved] {
            assert_eq!(errors.len(), 1, "{target}: {errors:?}");
            let message = &errors[0].2;
            assert!(
                message.contains("exact.navigation") && message.contains(target),
                "{message}"
            );
        }
        assert_eq!(mapped[0].1, 6);
    }
}

#[test]
fn visible_visits_need_a_keyed_root_and_a_visit_pane() {
    let source = r#"type Pane = { width: number }
type Visible = { entries: Pane[] }
routes nav:
  home "/"
component App:
  resource panes = exactSurface("exact.navigation") as shape Visible
  view:
    main:
      column navigationKey="foo"
      column navigationKey="bar"
"#;
    let keyed = source.replace("main:", "main navigationKey=`${top(nav).id}`:");
    let missing_root = source.replace(r#""foo""#, r#""0""#);
    let pane = keyed.replace(r#""foo""#, r#""0""#);
    for target in ["ios", "macos"] {
        for app in [&missing_root, &keyed] {
            for errors in refusals(app, target) {
                assert!(
                    errors
                        .iter()
                        .any(|e| e.2.contains("exact.navigation") && e.2.contains("outlet")),
                    "{target} {app}"
                );
            }
        }
        assert_eq!(refusals(&pane, target), [vec![], vec![]]);
    }
}

#[test]
fn a_visit_finds_its_timer_through_styles_lets_and_forwarding_calls() {
    let direct = SCREEN.replace(
        "component Reader:",
        "component Reader:\n  view:\n    Clock()\ncomponent Clock:",
    );
    for source in [
        direct.replace("    text", "    with style(color=\"red\"):\n      text"),
        direct.replace("text `${beats}`", "let n = beats\n    text `${n}`"),
        direct.replace(
            "    Clock()",
            "    Frame()\ncomponent Frame:\n  view:\n    Clock()",
        ),
        direct.replace(
            "    Clock()",
            "    let color = \"red\"\n    with style(color=color):\n      Clock()",
        ),
        direct
            .replace(
                "    text",
                "    Face(n=beats)\ncomponent Face(n: number):\n  view:\n    text",
            )
            .replace("${beats}", "${n}"),
    ] {
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        assert_eq!(plan.timers.len(), 1);
        let file = contract_syntax::parse(&source).unwrap();
        assert_eq!(contract_syntax::expand(&file).unwrap().visit_tasks.len(), 1);
    }
}

#[test]
fn a_childs_refusal_names_the_timer_option_and_where_to_keep_it() {
    let child = SCREEN.replace(
        "component Reader:",
        "component Reader:\n  view:\n    column:\n      Clock()\ncomponent Clock:",
    );
    for option in ["wait=idle", "tolerance=50"] {
        let source = child.replace("1000, beat", &format!("1000, beat, {option}"));
        let err = contract::compile(&source).unwrap_err();
        assert_eq!(err.id, "syntax-child-request-place");
        assert!(
            err.message.contains("root component")
                && err
                    .message
                    .contains(&format!("remove `{}=`", option.split_once('=').unwrap().0)),
            "{err}"
        );
        assert!(!err.message.contains("outside the web"));
    }
    let both = child.replace(
        "every(1000, beat)",
        "every(1000, beat, wait=idle, max=500)\n  task pulse mount:\n    every(1000, beat, tolerance=50)",
    );
    let error = contract::compile(&both).unwrap_err();
    for option in ["wait", "max", "tolerance"] {
        assert!(error.message.contains(&format!("`{option}=`")), "{error}");
    }
}

#[test]
fn the_timer_remedy_distinguishes_a_visit_mount_from_a_child_frame() {
    for declaration in [
        "mutation saved as shape string",
        "resource item = loadItem(\"a\") as shape string",
        "provide:\n    total = beats",
    ] {
        let page = SCREEN.replace(
            "component Reader:",
            &format!("component Reader:\n  view:\n    Clock()\ncomponent Clock:\n  {declaration}"),
        );
        let nested = page.replace("    Clock()", "    column:\n      Clock()");
        for (source, can_keep) in [(page, true), (nested, false)] {
            let with_option = source.replace("1000, beat", "1000, beat, tolerance=50");
            let kept = contract::compile(&with_option);
            assert_eq!(kept.is_ok(), can_keep, "{kept:?}");
            if let Err(error) = kept {
                assert_eq!(error.id, "syntax-child-request-place", "{error}");
                assert!(error.message.contains("root component"), "{error}");
                assert!(!error.message.contains("remove `tolerance=`"), "{error}");
            }
            let result = contract::compile(&source);
            if can_keep {
                assert_eq!(result.unwrap().timers.len(), 1);
            } else {
                let error = result.unwrap_err();
                assert_eq!(error.id, "syntax-child-request-place", "{error}");
                assert!(
                    error.message.contains("cannot keep a component frame"),
                    "{error}"
                );
            }
        }
    }
}

#[test]
fn a_keyed_call_outside_the_routes_runs_its_task_on_every_host() {
    let source = r#"source loadNote(id: string) -> string:
  url "https://notes.example/{id}"

component App:
  state selected = "A"
  view:
    column:
      Card(id=selected) key=selected

component Card(id: string):
  resource note = loadNote(id)
  state shown = false
  action show:
    shown = true
  task later mount:
    after(3000, show)
  view:
    text `${note}${shown}`
"#;
    let nested = source
        .replace("\n  state shown = false\n  action show:\n    shown = true\n  task later mount:\n    after(3000, show)", "")
        .replace(
            "    text `${note}${shown}`\n",
            "    column:\n      text note\n      if note != \"\":\n        Hint()\n\ncomponent Hint:\n  state shown = false\n  action show:\n    shown = true\n  task later mount:\n    after(3000, show)\n  view:\n    text `${shown}`\n",
        );
    // A screen that a provider presents stands in a loop of its own.
    let provider = SCREEN
        .replace("  reader \"/\" Reader\n", "  home \"/\" Home:\n    reader \"/reader\" Reader\n")
        .replace("component Reader:", "component Home:\n  state draft = 1\n  provide:\n    draft = draft\n  view:\n    text \"Home\"\n\ncomponent Reader:\n  inject:\n    draft: number")
        .replace("${beats}", "${beats}${draft}")
        .replace("when visitVisible()", "mount");
    for errors in refusals(&provider, "tvos") {
        let screen = |e: &(_, _, String)| e.2.contains("a task in a component on a route screen");
        assert!(errors.iter().any(screen), "{errors:?}");
    }
    // Beside the routes, a saved plan has to tell the call from a screen.
    let routed = nested
        .replace(
            "component App:",
            "routes nav:\n  home \"/\" Home\n\ncomponent App:",
        )
        .replace(
            "    column:\n      Card(",
            "    main:\n      outlet\n      Card(",
        )
        + "\ncomponent Home:\n  view:\n    text \"Home\"\n";
    let by_route = routed.replace("key=selected", "key=top(nav).id");
    // A child that no definition can keep mounts its timer in the arm around it.
    let expanded = by_route.replace(
        "component Hint:\n",
        "component Hint:\n  mutation saved as shape string\n",
    );
    assert_ne!(expanded, by_route);
    let plan = contract::compile(&expanded).unwrap();
    assert!(plan.component_uses.iter().any(|u| plan.visit_timers(u.def)));
    for source in [source, &nested, &routed, &by_route, &expanded] {
        assert_eq!(refusals(source, "tvos"), [vec![], vec![]], "{source}");
    }
}
