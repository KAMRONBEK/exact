//! Stores that use other stores, and what a place refuses of a store (LLP 1035.005.004).

use crate::folder::Folder;

/// The plan, with each name of `named` as it is by hand.
fn plan(source: &str, named: &[(&str, &str)]) -> String {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let mut plan = format!("{plan:#?}");
    for (store, hand) in named {
        plan = plan.replace(store, hand);
    }
    plan
}

fn same(store: &str, by_hand: &str, named: &[(&str, &str)]) {
    let (store, by_hand) = (plan(store, named), plan(by_hand, &[]));
    let differs = store.lines().zip(by_hand.lines()).find(|(a, b)| a != b);
    assert_eq!(differs, None);
    assert_eq!(store.len(), by_hand.len());
}

fn refused(source: &str) -> contract::CompileError {
    let error = contract::compile(source).map_or_else(|e| e, |_| panic!("accepted:\n{source}"));
    assert_store_line(&[("app.contract", source)], &error);
    error
}

/// The top-level declaration that `line` of `text` is in, by its kind and its name.
fn declaration(text: &str, line: usize) -> Option<(&str, &str)> {
    let above: Vec<&str> = text.lines().take(line).collect();
    let head = above
        .iter()
        .rev()
        .find(|l| l.starts_with(char::is_alphabetic))?;
    let (kind, rest) = head.split_once(' ')?;
    Some((kind, rest.split([':', '(']).next()?))
}

/// The `store` lines of the components that own `store`, also through other stores.
fn store_lines(files: &[(&str, &str)], store: &str) -> Vec<String> {
    let lines = files.iter().flat_map(|(_, text)| {
        (text.lines().enumerate()).filter_map(move |(at, line)| {
            let (alias, of) = line.strip_prefix("  store ")?.split_once(" = ")?;
            (of.split('(').next()? == store).then_some((alias, declaration(text, at + 1)?))
        })
    });
    let found = lines.flat_map(|(alias, (kind, owner))| match kind {
        "store" => store_lines(files, owner),
        _ => vec![format!("`store {alias} = {store}(…)`")],
    });
    found.collect()
}

/// An error that stands in a store which a component owns names the component's `store` line.
/// The parser has no such line yet, and its errors are about the declaration alone.
pub(crate) fn assert_store_line(files: &[(&str, &str)], error: &contract::CompileError) {
    if error.pass == "syntax" {
        return;
    }
    let of = error.file.as_ref().and_then(|f| f.file_name()?.to_str());
    let file = files.iter().find(|(name, _)| Some(*name) == of);
    let (_, text) = file.unwrap_or(&files[0]);
    let Some(("store", store)) = declaration(text, error.span.line as usize) else {
        return;
    };
    let lines = store_lines(files, store);
    if lines.is_empty() {
        return;
    }
    let said = error.to_string();
    assert!(lines.iter().any(|line| said.contains(line)), "{said}");
}

const SOURCES: &str = "source load(n: number) -> string:\n  url \"https://a.example/{n}\"\nsource save(n: number) -> string:\n  method \"POST\"\n  url \"https://a.example/{n}\"\n\n";
const SESSION: &str = "store Session:\n  state count = 1\n  resource user = load(count) as shape string else empty()\n  action up:\n    count = count + 1\n\n";
const CART: &str = "store Cart(n: number):\n  inject:\n    session: Session\n  state own = 0\n  derive total = own + session.count + n\n  derive waits = pending(session.user)\n  mutation sent as shape string refreshes session.user\n  action add:\n    own = own + 1\n    session.up()\n  action pay:\n    send sent = save(total)\n\n";
const SESSION_BY_HAND: &str = "  state count = 1\n  resource user = load(count) as shape string else empty()\n  action up:\n    count = count + 1\n  provide:\n    count\n    up\n    user\n    waiting = pending(user)\n";
const CART_BY_HAND: &str = "  inject:\n    count: number\n    up: action()\n    user: string\n    waiting: bool\n  state own = 0\n  derive total = own + count + N\n  derive waits = waiting\n  mutation sent as shape string refreshes user\n  action add:\n    own = own + 1\n    up()\n  action pay:\n    send sent = save(total)\n";

/// An app whose root has a session, and whose component with a cart stands where `shown` says.
fn cart(by_hand: bool, shown: &str) -> String {
    let (top, root, owner, dot) = match by_hand {
        true => (
            String::new(),
            SESSION_BY_HAND,
            CART_BY_HAND.replace('N', "id"),
            "",
        ),
        false => (
            format!("{SESSION}{CART}"),
            "  store session = Session()\n  provide:\n    session\n",
            "  store cart = Cart(id)\n".to_owned(),
            "cart.",
        ),
    };
    format!("{SOURCES}{top}component App:\n{root}  view:\n    column:\n{shown}\ncomponent Item:\n  props:\n    id: number\n{owner}  view:\n    column:\n      button `${{{dot}total}}` press={dot}add\n      button \"Pay\" press={dot}pay disabled={dot}waits\n")
}

