//! The arm that shows a child owns the results of its mutations.
use super::*;

const EDITOR: &str = r#"type Reply = { ok: bool }
api store:
  url "https://example.invalid"
  source save(title: string) -> Reply:
    post "/notes"
    body json

component App:
  state editing = true
  action toggle:
    editing = !editing
  view:
    column:
      button "Edit" press=toggle testId="toggle"
      if editing:
        Editor(dismiss=toggle)

component Editor(dismiss: action):
  state title = ""
  mutation saved as shape Reply then done
    on failed(e):
      title = "retry"
  action done:
    if match saved { case some(v) => v.ok, case none => false }:
      dismiss()
  action save:
    send saved = store.save(title)
  view:
    column:
      input bind=title aria-label="Title"
      button "Save" disabled=pending(saved) press=save testId="save"
      text `${title}|${pending(saved)}|${failed(saved)}|${match saved { case some(v) => v.ok, case none => false }}` testId="status"
"#;

#[test]
fn closing_the_editor_detaches_the_save_until_its_own_reply() {
    let reply = |ok| {
        Outcome::Response(Response {
            status: if ok { 200 } else { 500 },
            headers: vec![],
            body: br#"{"ok":true}"#.to_vec(),
        })
    };
    for a_succeeds in [true, false] {
        let mut r = boot(EDITOR);
        let save = |r: &mut Runner<Items>| {
            press(r, "save").unwrap();
            assert_eq!(text(r, "status"), "|true|false|false");
            let requests = r.take_requests();
            assert_eq!(requests.len(), 1);
            requests[0].ticket
        };
        let a = save(&mut r);
        press(&mut r, "toggle").unwrap();
        assert!(texts(&r, "status").is_empty());
        press(&mut r, "toggle").unwrap();
        assert_eq!(text(&r, "status"), "|false|false|false");
        let b = save(&mut r);
        assert!(r.holds(a) && r.holds(b));
        assert_eq!(r.fulfill(a, reply(a_succeeds)).unwrap(), Some(()));
        assert!(r.holds(b));
        assert_eq!(text(&r, "status"), "|true|false|false");
        assert_eq!(r.fulfill(b, reply(!a_succeeds)).unwrap(), Some(()));
        if a_succeeds {
            assert_eq!(text(&r, "status"), "retry|false|true|false");
            press(&mut r, "toggle").unwrap();
        } else {
            assert!(texts(&r, "status").is_empty());
        }
        press(&mut r, "toggle").unwrap();
        assert_eq!(text(&r, "status"), "|false|false|false");
        assert!(r.take_requests().is_empty());
    }
}

#[test]
fn a_lifted_child_timer_cannot_send_an_arm_owned_mutation() {
    let source = EDITOR.replace(
        "  action save:",
        "  task later mount:\n    after(1, save)\n  action save:",
    );
    let err = contract::compile(&source).expect_err("timer has no editor frame");
    assert_eq!(err.id, "syntax-child-request-state", "{err}");
    assert!(err.message.contains("saved"));
}

fn editor_panel(body: &str, plain_uses: usize) -> String {
    let plain = "      Panel(show=true):\n        text(\"other\")\n".repeat(plain_uses);
    format!(
        r#"type P = {{ n: number }}
component App:
  state editing = true
  state open = true
  action flip:
    open = !open
  view:
    column:
      if editing:
        Panel(show=open):
          Editor()
{plain}
component Panel(show: bool):
  slot
  view:
    column:
      {body}
component Editor:
  mutation saved as shape P[]
  action save:
    send saved = wait()
  view:
    column:
      button("Save", press=save, testId="save")
      text(`${{pending(saved)}}`, testId="pending")
"#
    )
}

#[test]
fn a_mutation_only_fill_follows_the_panels_inner_condition() {
    let mut r = boot(&editor_panel("if show:\n        children", 2));
    press(&mut r, "save").unwrap();
    let a = r.take_requests()[0].ticket;
    assert_eq!(text(&r, "pending"), "true");
    r.act("flip", vec![]).unwrap();
    assert!(texts(&r, "pending").is_empty());
    r.act("flip", vec![]).unwrap();
    assert!(r.holds(a));
    assert_eq!(text(&r, "pending"), "false");
    assert_eq!(r.plan().component_uses.len(), 2, "plain panels stay shared");
}

#[test]
fn a_mutation_only_fill_gets_a_slot_per_yield() {
    let mut r = boot(&editor_panel("children\n      children", 2));
    press(&mut r, "save").unwrap();
    assert_eq!(texts(&r, "pending"), ["true", "false"]);
}

#[test]
fn a_mutation_only_fill_in_a_row_is_refused_even_when_checking_shared_panels() {
    // Eight uses allow the type checker to keep a shared panel.
    let rows = editor_panel("for n in [1, 2] key=n:\n        children", 7);
    let err = contract::compile(&rows).err().expect("a mutation in a row");
    assert_eq!(err.id, "syntax-child-request-place", "{err}");
}

/// `outlet` gives a screen only its parameters, so the refusal names `provide`.
#[test]
fn a_screen_with_a_mutation_is_told_to_take_the_action_from_the_root() {
    let app = |root: &str, screen: &str| {
        contract::compile(&format!(
            "type Saved = {{ ok: bool }}\nroutes nav:\n  home \"/\" Home\ncomponent App:\n{root}  view:\n    main:\n      outlet\ncomponent Home:\n{screen}  view:\n    button \"Save\" press=save\n"
        ))
    };
    let send = "  mutation saved as shape Saved\n  action save:\n    send saved = write()\n";
    let err = app("", send).err().expect("a screen's mutation");
    assert_eq!(err.id, "syntax-child-request-place", "{err}");
    assert!(
        err.to_string()
            .contains("`provide` the action and `inject` it in `Home`"),
        "{err}"
    );
    app(
        &format!("{send}  provide:\n    save\n"),
        "  inject:\n    save: action\n",
    )
    .unwrap();
}
