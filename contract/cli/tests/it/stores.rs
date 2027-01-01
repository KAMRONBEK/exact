//! A store's members are the ones its owner would declare by hand (LLP 1035.005.004).

use crate::folder::Folder;

const DATA: &str = r#"
type Order = { id: string, title: string }
type Saved = { id: string }
source getOrder(id: string) -> Order:
  url "https://api.example/orders/{id}"
source saveOrder(id: string, title: string) -> Saved:
  method "POST"
  url "https://api.example/orders/{id}"
  body json
"#;

const STORE: &str = r#"
store OrderDesk(id: string):
  state draft = ""
  derive canSave = draft != "" && !pending(saved)
  resource order = getOrder(id) as shape Order else empty()
  mutation saved as shape Saved refreshes order
  action edit(value: string):
    draft = value
  action save:
    if canSave:
      send saved = saveOrder(id, draft)
"#;

const MEMBERS: &str = r#"
  state draft = ""
  derive canSave = draft != "" && !pending(saved)
  resource order = getOrder(ID) as shape Order else empty()
  mutation saved as shape Saved refreshes order
  action edit(value: string):
    draft = value
  action save:
    if canSave:
      send saved = saveOrder(ID, draft)
"#;

const ROUTES: &str = "\nroutes nav:\n  home \"/\" Home\n  order \"/orders/:id\" OrderScreen\n";

/// What a screen and a reader below it show, with `.` after the alias or without one.
fn views(screen: &str, top: &str, by_hand: bool) -> String {
    let (inject, provide) = match by_hand {
        true => (
            "    canSave: bool\n    draft: string\n    edit: action(string)\n    order: Order\n    orderFailed: bool\n    save: action()\n    savedPending: bool\n",
            "    canSave\n    draft\n    edit\n    order\n    orderFailed = failed(order)\n    save\n    savedPending = pending(saved)\n",
        ),
        false => ("    desk: OrderDesk\n", "    desk\n"),
    };
    let text = format!(
        r#"{top}
  provide:
{provide}  view:
    column:
      text desk.order.title
      Editor()

component Editor:
  inject:
{inject}  view:
    column:
      input value=desk.draft input=desk.edit aria-label="Title" testId="field"
      text desk.order.title
      if desk.canSave:
        button "Save" press=desk.save
      if pending(desk.saved):
        text "Saving"
      if failed(desk.order):
        text "Lost"
"#
    );
    let text = text.replace("component Screen", &format!("component {screen}"));
    match by_hand {
        true => text
            .replace("pending(desk.saved)", "savedPending")
            .replace("failed(desk.order)", "orderFailed")
            .replace("desk.", ""),
        false => text,
    }
}

/// The plan, with each name as it is written by hand.
fn plan(source: &str) -> String {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e:?}\n{source}"));
    format!("{plan:#?}")
        .replace("desk.", "")
        .replace("saved:pending", "savedPending")
        .replace("order:failed", "orderFailed")
}

/// Assert equal plans, showing the first line that differs.
fn same(store: &str, by_hand: &str) {
    let differs = store.lines().zip(by_hand.lines()).enumerate();
    let differs = differs.into_iter().find(|(_, (a, b))| a != b);
    assert_eq!(differs, None);
    assert_eq!(store.len(), by_hand.len());
}

fn root(by_hand: bool) -> String {
    let members = MEMBERS.replace("ID", "\"7\"");
    let (store, top) = match by_hand {
        true => ("", format!("component Screen:{members}")),
        false => (
            STORE,
            "component Screen:\n  store desk = OrderDesk(\"7\")\n".into(),
        ),
    };
    format!("{DATA}{store}\n{}", views("App", &top, by_hand))
}

fn route(by_hand: bool) -> String {
    let members = MEMBERS.replace("ID", "id");
    let (store, top) = match by_hand {
        true => (
            "",
            format!("component Screen:\n  props:\n    id: string{members}"),
        ),
        false => (
            STORE,
            "component Screen:\n  props:\n    id: string\n  store desk = OrderDesk(id)\n".into(),
        ),
    };
    format!(
        "{DATA}{ROUTES}{store}\ncomponent App:\n  view:\n    column:\n      outlet\n\ncomponent Home:\n  view:\n    text \"Home\"\n\n{}",
        views("OrderScreen", &top, by_hand)
    )
}

#[test]
fn a_store_in_the_root_and_on_a_route_screen_makes_the_plan_of_its_members_by_hand() {
    for form in [root, route] {
        same(&plan(&form(false)), &plan(&form(true)));
    }
}

/// Every way to read a resource or a mutation, in the store, its owner and a reader.
const READS: &str = r#"
source backup() -> Order:
  url "https://api.example/backup"
source keepOrder(title: string) -> Saved:
  method "POST"
  url "https://api.example/kept/{operation}"
  body json

store Desk(id: string, open: bool = true):
  state draft = id
  state shown: string? = none
  derive long = draft.length > 3
  resource order = getOrder(id) when open as shape Order else empty()
  resource spare = backup() as shape Order else backup()
  mutation saved as shape Saved queue refreshes order, spare then done
    on failed(e):
      shown = some(e.message)
  mutation kept as shape Saved keep 5m
  action done:
    shown = none
  action edit(id: string):
    let trimmed = id.trim()
    draft = trimmed
  action save(title: string):
    done()
    match order:
      case Ok(o):
        send saved = saveOrder(o.id, title)
      case _:
        refresh order
    send kept = keepOrder(title)

component App:
  store desk = Desk("7")
  store other = Desk(desk.draft, desk.long)
  provide:
    desk
    left = other
  slot-free-view
component Reader:
  inject:
    desk: Desk
    left: Desk
  derive label = `${desk.draft} ${left.order.title} ${pending(desk.saved)}`
  derive state = desk.order is Ok ? "ok" : left.order is Idle ? "idle" : failure(desk.saved)?.code ?? "none"
  action both(title: string):
    desk.save(title)
    if desk.long && title != left.draft:
      left.edit(title)
  view:
    column:
      text label
      text state
      text (desk.order.ok?.title ?? "")
      text (operation(desk.kept).isSome() ? "kept" : "not kept")
      text (match left.spare { case Ok(o) => o.title, case Pending => "wait", case Failed(e) => e.code })
      match desk.order:
        case Ok(o):
          text o.title
        case Pending:
          text "Loading"
        case Failed(e):
          text e.message
        case Idle:
          text "Closed"
      match desk.saved:
        case Pending:
          text "Saving"
        case _:
          button "Save" press=both("x")
      for desk in ["a", "b"] key=desk:
        text desk
"#;

fn reads() -> String {
    format!("{DATA}{READS}").replace(
        "  slot-free-view\n",
        "  view:\n    column:\n      text desk.order.title\n      text (left())\n      Reader()\n\n",
    ).replace("text (left())", "text other.draft")
}

#[test]
fn a_reader_sees_every_form_that_the_owner_does() {
    let plan = plan(&reads());
    for name in ["kept", "other.draft"] {
        assert!(plan.contains(name), "{name}");
    }
}

/// A root that owns a store and a component that reads it.
const SMALL: &str = r#"store Desk(id: string):
  state draft = id
  derive long = draft.length > 3
  action edit(value: string):
    draft = value

component App:
  store desk = Desk("7")
  provide:
    desk
  action go:
    desk.edit("x")
  view:
    column:
      text desk.draft
      Reader()

component Reader:
  inject:
    desk: Desk
  view:
    text desk.draft
"#;

