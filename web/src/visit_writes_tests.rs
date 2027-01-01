use super::*;

#[test]
fn credential_classification_bounds_eighteen_choices() {
    let mut source = String::from("component App\n  state draft = \"\"\n");
    for index in 0..18 {
        source.push_str(&format!("  state flag{index} = false\n"));
    }
    let alternatives = (0..18)
        .map(|index| format!(r#"(flag{index} ? "a" : "b")"#))
        .collect::<Vec<_>>()
        .join(" + ");
    source.push_str(&format!(
        r#"  action edit(value: string)
    draft = value
  view
    input autocomplete=({alternatives}) input=edit aria-label="Draft"
"#
    ));
    let raw = contract::compile(&source).unwrap();
    let (site, node) = raw
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| address_payloads::control(node))
        .unwrap();
    let start = std::time::Instant::now();
    let is_credential = field_matches::<false>(&raw, &OnceCell::new(), site, &node);
    let elapsed = start.elapsed();
    eprintln!(
        "Eighteen credential choices: {:.3} ms",
        elapsed.as_secs_f64() * 1_000.
    );
    assert!(!is_credential);
    assert!(elapsed.as_millis() < 50, "{elapsed:?} exceeds 50 ms");
}

#[test]
fn seeded_visit_graph_follows_arguments_branches_and_continuations() {
    let source = r#"
type Reply = {
  value: string,
}
source write(value: string) -> Reply:
  url "https://routes.example/write/{value}"
  method "POST"
  body json
component App:
  state draft = ""
  state viaArgument = ""
  state viaBranch = ""
  state viaReply = ""
  state viaPaste = false
  state ordinary = ""
  mutation reply as shape Reply then finish
  action edit(value: string):
    draft = value
  action record(value: string):
    viaArgument = value
    if value.length > 0 && value != "":
      viaBranch = "filled"
    ordinary = "ordinary"
  action argument:
    openURL(viaArgument)
  action inspect:
    openURL(viaBranch)
  action request:
    send reply = write(draft)
  action finish:
    viaReply = match reply { case some(answer) => answer.value, case none => "" }
  action response:
    openURL(viaReply)
  action pasted:
    viaPaste = true
  action clipboard:
    openURL(`${viaPaste}`)
  view:
    column:
      input type="password" input=edit paste=pasted aria-label="Password"
      button press=record(draft):
        text "Record"
      button press=inspect:
        text "Inspect"
      button press=request:
        text "Request"
"#;
    let read = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let mut actions: Vec<_> = addresses(&plan)
            .unwrap()
            .into_iter()
            .map(|(_, sink)| match sink {
                Sink::Command { action, .. } | Sink::Mutation { action, .. } => {
                    plan.str(plan.actions[action].name).to_owned()
                }
                _ => panic!("unexpected address sink"),
            })
            .collect();
        actions.sort();
        actions
    };
    // The branch condition, the paste event and the response carry no field value.
    assert_eq!(read(source), ["argument", "request"]);
    // A `share` for a mutation has an address as the statement has.
    for share in [
        "share(url=viaArgument)",
        "send told = share(url=viaArgument)",
    ] {
        let shared = source
            .replace(
                "  mutation reply",
                "  mutation told as shape string\n  mutation reply",
            )
            .replace("openURL(viaArgument)", share);
        assert_eq!(read(&shared), ["argument", "request"], "{share}");
    }
    let loaded = source
        .replace(
            "  mutation reply",
            "  mutation shown as shape bool\n  mutation reply",
        )
        .replace(
            "openURL(viaArgument)",
            r#"send shown = loadModel("world", "stage", viaArgument)"#,
        )
        .replace(
            "    column:\n",
            "    column:\n      canvas surface=world() width=80 height=48\n",
        );
    assert_eq!(read(&loaded), ["argument", "request"]);
    let ordinary = source.replace("send reply = write(draft)", "send reply = write(ordinary)");
    assert_eq!(read(&ordinary), ["argument"]);
    let carried = source
        .replace("viaBranch = \"filled\"", "viaBranch = value")
        .replace("openURL(viaReply)", "openURL(viaReply + draft)")
        .replace("openURL(`${viaPaste}`)", "openURL(draft)");
    assert_eq!(
        read(&carried),
        ["argument", "clipboard", "inspect", "request", "response"]
    );
}