const CART_NAMES: &[(&str, &str)] = &[
    ("session.user:pending", "waiting"),
    ("session.", ""),
    ("cart.", ""),
];

#[test]
fn a_store_takes_another_from_above_its_owner() {
    for shown in [
        "      Item(id=7)\n",
        "      if count > 1:\n        Item(id=7)\n",
        "      for n in [1, 2] key=n:\n        Item(id=n)\n",
    ] {
        let store = cart(false, &shown.replace("count", "session.count"));
        same(&store, &cart(true, shown), CART_NAMES);
    }
}

/// The store that is taken is the nearest one above the component that owns the other.
#[test]
fn a_store_does_not_take_one_from_its_owner() {
    let app = |owner: &str, more: &str| {
        format!("{SOURCES}{SESSION}{CART}component App:\n{owner}  view:\n    text \"x\"\n{more}")
    };
    let beside = refused(&app(
        "  store session = Session()\n  store cart = Cart(1)\n  provide:\n    session\n",
        "",
    ));
    assert_eq!(beside.id, "syntax-store-inject", "{beside}");
    assert!(
        beside
            .message
            .contains("takes from above `App`, and `App` has a store of that name"),
        "{beside}"
    );
    let alone = refused(&app("  store cart = Cart(1)\n", ""));
    assert_eq!(alone.id, "syntax-store-inject", "{alone}");
    assert!(
        alone
            .message
            .contains("`App` owns the store `cart`, which injects `session: Session`"),
        "{alone}"
    );
    // Two stores of one owner take the same one.
    let two = app("  store session = Session()\n  provide:\n    session\n", "")
        .replace("text \"x\"", "Two()");
    contract::compile(&format!("{two}\ncomponent Two:\n  store left = Cart(1)\n  store right = Cart(2)\n  inject:\n    session: Session\n  view:\n    text `${{left.total}} ${{right.total}} ${{session.count}}`\n")).unwrap();
    let other = two.replace(
        "component App",
        "store Other:\n  state count = 0\n\ncomponent App",
    );
    let clash = refused(&format!("{other}\ncomponent Two:\n  store left = Cart(1)\n  inject:\n    session: Other\n  view:\n    text `${{session.count}}`\n"));
    assert_eq!(clash.id, "syntax-store-inject", "{clash}");
    assert!(
        clash.message.contains("an inject of another store"),
        "{clash}"
    );
}

#[test]
fn a_store_that_needs_itself_is_refused_with_the_cycle() {
    let app = |stores: &str| {
        refused(&format!(
            "{stores}component App:\n  view:\n    text \"x\"\n"
        ))
    };
    for (stores, says) in [
        ("store A:\n  store a = A()\n\n", "`A` owns `A`, so"),
        (
            "store A:\n  store b = B()\n\nstore B:\n  store c = C()\n\nstore C:\n  store a = A()\n\n",
            "`A` owns `B` and `B` owns `C` and `C` owns `A`, so",
        ),
        (
            "store A:\n  store b = B()\n\nstore B:\n  inject:\n    a: A\n\n",
            "`A` owns `B` and `B` injects `A`, so",
        ),
        (
            "store A:\n  inject:\n    b: B\n\nstore B:\n  inject:\n    a: A\n\n",
            "`A` injects `B` and `B` injects `A`, so",
        ),
    ] {
        let error = app(stores);
        assert_eq!(error.id, "syntax-store-cycle", "{error}");
        assert!(error.message.starts_with(says), "{error}");
    }
}

/// A store in a store belongs to that one, and what it gets wrong is reported once.
#[test]
fn only_its_owner_reads_an_inner_store() {
    let app = |inner: &str, outer: &str, read: &str| {
        format!("store Inner(n: number):\n  state draft = n\n{inner}\nstore Desk:\n  store inner = Inner({outer})\n  derive shown = inner.draft\n\ncomponent App:\n  store desk = Desk()\n  view:\n    text `${{{read}}}`\n")
    };
    contract::compile(&app("", "1", "desk.shown")).unwrap();
    let reached = refused(&app("", "1", "desk.inner.draft"));
    assert_eq!(reached.id, "syntax-store-access", "{reached}");
    assert!(
        reached
            .message
            .contains("`desk.inner` is a store that only `desk` uses"),
        "{reached}"
    );
    let errors = |source: &str| {
        let errors = contract::check_path(Folder::app(&[("app.contract", source)]).as_ref());
        (errors.diagnostics.iter())
            .map(|e| format!("{} {}", e.error.id, e.error.span.line))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        errors(&app("  derive bad = nothing\n", "1", "desk.shown")),
        ["type-unknown-name 3"]
    );
    assert_eq!(
        errors(&app("", "\"a\"", "desk.shown")),
        ["type-store-argument 5"]
    );
}

