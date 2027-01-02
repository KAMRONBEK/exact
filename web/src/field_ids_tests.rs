use crate::{prepare, regressions_tests::fixture};

/// The ids of the published fields, and the page.
fn published(view: &str, manifest: Option<&str>) -> (Vec<String>, String) {
    publish(&source(view), manifest)
}

fn source(view: &str) -> String {
    format!(
        "type Part = {{
  id: string,
}}

component App:
  state name = \"children\"
  state value = \"\"
  state kind = \"title\"
  state on = false
  action set(next: string):
    value = next
  action flip:
    on = !on
    kind = \"email\"
  action rename(next: string):
    name = next
  action jump:
    focus(\"children\")
  view:
    column:
{view}
      button \"Flip\" press=flip
component Field:
  props:
    id: string
    value: string
    set: action(next: string)
    save: action
  view:
    column:
      input id=id aria-label=\"Field\" value=value input=set submit=save
"
    )
}

fn publish(source: &str, manifest: Option<&str>) -> (Vec<String>, String) {
    let (_temp, build) = fixture(source);
    if let Some(manifest) = manifest {
        std::fs::write(build.app.join("app.json"), manifest).unwrap();
    }
    let site = prepare(&build).unwrap_or_else(|_| panic!("{source} is not published"));
    let page = std::str::from_utf8(&site.files["index.html"])
        .unwrap()
        .to_owned();
    let ids = page
        .split("<input")
        .skip(1)
        .map(|field| {
            let field = field.split_once('>').unwrap().0;
            let id = field.split_once(" id=\"").unwrap().1;
            id.split_once('"').unwrap().0.to_owned()
        })
        .collect();
    (ids, page)
}

const FIELD: &str = "aria-label=\"Field\" value=value input=set";

#[test]
fn harmless_form_ids_skip_the_guard_scan() {
    let view = format!("      input id=(on ? \"email\" : \"phone\") {FIELD} submit=flip");
    let compiled = contract::compile(&source(&view)).unwrap();
    let plan = super::Plan::new(&compiled);
    assert!(super::find(&plan).is_empty());
    assert!(plan.facts.view.constant_guards.get().is_none());
}

#[test]
fn a_submitting_field_keeps_every_id_that_its_form_does_not_use() {
    let view = format!("      input id=\"name\" {FIELD} submit=flip\n      input id=\"children\" {FIELD}\n      Field(id=\"title\", value=value, set=set, save=flip)\n      Field(id=\"email\", value=value, set=set, save=flip)\n      input id=`field-${{name}}` {FIELD} submit=flip");
    let (ids, page) = published(&view, None);
    assert_eq!(
        ids,
        ["name", "children", "title", "email", "field-children"]
    );
    assert!(!page.contains("@field"));
    assert!(!page.contains(".test(id)"));

    let row = format!("      for row in [1] key=row:\n        input id=\"children\" {FIELD} submit=flip\n      button \"Go\" press=jump");
    let (ids, page) = published(&row, None);
    assert!(ids[0].starts_with("children@") && ids[0] != "children@field");
    assert!(!page.contains("@field"));
}

#[test]
fn a_viewport_list_keeps_the_end_of_its_range() {
    let view = format!("      text (window.width > 600 ? \"wide\" : \"narrow\")\n      for row in [name] key=row:\n        text row\n      input id=\"end\" {FIELD} submit=flip");
    let source = source(&view);
    assert_eq!(
        publish(&source.replace("window.width > 600", "on"), None).0,
        ["end"]
    );
    let facts = "type Facts = { width: number }\ncomponent App:\n  resource window = exactViewport() as shape Facts\n";
    let source = source.replacen("component App:\n", facts, 1);
    assert_eq!(publish(&source, None).0, ["end@field"]);
}

#[test]
fn an_id_that_the_source_decides_needs_no_test_in_the_page() {
    let call = "      if on:\n        Field(id=\"phone\", value=value, set=set, save=flip)\n      Field(id=\"email\", value=value, set=set, save=flip)";
    let state = format!("      input id=kind {FIELD} submit=flip");
    let list = format!("      for part in [\"city\", \"street\"] key=part:\n        input id=part {FIELD} submit=flip");
    for (view, first) in [(call, "email"), (&state, "title"), (&list, "city")] {
        let (ids, page) = published(view, None);
        assert_eq!(ids[0], first);
        assert!(!page.contains(".test(id)"), "{view}");
    }

    // No page takes the first branch of these.
    let never = format!("      if false:\n        input id=\"children\" {FIELD} submit=flip\n      input id=\"email\" {FIELD} submit=flip\n      button \"Go\" press=jump");
    let (ids, page) = published(&never, None);
    assert_eq!(ids, ["email"]);
    assert!(!page.contains("@field"));
    let never = "      if false:\n        Field(id=\"children\", value=value, set=set, save=flip)\n      Field(id=\"email\", value=value, set=set, save=flip)\n      Field(id=\"phone\", value=value, set=set, save=flip)\n      button \"Go\" press=jump";
    let (ids, page) = published(never, None);
    assert_eq!(ids, ["email", "phone"]);
    assert!(!page.contains("@field") && !page.contains(".test(id)"));
    let calls = "      if window.arrangementAvailable:\n        Field(id=\"children\", value=value, set=set, save=flip)\n      Field(id=\"email\", value=value, set=set, save=flip)\n      Field(id=\"phone\", value=value, set=set, save=flip)";
    let facts = "type Facts = { arrangementAvailable: bool }\ncomponent App:\n  resource window = exactViewport() as shape Facts\n";
    let source = source(calls).replacen("component App:\n", facts, 1);
    let (ids, page) = publish(&source, None);
    assert_eq!(ids, ["email", "phone"]);
    assert!(!page.contains("@field"));
}

