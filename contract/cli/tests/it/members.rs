//! A component's members across files (LLP 1091.002).

use crate::folder::Folder;
use std::path::PathBuf;

struct App(Folder);
impl App {
    fn new() -> Self {
        let path = Folder::new();
        Self(path)
    }
    fn write(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, source).unwrap();
        path
    }
    fn refuse(&self, root: &str) -> contract::CompileError {
        contract::compile_path(&self.write("app.contract", root)).unwrap_err()
    }
}

const ROOT: &str = "\
use label from \"./label.contract\"
component App
  state count = 1
  members \"./features/counting.contract\"
  state shown = true
  action reset
    count = 0
    step = 0
  view
    column
      text label(count)
      text `${doubled} ${step}`
      button press=bump aria-label=\"Bump\"
        text \"Bump\"
";

const COUNTING: &str = "\
use label from \"./label.contract\"
members App
  state step = count + 1
  derive doubled = count * 2
  action bump
    let was = count
    count = count + step
    shown = label(was) != \"\"
  action tick
    reset()
  task ticker mount
    every(1000, tick)
";

// The same members written where the line stands, and one `fn` for the two
// files' (a `fn`'s name never reaches the plan, LLP 1091).
const FLAT: &str = "\
fn label(n: number) -> string = `${n}`
fn label2(n: number) -> string = `${n}!`
component App
  state count = 1
  state step = count + 1
  derive doubled = count * 2
  action bump
    let was = count
    count = count + step
    shown = label2(was) != \"\"
  action tick
    reset()
  task ticker mount
    every(1000, tick)
  state shown = true
  action reset
    count = 0
    step = 0
  view
    column
      text label(count)
      text `${doubled} ${step}`
      button press=bump aria-label=\"Bump\"
        text \"Bump\"
";

#[test]
fn component_members_across_files_compile_to_the_one_file_plan() {
    let app = App::new();
    app.write("label.contract", "fn label(n: number) -> string = `${n}`\n");
    // The members file's `label` is its own file's, not the root's (D5).
    app.write(
        "features/label.contract",
        "fn label(n: number) -> string = `${n}!`\n",
    );
    app.write("features/counting.contract", COUNTING);
    let root = app.write("app.contract", ROOT);
    let split = contract::compile_path(&root).unwrap();
    let flat = contract::compile(FLAT).unwrap();
    assert_eq!(split.encode(), flat.encode());
}

const SMALL: &str = "\
component App
  state count = 1
  members \"./more.contract\"
  view
    text `${count}`
";

#[test]
fn a_members_file_is_its_listing_components_once() {
    let app = App::new();
    let more = app.write("more.contract", "members Other\n  state step = 1\n");
    let error = app.refuse(SMALL);
    assert_eq!(error.id, "contract-members-owner", "{error}");
    assert_eq!(
        error.file.as_deref(),
        Some(more.canonicalize().unwrap().as_path())
    );
    assert!(error.message.contains("`members App`"), "{}", error.message);

    app.write("more.contract", "fn step() -> number = 1\n");
    let error = app.refuse(SMALL);
    assert_eq!(error.id, "contract-members-owner", "{error}");
    assert_eq!((error.span.line, error.span.col), (3, 3), "{error}");

    app.write("more.contract", "members App\n  state step = 1\n");
    let twice = SMALL.replace("  view", "  members \"./more.contract\"\n  view");
    let error = app.refuse(&twice);
    assert_eq!(error.id, "contract-members-twice", "{error}");
    assert_eq!(error.span.line, 4, "{error}");

    // Reached by a `use` and listed by no line, its members are no one's.
    app.write(
        "lib.contract",
        "fn one() -> number = 1\nmembers App:\n  state step = 1\n",
    );
    let error =
        app.refuse("use one from \"./lib.contract\"\ncomponent App\n  view\n    text `${one()}`\n");
    assert_eq!(error.id, "contract-members-unlisted", "{error}");
}

#[test]
fn a_member_declared_in_two_of_a_components_files_names_both() {
    let app = App::new();
    app.write(
        "more.contract",
        "members App\n  derive step = 2\n  state count = 2\n",
    );
    let error = app.refuse(SMALL);
    assert_eq!(error.id, "contract-members-duplicate", "{error}");
    assert_eq!(error.span.line, 3, "{error}");
    assert!(
        error.message.contains("app.contract") && error.message.contains("more.contract"),
        "{}",
        error.message
    );
    assert_eq!(error.related.len(), 1);
    assert_eq!(error.related[0].span.line, 2);
}