/// A change to [`SMALL`], the diagnostic it gets and part of the message.
type Refusal = (&'static str, &'static str, &'static str, &'static str);

fn refused(cases: &[Refusal]) {
    contract::compile(SMALL).unwrap();
    for (old, new, id, says) in cases {
        assert!(SMALL.contains(old), "{old}");
        let error = contract::compile(&SMALL.replacen(old, new, 1)).unwrap_err();
        assert_eq!(error.id, *id, "{new}: {}", error.message);
        assert!(error.message.contains(says), "{new}: {}", error.message);
    }
}

const GO: &str = "    desk.edit(\"x\")\n";
const READ: &str = "  view:\n    text desk.draft\n";
const DERIVE: &str = "  derive long";
const OWN: &str = "  store desk = Desk(\"7\")\n";

#[test]
fn only_a_stores_actions_change_it() {
    let id = "syntax-store-access";
    refused(&[
        (
            GO,
            "    desk.draft = \"x\"\n",
            id,
            "`desk.draft = …` changes a member of the store",
        ),
        (
            GO,
            "    refresh desk.order\n",
            id,
            "`refresh desk.order` changes",
        ),
        (
            GO,
            "    send desk.saved = f()\n",
            id,
            "Write an action for it in the store",
        ),
        (
            GO,
            "    forget desk.draft\n",
            id,
            "`forget desk.draft` changes",
        ),
        (
            GO,
            "    retry desk.order\n",
            id,
            "`retry desk.order` changes",
        ),
        (
            GO,
            "    desk.draft(\"x\")\n",
            id,
            "is a value, not an action",
        ),
        (
            "      text desk.draft\n",
            "      input bind=desk.draft aria-label=\"x\"\n",
            id,
            "pass `value=desk.draft` and `input=desk.setValue`",
        ),
        (
            READ,
            "  view:\n    input bind=desk.draft aria-label=\"x\"\n",
            id,
            "Write an action such as `setValue(value: string)`",
        ),
        (
            OWN,
            "  store desk = Desk(\"7\")\n  mutation sent as shape string refreshes desk.order\n",
            id,
            "`refreshes desk.order` changes",
        ),
        (
            "text desk.draft",
            "text desk.drafts",
            id,
            "Did you mean `desk.draft`?",
        ),
        (
            "text desk.draft",
            "text desk",
            id,
            "`desk` is a store, not a value",
        ),
        (
            "text desk.draft",
            "text desk.long()",
            id,
            "Read it without parentheses",
        ),
    ]);
}

#[test]
fn a_store_refuses_by_name_what_it_cannot_hold() {
    let id = "syntax-store-member";
    refused(&[
        (
            DERIVE,
            "  task tick when long:\n    after(1s, go)\n  action go:\n    draft = \"\"\n  derive long",
            id,
            "a store cannot have a `task`. Write `task tick` in the component that owns `Desk`",
        ),
        ("= id\n", "= id persist\n", id, "a store's state cannot say `persist`"),
        ("= id\n", "= id restore\n", id, "a store's state cannot say `restore`"),
        (DERIVE, "  store b = Desk(\"1\")\n  derive long", id, "Write both `store` lines"),
        (DERIVE, "  inject:\n    a: string\n  derive long", id, "Pass the value as an argument"),
        (DERIVE, "  provide:\n    draft\n  derive long", id, "a store cannot have `provide`"),
        (DERIVE, "  view:\n    text \"x\"\n  derive long", id, "a store cannot have `view`"),
        (DERIVE, "  props:\n    a: string\n  derive long", id, "parentheses after its name"),
        ("id: string", "id: string, done: action", id, "a store takes values"),
        ("id: string", "id: string, @content: view", id, "a store cannot have `slot`"),
        ("edit(value", "toggle(value", id, "rename `toggle`"),
        (DERIVE, "  collect:\n    dirty: bool = any\n  derive long", id, "a store cannot have `collect`"),
        (DERIVE, "  report:\n    dirty = true\n  derive long", id, "a store cannot have `report`"),
        (DERIVE, "  in-out note: string\n  derive long", id, "a store cannot have `in-out`"),
        (DERIVE, "  out done: action\n  derive long", id, "a store cannot have `out`"),
        (DERIVE, "  tool look reads \"Look\" = go\n  derive long", id, "a store cannot have `tool`"),
    ]);
}

/// A task and a tool name one action of their own component, so what the refusals say compiles.
#[test]
fn a_task_and_a_tool_of_the_owner_start_its_action_that_calls_the_stores() {
    let calls = "  store desk = Desk(\"7\")\n  action write:\n    desk.edit(\"x\")\n";
    for member in [
        "  task tick when desk.long:\n    after(1s, write)\n",
        "  tool write writes \"Write the draft\" = write\n",
    ] {
        let source = SMALL.replacen(OWN, &format!("{calls}{member}"), 1);
        contract::compile(&source).unwrap_or_else(|e| panic!("{member}: {e}"));
    }
}

#[test]
fn a_store_is_owned_by_the_root_or_a_screen_and_read_from_the_nearest() {
    let provide = "  provide:\n    desk\n";
    refused(&[
        (
            "  inject:\n    desk: Desk\n",
            OWN,
            "syntax-store-place",
            "add `provide: desk` there, and take it here with `inject:`",
        ),
        (provide, "", "syntax-store-inject", "no component above this use provides one"),
        (
            provide,
            "  provide:\n    desk = \"x\"\n",
            "syntax-store-inject",
            "the nearest `provide` of `desk` is a value",
        ),
        (
            "      Reader()\n\n",
            "      Near()\n\nstore Other():\n  state draft = \"\"\n\ncomponent Near:\n  provide:\n    desk = \"x\"\n  view:\n    Reader()\n\n",
            "syntax-store-inject",
            "the nearest `provide` of `desk` is a value",
        ),
        (OWN, "  store desk = Reader(\"7\")\n", "syntax-store-unknown", "is a component, not a store"),
        (OWN, "  store desk = Dsk(\"7\")\n", "syntax-store-unknown", "is not a store that this file"),
        (
            "      Reader()\n\n",
            "      Desk(id=\"1\")\n      Reader()\n\n",
            "type-unknown-component",
            "`Desk` is a store, which shows nothing",
        ),
        (
            OWN,
            "  store desk = Desk(\"7\")\n  store desk = Desk(\"8\")\n",
            "syntax-store-name",
            "already has a `desk`",
        ),
        (
            OWN,
            "  store desk = Desk(\"7\")\n  state desk = 1\n",
            "syntax-store-name",
            "already has a `desk`",
        ),
        (OWN, "  store desk = Desk()\n", "syntax-store-arguments", "needs a value for `id`"),
        (OWN, "  store desk = Desk(\"7\", 3)\n", "syntax-store-arguments", "no parameter for argument 2"),
        (OWN, "  store desk = Desk(id=\"7\")\n", "syntax-store-arguments", "without its name"),
        (OWN, "  store desk = Desk(7)\n", "type-store-argument", "`id` of the store `Desk` is `string`"),
    ]);
}

/// A store is checked whole and once, whoever reads it.
#[test]
fn a_member_that_nobody_reads_is_checked() {
    let unread = "  derive unread = nothing\n  derive long";
    refused(&[(DERIVE, unread, "type-unknown-name", "`nothing`")]);
    let unowned = SMALL
        .split("component App")
        .next()
        .unwrap()
        .replace(DERIVE, unread);
    let error = contract::compile(&format!(
        "component App:\n  view:\n    text \"x\"\n\n{unowned}"
    ));
    assert_eq!(error.unwrap_err().id, "type-unknown-name");
}

