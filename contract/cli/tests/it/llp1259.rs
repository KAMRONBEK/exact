//! End-to-end compiler integration tests for LLP 1259.000–1259.004.

#[test]
fn llp1259_view_match_optional_none_and_option_predicates() {
    let src = r#"component App:
  state note: string? = some("hi")
  derive has = note.isSome()
  derive empty = note.isNone()
  view:
    column:
      text (has ? "yes" : "no")
      text (empty ? "empty" : "filled")
      match note:
        some(v):
          text v
"#;
    let plan = contract::compile(src).expect("compile optional-none match and isSome/isNone");
    assert!(!plan.nodes.is_empty());

    // Non-Option receiver on isSome() fails closed in typechecker.
    let bad = "component App:\n  state x = 1\n  derive h = x.isSome()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad).is_err());
}

#[test]
fn llp1259_string_match_exhaustive_and_fail_closed() {
    let src = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "Home",
    case "about" | "info" => "Info",
    case _ => "Other",
  }
  action next:
    match tab:
      "home":
        tab = "about"
      _:
        tab = "home"
  view:
    column:
      text title
      match tab:
        "home":
          text "Welcome"
        "about" | "info":
          text "About"
        _:
          text "Fallback"
      button "Next" press=next
"#;
    contract::compile(src).expect("compile exhaustive string match across expr, stmt, and view");

    // Missing `_` fails closed with type-match-nonexhaustive (P13).
    let non_exhaustive = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "Home",
  }
  view:
    text title
"#;
    let err = contract::compile(non_exhaustive).unwrap_err();
    assert_eq!(err.id, "type-match-nonexhaustive", "{err:?}");

    // Duplicate string literal fails closed with type-match-duplicate.
    let dup = r#"component App:
  state tab = "home"
  derive title = match tab {
    case "home" => "A",
    case "home" => "B",
    case _ => "C",
  }
  view:
    text title
"#;
    let err = contract::compile(dup).unwrap_err();
    assert_eq!(err.id, "type-match-duplicate", "{err:?}");
}