const PROVIDING: &str = r#"component App:
  members "./domain.contract"
  view:
    Child()

component Child:
  inject:
    x: number
  view:
    text `${x}`
"#;

#[test]
fn a_members_provide_is_the_components_own() {
    let app = App::new();
    let domain = "  state x = 1\n  provide:\n    x";
    app.write("domain.contract", &format!("members App:\n{domain}\n"));
    let root = app.write("app.contract", PROVIDING);
    let flat = PROVIDING.replace(r#"  members "./domain.contract""#, domain);
    assert_eq!(
        contract::compile_path(&root).unwrap().encode(),
        contract::compile(&flat).unwrap().encode()
    );
}

#[test]
fn provided_expressions_use_their_files_imports_in_either_order() {
    let app = App::new();
    let ty = "type Metric = { value: number }\n";
    app.write("types.contract", ty);
    app.write(
        "domain.contract",
        "use Metric from \"./types.contract\"\nmembers App:\n  provide:\n    x = Metric(value=n).value\n",
    );
    app.write(
        "edit.contract",
        "members App:\n  provide:\n    edit = bump\n",
    );
    let root = r#"component App:
  state n = 1
  action bump:
    n = n + 1
  FILES
  provide:
    label = "Count"
  view:
    Child()
component Child:
  inject:
    x: number
    label: string
    edit: action
  view:
    button `${label} ${x}` press=edit
"#;
    let flat = root.replace("  FILES\n", "").replace(
        "  provide:",
        "  provide:\n    x = Metric(value=n).value\n    edit = bump",
    );
    let expected = contract::compile(&format!("{ty}{flat}")).unwrap().encode();
    for (a, b) in [("domain", "edit"), ("edit", "domain")] {
        let lines = format!("members \"./{a}.contract\"\n  members \"./{b}.contract\"");
        let path = app.write("app.contract", &root.replace("FILES", &lines));
        assert_eq!(contract::compile_path(&path).unwrap().encode(), expected);
    }
}

#[test]
fn a_repeated_provided_name_points_to_both_files() {
    let app = App::new();
    let more = app.write(
        "domain.contract",
        "members App:\n  state n = 2\n  provide:\n    x = n\n",
    );
    let binding = "  provide:\n    x = 1\n";
    app.write("first.contract", &format!("members App:\n{binding}"));
    for (first, file) in [
        (binding, "app.contract"),
        ("  members \"./first.contract\"\n", "first.contract"),
    ] {
        let err = app.refuse(&PROVIDING.replace("  members", &format!("{first}  members")));
        assert_eq!(err.id, "contract-members-duplicate", "{err}");
        assert!(
            err.message.contains("provided") && err.message.contains("`x`"),
            "{err}"
        );
        assert_eq!(
            err.file.as_deref(),
            Some(more.canonicalize().unwrap().as_path())
        );
        assert_eq!((err.span.line, err.span.col), (4, 5));
        let [other] = &*err.related else {
            panic!("expected the first binding")
        };
        assert!(other.file.as_ref().unwrap().ends_with(file));
        assert_eq!((other.span.line, other.span.col), (3, 5));
    }

    let twice = format!("{binding}  provide:\n    y = 2\n");
    app.write("domain.contract", &format!("members App:\n{twice}"));
    assert_eq!(app.refuse(PROVIDING).id, "syntax-duplicate-declaration");
    let root = PROVIDING.replace("  members \"./domain.contract\"\n", &twice);
    assert_eq!(app.refuse(&root).id, "syntax-duplicate-declaration");
}

#[test]
fn a_members_block_holds_members_only() {
    let app = App::new();
    for section in [
        "view\n    text \"x\"",
        "props\n    x: number",
        "inject:\n    x: number",
        "slot",
        "slot title",
        "tool mark reads \"Mark\" = mark",
        "members \"./other.contract\"",
    ] {
        app.write(
            "more.contract",
            &format!("members App\n  state step = 1\n  {section}\n"),
        );
        let error = app.refuse(SMALL);
        assert_eq!(error.id, "syntax-members-section", "{section}: {error}");
        assert!(error.message.contains("`provide`"), "{error}");
    }
    // A word that is no section anywhere keeps its own refusal and remedy.
    for (section, id, remedy) in [
        ("states x = 1", "syntax-unknown-section", "`state`"),
        ("timer tick = 100", "syntax-unknown-section", "`task`"),
        ("foo x = 1", "syntax-unknown-section", "`foo`"),
        ("contract:", "syntax-contract-block", "app.test.contract"),
    ] {
        app.write(
            "more.contract",
            &format!("members App\n  state n = 0\n  {section}\n"),
        );
        let error = app.refuse(SMALL);
        assert_eq!(error.id, id, "{section}: {error}");
        assert!(error.message.contains(remedy), "{section}: {error}");
        assert!(!error.message.contains("component's own body"), "{error}");
    }
}

#[test]
fn a_members_file_is_checked_where_it_is_written() {
    let app = App::new();
    // A refusal in a member points at its own file and line.
    let more = app.write(
        "more.contract",
        "members App\n  action bump\n    count = \"many\"\n",
    );
    let error = app.refuse(SMALL);
    assert_eq!(
        error.file.as_deref(),
        Some(more.canonicalize().unwrap().as_path()),
        "{error}"
    );
    assert_eq!(error.span.line, 3, "{error}");

    // A child's members file sees its props and is held to a child's rules.
    let root = "\
component App
  view
    Row(start=1)
component Row
  props
    start: number
  members \"./row.contract\"
  view
    text `${shown}`
";
    let row = app.write("row.contract", "members Row\n  state shown = start + 1\n");
    contract::compile_path(&app.write("app.contract", root)).unwrap();
    app.write(
        "row.contract",
        "type Time = {\n  epochAtZero: number,\n}\nmembers Row\n  state shown = start + 1\n  resource now = exactDelivery() as shape Time\n",
    );
    let error = app.refuse(root);
    assert_eq!(error.id, "type-child-resource", "{error}");
    assert_eq!(
        error.file.as_deref(),
        Some(row.canonicalize().unwrap().as_path()),
        "{error}"
    );
}

#[test]
fn a_members_file_formats_as_a_component_does() {
    let src = "members App
  state picked = 0
  action pick(x: option<string>)
    picked = 1
  provide:
    picked
    choose = pick
";
    let formatted =
        contract_syntax::fmt::format(&src.replace("    picked\n", "    picked = picked\n"))
            .unwrap();
    assert_eq!(formatted, src);
    let root = "component App\n  members \"./more.contract\"\n  view\n    text \"x\"\n";
    assert_eq!(contract_syntax::fmt::format(root).unwrap(), root);
}

#[test]
fn a_member_in_another_file_shadows_a_timeline_as_one_written_here_does() {
    let app = App::new();
    let root = "\
timeline Pending
keyframes p
  to opacity=0
component App
  members \"./more.contract\"
  view
    text \"x\" animation=\"p 1s\" animation-timeline=Pending
";
    app.write(
        "more.contract",
        "members App\n  state Pending = \"--drag\"\n",
    );
    let split = contract::compile_path(&app.write("app.contract", root)).unwrap();
    let flat = root.replace(
        "  members \"./more.contract\"\n",
        "  state Pending = \"--drag\"\n",
    );
    let flat = contract::compile(&flat).unwrap();
    assert_eq!(split.encode(), flat.encode());
}

#[test]
fn a_text_with_no_path_names_no_members_file() {
    let error = contract::compile(SMALL).unwrap_err();
    assert_eq!(error.id, "contract-use-unresolved", "{error}");
    let block = "members App\n  state step = 1\ncomponent App\n  view\n    text \"x\"\n";
    let error = contract::compile(block).unwrap_err();
    assert_eq!(error.id, "contract-members-unlisted", "{error}");
    let (result, _) = contract::compile_warned(SMALL);
    assert_eq!(result.unwrap_err().id, "contract-use-unresolved");
}

#[test]
fn a_param_in_a_members_files_state_is_refused_as_in_the_components_own() {
    let app = App::new();
    let root = "\
component App
  params
    fill: color = \"#ffffff\"
  members \"./more.contract\"
  view
    column background-color=\"param.fill\"
      text c
";
    app.write("more.contract", "members App\n  state c = \"param.fill\"\n");
    let error = app.refuse(root);
    assert_eq!(error.id, "forma-param-scope", "{error}");
    assert_eq!(error.span.source_id, 1, "{error}");
}

#[test]
fn fmt_uses_writes_no_use_back_to_the_file_that_lists_a_members_file() {
    let app = App::new();
    let root = app.write(
        "app.contract",
        "fn helper() -> number = 1\ncomponent App:\n  members \"./more.contract\"\n  view:\n    text `${value}`\n",
    );
    let more = app.write("more.contract", "members App\n  derive value = helper()\n");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["fmt", "--uses"])
        .arg(&root)
        .output()
        .unwrap();
    let written = std::fs::read_to_string(&more).unwrap();
    assert!(
        !written.contains("use helper"),
        "{written}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let error = contract::compile_path(&root).unwrap_err();
    assert_eq!(error.id, "contract-use-missing", "{error}");
}

#[test]
fn an_initializer_sees_another_files_members_as_it_sees_its_own() {
    // The action in the members file cannot supply an initializer's call.
    // The function still needs its own `use`.
    let app = App::new();
    app.write(
        "math.contract",
        "fn one() -> number = 1\nfn helper(x: number) -> number = x\n",
    );
    app.write("more.contract", "members App\n  action helper\n    n = 1\n");
    let error = app.refuse(
        "use one from \"./math.contract\"\ncomponent App\n  state n = helper(one())\n  members \"./more.contract\"\n  view\n    text `${n}`\n",
    );
    assert_eq!(error.id, "contract-use-missing", "{error}");
}

#[test]
fn a_state_initializer_finds_later_members_before_another_files_data() {
    let app = App::new();
    app.write("value.txt", "unrelated");
    app.write(
        "math.contract",
        "data base: string from \"./value.txt\"\ndata step: string from \"./value.txt\"\nfn one() -> number = 1\n",
    );
    app.write("more.contract", "members App\n  state step = base + 1\n");
    let root = app.write(
        "app.contract",
        r#"use one from "./math.contract"
component App:
  state total = base + step
  members "./more.contract"
  state base = one()
  view:
    text total.toString()
"#,
    );
    let plan = contract::compile_path(&root).unwrap();
    let slots: Vec<_> = plan.slots.iter().map(|s| plan.str(s.name)).collect();
    assert_eq!(slots, ["base", "step", "total"]);
}

#[test]
fn an_action_named_like_a_method_is_the_components_wherever_it_is_written() {
    let app = App::new();
    let root = "\
component App
  state count = 0
  members \"./more.contract\"
  view
    button press=trim(1) aria-label=\"Trim\"
      text count.toString()
";
    app.write(
        "more.contract",
        "members App\n  action trim(n: number)\n    count = n\n",
    );
    let split = contract::compile_path(&app.write("app.contract", root)).unwrap();
    let flat = root.replace(
        "  members \"./more.contract\"\n",
        "  action trim(n: number)\n    count = n\n",
    );
    assert_eq!(split.encode(), contract::compile(&flat).unwrap().encode());

    // A method call the component's action would capture is refused, as in
    // one file.
    let root = root.replace("text count.toString()", "text \" x \".trim()");
    let error = app.refuse(&root);
    assert_eq!(error.id, "syntax-method-shadowed", "{error}");
    assert_eq!(error.span.source_id, 0, "{error}");
    // And a free call of a method's name no file declares, as in one file.
    app.write(
        "more.contract",
        "members App\n  action other\n    count = 1\n",
    );
    let error = app.refuse(&root.replace("text \" x \".trim()", "text \"x\""));
    assert_eq!(error.id, "syntax-method-form", "{error}");
}

#[test]
fn a_member_shares_its_name_with_a_shape_as_in_one_file() {
    let app = App::new();
    let root = "\
type Item = {
  value: number,
}
component App
  state Item = 0
  members \"./more.contract\"
  state item = Item(value=1)
  view
    text item.value.toString()
";
    app.write("more.contract", "members App\n  state extra = 0\n");
    let split = contract::compile_path(&app.write("app.contract", root)).unwrap();
    let flat = root.replace("  members \"./more.contract\"\n", "  state extra = 0\n");
    assert_eq!(split.encode(), contract::compile(&flat).unwrap().encode());
}