#[test]
fn seeded_password_reaches_an_address_through_beforeinput() {
    let source = |sent: &str| {
        format!(
            r#"component App:
  state shown = ""
  action before(e: InputEvent):
    shown = {sent}
  action next:
    openURL(shown)
  view:
    column:
      input type="password" beforeinput=before aria-label="Password"
      button "Next" press=next
"#
        )
    };
    let leaks = |source: &str| {
        let plan = contract::compile(source).unwrap();
        addresses(&plan).unwrap().len()
    };
    assert_eq!(leaks(&source("e.value")), 1);
    assert_eq!(leaks(&source("\"typed\"")), 0);
}

#[test]
fn seeded_unknown_type_keeps_path_protection_without_refusing_addresses() {
    let source = r#"
routes nav
  home "/"
    item "/items/:id"
component App
  state draft = ""
  state kind = "text"
  action edit(value: string)
    draft = value
  action next
    nav = push(nav, path("item", draft))
  view
    column
      input type="text" input=edit value=draft aria-label="Draft"
      text kind
      button press=next
        text "Next"
"#;
    let mut compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let (site, node) = plan
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| node.node_type == NodeType::TextInput as u8)
        .unwrap();
    let type_binding = node
        .bindings
        .iter()
        .find(|&id| plan.binding(id).id == PropId::Type as u16)
        .unwrap();
    assert!(props::binding(&plan, site, PropId::Autocomplete).is_none());
    assert_eq!(first_sensitive_field(&plan), None);
    let unknown = plan
        .bindings
        .iter()
        .find(|binding| {
            binding.id == PropId::Text as u16
                && exact_plan::bytecode::instructions(plan.code(binding.expr))
                    .flatten()
                    .any(|op| op.op == Opcode::LoadSlot)
        })
        .unwrap()
        .expr;
    compiled.bindings.to_mut()[type_binding.0 as usize].expr = unknown;
    let plan = Plan::new(&compiled);
    assert_eq!(first_sensitive_field(&plan), Some(site));
    assert!(addresses(&plan).unwrap().is_empty());

    let known = source.replace("type=\"text\"", "type=\"password\"");
    let compiled = contract::compile(&known).unwrap();
    assert_eq!(addresses(&Plan::new(&compiled)).unwrap().len(), 1);
}