#[test]
fn an_id_that_hides_a_property_of_the_form_takes_a_suffix() {
    let constant = format!("      input id=\"children\" {FIELD} submit=flip\n      button \"Open\" aria-controls=\"children\" press=jump");
    let (ids, page) = published(&constant, None);
    assert_eq!(ids, ["children@field"]);
    assert!(page.contains(r#"aria-controls="children@field""#));
    assert!(page.contains("node.id?.replace(/^(children)@field$/,'$1')"));

    let asked = format!("      input id=\"disabled\" {FIELD} submit=flip");
    assert_eq!(published(&asked, None).0, ["disabled@field"]);

    let login = "      input id=\"remove\" aria-label=\"User\" autocomplete=\"username\" value=value input=set\n      input id=\"key\" aria-label=\"Key\" type=\"password\" autocomplete=\"current-password\" value=value input=set submit=flip";
    assert_eq!(published(login, None).0, ["remove@field", "key"]);

    let choice = format!("      input id=(on ? \"dataset\" : \"email\") {FIELD} submit=flip");
    let (ids, page) = published(&choice, None);
    assert_eq!(ids, ["email"]);
    assert!(page.contains("(id=>/^(?:dataset)$/.test(id)?id+'@field':id)("));

    let calls = "      Field(id=\"matches\", value=value, set=set, save=flip)\n      Field(id=\"email\", value=value, set=set, save=flip)\n      if on:\n        text \"On\"";
    let (ids, page) = published(calls, None);
    assert_eq!(ids, ["matches@field", "email"]);
    assert!(page.contains("(id=>/^(?:matches)$/.test(id)"));

    let state = "      input id=name aria-label=\"Field\" value=value input=rename submit=flip";
    let (ids, page) = published(state, None);
    assert_eq!(ids, ["children@field"]);
    assert!(page.contains("|children|"));
}

#[test]
fn a_mounted_reference_restores_no_id_that_hides_a_property_of_the_form() {
    let manifest = r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_mounted_references":true}"#;
    for (id, clashes) in [("children", true), ("email", false)] {
        let view = format!(
            "      for row in [1] key=row:\n        input id=\"{id}\" {FIELD} submit=flip\n      button \"Go\" press=jump"
        );
        let (ids, page) = published(&view, Some(manifest));
        assert!(ids[0].starts_with(&format!("{id}@")));
        assert_eq!(page.contains("$&@field"), clashes);
    }
}

#[test]
fn an_optional_id_is_followed_into_its_option() {
    let view = format!(
        "      input id=((on ? some(\"children\") : none) ?? \"email\") {FIELD} submit=flip"
    );
    let (ids, page) = published(&view, None);
    assert_eq!(ids, ["email"]);
    assert!(page.contains("/^(?:children)$/.test(id)") || page.contains("children@field"));
}

#[test]
fn a_reference_beside_a_component_finds_a_field_with_a_suffix() {
    let view = format!("      input id=\"children\" {FIELD} submit=flip\n      button \"Open\" aria-controls=\"children\" press=jump\n      Field(id=\"email\", value=value, set=set, save=flip)\n      Field(id=\"phone\", value=value, set=set, save=flip)");
    let (ids, page) = published(&view, None);
    assert_eq!(ids, ["children@field", "email", "phone"]);
    assert!(page.contains(r#"aria-controls="children@field""#));
}

#[test]
fn field_ids_share_the_publications_constant_guards() {
    let view = format!("      if false:\n        input id=\"children\" {FIELD} submit=flip");
    let compiled = contract::compile(&source(&view)).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    assert!(super::find(&plan).is_empty());
    assert_eq!(plan.facts.view.constant_guards.get().unwrap(), &[(0, 1)]);
}

#[test]
fn a_script_without_ids_asks_for_none() {
    let asked = || panic!("the script reads no id");
    assert_eq!(super::read_authored(asked, "turn()"), "turn()");
    let suffix = || Some(".trim()".to_owned());
    assert_eq!(
        super::read_authored(suffix, "e.target.id"),
        "e.target.id?.trim()"
    );
}

#[test]
fn row_suffixes_follow_list_ids_and_dialog_copies() {
    use super::{authored, Plan};
    for (view, repeated) in [
        ("      button \"Go\" id=\"go\" press=flip", false),
        (
            "      for i in [1, 2] key=i:\n        button \"Go\" id=\"go\" press=flip",
            true,
        ),
        (
            "      for i in [1, 2] key=i:\n        button \"Go\" press=flip",
            false,
        ),
    ] {
        let compiled = contract::compile(&source(view)).unwrap();
        let plan = Plan::new(&compiled);
        assert_eq!(authored(&plan).is_some(), repeated);
        plan.facts
            .dialog_row_ids
            .borrow_mut()
            .insert(0, "go".into());
        assert!(authored(&plan).is_some());
    }
}