/// What a place refuses of a store's member names the member and the line that put it there.
#[test]
fn a_refused_place_names_the_member_and_the_store_line() {
    let app = |members: &str, shown: &str, row: &str| {
        refused(&format!("{SOURCES}store Desk:\n{members}\ncomponent App:\n  state open = true\n  view:\n    column:\n{shown}\ncomponent Row:\n  store desk = Desk()\n  view:\n    {row}\n"))
    };
    let read = "  resource order = load(1) as shape string else empty()\n";
    let task = "  state n = 0\n  action tick:\n    n = n + 1\n  task beat mount:\n    every(1s, tick, wait=idle)\n";
    let row = "      for n in [1, 2] key=n:\n        Row()\n";
    for (members, shown, id, member) in [
        (
            "  state draft = \"\" persist\n",
            row,
            "type-persist-child",
            "desk.draft",
        ),
        (
            "  state draft = \"\" restore\n",
            row,
            "type-persist-child",
            "desk.draft",
        ),
        (
            read,
            "      for n in [1, 2] key=n:\n        if open:\n          Row()\n",
            "syntax-child-request-place",
            "desk.order",
        ),
        (
            "  state ns = [1]\n  resource order = load(n) for n in ns as shape string\n",
            "      Row()\n",
            "syntax-child-request-place",
            "desk.order",
        ),
        (task, row, "syntax-child-request-place", "desk.beat"),
    ] {
        let error = app(members, shown, "text \"x\"");
        assert_eq!(error.id, id, "{error}");
        let line = format!("`{member}` comes from the line `store desk = Desk(…)` in `Row`.");
        assert!(error.message.contains(&line), "{error}");
    }
}

/// Two components of each app own a store as `desk`, and only `Row` is refused. The refusal names
/// its member and its line, wherever it is found, and never asks for a name with a dot.
#[test]
fn a_refusal_names_the_owner_among_two_with_one_alias() {
    let order = "  resource order = load(1) as shape string else empty()";
    let kept = format!("{order} keep\n");
    let pages = "  resource order = pages(1, cursor ?? \"\")\n    pages cursor: string\n    next page => page.next\n    limit 3\n";
    let host = "  resource now = exactDelivery() as shape Time\n";
    let below = "  resource order = load(two.length) as shape string else empty()\n  resource two = load(1) as shape string else empty()\n";
    let own = "  derive next = order.length\n  resource order = load(next) as shape string else empty()\n";
    let index = "  resource order = load(k) as shape string else empty()\n";
    let sent = "  mutation sent as shape string keep 5m\n";
    let list = "  state ns = [1]\n  resource order = load(n) for n in ns as shape string\n";
    let task = "  state n = 0\n  action tick:\n    n = n + 1\n  task beat mount:\n    every(1s, tick, wait=idle)\n";
    let place = "syntax-child-request-place";
    let state = "syntax-child-request-state";
    for (members, shown, id, member) in [
        (
            "  state draft = \"\" persist\n",
            "child",
            "type-persist-child",
            "desk.draft",
        ),
        (
            "  state draft = \"\" restore\n",
            "screen",
            "type-persist-child",
            "desk.draft",
        ),
        (sent, "child", "type-keep-root", "desk.sent"),
        (sent, "screen", "type-keep-root", "desk.sent"),
        (&kept, "row", place, "desk.order"),
        (&kept, "screen", "type-route-resource-keep", "desk.order"),
        (pages, "row", place, "desk.order"),
        (pages, "screen", "syntax-resource-pages-for", "desk.order"),
        (host, "child", "type-child-resource", "desk.now"),
        (host, "screen", "lower-resource-for-source", "desk.now"),
        (list, "child", place, "desk.order"),
        (list, "screen", place, "desk.order"),
        (index, "index", state, "desk.order"),
        (below, "screen", state, "desk.order"),
        (own, "row", state, "desk.order"),
        (own, "screen", state, "desk.order"),
        (task, "row", place, "desk.beat"),
        (task, "screen", place, "desk.beat"),
        (
            "  derive open = top(nav).name\n",
            "child",
            "type-unknown-name",
            "desk.open",
        ),
    ] {
        let (row, arg) = match shown {
            "child" => ("      Row(k=1)\n", "k"),
            "row" => ("      for n in [1, 2] key=n:\n        Row(k=n)\n", "k"),
            "index" => ("      for n, i in [1, 2] key=n:\n        Row(k=i)\n", "k"),
            _ => ("", "k.length"),
        };
        let (screen, k) = match row {
            "" => ("  order \"/orders/:k\" Row\n", "string"),
            _ => ("", "number"),
        };
        let error = refused(&format!("{SOURCES}type Page = {{ text: string, next: string? }}\ntype Time = {{ nowMs: number }}\nsource pages(n: number, after: string) -> Page:\n  url \"https://a.example/{{n}}?after={{after}}\"\n\nroutes nav:\n  home \"/\" Home\n{screen}\nstore Desk(k: number):\n{members}\nstore Fine:\n  state draft = \"\"\n\ncomponent App:\n  view:\n    column:\n{row}      main:\n        outlet\n\ncomponent Home:\n  store desk = Fine()\n  view:\n    text desk.draft\n\ncomponent Row(k: {k}):\n  store desk = Desk({arg})\n  view:\n    column:\n      text \"x\"\n"));
        assert_eq!(error.id, id, "{shown}: {error}");
        let line = format!("`{member}` comes from the line `store desk = Desk(…)` in `Row`.");
        assert!(error.message.contains(&line), "{shown}: {error}");
        let message = error.message.to_lowercase();
        for asks in ["declare `desk.", "declare `resource desk."] {
            assert!(!message.contains(asks), "{shown}: {error}");
        }
    }
}