/// `store` is a word only where a declaration or a member begins with it.
#[test]
fn an_api_an_action_and_a_state_can_be_named_store() {
    let source = "api store:\n  url \"https://shop.example\"\n  source items() -> string:\n    get \"/items\"\n\ncomponent App:\n  state kept = 0\n  resource list = store.items() as shape string else empty()\n  action store(n: number):\n    kept = n\n  view:\n    column:\n      text list\n      button \"Keep\" press=store(1)\n";
    contract::compile(source).unwrap();
}

const LOGIN: &str = "\
store Desk():
  state user: string? = none
  derive signedIn = user.isSome()
  action enter(name: string):
    user = some(name)
";

const DESK: &str = "\
type Note = { text: string }

store Desk(id: string):
  state draft = id
  resource note = getNote(id) as shape Note else empty()
  members \"./more.contract\"

component Field:
  inject:
    desk: Desk
  view:
    input value=desk.draft input=desk.edit aria-label=\"Draft\"
";

const MORE: &str = "\
members Desk
  derive long = draft.length > 3
  action edit(value: string)
    draft = value
";

const APP: &str = "\
use Desk, Field, Note from \"./desk.contract\"
use Desk as Login from \"./login.contract\"

source getNote(id: string) -> Note:
  url \"https://n.example/{id}\"

routes nav:
  signIn \"/login\" SignIn
  home \"/\" Home
    when login.signedIn else redirect signIn

component App:
  store login = Login()
  provide:
    login
  view:
    main:
      outlet

component SignIn:
  inject:
    login: Login
  view:
    button \"In\" press=login.enter(\"Ada\")

component Home:
  store desk = Desk(\"x\")
  provide:
    desk
  view:
    Frame():
      Field()
      text (desk.long ? \"long\" : \"short\")

component Frame:
  inject:
    desk: Desk
  slot:
    renamed = desk
  view:
    column:
      text desk.note.text
      children
";

/// Two files can each declare a `Desk`; a guard, a slot and a members file read them.
#[test]
fn stores_come_from_other_files() {
    let files = [
        ("desk.contract", DESK),
        ("more.contract", MORE),
        ("login.contract", LOGIN),
    ];
    let with = |app: &str| {
        let mut files = files.to_vec();
        files.insert(0, ("app.contract", app));
        let root = Folder::app(&files);
        contract::compile_path(&root)
    };
    let plan = with(APP).unwrap();
    for name in ["login.user", "desk.draft", "desk.long"] {
        assert!(format!("{plan:?}").contains(name), "{name}");
    }
    let refused = with(&APP.replace("use Desk, Field", "use Field")).unwrap_err();
    assert_eq!(refused.id, "contract-use-missing", "{refused}");
    let refused = with(
        &APP.replace(
            "  store desk = Desk(\"x\")",
            "  store login = Login()\n  store desk = Desk(\"x\")",
        )
        .replace("provide:\n    desk\n", "provide:\n    desk = login\n"),
    )
    .unwrap_err();
    assert_eq!(refused.id, "syntax-store-inject", "{refused}");
    assert!(
        refused
            .message
            .contains("the nearest `provide` of `desk` is a `Desk`"),
        "{refused}"
    );
    // A slot gives the caller's components the store under the name that it is written with.
    let renamed = DESK
        .replace("desk: Desk", "renamed: Desk")
        .replace("=desk.", "=renamed.");
    let root = Folder::app(&[
        ("app.contract", APP),
        ("desk.contract", &renamed),
        files[1],
        files[2],
    ]);
    contract::compile_path(&root).unwrap();
}

/// A name that a file gives to something else read with a dot is not a store's too.
#[test]
fn a_store_does_not_take_the_name_of_an_api_or_an_imported_file() {
    let api =
        "api desk:\n  url \"https://d.example\"\n  source list() -> string:\n    get \"/list\"\n\n";
    let refused = contract::compile(&format!("{api}{SMALL}")).unwrap_err();
    assert_eq!(refused.id, "syntax-store-name");
    assert!(
        refused.message.contains("`desk` is an `api` of this file"),
        "{refused}"
    );
    let owner = SMALL.split("component Reader").next().unwrap();
    let owner = owner.replace("      Reader()\n", "");
    let app = format!("use * as desk from \"./tools.contract\"\n\n{owner}");
    let root = Folder::app(&[
        ("app.contract", &app),
        ("tools.contract", "fn half(n: number) -> number = n / 2\n"),
    ]);
    let refused = contract::compile_path(&root).unwrap_err();
    assert_eq!(refused.id, "contract-use-shadows", "{refused}");
}

/// A store that could not be read hides what follows from it.
#[test]
fn a_refused_member_is_reported_once() {
    let source = SMALL.replace("  state draft = id\n", "  state draft = = id\n");
    let root = Folder::app(&[("app.contract", &source)]);
    let errors = contract::compile_path_all(&root, false).err().unwrap();
    let ids: Vec<_> = errors.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), 1, "{errors:?}");
}

/// `app` names the root wherever it stands. The root can own a store, which a guard reads, and
/// the first component cannot.
#[test]
fn the_root_that_app_names_can_own_a_store() {
    let source = r#"app App uses [routes]

routes nav:
  home "/" Home
  long "/long" Home
    when desk.long else redirect home

store Desk(id: string):
  derive long = id.length > 3

component Home:
  view:
    text "Home"

component App:
  store desk = Desk("7")
  view:
    main:
      outlet
"#;
    contract::compile(source).unwrap();
    let first = "component First:\n  store desk = Desk(\"7\")\n  view:\n    text \"x\"\n\n";
    let first = source.replace("component Home:", &format!("{first}component Home:"));
    let refused = contract::compile(&first).unwrap_err();
    assert_eq!(refused.id, "syntax-store-place", "{refused}");
    assert!(refused.message.contains("`First`"), "{refused}");
}

/// A record that a component takes with `inject:` is not called a store.
#[test]
fn a_record_with_a_dot_is_not_a_store() {
    let app = |go: &str| {
        format!("component App:\n  state desk = Note(text=\"a\")\n  provide:\n    desk\n  view:\n    Reader()\n\ncomponent Reader:\n  inject:\n    desk: Note\n  state n = 0\n  action go:\n    {go}\n  view:\n    button desk.text press=go\n")
    };
    let note = "type Note = { text: string }\n";
    let imported = |note: &str, go: &str| {
        let root = Folder::app(&[
            (
                "app.contract",
                &format!("use Note from \"./note.contract\"\n\n{}", app(go)),
            ),
            ("note.contract", note),
        ]);
        contract::compile_path(&root)
    };
    contract::compile(&format!("{note}\n{}", app("n = 1"))).unwrap();
    imported(note, "n = 1").unwrap();
    // Another component's `store desk` does not make this one's record a store.
    let other = format!(
        "{note}\n{}\nstore Desk():\n  state draft = \"\"\n\ncomponent Other:\n  inject:\n    desk: Desk\n  view:\n    text desk.draft\n",
        app("desk.text = \"b\"")
    );
    for source in [format!("{note}\n{}", app("desk.text = \"b\"")), other] {
        let refused = contract::compile(&source).unwrap_err();
        assert!(!refused.message.contains("store"), "{refused}");
    }
    // The type is in another file, which the parser does not see, and the app has a store.
    let beside = format!("{note}\nstore Idle():\n  state n = 0\n");
    let refused = imported(&beside, "desk.text = \"b\"").unwrap_err();
    assert!(
        refused.message.contains("If it is a record, assign a copy"),
        "{refused}"
    );
}