#[test]
fn a_members_files_own_fn_is_renamed_away_from_the_components_bindings() {
    // `save(1)` in the listing file is the action; the members file's private `fn save` must
    // not capture it.
    let app = App::new();
    app.write(
        "more.contract",
        "fn save(x: number) -> number = x + 100\nmembers App:\n  state extra = 0\n",
    );
    let root = "\
component App
  state n = 0
  action save(value: number)
    n = value
  members \"./more.contract\"
  view
    Button(onSave=save(1))
component Button
  props
    onSave: action
  view
    button press=onSave aria-label=\"Save\"
      text \"Save\"
";
    contract::compile_path(&app.write("app.contract", root)).unwrap();

    // A shape only the members file declares is not the listing file's to
    // call, as it would not be had the block been written there.
    app.write(
        "more.contract",
        "type Item = {\n  value: number,\n}\nmembers App:\n  state extra = 0\n",
    );
    let root = "\
component App
  state Item = 0
  state item = Item(value=1)
  members \"./more.contract\"
  view
    text item.value.toString()
";
    let split = app.refuse(root);
    let flat = root.replace("  members \"./more.contract\"\n", "  state extra = 0\n");
    let flat = contract::compile(&flat).unwrap_err();
    assert_eq!(split.id, flat.id, "{split}");
}