/// One refusal stands for both instances of a store in one component, and names each line.
#[test]
fn only_the_root_and_a_screen_own_a_store_that_reads_the_router() {
    let app = |owner: &str| {
        format!("store Place:\n  derive open = top(nav).name\n\nroutes nav:\n  home \"/\" Home\n\ncomponent App:\n  view:\n    column:\n      Row()\n      main:\n        outlet\n\ncomponent Home:\n  view:\n    text \"h\"\n\ncomponent Row:\n  view:\n    text \"x\"\n").replace(&format!("component {owner}:\n"), &format!("component {owner}:\n  store left = Place()\n  store right = Place()\n"))
    };
    for owner in ["App", "Home"] {
        contract::compile(&app(owner)).unwrap_or_else(|e| panic!("{owner}: {e}"));
    }
    let error = refused(&app("Row"));
    assert_eq!(error.id, "type-unknown-name");
    assert_eq!(error.message, "`Row` cannot use the router `nav`, which only the root component and the screens of `routes` can. `left.open` comes from the line `store left = Place(…)` and `right.open` comes from the line `store right = Place(…)` in `Row`. Move each line to the component that can own it, `provide` the store there and take it here with `inject`.");
}

/// A name that a store does not declare is refused there, also where its owner declares it.
#[test]
fn a_store_takes_no_name_from_its_owner() {
    let owned = "  state n = 1\n  state text = \"\" persist\n  resource order = load(1) as shape string else empty()\n  mutation sent as shape string\n  action tick:\n    n = n + 1\n  action done(answer: string):\n    text = answer\n";
    let sends = |mutation: &str| {
        format!("  mutation own as shape string{mutation}\n  action go:\n    send own = save(1)\n")
    };
    let does = |line: &str| format!("  state m = 1\n  action go:\n    {line}\n");
    let task =
        |head: &str, timer: &str| format!("{}  task beat {head}:\n    {timer}\n", does("m = 2"));
    for (members, id, name) in [
        (
            task("mount", "every(1s, tick)"),
            "analyze-unknown-action",
            "tick",
        ),
        (task("mount", "after(n, go)"), "type-unknown-name", "n"),
        (
            task("when n > 0", "every(1s, go)"),
            "type-unknown-name",
            "n",
        ),
        (
            task("when m > 0 key=n", "every(1s, go)"),
            "type-unknown-name",
            "n",
        ),
        (sends(" then done"), "analyze-unknown-action", "done"),
        (
            sends(" refreshes order"),
            "type-refreshes-not-resource",
            "order",
        ),
        (
            sends("\n    on failed(e):\n      tick()"),
            "type-unknown-command",
            "tick",
        ),
        (does("refresh order"), "type-refresh-not-resource", "order"),
        (does("retry order"), "type-retry-not-resource", "order"),
        (does("forget text"), "syntax-forget-target", "text"),
        (
            does("send sent = save(1)"),
            "type-send-not-mutation",
            "sent",
        ),
        (does("n = 2"), "type-assign-not-state", "n"),
        (does("m = n"), "type-unknown-name", "n"),
        (does("tick()"), "type-unknown-command", "tick"),
        ("  state m = n\n".into(), "type-unknown-name", "n"),
        (
            "  derive m = pending(order)\n".into(),
            "type-pending-argument",
            "order",
        ),
        (
            "  resource own = load(n) as shape string else empty()\n".into(),
            "type-unknown-name",
            "n",
        ),
        (
            "  resource own = load(1) when n > 0 as shape string else empty()\n".into(),
            "type-unknown-name",
            "n",
        ),
        (
            "  state ms = [1]\n  resource own = load(m) for m in ms key=n as shape string\n".into(),
            "type-unknown-name",
            "n",
        ),
    ] {
        for line in ["", "  store desk = Desk()\n"] {
            let source = format!("{SOURCES}component App:\n{line}{owned}  view:\n    column:\n      button `${{n}} ${{order}} ${{text}}` press=tick\n      button \"b\" press=done(\"\")\n\nstore Desk:\n{members}");
            let error = refused(&source);
            assert_eq!(error.id, id, "{members}{error}");
            assert!(
                error.message.contains(&format!("`{name}`")),
                "{members}{error}"
            );
            // At the line of the store, and not at that of the owner.
            let store = source.lines().position(|l| l == "store Desk:").unwrap() as u32;
            assert!(error.span.line > store, "{members}{error}");
        }
    }
}

