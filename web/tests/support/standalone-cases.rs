//! The authored cases that the runner and the published page both take.
use super::*;

pub(super) const STRING_WRITES: &str = r#"component App
  state a = ""
  state b = ""
  action run
    a = "x"
    b = ""
  view
    main
      button press=run testId="run"
        text "Run"
      text b testId="b"
"#;

pub(super) fn snapshot_read() -> Case<'static> {
    let authored = STRING_WRITES.replace(r#"    b = """#, "    b = a");
    let error = contract::compile(&authored).unwrap_err();
    assert_eq!(error.id, "analyze-read-after-assign");
    Case {
        plan: Some(|b| {
            let mut body = Asm::new();
            body.str(b.str("x"))
                .store_slot(SlotsId(0))
                .load_slot(SlotsId(0))
                .store_slot(SlotsId(1));
            body
        }),
        ..press("snapshot_read", STRING_WRITES, &["b"])
    }
}

pub(super) fn identity_write() -> Case<'static> {
    press(
        "identity_write",
        r#"component App
  state a = 1
  state b = 0
  action run
    a = a
    b = a
  view
    main
      button press=run testId="run"
        text "Run"
      text a.toString() testId="a"
      text b.toString() testId="b"
"#,
        &["a", "b"],
    )
}

pub(super) fn negative_argument() -> Case<'static> {
    Case {
        name: "negative_argument",
        source: r#"component App
  state n = 0
  action adjust(step: number)
    n = n >= 0 ? n - step : 0
  view
    main
      input submit=adjust("x".indexOf("!")) aria-label="Adjust" testId="run"
      text n.toString() testId="out"
"#,
        control: "run",
        event: Some(Event::Submit),
        plan: None,
        browser_event: json!({"kind":"submit"}),
        reads: &["out"],
    }
}

pub(super) const NUMERIC_WRITE: &str = r#"component App
  state output = 0
  action run
    output = 3
  view
    main
      button press=run testId="run"
        text "Run"
      text output.toString() testId="out"
"#;

pub(super) fn branch_operand() -> Case<'static> {
    Case {
        plan: Some(|_| {
            let mut body = Asm::new();
            let no = body.label();
            let end = body.label();
            body.number(2.0)
                .bool(false)
                .jump_if_false(no)
                .simple(Opcode::Neg)
                .number(0.0)
                .jump(end)
                .place(no)
                .number(0.0)
                .place(end)
                .simple(Opcode::Add)
                .store_slot(SlotsId(0));
            body
        }),
        ..press("branch_operand", NUMERIC_WRITE, &["out"])
    }
}

pub(super) fn branch_local() -> Case<'static> {
    Case {
        plan: Some(|b| {
            let mut body = Asm::new();
            let no = body.label();
            let end = body.label();
            let empty = b.str("");
            body.bool(true)
                .jump_if_false(no)
                .str(b.str("yes"))
                .bind_local()
                .str(empty)
                .jump(end)
                .place(no)
                .str(b.str("no"))
                .bind_local()
                .str(empty)
                .place(end)
                .load_local(0)
                .simple(Opcode::Concat)
                .drop_local()
                .store_slot(SlotsId(0));
            body
        }),
        ..press("branch_local", STRING_BRANCH, &["out"])
    }
}

pub(super) fn option_argument() -> Case<'static> {
    press(
        "option_argument",
        r#"component App
  state n = 0
  state flag = false
  action run(p: option<number>)
    flag = p != p
  view
    main
      button press=run(some(n / n)) testId="run"
        text "Run"
      text flag.toString() testId="out"
"#,
        &["out"],
    )
}

pub(super) fn unused_local() -> Case<'static> {
    let huge = "a".repeat((1 << 25) + 1);
    Case {
        name: "unused_local",
        source: r#"component App
  state done = false
  action edit(value: string)
    let size = (value + value).length
    done = true
  view
    main
      input input=edit aria-label="Edit" testId="run"
      text done.toString() testId="out"
"#,
        control: "run",
        event: Some(Event::Input(huge.into())),
        plan: None,
        browser_event: json!({"kind":"longEdit","length":(1 << 25) + 1}),
        reads: &["out"],
    }
}