#[test]
fn a_method_name_is_decided_where_the_call_is_written() {
    let app = App::new();
    let root = "\
use label from \"./more.contract\"
component App
  state count = 0
  members \"./more.contract\"
  view
    text label()
";
    // A `fn` in a members file is outside the component: the block's action
    // `trim` neither shadows its method call nor permits its free call.
    let block = "members App\n  action trim(n: number)\n    count = n\n";
    app.write(
        "more.contract",
        &format!("fn label() -> string = \" x \".trim()\n{block}"),
    );
    contract::compile_path(&app.write("app.contract", root)).unwrap();
    app.write(
        "more.contract",
        &format!("fn label() -> string = trim(\" x \")\n{block}"),
    );
    assert_eq!(app.refuse(root).id, "syntax-method-form");

    // Nor does it reach a component the members file declares.
    let card = "component Card\n  view\n    text \"  hi  \".trim()\n";
    app.write(
        "more.contract",
        &format!("fn label() -> string = \"x\"\n{block}{card}"),
    );
    contract::compile_path(&app.write("app.contract", root)).unwrap();
    let card = "component Card\n  view\n    text trim(\"  hi  \")\n";
    app.write(
        "more.contract",
        &format!("fn label() -> string = \"x\"\n{block}{card}"),
    );
    assert_eq!(app.refuse(root).id, "syntax-method-form");
}