#[test]
fn action_props_carry_field_values_to_the_bound_parameter() {
    let findings = |source: &str| {
        let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
        assert_eq!(plan.component_defs.len(), 1);
        addresses(&plan).unwrap().len()
    };
    let source = r#"component App:
  state draft = ""
  state path = "home"
  action edit(value: string):
    draft = value
  action visit(prefix: string, value: string):
    openURL(prefix + value)
  view:
    column:
      input type="password" input=edit aria-label="Password"
      Link(value=draft, follow=edit)
      Link(value=path, follow=visit("https://b.example/"))
component Link(value: string, follow: action(string)):
  action submit:
    follow(value)
  view:
    button "Visit" press=submit
"#;
    assert_eq!(findings(source), 0);
    let exposed = source.replace("value=path", "value=draft");
    assert_eq!(findings(&exposed), 1);
    let both = exposed.replace("follow=edit", r#"follow=visit("https://a.example/")"#);
    assert_eq!(findings(&both), 1);
    let direct = source
        .replace("  action submit:\n    follow(value)\n", "")
        .replace("press=submit", "press=follow(value)");
    assert_eq!(findings(&direct), 0);
    assert_eq!(findings(&direct.replace("value=path", "value=draft")), 1);
    let computed = source.replace("follow(value)", r#"follow("item-" + value)"#);
    assert_eq!(findings(&computed), 0);
    assert_eq!(findings(&computed.replace("value=path", "value=draft")), 1);
}

#[test]
fn a_returned_field_value_reaches_the_receiver() {
    let source = r#"
routes nav:
  edit "/" Editor:
    pick "/pick" Picker
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Editor:
  state key = ""
  action choose(value: string):
    key = value
  action show:
    nav = push(nav, path("pick"), result=choose)
  action visit:
    openURL("https://a.example/" + key)
  view:
    button "Pick" press=show
    button "Visit" press=visit
component Picker:
  state draft = ""
  action edit(value: string):
    draft = value
  action select:
    nav = back(nav, result=draft)
  view:
    input type="password" input=edit aria-label="Password"
    button "Use" press=select
"#;
    let leaks = |source: &str| {
        addresses(&contract::compile(source).unwrap())
            .unwrap()
            .len()
    };
    assert_eq!(leaks(source), 1);
    assert_eq!(leaks(&source.replace("result=draft", "result=\"a\"")), 0);
}

#[test]
fn a_returned_field_value_stays_with_the_receivers_of_its_picker() {
    let source = r#"
routes nav:
  edit "/" Editor:
    pick "/pick/:kind" Picker
    secret "/secret" Secret
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Editor:
  state page = ""
  state key = ""
  state kind = "a"
  action choose(value: string):
    page = value
  action unlock(value: string):
    key = value
  action show:
    nav = push(nav, path("pick", kind), result=choose)
  action ask:
    nav = push(nav, path("secret"), result=unlock)
  action visit:
    openURL("https://a.example/" + page)
  view:
    button "Pick" press=show
    button "Ask" press=ask
    button "Visit" press=visit
component Picker(kind: string):
  action select:
    nav = back(nav, result="a")
  view:
    button "Use" press=select
component Secret:
  state draft = ""
  action edit(value: string):
    draft = value
  action select:
    nav = back(nav, result=draft)
  view:
    input type="password" input=edit aria-label="Password"
    button "Use" press=select
"#;
    let leaks = |edits: &[(&str, &str)]| {
        let source = edits.iter().fold(source.to_owned(), |source, (from, to)| {
            assert!(source.contains(from), "{from}");
            source.replace(from, to)
        });
        [
            contract::ComponentTier::Defs,
            contract::ComponentTier::Frames,
        ]
        .map(|tier| {
            let plan = contract::compile_at_tier(&source, tier).unwrap();
            addresses(&plan).unwrap().len()
        })
    };
    assert_eq!(leaks(&[]), [0, 0]);
    let chosen = r#"path("pick", (kind == "" ? "a" : kind))"#;
    assert_eq!(leaks(&[(r#"path("pick", kind)"#, chosen)]), [0, 0]);
    for (from, to) in [
        (
            r#"path("secret"), result=unlock"#,
            r#"path("secret"), result=choose"#,
        ),
        (r#"" + page)"#, r#"" + key)"#),
    ] {
        assert_eq!(leaks(&[(from, to)]), [1, 1], "{to}");
    }
    // The password goes to every receiver when nothing shows which page returns it (the end of an
    // animation, or no caller), and when an address outside `pages=` can open its page.
    let button = "aria-label=\"Password\"\n    button \"Use\" press=select\n";
    let field = "aria-label=\"Password\"\n";
    let back = "    nav = back(nav, result=draft)\n";
    let ending = format!("{back}  action leave:\n    motion(\"card\", then=select)\n");
    let card = "aria-label=\"Password\"\n    box id=\"card\" opacity=(draft == \"\" ? 0 : 1) transition=\"opacity 200ms\"\n    button \"Use\" press=select\n    button \"Leave\" press=leave\n";
    let pages = (
        "\"/pick/:kind\" Picker",
        "\"/pick/:kind\" render=build pages=[\"b\"] Picker",
    );
    let secret = "\"/secret\" Secret\n";
    let redirect = format!("{secret}  redirect \"/pick/a\" -> secret\n");
    let notfound = format!("{secret}  notfound Secret\n");
    assert_eq!(leaks(&[pages]), [0, 0]);
    let unsure = [
        leaks(&[(back, &ending), (button, card)]),
        leaks(&[(button, field)]),
        leaks(&[pages, (secret, &redirect)]),
        leaks(&[pages, (secret, &notfound)]),
    ];
    assert_eq!(unsure, [[1, 1]; 4]);
    // Without a page of its own, the password can return from either picker.
    let stack = "      for e in stack(nav) key=e.id:\n        if e.name == \"edit\":\n          Editor()\n        else:\n          Secret()\n";
    assert_eq!(leaks(&[("      outlet\n", stack)]), [1, 1]);
}

#[test]
fn a_button_in_supplied_children_gets_its_callers_row() {
    let source = r#"component App:
  state secret = ""
  action edit(value: string):
    secret = value
  action visit(value: string):
    openURL("https://a.example/" + value)
  view:
    column:
      input type="password" input=edit aria-label="Password"
      Link(value=secret, follow=edit)
      for item in [secret] key=item:
        Panel():
          Link(value=item, follow=visit)
          link href="https://a.example/" + item:
            text "Open"
      Panel():
        text "Ready"

component Panel:
  slot
  view:
    column:
      children

component Link(value: string, follow: action(string)):
  view:
    button "Go" press=follow(value)
"#;
    for (rows, expected) in [("[secret]", 2), (r#"["home"]"#, 0)] {
        let app = source.replace("[secret]", rows);
        let plan = contract::compile_at_tier(&app, contract::ComponentTier::Frames).unwrap();
        assert_eq!(plan.component_uses.len(), 4);
        assert_eq!(addresses(&plan).unwrap().len(), expected, "{rows}");
    }
}

#[test]
fn a_password_change_bubbles_out_of_its_slot_to_the_callers_handler() {
    let source = r#"component App:
  state secret = ""
  state path = "home"
  action edit(value: string):
    secret = value
  action changePath(value: string):
    path = value
  action visit(value: string):
    openURL("https://a.example/" + value)
  view:
    column:
      column change=changePath:
        Panel():
          input type="password" input=edit aria-label="Password"
      column change=edit:
        Panel():
          text "Ready"
      Link(value=secret, follow=edit)
      Link(value=path, follow=visit)

component Panel:
  slot
  view:
    column:
      children

component Link(value: string, follow: action(string)):
  view:
    button "Go" press=follow(value)
"#;
    let findings = |source: &str| {
        let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
        addresses(&plan).unwrap().len()
    };
    assert_eq!(findings(source), 1);
    let sibling = source.replace("change=edit", "change=changePath").replacen(
        "change=changePath",
        "change=edit",
        1,
    );
    assert_eq!(findings(&sibling), 0);
    let mirror = sibling.replace(
        r#"text "Ready""#,
        r#"input value=secret readonly=false aria-label="Copy""#,
    );
    assert_eq!(findings(&mirror), 1);
}

#[test]
fn a_change_handler_can_receive_a_value_from_another_component() {
    let source = r#"component App:
  state secret = ""
  state page = "home"
  action edit(value: string):
    secret = value
  action visit(value: string):
    openURL("https://a.example/" + value)
  view:
    column:
      input type="password" input=edit aria-label="Password"
      Panel(value=secret, follow=visit)
      Panel(value=page, follow=edit)

component Panel(value: string, follow: action(string)):
  view:
    column change=follow:
      Copy(value=value)
      Copy(value="other")

component Copy(value: string):
  view:
    column:
      input value=value readonly=false aria-label="Copy"
"#;
    for (value, expected) in [("secret", 1), ("page", 0)] {
        let app = source.replace("value=secret", &format!("value={value}"));
        let plan = contract::compile_at_tier(&app, contract::ComponentTier::Frames).unwrap();
        assert_eq!(plan.component_uses.len(), 4);
        assert_eq!(addresses(&plan).unwrap().len(), expected, "{app}");
    }
}