pub(super) fn refused_edit() -> Case<'static> {
    Case {
        name: "refused_edit",
        source: r#"component App
  state word = ""
  state n = 1
  action edit(value: string)
    word = value
    n = 1 / value.indexOf("a")
  view
    main
      input value=word input=edit aria-label="Word" testId="draft"
      text word testId="out"
      text n.toString() testId="n"
"#,
        control: "draft",
        event: Some(Event::Input("a".into())),
        plan: None,
        browser_event: json!({"kind":"edit","value":"a"}),
        reads: &["draft", "out", "n"],
    }
}

pub(super) fn option_derive() -> Case<'static> {
    Case {
        name: "option_derive",
        source: r#"component App
  state n = 1
  derive ratio = some(1 / n)
  action submit
    n = n == 1 ? 0 : 1
  view
    main
      input submit=submit aria-label="Submit" testId="run"
      text (ratio == some(1)).toString() testId="out"
      text n.toString() testId="n"
"#,
        control: "run",
        event: Some(Event::Submit),
        plan: None,
        browser_event: json!({"kind":"submit"}),
        reads: &["out", "n"],
    }
}

pub(super) fn derive_guard() -> Case<'static> {
    press(
        "derive_guard",
        r#"component App
  state n = 0
  state word = "x"
  derive product = n * word.length
  action run
    n = 1
  view
    main
      button press=run testId="run"
        text "Run"
      text n.toString() testId="out"
"#,
        &["out"],
    )
}

pub(super) fn hidden_handler() -> Case<'static> {
    Case {
        name: "hidden_handler",
        source: r#"component App:
  state flag = false
  action flip:
    flag = !flag
  view:
    main:
      input submit=flip aria-label="Toggle" testId="run"
      if false:
        button press=flip testId="hidden":
          text "Toggle"
      text flag.toString() testId="out"
"#,
        control: "run",
        event: Some(Event::Submit),
        plan: None,
        browser_event: json!({"kind":"submit"}),
        reads: &["hidden", "out"],
    }
}

pub(super) fn single_submit() -> Case<'static> {
    Case {
        name: "single_submit",
        source: r#"component App
  state name = ""
  action send
    name = "ok"
  view
    main
      input submit=send aria-label="Name" testId="run"
      text name testId="out"
"#,
        control: "run",
        event: Some(Event::Submit),
        plan: None,
        browser_event: json!({"kind":"submit"}),
        reads: &["out"],
    }
}

pub(super) fn composition_cancel() -> Case<'static> {
    Case {
        name: "composition_cancel",
        source: r#"component App:
  state draft = ""
  state count = 0
  state sent = false
  action edit(value: string):
    draft = value
    count = count + 1
  action submit:
    sent = !sent
  view:
    main:
      input value=draft input=edit aria-label="Draft" testId="draft"
      input submit=submit aria-label="Submit" testId="run"
      text count.toString() testId="count"
      text sent.toString() testId="sent"
"#,
        control: "draft",
        event: None,
        plan: None,
        browser_event: json!({"kind":"cancel","heard":["候",""]}),
        reads: &["draft", "count", "sent"],
    }
}

pub(super) fn scoped_submit() -> Case<'static> {
    Case {
        name: "scoped_submit",
        source: r#"fn twice(x: string) -> string = x + x
component App:
  state s = " a "
  action submit:
    let t = twice(s.trim())
    s = t
  view:
    main:
      input submit=submit aria-label="Submit" testId="run"
      text s testId="out"
"#,
        control: "run",
        event: Some(Event::Submit),
        plan: None,
        browser_event: json!({"kind":"submit"}),
        reads: &["out"],
    }
}
