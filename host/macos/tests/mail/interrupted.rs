#[test]
#[ignore = "disables and moves fields during an edit on the worker"]
fn interrupted_edits_on_appkit() {
    exercise_interrupted(true);
}

#[test]
#[ignore = "disables and moves fields during an edit with the worker disabled"]
fn interrupted_edits_on_main() {
    exercise_interrupted(false);
}

fn exercise_interrupted(worker: bool) {
    super::exercise_list_fixture(
        worker,
        "Interrupted",
        r##"routes nav:
  home "/"
  cover "/cover"
component App:
  state mode = ""
  state user = ""
  state pass = ""
  state loose = ""
  state later = ""
  state ends = 0
  state picks = 0
  state inputs = 0
  state note = ""
  state report = ""
  state rich = ""
  state copies = ""
  state query = ""
  state held = "held"
  action follow(url: string):
    nav = push(nav, url)
  action cover:
    nav = push(nav, "/cover")
  action uncover:
    nav = back(nav)
  action hear(value: string):
    loose = value
  action ask(value: string):
    query = value
    inputs = inputs + 1
  action jot(value: string, e: InputEvent):
    let data = match e.data { case some(s) => s, case none => "-" }
    report = `${e.inputType}[${data}]${e.selectionStart};`
    note = value
    inputs = inputs + 1
  action ended(data: string):
    ends = ends + 1
  action pick(e: InputEvent):
    report = report + `move[${e.value}]${e.selectionStart};`
    picks = picks + 1
  action settle(value: string):
    later = value
  action refuse:
    user = "New"
    pass = ""
  view:
    main navigationBack="back" navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "cover":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            button press=uncover testId="uncover":
              text "Back"
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            header:
              h2 "Mail"
              input type="search" input=ask disabled=(mode == "saving") aria-label="Find mail" testId="search"
            input bind=mode aria-label="Mode" testId="mode" width=200 height=30
            button press=refuse testId="refuse":
              text "Refuse"
            button press=cover testId="cover":
              text "Cover"
            text(loose, testId="heard")
            text(note, testId="noted")
            text(report, testId="report")
            text(query, testId="asked")
            text(`${ends}`, testId="ends")
            text(`${picks}`, testId="picks")
            text(`${inputs}`, testId="inputs")
            if mode != "gone":
              column background-color=(mode == "framed" ? "#e5e7eb" : "transparent"):
                input bind=user compositionend=ended readonly=(mode == "locked") disabled=(mode == "saving") aria-label="Name" testId="user" width=200 height=30
                input disabled=(mode == "saving") aria-label="Free" testId="free" width=200 height=30
                input value=held readonly=false disabled=(mode == "saving") aria-label="Draft" testId="draft" width=200 height=30
                input type="password" input=hear disabled=(mode == "saving") aria-label="Loose" testId="loose" width=200 height=30
                input type="password" value=later change=settle disabled=(mode == "saving") aria-label="Later" testId="later" width=200 height=30
                input type="password" bind=pass disabled=(mode == "saving") aria-label="Password" testId="pass" width=200 height=30
                textarea input=jot compositionend=ended selectionchange=pick disabled=(mode == "saving") aria-label="Note" testId="note" width=200 height=40
                textarea bind=rich markup="markdown" disabled=(mode == "saving") aria-label="Letter" testId="rich" width=200 height=40
                input type="email" multiple=true bind=copies disabled=(mode == "saving") aria-label="Copies" testId="copies" width=200 height=30
            list virtualized=true width=320 height=120:
              for i in range(40) key=i:
                row height=40:
                  text `Row ${i}`
"##,
        include_str!("InterruptedWindow.swift"),
    );
}