/// An app whose one option `match` stands in each position a `match` can: a braced
/// expression, the end of a `fn`, an action and a view.
fn option_matches(cases: &[(&str, &str)]) -> [(&'static str, String); 4] {
    let lines = |before: &str, between: &str, after: &str| -> String {
        cases
            .iter()
            .map(|(pattern, value)| format!("{before}{pattern}{between}{value}{after}"))
            .collect()
    };
    let braced = lines("case ", " => ", ", ").replace("case /- ", "/- case ");
    [
        ("expression", format!("fn f(s: string?) -> string = match s {{ {braced}}}\ncomponent App:\n  state s: string? = none\n  view:\n    text(f(s))\n")),
        ("fn", format!("fn f(s: string?) -> string:\n  match s:\n{}\ncomponent App:\n  state s: string? = none\n  view:\n    text(f(s))\n", lines("    ", ": ", "\n"))),
        ("action", format!("component App:\n  state s: string? = none\n  state to = \"\"\n  action go:\n    match s:\n{}  view:\n    button(to, press=go)\n", lines("      ", ":\n        to = ", "\n"))),
        ("view", format!("component App:\n  state s: string? = none\n  view:\n    column:\n      match s:\n{}", lines("        ", ":\n          text(", ")\n"))),
    ]
}

#[test]
fn llp1259_option_match_reads_alike_in_every_position() {
    let (some, none, rest) = (("some(x)", "x"), ("none", "\"n\""), ("_", "\"n\""));
    let plans = |cases: &[(&str, &str)]| {
        option_matches(cases).map(|(position, src)| {
            contract::compile(&src)
                .unwrap_or_else(|e| panic!("{position} {cases:?}: {e}"))
                .encode()
        })
    };
    let written = plans(&[some, none]);
    assert_eq!(written[0], written[1], "the braced and the indented value");
    for cases in [
        &[none, some][..],
        &[some, rest],
        &[some, ("/- none", "\"off\""), none],
        &[("/- none", "\"off\""), none, some],
    ] {
        assert!(plans(cases) == written, "{cases:?}");
    }
    // `_` after `none` runs for a value, which it does not name.
    let (present, wild) = (("some(_)", "\"y\""), ("_", "\"y\""));
    assert!(plans(&[none, wild]) == plans(&[none, present]));

    for (cases, id) in [
        (
            &[some, ("some(y)", "y"), none][..],
            "syntax-duplicate-declaration",
        ),
        (&[none, none, some], "syntax-duplicate-declaration"),
        (&[rest, some], "type-match-unreachable"),
        (&[some, rest, none], "type-match-unreachable"),
        (&[some, none, rest], "type-match-unreachable"),
        (&[none], "contract-match-arms"),
        (&[some, ("Big", "\"b\"")], "syntax-expected"),
        (&[none, ("_", "_")], "type-unknown-name"),
        (&[none, ("_", "__opt_0")], "type-unknown-name"),
    ] {
        for (position, src) in option_matches(cases) {
            let e = contract::compile(&src).expect_err(position);
            assert_eq!(e.id, id, "{position} {cases:?}: {e}");
        }
    }
    // Only a view may leave `none` out, and a disabled case is left out.
    let missing = Some("contract-match-arms".to_string());
    for cases in [&[some][..], &[some, ("/- none", "\"off\"")]] {
        let ids = option_matches(cases)
            .map(|(_, src)| contract::compile(&src).err().map(|e| e.id.to_string()));
        assert_eq!(
            ids,
            [missing.clone(), missing.clone(), missing.clone(), None],
            "{cases:?}"
        );
    }
}

#[test]
fn llp1259_option_wildcard_preserves_outer_names() {
    let src = r#"type Item = { title: string? }
fn f(s: string?, __opt_0: Item) -> string = (match s { case none => none, case _ => some(__opt_0) })?.title ?? "empty"
component App:
  state s: string? = some("value")
  view:
    text(f(s, Item(title=some("ready"))))
"#;
    let plan = |src: &str| contract::compile(src).unwrap().encode();
    let wildcard = plan(src);
    assert_eq!(wildcard, plan(&src.replace("__opt_0", "outer")));
    assert_eq!(wildcard, plan(&src.replace("case _", "case some(x)")));
}

#[test]
fn llp1259_option_value_without_a_name_is_no_symbol() {
    let path = std::path::Path::new("option.contract");
    let mut session = contract::CompileSession::new();
    let mut symbols = |src: String| {
        session.set_contract_overlay(path, src);
        session.symbols_json(path, None).unwrap()
    };
    for (position, src) in option_matches(&[("none", "\"n\""), ("_", "s ?? \"y\"")]) {
        let graph = symbols(src);
        assert!(!graph.contains("\"local\""), "{position}: {graph}");
    }
    // The outer `??` and its subject start at the same `match`. Only the inner case names x.
    let graph = symbols(
        r#"component App:
  state s: string? = none
  derive label = (match s { case some(x) => some(x), case none => none }) ?? "off"
  view:
    text(label)
"#
        .into(),
    );
    let graph: serde_json::Value = serde_json::from_str(&graph).unwrap();
    for key in ["definitions", "references"] {
        let names: Vec<_> = graph[key]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "local")
            .map(|s| s["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["x"], "{key}");
    }
}

#[test]
fn llp1259_scalar_text_coercion() {
    let src = r#"routes nav:
  home "/" render=build
component App:
  state count = 42
  action inc:
    count = count + 1
  view:
    column navigationKey=top(nav).id:
      h1 count
      p count
      text count
      button count press=inc
"#;
    contract::compile(src).expect("compile number on text/h1/p/button/navigationKey");

    // Non-number scalar (bool) and compound types (list) remain refused (P13).
    let bad_bool = "component App:\n  state flag = true\n  view:\n    text flag\n";
    assert_eq!(
        contract::compile(bad_bool).unwrap_err().id,
        "lower-attr-type"
    );
    let bad_list = "component App:\n  state xs = [1, 2]\n  view:\n    text xs\n";
    assert_eq!(
        contract::compile(bad_list).unwrap_err().id,
        "lower-attr-type"
    );
}

#[test]
fn llp1259_list_helpers_bounded() {
    let src = r#"component App:
  state tags: number[8] = [1, 2]
  action add(x: number):
    tags = tags.prepend(x, 8)
  action flip(x: number):
    tags = tags.toggle(x, 8)
  view:
    column:
      text tags.length
      button "Add" press=add(3)
      button "Flip" press=flip(1)
"#;
    contract::compile(src).expect("compile bounded list prepend and toggle");

    let src = r#"component App:
  state tags: string[] = []
  derive flipped = tags.toggle("b")
  action flip(x: string):
    tags = tags.toggle(x)
  view:
    column:
      text flipped.length
      button "Flip" press=flip("a")
"#;
    contract::compile(src).expect("compile toggle without a cap");
}

#[test]
fn llp1259_control_bind_and_fail_closed() {
    let src = r#"component App:
  state name = ""
  state bio = ""
  state done = false
  state switched = false
  state level = 5
  state kind = "a"
  state day = "2026-12-11"
  view:
    column:
      input type="text" bind=name aria-label="Name"
      textarea bind=bio aria-label="Bio"
      input type="checkbox" bind=done aria-label="Done"
      input type="checkbox" switch bind=switched aria-label="Switch"
      input type="range" min=0 max=10 bind=level aria-label="Level"
      select bind=kind aria-label="Kind":
        option value="a" "A"
        option value="b" "B"
      input type="date" bind=day aria-label="Day"
"#;
    contract::compile(src).expect("compile bind= across admitted control types");

    let list = r#"component App:
  state selected: string[]? = none
  view:
    list virtualized=true bind=selected height=100:
      for id in ["A", "B"] key=id:
        row height=44:
          text id
"#;
    contract::compile(list).unwrap();
    // One optional key selects one row.
    contract::compile(&list.replace("string[]?", "string?")).unwrap();
    // An ID names a row, but not a row of another entity.
    let ids = format!("type Deck = {{ id: Id<Deck> }}\ntype Card = {{ id: Id<Card> }}\n{list}")
        .replace("  view:", "  state decks: Deck[] = []\n  view:")
        .replace("id in [\"A\", \"B\"] key=id", "d in decks key=d.id")
        .replace("text id", "text \"Deck\"");
    for ty in ["Id<Deck>?", "Id<Deck>[]?"] {
        contract::compile(&ids.replace("string[]?", ty)).expect(ty);
    }
    assert!(contract::compile(&ids.replace("string[]?", "Id<Card>?")).is_err());
    for (ty, words) in [
        ("string[][]?", "key type"),
        ("number?", "key type"),
        ("string", "an optional row key"),
    ] {
        let first = if ty.ends_with('?') { "none" } else { "\"A\"" };
        let bad = list.replace("string[]? = none", &format!("{ty} = {first}"));
        let error = contract::compile(&bad).err().expect(ty).message;
        assert!(error.contains(words), "{ty}: {error}");
    }
    for bad in [
        list.replace("string[]?", "number[]?"),
        list.replace("virtualized=true ", ""),
        list.replace("row height", "row aria-selected=true height"),
        list.replace("bind=selected", "bind=selected change=toggle"),
    ] {
        assert!(contract::compile(&bad).is_err(), "{bad}");
    }

    // Negative fail-closed cases (P13).
    for bad in [
        // Non-control tag
        "component App:\n  state s = \"\"\n  view:\n    text \"hi\" bind=s\n",
        // Non-state target (derive)
        "component App:\n  derive d = \"hi\"\n  view:\n    input type=\"text\" bind=d aria-label=\"D\"\n",
        // Conflicting explicit value=
        "component App:\n  state s = \"\"\n  view:\n    input type=\"text\" bind=s value=s aria-label=\"S\"\n",
        // Unsupported input type="radio" / "file" / "number"
        "component App:\n  state s = \"\"\n  view:\n    input type=\"radio\" bind=s aria-label=\"R\"\n",
        "component App:\n  state s = \"\"\n  view:\n    input type=\"file\" bind=s aria-label=\"F\"\n",
        "component App:\n  state n = 0\n  view:\n    input type=\"number\" bind=n aria-label=\"N\"\n",
    ] {
        assert!(contract::compile(bad).is_err(), "must fail closed: {bad}");
    }
}

const DECKS: &str = r#"type Deck = { id: Id<Deck>, name: string }
type Card = { id: Id<Card> }
component App:
  state deck = parseId<Deck>("a")
  state decks: Deck[] = [Deck(id=parseId<Deck>("a"), name="Inbox")]
  state card: Card? = some(Card(id=parseId<Card>("c")))
  state spare: Id<Deck>? = none
  state more = true
  action choose(value: Id<Deck>):
    deck = value
  view:
    select value=deck change=choose aria-label="Deck":
      option "Travel" value=parseId<Deck>("b")
      for d in decks key=d.id:
        option d.name value=d.id
      if more:
        option "More" value=parseId<Deck>("m")
      match spare:
        some(id):
          option "Spare" value=id
"#;

#[test]
fn a_select_checks_one_entity_id_from_value_to_handler() {
    let string = DECKS
        .replace("parseId<Deck>(", "(")
        .replace("Id<Deck>", "string");
    let plan = contract::compile(DECKS).unwrap();
    // The ID is a compile-time type: the plan is the one that strings make.
    assert_eq!(
        plan.encode().len(),
        contract::compile(&string).unwrap().encode().len()
    );
    let bound = "value=deck change=choose";
    for source in [
        DECKS.replace(bound, "bind=deck"),
        DECKS.replace(bound, "value=deck input=choose"),
        DECKS.replace("choose(value: Id<Deck>)", "choose(value)"),
        DECKS
            .replace(
                "choose(value: Id<Deck>)",
                "choose(value: Id<Deck>, event: InputEvent)",
            )
            .replace("deck = value", "deck = parseId<Deck>(event.value)"),
        // A number-carried ID is printed where it meets the string-carried choice.
        DECKS.replace("parseId<Deck>(\"b\")", "parseId<Deck, number>(2)"),
        DECKS.replace("value=deck", "value=parseId<Deck, number>(2)"),
    ] {
        contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    }
}

#[test]
fn a_select_refuses_what_is_not_its_entity_id_where_it_stands() {
    let card = "parseId<Card>(\"x\")";
    let refuse = |from: &str, to: &str, id: &str, at: &str| {
        for source in [
            DECKS.to_string(),
            DECKS.replace("value=deck change=choose", "bind=deck"),
        ] {
            if !source.contains(at) {
                continue;
            }
            let source = source.replace(from, to);
            let errors = contract::compile(&source).err().expect(to);
            assert_eq!(errors.id, id, "{to}: {errors}");
            let line = source.lines().nth(errors.span.line as usize - 1).unwrap();
            assert!(line.contains(at), "{to}: {errors}\n{line}");
        }
    };
    let travel = "parseId<Deck>(\"b\")";
    refuse(travel, card, "type-id-mismatch", "Travel");
    refuse(travel, "\"b\"", "type-id-raw", "Travel");
    refuse(&format!(" value={travel}"), "", "type-id-raw", "Travel");
    refuse(
        "option d.name value=d.id",
        &format!("option d.name value={card}"),
        "type-id-mismatch",
        "d.name",
    );
    refuse("parseId<Deck>(\"m\")", card, "type-id-mismatch", "More");
    refuse(
        "state spare: Id<Deck>?",
        "state spare: Id<Card>?",
        "type-id-mismatch",
        "Spare",
    );
    for params in [
        "(value: Id<Card>)",
        "(value: string)",
        "(value: Id<Deck, number>)",
        "",
    ] {
        refuse(
            "choose(value: Id<Deck>):\n    deck = value",
            &format!("choose{params}:\n    more = false"),
            "type-handler-payload",
            "change=choose",
        );
    }
    let none = DECKS.replace(
        "choose(value: Id<Deck>):\n    deck = value",
        "choose:\n    more = false",
    );
    let e = contract::compile(&none).err().unwrap();
    assert!(e.message.contains("optionally `event: InputEvent`"), "{e}");
    // Without an ID as its value a `select` still takes strings alone.
    refuse(
        "value=deck",
        "value=formatId(deck)",
        "type-handler-payload",
        "change=choose",
    );
    let plain = DECKS.replace("value=deck", "value=formatId(deck)").replace(
        "choose(value: Id<Deck>):\n    deck = value",
        "choose(value: string):\n    more = false",
    );
    let e = contract::compile(&plain).err().unwrap();
    assert_eq!(e.id, "type-id-raw", "{e}");
    assert!(e.message.contains("formatId"), "{e}");
}

/// `picked` has no type until `init`'s handler, below the `select`, gives it one.
const LATE: &str = r#"type Deck = { id: Id<Deck> }
type Card = { id: Id<Card> }
type Shelf = { name: string, decks: Deck[] }
component App:
  state deck = parseId<Deck>("a")
  state picked = none
  state shelves: Shelf[] = [Shelf(name="s", decks=[Deck(id=parseId<Deck>("a"))])]
  action init(shelf):
    picked = some(shelf)
  action choose(value):
    deck = value
  view:
    column:
      match picked:
        some(shelf):
          for d in shelf.decks key=d.id:
            select value=d.id change=choose aria-label="Deck":
              option "A" value=parseId<Deck>("a")
      for shelf in shelves key=shelf.name:
        button "Go" press=init(shelf)
"#;

#[test]
fn a_select_whose_value_is_typed_late_checks_the_same_ids() {
    let bound = LATE
        .replace("value=d.id change=choose", "bind=deck")
        .replace("  action choose(value):\n    deck = value\n", "");
    let string = bound
        .replace("parseId<Deck>(\"a\")", "\"a\"")
        .replace("Id<Deck>", "string");
    // The value itself, and not only the list around it, can come late.
    let value = r#"type Deck = { id: Id<Deck> }
type Card = { id: Id<Card> }
component App:
  state deck = parseId<Deck>("a")
  state picked = none
  action init(id):
    picked = some(id)
  action choose(value):
    deck = value
  view:
    column:
      match picked:
        some(id):
          select value=id change=choose aria-label="Deck":
            option "A" value=parseId<Deck>("a")
      button "Go" press=init(parseId<Deck>("a"))
"#;
    for source in [LATE, &bound, &string, value] {
        contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
        if source == string {
            continue;
        }
        let card = source.replace("\"A\" value=parseId<Deck>", "\"A\" value=parseId<Card>");
        let e = contract::compile(&card).err().expect(&card);
        assert_eq!(e.id, "type-id-mismatch", "{e}");
    }
    for source in [LATE, value] {
        for ty in ["string", "Id<Card>"] {
            let typed = source.replace("choose(value)", &format!("choose(value: {ty})"));
            let typed = typed.replace("deck = value", "deck = parseId<Deck>(\"b\")");
            let e = contract::compile(&typed).err().expect(&typed);
            assert_eq!(e.id, "type-handler-payload", "{e}");
            assert!(
                e.message.contains("declare `value: Id<Deck, string>`"),
                "{e}"
            );
        }
    }
    // One late `select` can type the value of the next.
    let chain = value
        .replace(
            "state picked = none",
            "state picked = none\n  state next = none",
        )
        .replace("deck = value", "next = some(value)")
        .replace(
            "      button",
            r#"      match next:
        some(id):
          select value=id change=last aria-label="Next":
            option "A" value=parseId<Deck>("a")
      button"#,
        );
    let last = |ty| {
        chain.replace(
            "  view:",
            &format!("  action last(value: {ty}):\n    picked = none\n  view:"),
        )
    };
    contract::compile(&last("Id<Deck>")).unwrap_or_else(|e| panic!("{e}"));
    let e = contract::compile(&last("string")).err().unwrap();
    assert_eq!(e.id, "type-handler-payload", "{e}");
    // A setter that nobody wrote is not what a missing name's refusal is about.
    let missing = bound.replace("in shelf.decks", "in missing");
    let e = contract::compile(&missing).err().unwrap();
    assert_eq!(e.id, "type-unknown-name", "{e}");
}

#[test]
fn a_select_binds_a_record_field_and_shares_a_string_setter() {
    let field = r#"type Deck = { id: Id<Deck> }
type Card = { id: Id<Card> }
type Draft = { deck: Id<Deck>, title: string }
component App:
  state draft = Draft(deck=parseId<Deck>("a"), title="t")
  view:
    select bind=draft.deck aria-label="Deck":
      option "Travel" value=parseId<Deck>("b")
"#;
    contract::compile(field).unwrap_or_else(|e| panic!("{e}"));
    let e = contract::compile(&field.replace("value=parseId<Deck>", "value=parseId<Card>"));
    assert_eq!(e.err().unwrap().id, "type-id-mismatch");

    let both = r#"component App:
  state s = "a"
  view:
    column:
      input bind=s aria-label="Name"
      select bind=s aria-label="Choice":
        option "A" value="a"
"#;
    assert_eq!(contract::compile(both).unwrap().actions.len(), 1);
    // An ID cannot share the text control's string setter.
    let id = both.replace("\"a\"", "parseId<Deck>(\"a\")");
    let e = contract::compile(&format!("type Deck = {{ id: Id<Deck> }}\n{id}"));
    let e = e.err().unwrap();
    assert_eq!(e.id, "type-handler-payload", "{e}");
    assert!(
        e.message.contains("the setter that `bind=` supplies"),
        "{e}"
    );
}

#[test]
fn a_select_checks_ids_across_components() {
    let source = r#"type Deck = { id: Id<Deck> }
type Card = { id: Id<Card> }
component App:
  state deck = parseId<Deck>("a")
  view:
    column:
      Picker(bind=deck):
        Choice(id=parseId<Deck>("b"))
component Picker:
  slot
  props:
    value: Id<Deck>
    edit: action(Id<Deck>)
  bind value = edit
  view:
    select value=value change=edit aria-label="Deck":
      children
component Choice:
  props:
    id: Id<Deck>
  view:
    option "Travel" value=id
"#;
    contract::compile(source).unwrap_or_else(|e| panic!("{e}"));
    let wrong = source
        .replace("    id: Id<Deck>\n", "    id: Id<Card>\n")
        .replace("Choice(id=parseId<Deck>", "Choice(id=parseId<Card>");
    let e = contract::compile(&wrong).err().unwrap();
    assert_eq!(e.id, "type-id-mismatch", "{e}");
    let wrong = source
        .replace("value: Id<Deck>\n", "value: string\n")
        .replace("edit: action(Id<Deck>)", "edit: action(string)")
        .replace("select value=value", "select value=parseId<Deck>(value)")
        .replace("state deck = parseId<Deck>(\"a\")", "state deck = \"a\"");
    let e = contract::compile(&wrong).err().unwrap();
    assert_eq!(e.id, "type-handler-payload", "{e}");
}

#[test]
fn llp1259_builtin_host_shapes() {
    let src = r#"component App:
  resource clock = exactTime()
  resource acct = exactAccount()
  view:
    column:
      text clock.timeZone
      text clock.utcOffset
      text acct.state
"#;
    contract::compile(src).expect("compile exactTime() and exactAccount() without as shape");

    // A plan carries the direction only for an app that reads it.
    for (view, present) in [("clock.timeZone", false), ("clock.direction", true)] {
        let plan = contract::compile(&src.replace("clock.timeZone", view)).unwrap();
        let clock = &plan.resources[0];
        assert_eq!(plan.field_index(clock.ty, "direction").is_some(), present);
        assert!(plan.field_index(clock.ty, "firstDayOfWeek").is_none());
    }

    // User-shadowed ExactTime still compiles cleanly.
    let shadowed = r#"type ExactTime = { epochAtZero: number }
component App:
  resource clock = exactTime()
  view:
    text clock.epochAtZero
"#;
    contract::compile(shadowed).expect("compile user-shadowed ExactTime");

    // Omitting `as shape` on exactViewport() and external sources remains refused (P9/P13).
    let bad_vp = "component App:\n  resource vp = exactViewport()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad_vp).is_err());
    let bad_ext = "component App:\n  resource items = fetchItems()\n  view:\n    text \"x\"\n";
    assert!(contract::compile(bad_ext).is_err());
}

const BOUND_LIST: &str = r#"component App:
  state selected: number[] = []
  view:
    column:
      list virtualized=true bind=selected height=120:
        for i in [0, 1, 2] key=i:
          button "Select" height=40
"#;

#[test]
fn list_selection_host_support() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, BOUND_LIST).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for (plan, map) in [(&plan, Some(&map)), (&saved, None)] {
        contract::check_plan_target(plan, "macos", map, path).unwrap();
        contract::check_plan_target(plan, "ios", map, path).unwrap();
        for target in ["android", "linux", "windows", "web"] {
            let Err(errors) = contract::check_plan_target(plan, target, map, path) else {
                panic!("{target}, mapped = {}", map.is_some())
            };
            let [error] = errors.as_slice() else {
                panic!("{errors:?}")
            };
            assert!(
                error.message.contains("Remove `bind`") && error.message.contains(target),
                "{error:?}"
            );
            if map.is_some() {
                assert_eq!(error.span.line, 5);
            }
        }
    }
}

