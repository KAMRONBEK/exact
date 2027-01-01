//! What a test reads and does is the same with and without a browser.
use super::{only_the_wrong_lines_fail, MANIFEST};

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_send_that_reaches_its_limit_counts_as_refused() {
    let app = r#"api store:
  url "https://api.example.com"
  timeout 20000
  source save(title: string) -> string:
    post "/notes"
    body json
component App:
  mutation saved as shape string
  action keep:
    send saved = store.save("a")
  view:
    column:
      text (failed(saved) ? "failed" : pending(saved) ? "saving" : "ready") testId="saved"
      button "Keep" testId="keep" press=keep
"#;
    let suite = r#"test "limit":
  answer fetch "https://api.example.com/notes" with 200 "\"a\""
  defer send saved
  tap "keep"
  clock +19999
  expect text "saved" == "saving"
  expect refusal "saved" // wrong
  clock +1
  expect text "saved" == "failed"
  expect refusal "saved"
  expect refusal "saved" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_plain_text_has_a_baseline() {
    let app = r#"component App:
  view:
    column:
      text "Words" testId="plain"
      text "Words" font-size=16 line-height="20px" testId="words"
      column height=10 testId="box"
"#;
    let suite = r#"test "baseline":
  expect layout "plain" baseline >= layout "plain" top + 5
  expect layout "plain" baseline <= layout "plain" bottom
  expect layout "words" baseline >= layout "words" top + 12
  expect layout "words" baseline <= layout "words" bottom - 2
  remember layout "words" as kept
  expect layout "words" baseline == layout kept baseline
  expect layout "box" baseline == 0 // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_disabled_control_takes_no_input() {
    let app = r#"component App:
  state taps = 0
  state draft = "a"
  action press:
    taps = taps + 1
  action edit(value: string):
    draft = value
  view:
    column:
      button "Off" disabled=true press=press testId="off"
      button "Dimmed" aria-disabled=true press=press testId="dimmed"
      column aria-disabled=true:
        button "Under" press=press testId="under"
        input value=draft input=edit aria-label="Draft" testId="draft"
      column aria-disabled=false:
        button "On" press=press testId="on"
"#;
    let suite = r#"test "refusals":
  tap "off" expect refusal
  tap "dimmed" expect refusal
  tap "under" expect refusal
  type "draft" "b" expect refusal
  expect state draft == "a"
  expect state taps == 0
  tap "on"
  expect state taps == 1
test "on takes the tap":
  tap "on" expect refusal // wrong
test "a tap":
  tap "under" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_touch_reaches_the_handlers_around_its_target() {
    let app = r#"component App:
  state said = ""
  state at = ""
  action tell(what: string):
    if !said.endsWith(what):
      said = `${said} ${what}`
  action keep(what: string):
    said = `${said} ${what}`
    stopPropagation()
  action place(event: PointerEvent):
    said = `${said} page+`
    at = `${event.offsetX},${event.offsetY}`
  view:
    column touch-action="none" width=300 padding-top=10 padding-left=20 pointerdown=place pointerup=tell("page-") testId="page":
      column width=100 height=40 pointerdown=tell("tip+") pointerup=tell("tip-") testId="tip"
      column width=100 height=40 pointerdown=keep("shut+") pointerup=keep("shut-") testId="shut"
      column width=100 height=40 pointerup=tell("lift-") testId="lift"
      column width=200 height=80 pointerdown=tell("bar+") pointermove=tell("bar~") pointerup=tell("bar-") testId="bar":
        column width=100 height=40 pointerdown=tell("knob+") pointermove=tell("knob~") pointerup=tell("knob-") testId="knob"
        column width=100 height=40 pointermove=tell("near~") pointerup=tell("near-") testId="near"
      column width=200 height=40 pointerdown=tell("bar+") pointermove=tell("bar~") pointerup=tell("bar-"):
        column width=100 height=40 pointerdown=tell("held+") pointermove=tell("held~") pointercancel=tell("held!") testId="held"
      text said testId="said"
"#;
    let suite = r#"test "around":
  tap "tip" drag 0 2
  expect state said == " tip+ page+ tip- page-"
  expect state at == "70,30"
test "stopped":
  tap "shut" drag 0 2
  expect state said == " shut+ shut-"
test "a lift alone":
  tap "lift" drag 0 2
  expect state said == " page+ page- lift-"
test "a short move":
  tap "near" drag 0 2
  expect state said == " bar+ page+ near~ bar- page- near-"
test "a drag of the box around":
  tap "near" drag 0 30
  expect state said == " bar+ page+ bar~ bar- page-"
test "a drag of the inner box":
  tap "knob" drag 0 30
  expect state said == " knob+ bar+ page+ knob~ knob- bar- page-"
test "a short move over two boxes that hear it":
  tap "knob" drag 0 2
  expect state said == " knob+ bar+ page+ knob~ knob- bar- page-"
test "a drag of a box without a lift":
  tap "held" drag 0 30
  expect state said == " held+ bar+ page+ held~ bar- page-"
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_list_in_a_row_scrolls_without_the_list_around_it() {
    let app = r#"component App:
  derive lanes = ["a", "b", "c", "d", "e", "f"]
  view:
    column:
      list virtualized=true estimated-item-height=120 width=300 height=200 testId="lanes":
        for lane in lanes key=lane:
          column height=120 testId=`lane-${lane}`:
            list virtualized=true estimated-item-height=30 width=300 height=90 testId=`cards-${lane}`:
              for card in range(40) key=card:
                text `Card ${card}` height=30 testId=`${lane}-${card}`
"#;
    let suite = r#"test "inner":
  expect layout "a-0" top == layout "cards-a" top
  expect tree missing "a-39"
  tap "cards-a" drag 0 -80
  expect layout "a-3" top <= layout "cards-a" top + 60
  expect layout "lane-a" top == layout "lanes" top
  expect layout "b-0" top == layout "cards-b" top
  expect tree has "a-3"
  expect tree missing "a-39"
  expect tree has "a-39" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_diagonal_drag_moves_each_axis_that_scrolls() {
    // A browser keeps the first points of a touch, lets the content glide on and can add the
    // width of a scrollbar to the range. The hostless tests of the session have the exact offsets.
    let app = r#"component App:
  state wide = true
  action narrow:
    wide = false
  view:
    column:
      box overflow="auto" width=100 height=100 testId="both":
        column width=(wide ? 140 : 60) height=300 testId="sheet"
      button "Narrow" press=narrow testId="narrow"
      box overflow-x="hidden" overflow-y="auto" width=100 height=100 testId="down":
        column width=300 height=300 testId="page"
"#;
    let suite = r#"test "both":
  tap "both" drag -90 -90
  expect layout "sheet" left <= layout "both" left - 40
  expect layout "sheet" left >= layout "both" left - 60
  expect layout "sheet" top <= layout "both" top - 20
  expect layout "sheet" top >= layout "both" top - 220
test "content that shrinks":
  tap "both" drag -90 -90
  tap "narrow"
  expect layout "sheet" left == layout "both" left
  expect layout "sheet" top <= layout "both" top - 20
test "down":
  tap "down" drag -90 -90
  expect layout "page" left == layout "down" left
  expect layout "page" top <= layout "down" top - 20
  expect layout "page" top == layout "down" top // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn an_action_finds_the_elements_under_a_point() {
    let app = r#"component App:
  state one = ""
  state all = ""
  action look(id: string, x: number, y: number):
    let at = frame(id)
    one = (match elementFromPoint(at.x + x, at.y + y) { case some(id) => id, case none => "none" })
    all = elementsFromPoint(at.x + x, at.y + y).join(" ")
  action ask:
    showModal("ask")
  action turned(e: ToggleEvent):
    one = e.newState
  view:
    column:
      column id="page" width=390 height=340 flex-shrink=0:
        row id="card" height=40:
          text "Inside" width=100
          text "Own" id="own" width=100
        row height=40:
          text "Loose"
        column id="box" testId="box" overflow="auto" height=60:
          column id="long" height=120 flex-shrink=0:
            for name in ["a", "b", "c"] key=name:
              row id=`row-${name}` height=40:
                text name
            view position="fixed" z-index=1 right=0 bottom=0 width=20 height=20
            view id="note" popover="manual" toggle=turned margin=0 width=40 height=20 position="absolute" top=100 left=300:
              text "Note"
        view position="relative" height=40 id="stack":
          text "Under" id="under" position="absolute" top=0 left=0 width=100 height=40
          view position="absolute" top=0 left=0 width=50 height=40
          view id="glass" pointer-events="none" position="absolute" top=0 left=0 width=100 height=40:
            view id="pane" width=100 height=40
        view position="relative" height=40 id="pile":
          view id="high" z-index=2 position="absolute" top=0 left=0 width=50 height=40
          view id="low" z-index=1 position="absolute" top=0 left=0 width=50 height=40
        row id="far" height=20 position="relative":
          text "Out" position="absolute" top=40 left=0 width=60 height=20
        view height=60 inert=true id="asleep"
        view id="cut" overflow="hidden" width=50 height=20:
          view id="wide" width=200 height=20 flex-shrink=0
        view id="mark" position="absolute" right=0 bottom=0 width=20 height=20
        view id="tip" popover="manual" toggle=turned width=100 height=50 position="absolute" top=0 left=0:
          text "Tip"
        dialog id="ask" aria-label="Ask" width=100 height=100:
          button "Corner" testId="corner" press=look("page", 380, 330)
      row flex-wrap="wrap" width=390:
        button "Look" testId="inside" press=look("card", 5, 5)
        button "Look" testId="own" press=look("own", 5, 5)
        button "Look" testId="loose" press=look("card", 300, 45)
        button "Look" testId="row" press=look("box", 5, 5)
        button "Look" testId="below" press=look("box", 90, 65)
        button "Look" testId="under" press=look("stack", 70, 5)
        button "Look" testId="cover" press=look("stack", 20, 5)
        button "Look" testId="pile" press=look("pile", 5, 5)
        button "Look" testId="far" press=look("far", 5, 45)
        button "Look" testId="asleep" press=look("asleep", 5, 45)
        button "Look" testId="cut" press=look("cut", 5, 5)
        button "Look" testId="past" press=look("cut", 70, 5)
        button "Look" testId="nowhere" press=look("page", -5000, 5)
        button "Look" testId="mark" press=look("mark", 5, 5)
        button "Look" testId="tip" press=look("tip", 5, 5)
        button "Turn" testId="turn" popovertarget="tip"
        button "Look" testId="note" press=look("page", 305, 105)
        button "Flip" testId="flip" popovertarget="note"
        button "Ask" testId="open" press=ask
"#;
    let suite = r#"test "one point":
  tap "inside"
  expect state one == "card"
  expect state all == "card page"
  tap "own"
  expect state one == "own"
  expect state all == "own card page"
  tap "loose"
  expect state one == "page"
  expect state all == "page"
  tap "row"
  expect state one == "row-a"
  expect state all == "row-a long box page"
  tap "below"
  expect state one == "under"
  expect state all == "under stack page"
  tap "under"
  expect state one == "under"
  expect state all == "under stack page"
  tap "cover"
  expect state one == "stack"
  expect state all == "under stack page"
  tap "pile"
  expect state one == "high"
  expect state all == "high low pile page"
  tap "far"
  expect state one == "far"
  expect state all == "far page"
  tap "asleep"
  expect state one == "page"
  expect state all == "page"
  tap "cut"
  expect state one == "wide"
  expect state all == "wide cut page"
  tap "past"
  expect state one == "page"
  expect state all == "page"
  tap "nowhere"
  expect state one == "none"
  expect state all == ""
  tap "own"
  expect state one == "card" // wrong
test "scrolled":
  tap "box" drag 0 -80
  tap "row"
  expect state all == "row-b long box page"
  tap "mark"
  expect state all == "long mark"
test "popover":
  tap "turn"
  expect state one == "open"
  tap "tip"
  expect state one == "tip"
test "popover of a scrolled box":
  tap "box" drag 0 -80
  tap "flip"
  expect state one == "open"
  tap "note"
  expect state one == "note"
test "dialog":
  tap "open"
  tap "corner"
  expect state one == "ask"
  expect state all == "ask"
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

/// LLP 1035.005.004 D2: a test reads a member of a store by the name that a component does.
#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_test_reads_the_members_of_a_store_in_the_root() {
    let app = r#"type Note = { text: string, tags: string[4] }
store Desk(title: string):
  state draft = title
  state note = Note(text="first", tags=["a", "b"])
  derive long = draft.length > 3
  action edit(value: string):
    draft = value
component App:
  state other = "Lamp"
  store desk = Desk("Tea")
  view:
    input value=desk.draft input=desk.edit aria-label="Title" testId="title"
"#;
    let suite = r#"test "members":
  expect state desk.draft == "Tea"
  expect state desk.long == false
  expect state desk.note.text == "first"
  expect state desk.note.tags.1 == "b"
  expect state desk.note.tags.length == 2
  type "title" "Lamp"
  expect state desk.draft == "Lamp"
  expect state desk.draft == state other
  expect state desk.long == true
  expect state desk.draft == "Tea" // wrong
  expect state desk.missing == "Tea" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

/// A browser is asked with a real right click or a real key, so what it reports is what the
/// hostless driver must report.
#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_context_menu_says_where_and_how_it_was_asked_for() {
    let app = r#"component App:
  state place = ""
  state button = ""
  state device = ""
  state held = ""
  state more = ""
  state said = ""
  action ask(name: string, e: PointerEvent):
    said = `${name} ${e.target}`
    place = `${e.offsetX},${e.offsetY} ${e.clientX},${e.clientY}`
    button = `${e.button} ${e.buttons} ${e.pressure}`
    device = `${e.pointerType} ${e.pointerId} ${e.isPrimary} ${e.width}x${e.height}`
    held = `${e.shiftKey} ${e.ctrlKey} ${e.altKey} ${e.metaKey} ${e.getModifierState("CapsLock")} ${e.getModifierState("NumLock")} ${e.getModifierState("ScrollLock")}`
    more = `${e.movementX},${e.movementY} ${e.samples.length} ${e.characterRange?.start ?? -1}`
  view:
    column width=400 height=600 flex-shrink=0:
      box height=20 flex-shrink=0
      button "Edge" id="edge" testId="edge" position="absolute" left=-40 top=0 width=100 height=20 appearance="none" contextmenu=ask("edge")
      box id="card" testId="card" position="relative" width=101 height=60 flex-shrink=0 border-width=3 border-style="solid" border-color="black" contextmenu=ask("card"):
        box id="chip" position="absolute" left=10 top=5 width=20 height=10
        box id="own" position="absolute" left=60 top=5 width=20 height=10 contextmenu=ask("own")
      scroll testId="port" width=200 height=60 flex-shrink=0:
        column flex-shrink=0:
          box height=30 flex-shrink=0
          button "Half" id="half" testId="half" width=100 height=40 flex-shrink=0 appearance="none" contextmenu=ask("half")
          box height=300 flex-shrink=0
          box id="row" testId="row" width=100 height=40 flex-shrink=0 contextmenu=ask("row")
          button "Far" id="far" testId="far" width=100 height=40 flex-shrink=0 appearance="none" contextmenu=ask("far")
          box height=300 flex-shrink=0
      box id="bar" testId="bar" width=200 height=50 flex-shrink=0 contextmenu=ask("bar"):
        button "Off" id="off" disabled=true width=80 height=30 appearance="none"
      box id="big" testId="big" width=100 height=20 margin-top=40 flex-shrink=0 transform="scale(2)" contextmenu=ask("big")
"#;
    let suite = r#"test "the middle":
  tap "card" contextmenu
  expect state said == "card card"
  expect state place == "50,30 53,53"
  expect state button == "2 2 0"
  expect state device == "mouse 1 false 1x1"
  expect state held == "false false false false false false false"
  expect state more == "0,0 0 -1"
  expect state place == "0,0 0,0" // wrong
test "a place":
  tap "card" contextmenu at 15 10
  expect state said == "card chip"
  expect state place == "12,7 15,30"
  tap "card" contextmenu at 65 10
  expect state said == "own own"
  expect state place == "2,2 65,30"
  tap "bar" contextmenu at 10 10
  expect state said == "bar off"
  tap "card" contextmenu at 150 10 // wrong
test "a scaled box":
  tap "big" contextmenu
  expect state place == "100,20 50,246"
test "a scrolled box":
  tap "row" contextmenu
  expect state said == "row row"
  expect state place == "50,20 50,116"
  tap "row" contextmenu at 30 5
  expect state place == "30,5 30,101"
  expect state button == "2 2 0"
  tap "half" contextmenu at 5 5 // wrong
test "a key":
  tap "far" contextmenu keyboard
  expect state said == "far far"
  expect state place == "50,20 50,116"
  expect state button == "-1 0 0"
  expect state device == "mouse 1 false 1x1"
  expect state held == "false false false false false false false"
  expect state more == "0,0 0 -1"
  expect focused "far"
test "a key for an element that shows in part":
  tap "edge" contextmenu keyboard
  expect state place == "70,10 30,10"
  tap "half" contextmenu keyboard
  expect state place == "50,20 50,126"
  tap "card" contextmenu keyboard // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}

/// A menu step that says nothing of the place still reaches what a person would reach, and a step
/// that expects a refusal keeps to the same rules.
#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn a_context_menu_step_reaches_what_a_person_would() {
    let app = r#"component App:
  state log = ""
  state top = 0
  state popover = ""
  action ask(name: string, e: PointerEvent):
    log = `${name} ${e.clientY}`
  action note(name: string):
    log = name
  action scrolled(left: number, to: number):
    top = to
  action turned(e: ToggleEvent):
    popover = e.newState
  action go(id: string):
    focus(id)
  view:
    column width=300 height=700 flex-shrink=0:
      scroll testId="port" width=200 height=60 flex-shrink=0 scroll=scrolled:
        column flex-shrink=0:
          box height=200 flex-shrink=0
          box testId="outer" width=100 height=40 flex-shrink=0 contextmenu=note("outer"):
            box width=100 height=40 contextmenu=ask("inner")
          box height=200 flex-shrink=0
          button "Off" testId="off" disabled=true width=100 height=40 flex-shrink=0 contextmenu=ask("off")
          button "Aria" testId="aria" aria-disabled=true width=100 height=40 flex-shrink=0 contextmenu=ask("aria")
          box height=200 flex-shrink=0
          box testId="tall" width=100 height=300 flex-shrink=0 contextmenu=ask("tall"):
            button "Hidden" id="hidden" width=50 height=20 appearance="none"
            box height=85
            button "Cut" id="cut" width=50 height=30 appearance="none"
      box position="relative" width=200 height=40 flex-shrink=0:
        box testId="under" width=200 height=40 contextmenu=note("under")
        box position="absolute" left=0 top=0 width=200 height=40
      button "Open" testId="open" popovertarget="pop" width=100 height=40 flex-shrink=0
      box testId="card" width=100 height=40 flex-shrink=0 contextmenu=note("card"):
        box id="pop" popover="auto" margin=0 left=0 top=0 width=90 height=90 border-width=0 padding=0 toggle=turned:
          button "Deep" width=80 height=80 contextmenu=note("deep")
      box testId="veil" width=100 height=40 flex-shrink=0 visibility="hidden" contextmenu=note("veil"):
        button "Lit" id="lit" visibility="visible" width=100 height=40 appearance="none"
      scroll width=200 height=60 flex-shrink=0 scroll=scrolled:
        column flex-shrink=0:
          box height=35 flex-shrink=0
          box testId="half" height=40 width=100 flex-shrink=0 contextmenu=ask("half"):
            button "Shown" id="shown" width=50 height=20 appearance="none"
      button "To shown" testId="to-shown" press=go("shown") height=20
      button "To hidden" testId="to-hidden" press=go("hidden") height=20
      button "To cut" testId="to-cut" press=go("cut") height=20
      button "To lit" testId="to-lit" press=go("lit") height=20
"#;
    let suite = r#"test "a child out of view":
  tap "outer" contextmenu
  expect state log == "inner 30"
test "under another element":
  tap "under" contextmenu // wrong
test "beside the element":
  tap "card" contextmenu at 150 10 expect refusal // wrong
test "an element that no key reaches":
  tap "card" contextmenu keyboard expect refusal
  expect state log == ""
test "a disabled control":
  tap "off" contextmenu expect refusal
  tap "off" contextmenu keyboard expect refusal
  tap "aria" contextmenu keyboard expect refusal
  expect state top == 0
  expect state log == ""
  tap "aria" contextmenu keyboard // wrong
test "a key for the focus inside":
  tap "to-shown"
  tap "half" contextmenu keyboard
  expect state top == 0
  tap "to-hidden"
  tap "tall" contextmenu keyboard
  expect state top == 700
  expect state log == "tall 30"
  tap "to-cut"
  tap "tall" contextmenu keyboard
  expect state top == 825
  expect state log == "tall 15"
test "a hidden element with a control that shows":
  tap "to-lit"
  tap "veil" contextmenu keyboard expect refusal
  expect state log == ""
  tap "veil" contextmenu keyboard // wrong
test "inside an open popover":
  tap "open"
  tap "card" contextmenu at 50 -100
  expect state log == "deep"
  expect state popover == "open"
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}