#[test]
fn a_deferred_refusal_is_reported_with_the_rest() {
    let app = App::new();
    app.write("more.contract", "members App\n  state extra = 0\n");
    let root = app.write(
        "app.contract",
        "component App\n  state count = 0\n  members \"./more.contract\"\n  action bad\n    count = \"bad\"\n  view\n    text trim(\" x \")\n",
    );
    let Err(errors) = contract::compile_path_all(&root, false) else {
        panic!("compiled")
    };
    let ids: Vec<&str> = errors.iter().map(|e| e.id.as_str()).collect();
    assert!(ids.contains(&"syntax-method-form"), "{ids:?}");
    assert!(ids.contains(&"type-assign"), "{ids:?}");
}

#[test]
fn a_method_call_in_a_block_template_counts_the_components_actions() {
    let app = App::new();
    let root = "\
component App
  state count = 0
  members \"./more.contract\"
  view
    text label
";
    app.write(
        "more.contract",
        "members App\n  state label = `${\"  hi  \".trim()}`\n  action trim(s: string)\n    count = 1\n",
    );
    assert_eq!(app.refuse(root).id, "syntax-method-shadowed");
    // A method call in a block counts the declarations of its own file, as
    // any call does: another component's action there shadows it too.
    app.write(
        "more.contract",
        "members App\n  derive label = \" x \".trim()\ncomponent Card\n  action trim\n    let x = 1\n  view\n    text \"c\"\n",
    );
    assert_eq!(app.refuse(root).id, "syntax-method-shadowed");
}

#[test]
fn a_binding_outside_the_block_still_renames_the_listing_files_declarations() {
    // `Card` stays in the members file; its `save` and `Item` are that file's
    // bindings, which a listing file's `fn` or shape must not capture.
    let app = App::new();
    app.write(
        "more.contract",
        "component Card\n  state save = 0\n  state shown = save(1)\n  view\n    text shown.toString()\nmembers App\n  state extra = 0\n",
    );
    let error = app.refuse(
        "use Card from \"./more.contract\"\nfn save(x: number) -> number = x + 100\ncomponent App:\n  state n = save(1)\n  members \"./more.contract\"\n  view:\n    column:\n      text n.toString()\n      Card()\n",
    );
    assert_eq!(error.id, "type-unknown-function", "{error}");
    app.write(
        "more.contract",
        "members App\n  state extra = 0\ncomponent Card\n  state Item = 0\n  state item = Item(value=1)\n  view\n    text item.value.toString()\n",
    );
    let error = app.refuse(
        "use Card from \"./more.contract\"\ntype Item = {\n  value: number,\n}\ncomponent App:\n  members \"./more.contract\"\n  view:\n    Card()\n",
    );
    assert_eq!(error.id, "type-unknown-function", "{error}");
}