/// The app's text tables are read after the types of a store's members are found.
#[test]
fn a_store_reads_the_apps_text() {
    let source = SMALL.replace(
        "  derive long",
        "  derive hello = t(\"hello\")\n  derive count = t(\"count\", n=2).length\n  derive long",
    );
    let source = source.replace(
        "  view:\n    text desk.draft\n",
        "  view:\n    column:\n      text desk.hello\n      text desk.count\n      text label()\n",
    );
    let source = format!("fn label() -> string = t(\"hello\")\n\n{}", source);
    let with = |source: &str| {
        let root = Folder::app(&[
            ("app.contract", source),
            (
                "strings/en.json",
                r#"{"hello": "Hello", "count": "{n} notes"}"#,
            ),
        ]);
        contract::compile_path(&root)
    };
    with(&source).unwrap();
    let refused = with(&source.replace("t(\"hello\")\n  derive", "t(\"helo\")\n  derive"));
    assert_eq!(refused.unwrap_err().id, "type-strings-unknown-key");
}

/// `inject: desk: Desk` would mean either, whichever file declares them.
#[test]
fn a_store_and_a_type_cannot_have_one_name() {
    let (store, rest) = SMALL.split_once("component App:").unwrap();
    let rest = format!("component App:{rest}");
    let chip = "component Chip:\n  view:\n    text \"c\"\n";
    for ty in [
        "type Desk = { title: string }\n\n",
        "enum Desk = *\"oak\" | \"pine\"\n\n",
    ] {
        let alone = contract::compile(&format!("{ty}{SMALL}")).unwrap_err();
        // The store's file reads the type's, and the reverse.
        let other = format!("{ty}{chip}");
        let with_type = [
            (
                "app.contract",
                format!("use Chip from \"./other.contract\"\n\n{SMALL}"),
            ),
            ("other.contract", other),
        ];
        let with_store = [
            (
                "app.contract",
                format!("use Desk as Bench from \"./other.contract\"\n\n{ty}{rest}")
                    .replace("= Desk(", "= Bench(")
                    .replace("desk: Desk", "desk: Bench"),
            ),
            ("other.contract", store.to_owned()),
        ];
        let folder = |files: [(&'static str, String); 2]| {
            let files = files.each_ref().map(|(name, text)| (*name, text.as_str()));
            contract::compile_path(&Folder::app(&files)).unwrap_err()
        };
        for refused in [alone, folder(with_type), folder(with_store)] {
            assert_eq!(refused.id, "syntax-store-name", "{refused}");
            assert!(
                refused
                    .message
                    .contains("the name of a store and of a type"),
                "{refused}"
            );
        }
    }
}

/// An alias is one name among those of its component, also where the store is injected.
#[test]
fn an_injected_store_shares_the_names_of_its_component() {
    let inject = "  inject:\n    desk: Desk\n";
    let id = "syntax-store-name";
    let says = "`Reader` already has a `desk`";
    refused(&[
        (
            inject,
            "  inject:\n    desk: Desk\n  state desk = \"local\"\n",
            id,
            says,
        ),
        (
            inject,
            "  inject:\n    desk: Desk\n  derive desk = 1\n",
            id,
            says,
        ),
        (
            inject,
            "  props:\n    desk: string\n  inject:\n    desk: Desk\n",
            id,
            says,
        ),
        (
            inject,
            "  inject:\n    desk: Desk\n  action desk:\n    desk.edit(\"\")\n",
            id,
            says,
        ),
        (
            inject,
            "  inject:\n    desk: Desk\n    desk: Desk\n",
            id,
            says,
        ),
    ]);
}

/// A screen that owns a store is shown by its route, and by a preview, and by nothing else.
#[test]
fn a_screen_with_a_store_is_not_shown_by_another_component() {
    let app = |home: &str, more: &str| {
        format!("store Desk():\n  state draft = \"\"\n\nroutes nav:\n  home \"/\" Home\n  order \"/order\" Order\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n  view:\n    column:\n{home}\ncomponent Order:\n  store desk = Desk()\n  view:\n    text desk.draft\n\ncomponent Frame:\n  slot\n  view:\n    column:\n      children\n{more}")
    };
    let empty = "      text \"Home\"\n";
    contract::compile(&app(empty, "")).unwrap();
    let row = "      for n in [1, 2] key=n:\n        Order()\n";
    for source in [
        app(row, ""),
        app("      Order()\n", ""),
        app("      Frame():\n        Order()\n", ""),
        app("      part()\n\n  fragment part:\n    Order()\n", ""),
        app(
            empty,
            "\npreview \"Rows\":\n  for n in [1, 2] key=n:\n    Order()\n",
        ),
    ] {
        let refused = contract::compile(&source).unwrap_err();
        assert_eq!(refused.id, "syntax-store-place", "{refused}\n{source}");
        assert!(
            refused.message.contains("`Order` owns the store `desk`"),
            "{refused}"
        );
    }
}

/// Another file's function of the name of a built-in call does not take the call in an argument.
#[test]
fn an_argument_calls_what_its_own_file_sees() {
    let chip = "fn path(name: string) -> string = `chip ${name}`\n\ncomponent Chip:\n  view:\n    text path(\"c\")\n";
    let app = "use Chip from \"./chip.contract\"\n\nroutes nav:\n  home \"/\" Home\n\nstore Desk(id: string):\n  state draft = id\n\ncomponent App:\n  store desk = Desk(path(\"home\"))\n  view:\n    column:\n      text desk.draft\n      Chip()\n      outlet\n\ncomponent Home:\n  view:\n    text \"Home\"\n";
    let by_hand = app
        .replace("store Desk(id: string):\n  state draft = id\n\n", "")
        .replace(
            "store desk = Desk(path(\"home\"))",
            "state draft = path(\"home\")",
        )
        .replace("desk.draft", "draft");
    let [store, by_hand] = [app, &by_hand].map(|app| {
        let root = Folder::app(&[("app.contract", app), ("chip.contract", chip)]);
        format!("{:#?}", contract::compile_path(&root).unwrap()).replace("desk.", "")
    });
    same(&store, &by_hand);
}

/// An argument of the wrong type hides what follows from it in the store, and nothing else.
#[test]
fn a_wrong_argument_hides_only_its_own_consequences() {
    // It is told before what follows from it where the members are read.
    let optional = SMALL
        .replace("id: string", "id: option<string>")
        .replace("draft = id\n", "draft = id ?? \"\"\n");
    let error = contract::compile(&optional).unwrap_err();
    assert_eq!(error.id, "type-store-argument", "{error}");
    let (store, components) = SMALL.split_once("component App:").unwrap();
    let source = format!(
        "{}\nroutes nav:\n  home \"/\" Home\n    when nothing else redirect other\n  other \"/other\" Home\n\ncomponent Home:\n  view:\n    text \"Home\"\n",
        format!("component App:{components}\n{store}")
            .replace("Desk(\"7\")", "Desk(7)")
            .replace("      Reader()\n", "      Reader()\n      outlet\n")
    );
    let errors = contract::compile_path_all(&Folder::app(&[("app.contract", &source)]), false);
    let errors = errors.err().unwrap();
    let mut ids: Vec<_> = errors.iter().map(|e| e.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(
        ids,
        ["type-route-guard-scope", "type-store-argument"],
        "{errors:?}"
    );
}

/// The owner's own names do not change what a store reads of its file.
#[test]
fn a_store_keeps_the_file_data_that_its_owner_hides() {
    let store = "data title: string = \"Original\"\n\nstore Desk(id: string = title):\n  state draft = id\n  derive size = title.length\n  action reset:\n    draft = title\n\n";
    let members = "  state title = 5\n  store desk = Desk()\n  view:\n    column:\n      text desk.draft\n      text desk.size\n      text title\n      button \"Reset\" press=desk.reset\n";
    contract::compile(&format!("{store}component App:\n{members}")).unwrap();
    contract::compile(&format!("{store}routes nav:\n  home \"/\" Home\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n{members}")).unwrap();
}

/// A store's own check fills the fields that a record leaves out.
#[test]
fn a_store_leaves_out_the_fields_of_a_record_that_have_a_default() {
    let source = SMALL.replace(
        DERIVE,
        "  state note = Note()\n  action write(value: string):\n    note = Note(title=value)\n  derive long",
    );
    let source = source.replace(READ, "  view:\n    text desk.note.title\n");
    let note = "type Note = { title: string = \"\", count: number = 1 }\n\n";
    contract::compile(&format!("{note}{source}")).unwrap();
}

/// A store takes the status of a request as an argument, also of a request in another store.
#[test]
fn an_argument_can_be_the_status_of_a_request() {
    const ORDER: &str = "resource order = getOrder(\"7\") as shape Order else empty()";
    let editor =
        |can: &str| format!("{DATA}\nstore Editor(ready: bool):\n  derive can = {can}\n\n");
    for can in ["ready", "true"] {
        for (members, subject) in [
            (format!("  {ORDER}\n"), "order"),
            (format!("  state on = true\n  {ORDER} when on\n"), "order"),
            ("  mutation saved as shape Saved\n".into(), "saved"),
        ] {
            for status in ["Ok", "Idle", "Pending", "Failed"] {
                let source = format!("{}component App:\n{members}  store editor = Editor({subject} is {status})\n  view:\n    text (editor.can ? \"Edit\" : \"Wait\")\n", editor(can));
                contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
            }
        }
        let source = format!("{}store Read():\n  {ORDER}\n\nroutes nav:\n  home \"/\" Home\n\ncomponent App:\n  store read = Read()\n  provide:\n    read\n  view:\n    main:\n      outlet\n\ncomponent Home:\n  inject:\n    read: Read\n  store editor = Editor(read.order is Ok)\n  view:\n    text (editor.can ? \"Edit\" : \"Wait\")\n", editor(can));
        contract::compile(&source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    }
}

/// A component cannot take a whole store as a value, whatever type it names.
#[test]
fn a_store_is_not_injected_as_a_value() {
    let take = "  inject:\n    desk: Desk\n  view:\n    text desk.draft\n";
    let read =
        "the nearest `provide` of `desk` is the store `Desk`, not a value. Write `desk: Desk`";
    refused(&[
        (
            take,
            "  inject:\n    desk: string\n  view:\n    text desk\n",
            "syntax-store-inject",
            read,
        ),
        (
            take,
            "  inject:\n    desk: string = \"\"\n  view:\n    text desk\n",
            "syntax-store-inject",
            read,
        ),
        (
            take,
            "  inject:\n    desk: action()\n  view:\n    button \"x\" press=desk\n",
            "syntax-store-inject",
            read,
        ),
    ]);
    let record = format!(
        "type Note = {{ draft: string }}\n\n{}",
        SMALL.replace("desk: Desk", "desk: Note")
    );
    let error = contract::compile(&record).unwrap_err();
    assert_eq!(error.id, "syntax-store-inject", "{error}");
    // A value that is nearer than the store is the one that is meant.
    let nearer = SMALL.replace("      Reader()\n", "      Near()\n").replace(
        take,
        "  inject:\n    desk: string\n  view:\n    text desk\n",
    );
    let near = "\ncomponent Near:\n  provide:\n    desk = \"x\"\n  view:\n    Reader()\n";
    contract::compile(&format!("{nearer}{near}")).unwrap();
}

/// The default of a parameter is checked where it is declared, whether or not a line uses it.
#[test]
fn the_default_of_a_parameter_has_its_type() {
    let wrong = ("id: string", "id: string = 7");
    let says = "the default of `id` is `number`, where the parameter is declared `string`";
    refused(&[
        (wrong.0, wrong.1, "type-store-argument", says),
        (
            wrong.0,
            "id: string = nothing",
            "type-unknown-name",
            "a parameter's default reads only",
        ),
    ]);
    let used = SMALL.replace(wrong.0, wrong.1).replace("(\"7\")", "()");
    let error = contract::compile(&used).unwrap_err();
    assert!(error.message.contains(says), "{error}");
    contract::compile(&used.replace("= 7", "= \"7\"")).unwrap();
}

/// A parameter's `where` holds for the arguments and for its default.
#[test]
fn an_argument_stays_inside_the_where_of_its_parameter() {
    let store = |param: &str, arg: &str| {
        contract::compile(&format!("store Desk(n: {param}):\n  state count = n\n\ncomponent App:\n  store desk = Desk({arg})\n  view:\n    text `${{desk.count}}`\n"))
    };
    store("number where 0..10", "4").unwrap();
    for (param, arg, id) in [
        ("number where 0..10", "11", "type-refinement-violated"),
        ("number where 0..10 = 11", "4", "type-refinement-violated"),
        ("string where 0..10", "\"a\"", "type-refinement-type"),
    ] {
        assert_eq!(store(param, arg).unwrap_err().id, id, "{param}, {arg}");
    }
    // What the owner knows of its own names counts, and a parameter of an action keeps its bound
    // where an argument has its name.
    let source = "store Desk(n: number where 0..10):\n  state count: number where 0..10 = 0\n  action put(size: number where 0..10):\n    count = size\n\ncomponent App:\n  state size: number where 0..10 = 3\n  store desk = Desk(size)\n  view:\n    button `${desk.count}` press=desk.put(size)\n";
    contract::compile(source).unwrap();
}

/// A reader proves and is held to what the store's declarations say, as a component is of its own.
#[test]
fn a_reader_is_held_to_the_where_of_the_store() {
    let app = |view: &str, body: &str| {
        contract::compile(&format!("fn half(n: number where 0..10) -> number = n / 2\n\nstore Desk():\n  state count: number where 0..10 = 0\n  state free = 0\n  derive more = free + 1\n  action put(to: number where 0..10):\n    count = to\n  action grow:\n    free = free + 100\n\ncomponent App:\n  store desk = Desk()\n  provide:\n    desk\n  view:\n    Reader()\n\ncomponent Reader:\n  inject:\n    desk: Desk\n  state at = 0\n  action go:\n{body}  view:\n    button `${{at}}` press={view}\n"))
    };
    let go = "    at = 1\n";
    app("desk.put(desk.count)", "    at = half(desk.count)\n").unwrap();
    app(
        "go",
        "    if desk.more >= 0 && desk.more <= 10:\n      desk.put(desk.more)\n",
    )
    .unwrap();
    for (view, body, id, at) in [
        ("desk.put(11)", go, "type-refinement-violated", 26),
        ("desk.put(at)", go, "type-refinement-unproved", 26),
        ("go", "    desk.put(11)\n", "type-refinement-violated", 24),
        // An action of the store can change what an `if` knew of its members.
        ("go", "    if desk.free >= 0 && desk.free <= 10:\n      desk.grow()\n      desk.put(desk.free)\n", "type-refinement-unproved", 26),
        ("go", "    if desk.more >= 0 && desk.more <= 10:\n      desk.grow()\n      desk.put(desk.more)\n", "type-refinement-unproved", 26),
    ] {
        let error = app(view, body).unwrap_err();
        assert_eq!((&*error.id, error.span.line), (id, at), "{view}, {body}: {error}");
    }
}

/// A store that nobody owns is checked as a component that nobody shows is.
#[test]
fn the_bounds_of_a_store_without_an_owner_are_checked() {
    let app = |store: &str| {
        contract::compile(&format!("type Raw = {{ n: number }}\ntype Wire = {{ n: number where 0..10 }}\nsource load() -> Raw:\n  url \"https://api.example/wire\"\n\ncomponent App:\n  view:\n    text \"x\"\n\nstore Desk(n: number where 0..10):\n{store}"))
    };
    for (store, id) in [
        ("  state count: number where 0..10 = 11\n", "type-refinement-violated"),
        ("  state count: number where 0..10 = n + 1\n", "type-refinement-unproved"),
        ("  state title: string where 0..10 = \"a\"\n", "type-refinement-type"),
        ("  state count = 0\n  action put(to: string where 0..10):\n    count = 1\n", "type-refinement-type"),
        ("  state count: number where 0..10 = 0\n  action put(to: number):\n    count = to\n", "type-refinement-unproved"),
        ("  state count: number where 0..10 = 0\n  action put(to: number where 0..10):\n    count = to\n  action far:\n    put(11)\n", "type-refinement-violated"),
        (
            "  resource wire = load() as shape Wire else empty()\n",
            "type-refinement-untrusted-ingress",
        ),
    ] {
        assert_eq!(app(store).unwrap_err().id, id, "{store}");
    }
}

/// `none` and `[]` take their type from the parameter, as an input of a component does.
#[test]
fn an_argument_without_a_type_takes_that_of_its_parameter() {
    let app = |ty: &str, arg: &str, default: &str, show: &str| {
        let arg = if default.is_empty() { arg } else { "" };
        let store = format!("enum Mode = \"a\" | \"b\"\n\nstore Desk(initial: {ty}{default}):\n  state draft = initial\n  derive seen = initial\n  action put(to: {ty}):\n    draft = to\n\ncomponent App:\n  store desk = Desk({arg})\n  view:\n    text {show}\n");
        contract::compile(&store)
    };
    for (ty, arg, show) in [
        ("string?", "none", "(desk.draft ?? \"-\")"),
        ("string[]", "[]", "`${desk.seen.length}`"),
        ("Mode", "\"a\"", "(desk.draft == \"b\" ? \"1\" : \"2\")"),
    ] {
        app(ty, arg, "", show).unwrap_or_else(|e| panic!("{ty} = {arg}: {e}"));
        let default = format!(" = {arg}");
        app(ty, arg, &default, show).unwrap_or_else(|e| panic!("{ty}{default}: {e}"));
    }
}

/// `inject` and `store` begin a section only where a line of the component's body begins.
#[test]
fn a_parameter_or_an_action_can_be_named_inject() {
    for (params, member) in [
        ("(inject: string)", ""),
        ("", "  action inject:\n    done = true\n"),
        ("", "  state inject = \"a\"\n"),
    ] {
        let app = format!("use Note from \"./note.contract\"\n\ncomponent App:\n  view:\n    Card({})\n\ncomponent Card{params}:\n  state done = false\n{member}  state note: Note = Note(text=\"a\")\n  action go:\n    note.text = \"b\"\n  view:\n    button note.text press=go\n", if params.is_empty() { "" } else { "inject=\"a\"" });
        let root = Folder::app(&[
            ("app.contract", &app),
            ("note.contract", "type Note = { text: string }\n"),
        ]);
        let error = contract::compile_path(&root).unwrap_err();
        assert!(
            !error.message.contains("store"),
            "{params}{member}: {error}"
        );
    }
}

/// A screen's store can wait until the visit is on screen, as the screen can. The root has no visit.
#[test]
fn a_store_asks_if_its_visit_is_on_screen() {
    let order =
        "  resource order = getOrder(\"7\") as shape Order else empty() when visitVisible()\n";
    let store = format!("{DATA}\nstore Desk():\n{order}\n");
    let owner = "  store desk = Desk()\n  view:\n    text desk.order.title\n";
    let page = "routes nav:\n  home \"/\" Home\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n";
    same(
        &plan(&format!("{store}{page}{owner}")),
        &plan(&format!(
            "{DATA}\n{page}{order}  view:\n    text order.title\n"
        )),
    );
    let error = contract::compile(&format!("{store}component App:\n{owner}")).unwrap_err();
    assert_eq!(error.id, "type-visit-visible", "{error}");
}

/// What every refusal of an app says, in order.
fn refusals(files: &[(&str, &str)]) -> Vec<(String, String)> {
    let errors = contract::compile_path_all(&Folder::app(files), false);
    let errors = errors.err().unwrap_or_default();
    errors.into_iter().map(|e| (e.id, e.message)).collect()
}

/// An `App` that owns nothing, and what the file declares beside it.
const BARE: &str = "component App:\n  view:\n    text \"x\"\n\n";

/// A members file of an app without a store says what such an app can write there.
#[test]
fn an_app_without_a_store_hears_nothing_of_stores() {
    let app = "component App:\n  state title = \"\"\n  members \"./more.contract\"\n  view:\n    text title\n";
    let record = "use Note from \"./note.contract\"\n\ncomponent App:\n  state note = Note(text=\"a\")\n  provide:\n    note\n  view:\n    Child()\n\ncomponent Child:\n  inject:\n    note: Note\n  action go:\n    LINE\n  view:\n    text note.text\n";
    let statement = "syntax-expected-statement";
    for (line, id) in [
        ("note.text = \"b\"", statement),
        ("note.text(\"b\")", statement),
        ("refresh note.text", "syntax-expected-newline"),
        ("send note.text", "syntax-expected"),
    ] {
        let more = format!("members App\n  action go:\n    {line}\n");
        let inject = record.replace("LINE", line);
        for files in [
            [("app.contract", app), ("more.contract", &*more)],
            [
                ("app.contract", &*inject),
                ("note.contract", "type Note = { text: string }\n"),
            ],
        ] {
            let told = refusals(&files);
            assert_eq!(told[0].0, id, "{line}: {told:?}");
            assert!(!format!("{told:?}").contains("store"), "{line}: {told:?}");
        }
    }
    // With one, the same lines are about it.
    let app = "use Desk from \"./desk.contract\"\n\ncomponent App:\n  store desk = Desk()\n  members \"./more.contract\"\n  view:\n    text desk.draft\n";
    let desk = "store Desk():\n  state draft = \"\"\n  action edit(to: string):\n    draft = to\n";
    for (line, id) in [
        ("desk.edit(\"b\")", None),
        ("desk.draft = \"b\"", Some("syntax-store-access")),
    ] {
        let more = format!("members App\n  action go:\n    {line}\n");
        let told = refusals(&[
            ("app.contract", app),
            ("desk.contract", desk),
            ("more.contract", &more),
        ]);
        assert_eq!(told.first().map(|(id, _)| &**id), id, "{line}: {told:?}");
    }
}

/// A component writes a collection in an app with a store too. A store cannot.
#[test]
fn a_component_beside_a_store_writes_a_collection() {
    let write =
        "  state title = \"b\"\n  action save:\n    write notes.put(Note(id=\"a\", title=title))\n";
    let app = |own: &str, press: &str, store: &str| {
        let source = format!("type Note = {{ id: string, title: string }}\n\ncollection notes: Note key id origin:\n  order (id)\n\ncomponent App:\n{own}  store desk = Desk()\n  view:\n    column:\n      button \"x\" press={press}\n      list virtualized=true height=384 estimated-item-height=48:\n        for n in notes:\n          text n.title\n\nstore Desk():\n{store}");
        let root = Folder::app(&[("app.contract", &source)]);
        contract::CompileSession::new()
            .compile_path_ported(&root)
            .map(|_| ())
    };
    app(write, "save", "  state draft = \"\"\n").unwrap();
    let refused = app("", "desk.save", write).unwrap_err();
    assert_eq!(refused[0].id, "syntax-store-member", "{refused:?}");
    assert!(
        refused[0].message.contains("a store cannot have a `write`"),
        "{refused:?}"
    );
}

/// A module is called in a store as in a component, whether or not anything owns the store.
#[test]
fn a_store_calls_a_module_with_named_arguments() {
    let owner = "component App:\n  store one = Desk()\n  store two = Desk()\n  view:\n    button \"x\" press=one.copy\n\n";
    let told = [BARE, owner].map(|app| {
        let told = ["text", "words"].map(|name| {
            let source = format!("use writeText from \"@exact/clipboard\"\n\n{app}store Desk():\n  action copy:\n    writeText({name}=\"Hello\")\n");
            refusals(&[("app.contract", &source)])
        });
        assert_eq!(told[0], [], "{app}");
        told[1].clone()
    });
    assert!(!told[0].is_empty());
    let module = |(id, _): &(String, String)| id == "contract-module-argument";
    assert!(told[0].iter().all(module), "{told:?}");
    assert_eq!(told[0], told[1]);
}

/// A value that only comes when the event does cannot be proved to keep a `where`.
#[test]
fn an_action_with_a_where_is_not_given_to_an_event() {
    let app = |action: &str, screen: &str| {
        contract::compile(&format!("store Desk():\n  state name = \"a\"\n  action edit({action}):\n    name = \"b\"\n\ncomponent App:\n  store desk = Desk()\n  provide:\n    desk\n{screen}"))
    };
    let (open, bounded) = ("to: string", "to: string where !isEmpty");
    let reader = "  view:\n    Reader()\n\ncomponent Reader:\n  inject:\n    desk: Desk\n  view:\n    input value=desk.name input=desk.edit aria-label=\"N\"\n";
    let owner = "  view:\n    input value=desk.name input=desk.edit aria-label=\"N\"\n";
    let partial = "  view:\n    input value=desk.name input=desk.edit(\"x\") aria-label=\"N\"\n";
    let prop = "  view:\n    Pick(pick=desk.edit)\n\ncomponent Pick:\n  props:\n    pick: action(string)\n  view:\n    button \"x\" press=pick(\"\")\n";
    let provided = "    pick = desk.edit\n  view:\n    Pick()\n\ncomponent Pick:\n  inject:\n    pick: action(string)\n  view:\n    button \"x\" press=pick(\"\")\n";
    let tested = "  action typed(to: string):\n    if to != \"\":\n      desk.edit(to)\n  view:\n    input value=desk.name input=typed aria-label=\"N\"\n";
    let both = |to: &str| format!("id: string where !isEmpty, {to}");
    for (to, screen) in [
        (bounded.into(), reader),
        (bounded.into(), owner),
        (bounded.into(), prop),
        (bounded.into(), provided),
        (both(bounded), partial),
        (both(open), partial),
    ] {
        let error = app(&to, screen).unwrap_err();
        assert_eq!(error.id, "type-refinement-unproved", "{screen}: {error}");
        assert!(
            error
                .message
                .contains("Write an action without the `where` that checks the value"),
            "{error}"
        );
    }
    for (to, screen) in [(open, reader), (bounded, tested)] {
        app(to, screen).unwrap_or_else(|e| panic!("{screen}: {e}"));
    }
}

/// A wrong argument of one store says nothing about another.
#[test]
fn a_wrong_argument_does_not_hide_what_is_wrong_in_another_store() {
    let source = "component App:\n  store a = A(7)\n  store b = B(\"x\")\n  provide:\n    a\n    b\n  view:\n    Child()\n\ncomponent Child:\n  inject:\n    a: A\n    b: B\n  view:\n    text `${a.t}${b.t}`\n\nstore A(id: string):\n  state t = id\n\nstore B(id: string):\n  state t = id\n  state n: number where 0..10 = 11\n";
    let told = refusals(&[("app.contract", source)]);
    let ids: Vec<_> = told.iter().map(|(id, _)| &**id).collect();
    assert_eq!(
        ids,
        ["type-store-argument", "type-refinement-violated"],
        "{told:?}"
    );
}

/// A store that nobody owns is refused what an owned one is.
#[test]
fn the_requests_of_a_store_without_an_owner_are_checked() {
    let sources = "source pay(x: string) -> string:\n  method \"POST\"\n  url \"https://a.example/{x}\"\nsource order(x: string) -> string:\n  method \"POST\"\n  url \"https://a.example/{operation}/{x}\"\n\n";
    let owner = "component App:\n  store desk = Desk()\n  view:\n    text \"x\"\n\n";
    let pay = "  action go:\n    send m = pay(\"a\")\n";
    let keep = "  mutation m as shape string keep 5m";
    let plain = "  mutation m as shape string";
    for members in [
        format!("{keep} closes missing within 5d\n{pay}"),
        format!("  resource r = order(\"a\") as shape string else empty()\n"),
        format!("{plain}\n  action go:\n    send m = order(\"a\")\n"),
        format!("{plain} then missing\n{pay}"),
        format!("{plain}\n{pay}    send m = pay(\"b\")\n"),
        "  action go:\n    sendGameMessage(\"none\", \"topic\", 1)\n".into(),
    ] {
        let told = [BARE, owner].map(|app| {
            let source = format!("{sources}{app}store Desk():\n{members}");
            refusals(&[("app.contract", &source)])
        });
        assert!(!told[0].is_empty(), "{members}");
        assert_eq!(told[0][0].0, told[1][0].0, "{members}: {told:?}");
    }
}

/// What a store asks of the app or of its views is checked without an owner too.
#[test]
fn a_store_without_an_owner_is_held_to_what_the_app_declares() {
    let owner = "component App:\n  store desk = Desk()\n  view:\n    text \"x\"\n\n";
    for (uses, members, id) in [
        (
            "app App uses []\n\n",
            "  action go:\n    copyText(\"a\")\n",
            "analyze-undeclared-capability",
        ),
        (
            "app App uses []\n\n",
            "  resource r = exactMIDI() as shape string else empty()\n",
            "analyze-undeclared-capability",
        ),
        (
            "",
            "  action go:\n    showPicker(\"nothing\")\n",
            "bake-picker-id",
        ),
        (
            "",
            "  action a:\n    b()\n  action b:\n    a()\n",
            "syntax-call-cycle",
        ),
    ] {
        let told = [BARE, owner].map(|app| {
            let source = format!("{uses}{app}store Desk():\n{members}");
            refusals(&[("app.contract", &source)])
        });
        let ids: Vec<_> = told[0].iter().map(|(id, _)| &**id).collect();
        assert_eq!(ids, [id], "{members}: {told:?}");
        assert_eq!(told[0], told[1], "{members}");
    }
}

/// An argument is an expression of the owner: what it calls is held to its `where` too.
#[test]
fn a_call_in_an_argument_is_held_to_its_where() {
    for (param, arg, id) in [
        ("number", "4", None),
        ("number", "11", Some("type-refinement-violated")),
        (
            "number where 0..100",
            "11",
            Some("type-refinement-violated"),
        ),
    ] {
        let source = format!("fn half(n: number where 0..10) -> number = n / 2\n\ncomponent App:\n  store desk = Desk(half({arg}))\n  view:\n    text \"x\"\n\nstore Desk(n: {param}):\n  state count = 0\n");
        let told = refusals(&[("app.contract", &source)]);
        assert_eq!(told.first().map(|(id, _)| &**id), id, "{param}: {told:?}");
    }
}

/// A preview gives an action that it leaves out the parameters of the action that the app
/// passes, also where a component takes a store.
#[test]
fn a_preview_infers_an_action_in_an_app_with_a_store() {
    let source = format!(
        "{}\ncomponent Pick:\n  props:\n    pick: action\n    style: sizing?\n  view:\n    column style=[style]:\n      button \"x\" press=pick(\"a\")\n\npreview \"Pick\":\n  Pick()\n",
        SMALL.replace("      Reader()\n", "      Reader()\n      Pick(pick=desk.edit)\n")
    );
    let report = contract::verify_previews_path_json("app.contract".as_ref(), None, Some(&source));
    let report = report.unwrap();
    assert_eq!(report["ok"], true, "{report}");
}

/// Two stores under one alias tell a reader of the platform what two sets of members by hand do.
#[test]
fn what_one_store_knows_of_the_platform_stays_with_its_own_reader() {
    let page = "  resource page = exactPage() as shape Page\n";
    let phone = format!("{page}  derive phone = page.platform == \"ios\"\n  derive both = page.platform == \"ios\"\n");
    let other = format!("{page}  derive both = page.platform == \"web\"\n");
    let app = |a: &str, b: &str, stores: &str, first: (&str, &str), second: (&str, &str)| {
        let source = format!("type Page = {{ platform: string }}\n\nroutes nav:\n  home \"/\" Home\n  far \"/far\" Far\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Home:\n{a}  provide:\n{}  view:\n    First()\n\ncomponent Far:\n{b}  provide:\n{}  view:\n    Second()\n\ncomponent First:\n  inject:\n{}  view:\n    column:\n      if desk.phone:\n        text \"Phone\"\n      if desk.both:\n        text \"Both\"\n\ncomponent Second:\n  inject:\n{}  view:\n    column:\n      if desk.both:\n        text \"Also\"\n{stores}", first.0, second.0, first.1, second.1);
        let source = match stores {
            "" => source.replace("desk.", ""),
            _ => source,
        };
        let root = Folder::app(&[("app.contract", &source)]);
        ["web", "ios"].map(|target| {
            let mut session = contract::CompileSession::for_target(Some(target));
            let plan = session.compile_path(&root);
            let plan = format!("{:?}", plan.unwrap_or_else(|e| panic!("{e:?}")));
            ["\"Phone\"", "\"Both\"", "\"Also\""].map(|text| plan.contains(text))
        })
    };
    let store = "  store desk = ";
    let stores = app(
        &format!("{store}Phone()\n"),
        &format!("{store}Other()\n"),
        &format!("\nstore Phone():\n{phone}\nstore Other():\n{other}"),
        ("    desk\n", "    desk: Phone\n"),
        ("    desk\n", "    desk: Other\n"),
    );
    let by_hand = app(
        &phone,
        &other,
        "",
        ("    phone\n    both\n", "    phone: bool\n    both: bool\n"),
        ("    both\n", "    both: bool\n"),
    );
    assert_eq!(stores, by_hand);
    assert_eq!(by_hand, [[false, true, true], [true, true, true]]);
}

/// An action whose parameter has a `where` is called with all of its arguments and nothing else.
#[test]
fn an_action_with_a_where_is_only_called_whole() {
    let app = |action: &str, provide: &str, screen: &str| {
        contract::compile(&format!("store Desk():\n  state name = \"a\"\n  action edit({action}):\n    name = \"b\"\n\ncomponent App:\n  store desk = Desk()\n  provide:\n    desk\n{provide}  view:\n{screen}"))
    };
    let (open, bounded) = (
        "id: string, value: string",
        "id: string, value: string where !isEmpty",
    );
    let pick = "    Pick()\n\ncomponent Pick:\n  inject:\n    pick: action(string)\n  view:\n    button \"x\" press=pick(\"\")\n";
    let whole = pick
        .replace("action(string)", "action()")
        .replace("pick(\"\")", "pick");
    let reader = "    Reader()\n\ncomponent Reader:\n  inject:\n    desk: Desk\n  provide:\n    pick = desk.edit(\"7\")\n  view:\n";
    let partial = "    pick = desk.edit(\"7\")\n";
    for (action, provide, screen) in [
        (bounded, partial, pick.to_owned()),
        (bounded, "", format!("{reader}{pick}")),
        // The bound of a parameter that has its value already is refused in the same way.
        (
            "id: string where !isEmpty, value: string",
            partial,
            pick.to_owned(),
        ),
        // A whole call is held to the bound, as in an event.
        (
            bounded,
            "    pick = desk.edit(\"7\", \"\")\n",
            whole.clone(),
        ),
    ] {
        let error = app(action, provide, &screen).expect_err(&screen);
        assert!(
            error.id.starts_with("type-refinement-"),
            "{screen}: {error}"
        );
        app(open, provide, &screen).unwrap_or_else(|e| panic!("{screen}: {e}"));
    }
    app(bounded, "    pick = desk.edit(\"7\", \"b\")\n", &whole).unwrap();
}

/// A reply can be any value, so no action with a `where` takes it.
#[test]
fn an_action_with_a_where_does_not_take_a_reply() {
    let store = |to: &str, owner: &str| {
        contract::compile(&format!("source save() -> string:\n  method \"POST\"\n  url \"https://a.example/save\"\n\nstore Desk():\n  state name: string where !isEmpty = \"a\"\n  mutation saved as shape string then accept\n  action accept(value: {to}):\n    if value != \"\":\n      name = value\n  action go:\n    send saved = save()\n\n{owner}"))
    };
    let owner =
        "component App:\n  store desk = Desk()\n  view:\n    button desk.name press=desk.go\n";
    for owner in [owner, BARE] {
        let error = store("string where !isEmpty", owner).expect_err(owner);
        assert_eq!(error.id, "type-refinement-unproved", "{error}");
        assert_eq!(error.span.line, 7, "{error}");
        assert!(error.message.contains("without the `where`"), "{error}");
        store("string", owner).unwrap_or_else(|e| panic!("{owner}: {e}"));
    }
}

/// A parameter is private to its store, so its name can be that of a method or a property.
#[test]
fn a_parameter_can_have_the_name_of_a_property() {
    let app = |members: &str| {
        contract::compile(&format!("store Pager(length: number):\n{members}\ncomponent App:\n  store pages = Pager(7)\n  view:\n    text `${{pages.last}}`\n"))
    };
    app("  derive last = length - 1\n").unwrap();
    let error = app("  derive last = length - 1\n  state find = 0\n").unwrap_err();
    assert_eq!(error.id, "syntax-store-member", "{error}");
}

/// The root has no component above it that could provide a store, also when it reads no member.
#[test]
fn an_inject_of_the_root_needs_a_store_that_it_does_not_read() {
    for view in ["text \"x\"", "text desk.name"] {
        let error = contract::compile(&format!("store Desk():\n  state name = \"a\"\n\ncomponent App:\n  inject:\n    desk: Desk\n  view:\n    {view}\n")).expect_err(view);
        assert_eq!(error.id, "syntax-store-inject", "{view}: {error}");
    }
}