#[test]
fn list_selection_and_split_read_both_report_their_refusals() {
    let source = format!(
        r#"routes nav:
  home "/" split Home empty=Leaf:
    leaf "/item" Leaf
{}component Home:
  view:
    text (splitCollapsed(nav, "home") ? "List" : "Shortcuts")
component Leaf:
  view:
    text "Leaf"
"#,
        BOUND_LIST.replace("    column:", "    column:\n      outlet")
    );
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
    for (target, refused) in [
        ("android", &["route-split-target", "lower-attr-tag"][..]),
        ("web", &["lower-attr-tag"]),
    ] {
        let errors = contract::check_plan_target(&plan, target, Some(&map), path).unwrap_err();
        let ids = errors.iter().map(|e| e.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids, refused, "{target}");
    }
}

#[test]
fn a_list_selects_into_a_state_of_its_own_component() {
    let child = BOUND_LIST.replace("component App", "component Child");
    let parent = "component App:\n  state visible = true\n  view:\n    column:\n";
    for uses in [
        "      if visible:\n        Child()\n",
        "      Child()\n      Child()\n",
    ] {
        contract::compile(&format!("{parent}{uses}{child}")).unwrap();
    }
    let list = BOUND_LIST.split_once("    column:\n").unwrap().1;
    for (source, refusal) in [
        (
            format!("{BOUND_LIST}{list}"),
            "Give each list its own state for `bind`.",
        ),
        (
            format!("{parent}      Child(visible)\n{child}")
                .replace("Child:", "Child(selected: bool):")
                .replace("  state selected: number[] = []\n", ""),
            "List `bind` needs a state of this component. A field of that state cannot hold the selection",
        ),
    ] {
        let error = contract::compile(&source).err().expect(refusal);
        assert_eq!(error.message, refusal);
    }
}