#[test]
fn a_block_call_counts_its_own_files_spliced_actions_too() {
    // `more.contract` is a members file of `App` and lists `card.contract`
    // for its own `Card`: a call in its block counts `Card`'s actions too.
    let app = App::new();
    app.write(
        "card.contract",
        "members Card\n  action trim\n    let x = 1\n",
    );
    let more =
        "component Card\n  members \"./card.contract\"\n  view\n    text \"c\"\nmembers App\n";
    app.write(
        "more.contract",
        &format!("{more}  derive shown = \" x \".trim()\n"),
    );
    let root = "\
use Card from \"./more.contract\"
component App
  members \"./more.contract\"
  view
    column
      text shown
      Card()
";
    let error = app.refuse(root);
    assert_eq!(error.id, "syntax-method-shadowed", "{error}");
    assert_eq!(error.span.source_id, 1, "{error}");
    app.write(
        "more.contract",
        &format!("{more}  derive shown = trim(\" x \")\n"),
    );
    contract::compile_path(&app.write("app.contract", root)).unwrap();
}

#[test]
fn members_can_declare_a_private_target_for_the_view() {
    let app = App::new();
    app.write(
        "id.contract",
        "members Entry:\n  derive fieldID = localId(\"field\")\n",
    );
    let source = r#"component App:
  view:
    Entry()
component Entry:
  members "./id.contract"
  action edit:
    focus(fieldID)
  view:
    input id=fieldID aria-label="Name"
"#;
    let split = contract::compile_path(&app.write("app.contract", source)).unwrap();
    let flat = contract::compile(&source.replace(
        r#"members "./id.contract""#,
        r#"derive fieldID = localId("field")"#,
    ))
    .unwrap();
    assert_eq!(split.encode(), flat.encode());
}

#[test]
fn formatting_and_migrating_members_keeps_the_owners_store_and_imported_style() {
    let app = App::new();
    let root = app.write("app.contract", "store Desk:\n  state draft = \"\"\n  action edit(value: string):\n    draft = value\ncomponent App:\n  store desk = Desk()\n  members \"./part.contract\"\n  view:\n    button desk.draft press=reset\n");
    app.write("styles.contract", "style Card:\n  padding=12\n");
    let style = "use Card from \"./styles.contract\"\ncomponent Note:\n  view:\n    text \"Note\" style=[Card]\n";
    for (start, call) in [
        ("", "desk.edit(\"a\")"),
        (style, "desk.edit(\"b\")"),
        (style, "let value = 1"),
    ] {
        let source = format!(
            "{start}members App:\n  state names: string[] = []\n  action reset:\n    {call}  \n"
        );
        let part = app.write("part.contract", &source);
        let before = contract::compile_path(&root).unwrap().encode();
        let mut session = contract::CompileSession::new();
        for canonical in [false, true] {
            let formatted =
                contract::format_source_at(&part, &source, canonical, |_| Ok(())).unwrap();
            assert!(formatted.contains(call));
            app.write("part.contract", &formatted);
            assert_eq!(contract::compile_path(&root).unwrap().encode(), before);
        }
        let legacy = source.replace("string[]", "list<string>");
        let after = session.migrate_path_source(&part, &legacy).unwrap();
        assert!(after.contains("names: string[]"));
        app.write("part.contract", &after);
        assert_eq!(contract::compile_path(&root).unwrap().encode(), before);
    }
}

/// The `app.contract` beside a members file can be missing or belong to another app.
#[test]
fn a_members_file_keeps_its_own_error_if_app_contract_is_not_its_owner() {
    let app = App::new();
    app.write("main.contract", "store Desk:\n  action edit(value: string):\n    let same = value\ncomponent App:\n  store desk = Desk()\n  members \"./part.contract\"\n  view:\n    text \"x\"\n");
    let source = "members App:\n  action reset:\n    desk.edit(\"a\")\n";
    let part = app.write("part.contract", source);
    for entry in [None, Some("component App:\n  view:\n    text missing(\n")] {
        if let Some(entry) = entry {
            app.write("app.contract", entry);
        }
        for canonical in [false, true] {
            let error =
                contract::format_source_at(&part, source, canonical, |_| Ok(())).unwrap_err();
            let file = error.file.as_ref().and_then(|f| f.file_name()?.to_str());
            assert_eq!(
                (&*error.id, file),
                ("syntax-expected-statement", Some("part.contract")),
                "{entry:?}"
            );
        }
    }
}