/// Stores that each own two of the one before double at each step. The size is known before any
/// member is copied, also for stores that nobody owns.
#[test]
fn the_members_that_stores_make_are_bounded() {
    let app = |steps: usize, line: &str, more: &str| {
        let steps: String = (1..=steps)
            .map(|n| {
                format!(
                    "store S{n}(n: number):\n  store a = S{}({more})\n{}  derive v = a.v\n\n",
                    n - 1,
                    line.replace("S()", &format!("S{}(n)", n - 1))
                )
            })
            .collect();
        format!("store S0(n: number):\n  derive v = n\n\n{steps}component App:\n  view:\n    text \"x\"\n")
    };
    let second = "  store b = S()\n";
    contract::compile(&app(5, second, "n")).unwrap();
    let error = refused(&app(30, second, "n"));
    assert_eq!(error.id, "syntax-store-size", "{error}");
    assert!(
        error.message.starts_with(
            "`S11` would have 8188 members of stores with this `S10`, and 4096 is the most."
        ),
        "{error}"
    );
    // An argument that reads the parameter twice doubles in the same way, in a single line.
    contract::compile(&app(5, "", "n + n")).unwrap();
    let error = refused(&app(30, "", "n + n"));
    assert_eq!(error.id, "syntax-store-size", "{error}");
    assert!(error.message.contains("and 65536 is the most"), "{error}");
}

const ORDER: &str = "  resource order = load(1) as shape string else empty()\n";

/// `refreshes desk.order` asks again as `refreshes order` does where `order` is given by hand.
#[test]
fn a_mutation_outside_a_store_refreshes_its_resource() {
    let app = |by_hand: bool, second: &str| {
        let order = ORDER.replace("empty()", second);
        let (store, owned, provide, inject, name) = match by_hand {
            true => (String::new(), order, "order", "order: string", "order"),
            false => (
                format!("store Desk:\n{order}\n"),
                "  store desk = Desk()\n".to_owned(),
                "desk",
                "desk: Desk",
                "desk.order",
            ),
        };
        let sends = format!(
            "  mutation sent as shape string refreshes {name}\n  action go:\n    send sent = save(2)\n"
        );
        format!("{SOURCES}{store}component App:\n{owned}{sends}  provide:\n    {provide}\n  view:\n    column:\n      button \"Go\" press=go\n      Reader()\n      Given(entries={name})\n\ncomponent Reader:\n  inject:\n    {inject}\n{sends}  view:\n    button {name} press=go\n\ncomponent Given(entries: string):\n  mutation sent as shape string refreshes entries\n  action go:\n    send sent = save(3)\n  view:\n    button entries press=go\n")
    };
    for second in ["empty()", "load(2)"] {
        same(&app(false, second), &app(true, second), &[("desk.", "")]);
    }
}

/// A store is held to what a launch can keep, also before anyone owns it.
#[test]
fn the_type_of_a_kept_state_is_checked_in_the_store() {
    let store = "enum Level = Low | High(value: number)\n\nstore Desk:\n  state level: Level = Level.Low persist\n\n";
    for owned in ["", "  store desk = Desk()\n"] {
        let error = refused(&format!(
            "{store}component App:\n{owned}  view:\n    text \"x\"\n"
        ));
        assert_eq!(error.id, "type-persist-type", "{error}");
    }
}

