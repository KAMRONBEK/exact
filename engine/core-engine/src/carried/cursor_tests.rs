use crate::failure_tests::{Host, Op};
use exact_engine_api::Engine;
#[cfg(not(exact_host_appkit))]
use exact_engine_api::{Answered, Question};

#[cfg(all(exact_native, exact_host_appkit))]
fn cursors(host: &mut Host, names: &[&str]) -> Vec<Option<String>> {
    names
        .iter()
        .map(|name| {
            let node = host.node(name);
            let row = host.scene.row::<exact_scene::PointerTarget>(node);
            row.map(|(_, cursor)| cursor.clone())
        })
        .collect()
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_constant_cursor_needs_no_other_paint() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      view cursor="grab" testId="constant"
      view cursor="auto" testId="auto"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    assert_eq!(
        cursors(&mut host, &["constant", "auto"]),
        [Some("grab".into()), None]
    );
}

#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_bound_cursor_follows_its_state_and_leaves_with_auto() {
    let plan = contract::compile(
        r#"component App:
  state shape = "grab"
  state words = ["text", "move"]
  action next:
    shape = shape == "grab" ? "grabbing" : "auto"
  action down(e: PointerEvent):
    shape = "grab"
  view:
    column:
      button "Next" press=next testId="next"
      view cursor=shape testId="state"
      view cursor=(shape == "grab" ? "pointer" : "auto") testId="choice"
      view cursor=shape pointerdown=down testId="heard"
      for word in words key=word:
        view cursor=word testId=word
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let names = ["state", "choice", "heard", "text", "move"];
    let some = |s: &str| Some(s.to_string());
    let rows = [some("text"), some("move")];
    for step in [
        [some("grab"), some("pointer"), some("grab")],
        [some("grabbing"), None, some("grabbing")],
        [None, None, some("")],
    ] {
        assert_eq!(cursors(&mut host, &names), [&step[..], &rows].concat());
        host.apply(&Op::Press("next"));
        host.apply(&Op::Present);
    }
}

#[cfg(not(exact_host_appkit))]
#[test]
fn another_host_ignores_a_bound_cursor() {
    let plan = contract::compile(
        r#"component App:
  state shape = "grab"
  state words = ["text", "move"]
  action next:
    shape = "not a cursor"
  view:
    column:
      button "Next" press=next testId="next"
      view cursor=shape testId="state"
      view cursor=(shape == "grab" ? "pointer" : "auto")
      for word in words key=word:
        view cursor=word
      text shape testId="shape"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    host.apply(&Op::Present);
    let pressed = host.apply(&Op::Press("next"));
    let shown = host.apply(&Op::Present);
    let node = host.node("shape");
    let text = host.engine.sync(Question::Text { node });
    let expected = Answered::Texts(vec!["not a cursor".into()]);
    assert_eq!(text, Ok(expected), "{pressed} {shown}");
}