#[test]
fn list_selection_requires_the_key_vocabulary() {
    let source = format!(
        "enum Key = *\"x\" | \"y\"\nenum Other = *\"z\" | \"y\"\n{}",
        BOUND_LIST
            .replace("number[]", "Key[]")
            .replace("[0, 1, 2]", "items")
            .replace("  view:", "  state items: Key[] = [\"x\"]\n  view:")
    );
    contract::compile(&source).unwrap();
    for ty in ["string", "Other"] {
        let src = source.replace(
            "items: Key[] = [\"x\"]",
            &format!("items: {ty}[] = [\"z\"]"),
        );
        let errors = contract::compile(&src)
            .err()
            .unwrap_or_else(|| panic!("accepted {ty}"));
        assert!(errors.message.contains("key type"), "{errors:?}");
    }
}

mod dialogs;

const LIST_MENU: &str = r#"component App:
  state selected: string[] = []
  state on = true
  state saved = ""
  action archive(e: ListActionEvent):
    saved = e.keys.join(",")
  view:
    column:
      list id="words" virtualized=true bind=selected contextPopover="actions" height=120:
        for key in ["A", "B"] key=key:
          row height=40:
            text key
      column role="menu" id="actions" popover="auto":
        button "Archive" press=archive -exact-menu="edit"