/// A parameter that a mutation refreshes stands for the resource that the `store` line passes, and
/// not for one of the owner with the parameter's name.
#[test]
fn a_mutation_refreshes_the_resource_that_a_parameter_stands_for() {
    let inner = "store Inner(order: string):\n  mutation sent as shape string refreshes order\n  action go:\n    send sent = save(1)\n\n";
    let two = |second: &str| {
        format!("  resource order = load(1) as shape string else empty()\n  resource other = load(2) as shape string else {second}\n")
    };
    let sends = |target: &str| {
        format!("  mutation sent as shape string refreshes {target}\n  action go:\n    send sent = save(1)\n")
    };
    let view = |read: &str| format!("  view:\n    button `${{order}} ${{other}}` press={read}go\n");
    for second in ["empty()", "load(3)"] {
        // A component owns the store.
        let by_hand = format!(
            "{SOURCES}component App:\n{}{}{}",
            two(second),
            sends("other"),
            view("")
        );
        let owned = format!(
            "{SOURCES}{inner}component App:\n{}  store inner = Inner(other)\n{}",
            two(second),
            view("inner.")
        );
        same(&owned, &by_hand, &[("inner.", "")]);
        // A store owns it, and passes its own resource or its own parameter on.
        let desk = |by_hand: bool, line: &str| {
            let (inner, members) = match by_hand {
                true => ("", sends("other")),
                false => (inner, format!("  store inner = Inner({line})\n")),
            };
            let go = if by_hand { "go" } else { "inner.go" };
            format!("{SOURCES}{inner}store Desk:\n{}{members}  derive shown = order + other\n  action run:\n    {go}()\n\ncomponent App:\n  store desk = Desk()\n  view:\n    button desk.shown press=desk.run\n", two(second))
        };
        same(
            &desk(false, "other"),
            &desk(true, ""),
            &[("desk.inner.", "desk.")],
        );
        let through = format!(
            "{SOURCES}{inner}store Desk(order: string):\n  store inner = Inner(order)\n  action run:\n    inner.go()\n\ncomponent App:\n{}  store desk = Desk(other)\n  view:\n    button `${{order}} ${{other}}` press=desk.run\n",
            two(second)
        );
        let through_by_hand = format!(
            "{SOURCES}component App:\n{}{}  action run:\n    go()\n  view:\n    button `${{order}} ${{other}}` press=run\n",
            two(second),
            sends("other")
        );
        same(
            &through,
            &through_by_hand,
            &[("desk.inner.", ""), ("desk.", "")],
        );
    }
    // The resource of a store beside it, of one above the owner, and one that a prop carries.
    for (app, reader) in [
        (
            "  store feed = Feed()\n  store inner = Inner(feed.news)\n  view:\n    button feed.news press=inner.go\n",
            "",
        ),
        (
            "  store inner = Inner(feed.news)\n  store feed = Feed()\n  view:\n    button feed.news press=inner.go\n",
            "",
        ),
        (
            "  store feed = Feed()\n  provide:\n    feed\n  view:\n    Reader()\n",
            "component Reader:\n  inject:\n    feed: Feed\n  store inner = Inner(feed.news)\n  view:\n    button \"Go\" press=inner.go\n",
        ),
        (
            "  store feed = Feed()\n  view:\n    Reader(news=feed.news)\n",
            "component Reader(news: string):\n  store inner = Inner(news)\n  view:\n    button \"Go\" press=inner.go\n",
        ),
    ] {
        let source = format!("{SOURCES}{inner}store Feed:\n  resource news = load(1) as shape string else empty()\n\ncomponent App:\n{app}\n{reader}");
        let plan = plan(&source, &[]);
        // The app has one resource, so a list that is not empty names it.
        assert!(plan.contains("mutation_refreshes: [\n"), "{source}");
    }
    // What is not the name of a resource is refused where it is passed.
    for (members, line, at) in [
        ("  state text = \"\"\n", "store inner = Inner(text)", "text"),
        (ORDER, "store inner = Inner(order + \"\")", "order + \"\""),
        ("", "store inner = Inner(\"a\")", "\"a\""),
        (
            "  store feed = Feed()\n",
            "store inner = Inner(feed.draft)",
            "draft",
        ),
    ] {
        for owner in ["component App", "store Desk"] {
            let rest = match owner {
                "component App" => "  view:\n    text \"x\"\n",
                _ => "\ncomponent App:\n  view:\n    text \"x\"\n",
            };
            let source = format!("{SOURCES}{inner}store Feed:\n  state draft = \"\"\n\n{owner}:\n{members}  {line}\n{rest}");
            let error = refused(&source);
            assert_eq!(error.id, "type-refreshes-not-resource", "{error}");
            assert!(error.message.contains("`sent`"), "{error}");
            let row = source.lines().position(|l| l.trim() == line).unwrap();
            let column = source.lines().nth(row).unwrap().rfind(at).unwrap();
            let span = error.span;
            assert_eq!(
                (span.line, span.col),
                (row as u32 + 1, column as u32 + 1),
                "{error}"
            );
        }
    }
}

