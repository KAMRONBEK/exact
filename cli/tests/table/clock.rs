use super::*;

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_clock_and_checks_match_the_hostless_driver() {
    let app = r#"type Note = { id: string, title: string }
source note(id: string) -> Note:
  url "https://api.example.com/notes/{id}"
api store:
  url "https://api.example.com"
  timeout 20000
  source save(id: string, title: string) -> Note:
    post "/notes"
    body json
component App:
  state draft = "a" persist
  state ticks = 0
  state running = false
  state waited = false
  state rows = [Note(id="1", title="a"), Note(id="2", title="b")]
  state picked: Note? = none
  derive double = ticks * 2
  resource first = note("1") as shape Note
  resource greeting = greet(draft) as shape string else empty()
  mutation saved as shape Note
  mutation marked as shape string
  task beat when running:
    every(1000, tick)
  task late when draft == "b" key=draft:
    after(300, wait)
  action tick:
    ticks = ticks + 1
  action wait:
    waited = true
  action start:
    running = !running
  action edit(value: string):
    draft = value
  action keep:
    send saved = store.save("1", draft)
  action mark:
    send marked = stamp(Note(id="7", title=draft))
  view:
    column:
      input value=draft input=edit aria-label="Title" testId="title"
      text `${ticks} ${double} ${waited}` testId="ticks"
      text greeting testId="greeting"
      text (failed(saved) ? "failed" : pending(saved) ? "saving" : "ready") testId="saved"
      row:
        box width=40 height=20 testId="left"
        box width=60 height=20 margin-left=8 testId="right"
      button "Start" testId="start" press=start
      button "Keep" testId="keep" press=keep disabled=(draft == "")
      button "Mark" testId="mark" press=mark aria-label="Mark the note"
"#;
    // Each test has at most one wrong line, marked with a comment.
    let suite = r#"answer fetch "https://api.example.com/notes/1" with 200 {"id":"1","title":"Tea"}
test "timers":
  tap "start"
  clock +999
  expect state ticks == 0
  clock +1
  expect state double == 2
  clock +2500
  expect text "ticks" == "3 6 false"
  clock settle
  expect state ticks == 4 // wrong
test "debounce":
  type "title" "b"
  clock +299
  expect state waited == false
  clock +1
  expect state waited == false // wrong
test "limit":
  tap "keep" // wrong: nothing answers it
  clock +19999
  expect text "saved" == "saving"
  clock +1
  expect text "saved" == "failed"
test "first data":
  before data
  expect text "greeting" == ""
  expect state first.title == ""
  clock data
  expect text "greeting" == "hello a"
  expect state first.title == "Tea"
  expect state first.id == "1"
  expect state rows.length == 2
  expect state rows.1.title in "a" "b"
  expect state picked == none
  expect state first.id != state draft
  expect state first.title != "Coffee"
  expect state first.id == state draft // wrong
test "inequality":
  expect state draft != "a" // wrong
test "sent":
  tap "mark"
  expect sent stamp times == 1
  expect sent stamp.0.title == "a"
  expect sent store__save times == 0
  expect sent stamp times == 2 // wrong
test "sent over HTTP":
  answer fetch "https://api.example.com/notes" method POST with 200 {"id":"1","title":"a"}
  tap "keep"
  expect sent store__save times == 1
  expect sent store__save.1 == "a"
  expect no failures
  tap "keep"
  expect sent store__save times == 3 // wrong
test "layout":
  size 400x600
  expect layout "left" width == 40
  expect layout "right" left == layout "left" right + 8
  expect layout "right" height >= 21 // wrong
test "missing box":
  expect layout "nothing" width == 40 // wrong
test "focus":
  tap "title"
  expect focused "title"
  expect focused "keep" // wrong
test "enabled":
  expect enabled "keep"
  type "title" ""
  expect disabled "keep"
  expect enabled "keep" // wrong
test "name":
  expect name "mark" == "Mark the note"
  expect name "title" == "Title"
  expect name "start" == "Stop" // wrong
test "failures":
  expect no failures
  answer fetch "https://api.example.com/notes" method POST with 200 "unreadable"
  tap "keep"
  expect refusal "saved"
  expect no failures // wrong
test "arranged failure":
  fail fetch "https://api.example.com/notes"
  tap "keep"
  expect no failures
  expect refusal "saved"
  expect refusal "saved" // wrong
test "reload":
  epoch 1000
  stored draft "kept"
  tap "start"
  clock +1000
  expect state ticks == 1
  type "title" "typed"
  reload
  expect state ticks == 0
  expect state draft == "typed"
  expect fetch "https://api.example.com/notes/1" times == 2
  expect request GET "https://api.example.com/notes/1"
  expect state draft == "kept" // wrong
"#;
    let module = r#"export async function greet(name: string): Promise<string> { return "hello " + name }
export function stamp(note: { id: string, title: string }): string { return note.title }
"#;
    only_the_wrong_lines_fail(MANIFEST, app, module, suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_timers_and_dates_match_the_hostless_driver() {
    let app = r#"type Item = { title: string }
type Clock = { epochAtZero: number }
source item(id: string) -> Item:
  url "https://api.example.com/items/{id}"
source feed() -> Item:
  url "https://api.example.com/feed"
  live
component App:
  state mode = ""
  state shown = "1"
  state copied = ""
  state read = 0
  mutation date as shape number
  state beats = 0
  resource news = feed() as shape Item else empty(title="none")
  resource wall = exactTime() as shape Clock
  resource one = item(shown) as shape Item else empty(title="Loading")
  task ask when mode == "copy":
    after(300, next)
  task copy when mode == "copy":
    after(600, take)
  task soon when mode == "soon":
    after(1, beat)
  task pulse when mode == "pulse":
    every(1, beat)
  action next:
    shown = "2"
  action take:
    copied = one.title
    read = wall.epochAtZero + performanceNow()
  action beat:
    beats = beats + 1
  action sample:
    send date = stamp()
  action choose(next: string):
    mode = next
  view:
    column:
      button "Sample" testId="sample" press=sample
      button "Copy" testId="copy" press=choose("copy")
      button "Soon" testId="soon" press=choose("soon")
      button "Pulse" testId="pulse" press=choose("pulse")
"#;
    let suite = r#"answer fetch "https://api.example.com/items/1" with 200 {"title":"one"}
answer fetch "https://api.example.com/items/2" with 200 {"title":"two"}
answer fetch "https://api.example.com/feed" with 200 {"title":"old"}
test "a reply lands before the next timer":
  tap "copy"
  clock +1000
  expect state copied == "two"
test "settle":
  tap "soon"
  expect state beats == 0
  clock settle
  expect state beats == 1
test "settle without end":
  tap "pulse"
  clock settle // wrong: a timer is always due
test "date":
  epoch 1000
  tap "copy"
  clock +900
  expect state read == 1600
  reload
  expect state wall.epochAtZero == 1900
  clock +0.5
  tap "sample"
  expect state date == 1900
  clock +0.5
  tap "sample"
  expect state date == 1901
test "live":
  expect state news.title == "old"
  answer fetch "https://api.example.com/feed" with 200 {"title":"new"}
  clock +999
  expect state news.title == "old"
  clock +1
  expect state news.title == "new"
"#;
    let module = r#"export const grants = "clock";
export function stamp(): number { return Date.now(); }
"#;
    only_the_wrong_lines_fail(MANIFEST, app, module, suite);
}