"#;

#[test]
fn list_menu_binds_the_opening_separately_from_selection() {
    let bind = |menu: &str| {
        menu.replace("  state on", "  state targets: string[] = []\n  state on")
            .replace("column role=", "column bind=targets role=")
            .replace(" -exact-menu=\"edit\"", "")
    };
    let button = r#"button "Archive" press=archive"#;
    let item = "button `Archive ${targets.length}` disabled=(targets.length == 0) press=archive";
    let menu = bind(LIST_MENU);
    let source = menu.replace(button, item);
    let shared = format!("{item}\n        button \"Delete\" press=archive -exact-menu=\"edit\" aria-keyshortcuts=\"Meta+D\"");
    let plan = contract::compile(&menu.replace(button, &shared)).unwrap();
    for host in ["macos", "ios"] {
        contract::check_plan_target(&plan, host, None, std::path::Path::new("app.contract"))
            .unwrap();
    }
    let edit = format!("{button} -exact-menu=\"edit\"");
    let gated = menu.replace("  state on", "  derive count = targets.length\n  state on");
    let indirect = menu.replace(
        "      column bind=",
        "      let count = targets.length\n      column bind=",
    );
    let wrapped = |guard: &str| {
        menu.replace(
            "      column bind=",
            &format!("      {guard}:\n        column bind="),
        )
        .replace(button, &format!("  {edit}"))
    };
    let opener = |attrs: &str| {
        source.replace(
            "      list id=",
            &format!("      button \"More\" {attrs} -exact-menu=\"view\"\n      list id="),
        )
    };
    contract::compile(&opener(r#"commandfor="actions" command="hide-popover""#)).unwrap();
    contract::compile(&opener(r#"popovertarget=(on ? "sort" : "view")"#)).unwrap();
    let swipe = bind(&shared_swipe()).replace("disabled=on", "disabled=(targets.length > 1)");
    let (list, actions) = source.split_once("      column bind=").unwrap();
    let panel = list
        .split_once("  view:")
        .unwrap()
        .0
        .replace("component App:", "component Panel:");
    let separate = format!("{list}      if on:\n        Panel()\n{panel}  view:\n    column:\n      column bind={actions}");
    let second = source
        .split_once("    column:\n")
        .unwrap()
        .1
        .replace("actions", "other")
        .replace("words", "notes")
        .replace("bind=selected", "bind=noted");
    let two = source.replace("  state on", "  state noted: string[] = []\n  state on") + &second;
    for (bad, reason) in [
        (menu.replace(button, &format!("{item} -exact-menu=\"edit\"")), "-exact-menu"),
        (menu.replace(button, &format!("{item} aria-keyshortcuts=\"Meta+G\"")), "aria-keyshortcuts"),
        (menu.replace(button, &format!("{item} aria-hidden=false")), "aria-hidden"),
        (gated.replace(button, &format!("if count > 0:\n          {edit}")), "-exact-menu"),
        (indirect.replace(button, &format!("{edit} disabled=(count == 0)")), "-exact-menu"),
        (source.replace("      list id=", "      button \"More\" popovertarget=\"actions\" -exact-menu=\"view\"\n      list id="), "popovertarget"),
        (opener(r#"commandfor="actions" command="show-popover""#), "commandfor"),
        (opener(r#"commandfor="actions" command="toggle-popover""#), "commandfor"),
        (opener(r#"commandfor=(on ? "actions" : "sort") command="show-popover""#), "commandfor"),
        (opener(r#"popovertarget=(on ? "sort" : "actions")"#), "popovertarget"),
        (opener("popovertarget=saved"), "popovertarget"),
        (opener(r#"commandfor="actions" command=(on ? "hide-popover" : "show-popover")"#), "commandfor"),
        (opener(r#"popovertarget="actions" popovertargetaction=(on ? "hide" : "show")"#), "popovertarget"),
        (wrapped(r#"column display=(targets.length > 0 ? "flex" : "none")"#), "-exact-menu"),
        (wrapped("column aria-hidden=(targets.length == 0)"), "-exact-menu"),
        (wrapped("column inert=(targets.length == 0)"), "-exact-menu"),
        (wrapped("fieldset disabled=(targets.length == 0)"), "-exact-menu"),
        (wrapped("if targets.length == 1"), "-exact-menu"),
        (swipe, "SwipeActions"),
        (
            source.replace("bind=targets", "bind=selected"),
            "separate states",
        ),
        (source.replace("bind=targets", "bind=on"), "string[]"),
        (
            source.replace("contextPopover=\"actions\"", ""),
            "contextPopover",
        ),
        (
            source.replace("targets: string[]", "targets: string[4]"),
            "string[]",
        ),
        (
            source.replace("targets: string[] = []", "targets: string[] = [] persist"),
            "persist",
        ),
        (
            source.replace("targets: string[] = []", "targets: string[] = [] restore"),
            "restore",
        ),
        (source.replace("press=archive", ""), "ListActionEvent"),
        (two, "own"),
        (separate, "cannot reach"),
    ] {
        let error = contract::compile(&bad).err().expect(reason);
        assert!(
            error.message.contains("bind") && error.message.contains(reason),
            "{error}"
        );
    }
}

#[test]
fn list_menu_selection_on_apple_hosts() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, LIST_MENU).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for (plan, map) in [(&plan, Some(&map)), (&saved, None)] {
        contract::check_plan_target(plan, "macos", map, path).unwrap();
        contract::check_plan_target(plan, "ios", map, path).unwrap();
        let errors = contract::check_plan_target(plan, "web", map, path).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.message.contains("List `bind` is unavailable on `web`"))
            .unwrap_or_else(|| panic!("{errors:?}"));
        assert!(map.is_none() || error.span.line == 9, "{error:?}");
    }
}

/// A button takes the keys of the list, or the compiler names the place for it.
#[test]
fn a_list_menu_takes_its_button_or_refuses_it_by_name() {
    let button = "button \"Archive\" press=archive -exact-menu=\"edit\"";
    let at = |place: &str| LIST_MENU.replace(button, &place.replace("BUTTON", button));
    // Each copy of a component has its own list and menu.
    let two = LIST_MENU
        .replace("component App:", "component App:\n  view:\n    column:\n      Pane(name=\"a\")\n      Pane(name=\"b\")\ncomponent Pane(name: string):")
        .replace("contextPopover=\"actions\"", "contextPopover=name")
        .replace("id=\"actions\"", "id=name");
    let accepted = [
        at("column role=\"group\":\n          BUTTON"),
        at("row:\n          BUTTON"),
        at("if on:\n          BUTTON"),
        at("if on:\n          text \"On\"\n        else:\n          column role=\"group\":\n            BUTTON"),
        two.replace("name=\"b\"", "name=\"a\""),
        two,
        LIST_MENU.replace(button, "Item(name=\"A\", done=archive)\n        Item(name=\"B\", done=archive)")
            + "component Item(name: string, done: action(ListActionEvent)):\n  view:\n    button name press=done -exact-menu=\"edit\"\n",
    ];
    for source in accepted {
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        assert!(exact_core_plan::lists::uses_menu(&plan), "{source}");
        let takes = |n| exact_core_plan::lists::takes_menu_keys(&plan, &n);
        let buttons = 1 + usize::from(source.contains("Pane(") || source.contains("Item("));
        assert_eq!(
            plan.nodes.iter().filter(|n| takes(*n)).count(),
            buttons,
            "{source}"
        );
    }
    let place = "in the `role=\"menu\"` that a `list` with `bind` names in `contextPopover`";
    let shared = LIST_MENU.replace("  state on", "  state other: string[] = []\n  state on")
        + r#"      list virtualized=true bind=other contextPopover="actions" height=120:
        for key in ["C", "D"] key=key:
          row height=40:
            text key
"#;
    let refused = [
        (LIST_MENU.replace(" bind=selected", ""), place),
        (LIST_MENU.replace("contextPopover=\"actions\" ", ""), place),
        (at("text \"None\"\n      column role=\"menu\" id=\"other\" popover=\"auto\":\n        BUTTON"), place),
        (LIST_MENU.replace(" virtualized=true", ""), "List `bind` requires `virtualized=true`"),
        (shared, "Two lists name this menu"),
    ];
    for (source, expected) in refused {
        let error = contract::compile(&source).unwrap_err();
        assert!(error.message.contains(expected), "{source}\n{error:?}");
    }
}

fn shared_swipe() -> String {
    LIST_MENU
        .replace(
            "button \"Archive\"",
            "button \"Archive\" id=\"archive\" disabled=on",
        )
        .replace(
            "row height=40:",
            r#"scroll height=40 swipeContent="body" swipeTrailing=SwipeActions(ids=["archive"]):
            row id="body" width="100%" flex-shrink=0 height=40:"#,
        )
        // The menu reads the boolean state even when the row key has the same name.
        .replace("for key in", "for on in")
        .replace("key=key", "key=on")
        .replace("            text key", "              text on")
}

#[test]
fn a_swipe_uses_its_lists_menu_button_with_the_row_key() {
    let source = shared_swipe();
    for full in [false, true] {
        let app = source.replace("])", &format!("], allowsFullSwipe={full})"));
        let plan = contract::compile(&app).unwrap();
        let groups: Vec<_> = plan
            .bindings
            .iter()
            .filter_map(|b| exact_core_plan::swipes::swipe_group(&plan, &b))
            .map(exact_core_plan::swipes::presses_at_full_swipe)
            .collect();
        assert_eq!(groups, [full]);
        let presses: Vec<_> = plan
            .nodes
            .iter()
            .filter(|node| {
                node.handlers.iter().any(|h| {
                    let handler = plan.handler(h);
                    plan.str(plan.action(handler.action).name) == "archive"
                })
            })
            .collect();
        assert_eq!(presses.len(), 2);
        use exact_core_plan::BindingKey;
        for button in &presses {
            let hidden = exact_core_plan::node_bindings(&plan, button)
                .any(|b| b.is_prop(exact_kernel_style::PropId::AccessibilityElementsHidden));
            assert_eq!(
                hidden,
                !exact_core_plan::lists::takes_menu_keys(&plan, button)
            );
            let disabled = exact_core_plan::node_bindings(&plan, button)
                .find(|b| b.is_prop(exact_kernel_style::PropId::Disabled))
                .unwrap();
            let code = plan.code_at(disabled.expr);
            let load = exact_plan::bytecode::direct(&code, exact_plan::Opcode::LoadSlot).unwrap();
            let slot = plan.slot(exact_plan::SlotsId(load));
            assert_eq!(plan.str(slot.name), "on");
        }
        assert_eq!(
            presses
                .iter()
                .filter(|n| exact_core_plan::lists::takes_menu_keys(&plan, n))
                .count(),
            1
        );
    }
    for bad in [
        source.replace("ids=[\"archive\"]", "ids=[\"other\"]"),
        source.replace("ids=[\"archive\"]", "ids=[\"archive\", \"archive\"]"),
        source.replace("button \"Archive\"", "if on:\n          button \"Archive\""),
        source.replace("disabled=on", "disabled=on width=44"),
    ] {
        let error = contract::compile(&bad).unwrap_err();
        assert!(error.message.contains("SwipeActions"), "{bad}\n{error}");
    }
}

#[test]
fn a_swipe_can_share_a_component_prop() {
    use exact_core_plan::BindingKey;
    let mail = shared_swipe()
        .replace("component App:", "component Mail:\n  props:\n    on: bool")
        .replace("  state on = true\n", "");
    let app = format!("component App:\n  state flag = true\n  view:\n    Mail(on=flag)\n\n{mail}");
    let plan = contract::compile(&app).unwrap();
    let disabled: Vec<_> = plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(exact_kernel_style::PropId::Disabled))
        .map(|b| plan.code_at(b.expr).to_vec())
        .collect();
    assert_eq!(disabled.len(), 2);
    assert_eq!(disabled[0], disabled[1]);
}

#[test]
fn a_swipe_refuses_menu_locals_by_their_written_names() {
    let source = shared_swipe();
    let (list, _) = source.split_once("      column role=").unwrap();
    let menu = r#"column role="menu" id="actions" popover="auto":"#;
    let button = r#"button "Archive" id="archive" press=archive"#;
    for (wrapper, depth, attr, name) in [
        ("column:\n        let flag = on", 8, "disabled=flag", "flag"),
        (
            "match some(on):\n        some(flag):",
            10,
            "destructive=flag",
            "flag",
        ),
        // Both loops bind the same name. Each would load a different item.
        ("for on in [\"other\"] key=on:", 8, "aria-label=on", "on"),
    ] {
        let pad = " ".repeat(depth);
        let app = format!("{list}      {wrapper}\n{pad}{menu}\n{pad}  {button} {attr}\n");
        let error = contract::compile(&app).unwrap_err();
        assert!(
            error.message.contains("SwipeActions")
                && error.message.contains(&format!("`{name}`"))
                && !error.message.contains("#view"),
            "{app}\n{error}"
        );
    }
    let inner = format!(
        r#"{list}      {menu}
        let label = "Archive"
        button id="archive" press=archive:
          text label
"#
    );
    let error = contract::compile(&inner).unwrap_err();
    assert!(
        error.message.contains("`label`") && !error.message.contains("#view"),
        "{error}"
    );
}

#[test]
fn a_swipe_refuses_to_bypass_a_menu_fieldset() {
    let source = shared_swipe()
        .replace(
            "      column role=",
            "      fieldset disabled=on:\n        column role=",
        )
        .replace("        button", "          button")
        .replace(" disabled=on press", " press");
    let error = contract::compile(&source).unwrap_err();
    assert!(
        error.message.contains("SwipeActions") && error.message.contains("fieldset"),
        "{error}"
    );
}

#[test]
fn both_swipe_edges_keep_their_handlers_and_destructive_colours() {
    use exact_core_plan::{node_bindings, BindingKey};
    use exact_kernel_style::StyleId;
    let source = shared_swipe()
        .replace(
            "  view:",
            "  action pin(e: ListActionEvent):\n    saved = e.keys.join(\";\")\n  view:",
        )
        .replace(
            "button \"Archive\"",
            "button \"Pin\" id=\"pin\" press=pin\n        button \"Delete\"",
        )
        .replace(
            "swipeTrailing=",
            "swipeLeading=SwipeActions(ids=[\"pin\"]) swipeTrailing=",
        );
    for condition in ["true", "on", "false"] {
        let app = source.replace("disabled=on", &format!("destructive={condition}"));
        let plan = contract::compile(&app).unwrap();
        let mut actions = Vec::new();
        for node in plan
            .nodes
            .iter()
            .filter(|n| !exact_core_plan::lists::takes_menu_keys(&plan, n))
        {
            for h in node.handlers.iter() {
                let name = plan.str(plan.action(plan.handler(h).action).name);
                if !matches!(name, "archive" | "pin") {
                    continue;
                }
                actions.push((node.order, name));
                if condition == "false" {
                    assert!(
                        !node_bindings(&plan, &node).any(|b| b.is_style(StyleId::TextColor)),
                        "{name}"
                    );
                }
                let red = name == "archive" && condition != "false";
                for (style, role) in [
                    (StyleId::BackgroundColor, "-exact-system-red"),
                    (StyleId::TextColor, "-exact-swipe-delete-color"),
                ] {
                    let has_role = node_bindings(&plan, &node)
                        .filter(|b| b.is_style(style))
                        .any(|b| {
                            exact_plan::bytecode::instructions(&plan.code_at(b.expr))
                                .flatten()
                                .any(|i| {
                                    i.op == exact_plan::Opcode::Str
                                        && plan.str(exact_plan::StrId(i.args[0] as u32)) == role
                                })
                        });
                    assert_eq!(has_role, red, "{condition}, {name}, {role}");
                }
            }
        }
        assert_eq!(actions, [(0, "pin"), (2, "archive")]);
    }
    let error =
        contract::compile(&source.replace("ids=[\"pin\"]", "ids=[\"archive\"]")).unwrap_err();
    assert!(error.message.contains("SwipeActions"));
}

#[test]
fn a_let_or_style_block_keeps_a_direct_menu_button_available() {
    for prefix in [
        "let label = \"More\"\n        button label press=archive\n        ",
        "with style(color=\"red\"):\n          ",
    ] {
        let app =
            shared_swipe().replace("button \"Archive\"", &format!("{prefix}button \"Archive\""));
        let plan = contract::compile(&app).unwrap();
        assert!(plan
            .bindings
            .iter()
            .any(|b| exact_core_plan::swipes::swipe_group(&plan, &b).is_some()));
    }
}

fn check_swipe_padding(outer: &str, content: &str, edges: &[(exact_kernel_style::StyleId, f64)]) {
    use exact_core_plan::BindingKey;
    let source = shared_swipe()
        .replace("scroll height", &format!("scroll {outer} height"))
        .replace("row id=", &format!("row {content} id="));
    let app = format!("style RowStyle:\n  padding-left=13\n{source}");
    let plan = contract::compile(&app).unwrap();
    for &(side, value) in edges {
        let values: Vec<_> = plan
            .bindings
            .iter()
            .filter(|b| b.written && b.is_style(side))
            .map(|b| {
                exact_core_plan::literal_value(&plan, &b)
                    .unwrap()
                    .as_number()
                    .unwrap()
            })
            .collect();
        assert_eq!(values, [value], "{outer}, {content}, {side:?}");
    }
}

#[test]
fn swipe_content_class_precedes_scroll_padding() {
    use exact_kernel_style::StyleId::*;
    check_swipe_padding(
        "padding=0",
        "class=RowStyle",
        &[(PaddingLeft, 13.), (PaddingRight, 0.)],
    );
}

#[test]
fn swipe_content_can_use_the_other_kind_of_padding() {
    use exact_kernel_style::StyleId::*;
    check_swipe_padding(
        "padding=0",
        "padding-inline-start=13",
        &[(PaddingInlineStart, 13.), (PaddingInlineEnd, 0.)],
    );
    check_swipe_padding(
        "padding-inline=7",
        "padding-left=13",
        &[(PaddingLeft, 13.), (PaddingRight, 7.)],
    );
}