/// An argument that a store passes to a store inside it came with the line of the outer one.
#[test]
fn an_argument_inside_a_store_is_refused_with_the_store_line() {
    let app = |line: &str| {
        refused(&format!("store Inner(at: string):\n  derive open = at\n\nstore Desk:\n  store inner = Inner(top(nav).name)\n  derive shown = inner.open\n\nroutes nav:\n  home \"/\" Home\n\ncomponent App:\n  view:\n    column:\n      Row()\n      main:\n        outlet\n\ncomponent Home:\n  view:\n    text \"h\"\n\ncomponent Row:\n  store desk = {line}\n  view:\n    text \"x\"\n"))
    };
    let error = app("Desk()");
    assert_eq!(error.id, "type-unknown-name");
    assert_eq!(error.message, "`Row` cannot use the router `nav`, which only the root component and the screens of `routes` can. `desk.inner.open` comes from the line `store desk = Desk(…)` in `Row`. Move that line to the component that can own it, `provide` the store there and take it here with `inject`.");
    // The component wrote this one itself.
    let own = app("Inner(top(nav).name)");
    assert_eq!(own.id, "type-unknown-name");
    assert!(!own.message.contains("store desk"), "{own}");
}

/// A chain of stores has a length that is checked before anything descends it.
#[test]
fn a_chain_of_stores_is_bounded() {
    let chain = |stores: usize, needs: fn(usize) -> String, inner_first: bool| {
        let mut all: Vec<String> = (1..=stores)
            .map(|n| match n {
                1 => "store S1:\n  derive v = 1\n\n".to_owned(),
                _ => format!("store S{n}:\n{}  derive v = 1\n\n", needs(n - 1)),
            })
            .collect();
        if !inner_first {
            all.reverse();
        }
        let source = format!("{}component App:\n  view:\n    text \"x\"\n", all.concat());
        // The stack of a thread that an editor or a server gives the compiler.
        let small = std::thread::Builder::new().stack_size(2 << 20);
        let compiled = small.spawn(move || contract::compile(&source).map(|_| ()));
        compiled.unwrap().join().unwrap()
    };
    let owns: fn(usize) -> String = |n| format!("  store s = S{n}()\n");
    let injects: fn(usize) -> String = |n| format!("  inject:\n    s{n}: S{n}\n");
    for needs in [owns, injects] {
        for inner_first in [false, true] {
            chain(64, needs, inner_first).unwrap();
            // Where the inner ones come first, the walk never descends.
            let long = if inner_first { 66 } else { 5_000 };
            for stores in [65, long] {
                let error = chain(stores, needs, inner_first).unwrap_err();
                assert_eq!(error.id, "syntax-store-size", "{error}");
                assert!(error.message.contains("64 is the most"), "{error}");
            }
        }
    }
}

/// The calls of an action are followed in the store itself, before a component owns it.
#[test]
fn a_store_without_an_owner_is_refused_a_send_through_a_helper() {
    let twice = "  action again:\n    helper()\n    helper()\n";
    for (then, more, id) in [
        (" then done", "", "analyze-then-self-send"),
        (
            "\n    on failed(e):\n      helper()",
            "",
            "analyze-then-self-send",
        ),
        ("", twice, "analyze-send-twice"),
    ] {
        for line in ["", "  store desk = Desk()\n"] {
            let error = refused(&format!("{SOURCES}store Desk:\n  mutation sent as shape string{then}\n  action done:\n    helper()\n  action helper:\n    send sent = save(1)\n{more}\ncomponent App:\n{line}  view:\n    text \"x\"\n"));
            assert_eq!(error.id, id, "{line}{error}");
            assert!(!error.message.contains("desk."), "{error}");
        }
    }
}

/// The component of a refused member is found also where calls before it stay unexpanded, as those
/// of a component with many uses do.
#[test]
fn the_owner_of_a_refused_member_is_found_after_unexpanded_calls() {
    let own = "  derive next = order.length\n  resource order = load(next) as shape string else empty()\n";
    for labels in [0, 8] {
        let labels = "      Label(t=\"a\")\n".repeat(labels);
        let error = refused(&format!("{SOURCES}store Desk:\n{own}\nroutes nav:\n  home \"/\" Row\n\ncomponent App:\n  view:\n    column:\n{labels}      main:\n        outlet\n\ncomponent Label(t: string):\n  view:\n    text t\n\ncomponent Row:\n  store desk = Desk()\n  view:\n    text \"x\"\n"));
        assert_eq!(error.id, "syntax-child-request-state", "{error}");
        let line = "`desk.order` comes from the line `store desk = Desk(…)` in `Row`.";
        assert!(error.message.contains(line), "{labels}: {error}");
    }
}

/// Each pass hands out its errors in a store with the line that puts the store into the app, also
/// those of the root, of a store inside another and of a store in a file of its own.
#[test]
fn an_error_in_a_store_names_the_line_that_owns_it() {
    let send =
        "  mutation sent as shape string then again\n  action again:\n    send sent = save(1)\n";
    for (members, id) in [
        ("  state n = missing\n", "type-unknown-name"),
        ("  action go:\n    nope()\n", "type-unknown-command"),
        ("  state n = 0\n  action go:\n    n = \"a\"\n", "type-assign"),
        ("  action go:\n    n = 1\n", "type-assign-not-state"),
        ("  derive n = 1\n  action go:\n    refresh n\n", "type-refresh-not-resource"),
        ("  mutation sent as shape string refreshes n\n", "type-refreshes-not-resource"),
        ("  state n = 0\n  action go:\n    n = 1\n  task t when n:\n    after(1, go)\n", "type-task-gate"),
        ("  state n = 0\n  action go:\n    n = 1\n  task t when visitVisible():\n    after(1, go)\n", "type-visit-visible"),
        ("  state n = 0\n  task t mount:\n    every(5, go)\n", "analyze-unknown-action"),
        ("  state n = 0\n  action go(to: number):\n    n = to\n  task t mount:\n    every(5, go)\n", "analyze-handler-arity"),
        (send, "analyze-then-self-send"),
        ("  state n = 0\n  action go:\n    n = 1\n  task t mount:\n    every(0, go)\n", "lower-timer-interval"),
        ("  state n = 0\n  action go:\n    n = 1\n  task t mount:\n    every(5, go, wait=nope)\n", "lower-timer-wait"),
        ("  state n = 0\n  action go:\n    n = 1\n  task t mount:\n    change(go)\n", "lower-change-task"),
    ] {
        let store = format!("store Desk:\n{members}");
        let outer = format!("{store}\nstore Outer:\n  store inner = Desk()\n");
        for (stores, line) in [(&store, "store desk = Desk"), (&outer, "store desk = Outer")] {
            let error = refused(&format!("{SOURCES}component App:\n  {line}()\n  view:\n    text \"x\"\n\n{stores}"));
            assert_eq!(error.id, id, "{error}");
            let note = format!("`{line}(…)` puts this store into `App`");
            let related: Vec<_> = error.related.iter().map(|r| &*r.note).collect();
            assert_eq!(related, [note], "{error}");
        }
    }
}

/// A target refuses a member before the checks of the language, and a store has its own file.
#[test]
fn a_target_names_the_line_that_owns_a_refused_member() {
    let app = "use Desk from \"./desk.contract\"\n\ncomponent App:\n  store desk = Desk()\n  view:\n    text desk.draft\n";
    let desk = "store Desk:\n  state draft = \"\" restore\n";
    let files = [("app.contract", app), ("desk.contract", desk)];
    let root = Folder::app(&files);
    let built = contract::CompileSession::new().compile_path_ported_for_target(&root, "tvos");
    let error = built
        .err()
        .expect("tvOS has no windows to restore")
        .remove(0);
    assert_eq!(error.id, "lower-window-restore");
    assert_store_line(&files, &error);
    let related = &error.related[0];
    assert_eq!(related.span.line, 4);
    assert!(related.file.as_ref().unwrap().ends_with("app.contract"));
}

/// The state of a store can start from a request above its owner. The error is at the use of the
/// owner, so its message has the line.
#[test]
fn a_state_that_starts_from_a_request_names_the_store_line() {
    let error = refused(&format!("{SOURCES}component App:\n  view:\n    Panel()\n\ncomponent Panel:\n  resource rows = load(1) as shape string else empty()\n  view:\n    Child(start=rows.length)\n\ncomponent Child(start: number):\n  store desk = Desk(start)\n  view:\n    text `${{desk.n}}`\n\nstore Desk(start: number):\n  state n = start\n"));
    assert_eq!(error.id, "type-state-reads-request");
    let line = ". `desk.n` comes from the line `store desk = Desk(…)`";
    assert!(error.message.contains(line), "{error}");
}

/// A schedule that no owner can make right is refused in a store that nobody owns.
#[test]
fn the_schedules_of_a_store_without_an_owner_are_checked() {
    for (task, id) in [
        ("mount:\n    change(tick)", "lower-change-task"),
        ("mount:\n    every(0, tick)", "lower-timer-interval"),
        ("mount:\n    after(1.5, tick)", "lower-timer-interval"),
    ] {
        let store = |task: &str| {
            format!("component App:\n  view:\n    text \"x\"\n\nstore Desk:\n  state n = 0\n  action tick:\n    n = n + 1\n  task beat {task}\n")
        };
        let error = refused(&store(task));
        assert_eq!((&*error.id, error.related.len()), (id, 0), "{error}");
        contract::compile(&store("key=n:\n    change(tick)")).unwrap();
        contract::compile(&store("mount:\n    every(frame, tick)")).unwrap();
    }
}
