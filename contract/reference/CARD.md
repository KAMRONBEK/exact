# Contract lookup card

`contract vocab` prints this card: the functions, tags, parts, test steps, session commands and short how-tos of Contract. Run `contract vocab <name>` for one entry and `contract vocab --all` for every table. Generated from the compiler's tables; do not edit.

````text
`contract vocab <name> … | --all`

functions: call -> result
xs.at(i) -> T?  (-1: last)
atan2(y, x) -> number
back(router) -> Router
calendarAdd(day, n, "days"|"months"|"years") -> string?  (YYYY-MM-DD)
calendarDiff(from, to, "years"|"months"|"days") -> number?
canonicalLocale(tag) -> string
cbrt(x) -> number
ceil(n) -> number
xs.concat(ys) -> T[]
cos(rad) -> number
depth(router) -> number
elementFromPoint(x, y) -> string?
elementsFromPoint(x, y) -> string[]
encodeRouteSegment(text) -> string
encodeURIComponent(text) -> string
text.endsWith(suffix) -> bool
escapeHtml(text) -> string
exp(x) -> number
xs.filter(x => bool) -> T[]
first(xs) -> T?
firstGraphemes(text, n) -> string
xs.flat() -> T[]
floor(n) -> number
foldAccents(text) -> string
foldLatinAccents(text) -> string
formatDate(msOrDay, offset|zone, "medium"|"month-year"|"month-day"|"iso"|"weekday"|"weekday-narrow"|"month"|"month-short"|"weekday-short"|"full") -> string
formatDateRange(from, to, "medium"|"month-year"|"month-day") -> string
formatDay(then, now, offset|zone, "day"|"day-time"|"list"|"section") -> string
formatDecimal(units, digits) -> string  (cents to "12.34")
formatDuration(ms, "short"|"long", units?) -> string
formatNumber(n, "compact"|"file"|"decimal"|"percent"|"currency", "USD"|digits?) -> string
formatShortcut(chord) -> string
formatTime(ms, offset|zone, "short"|"2-digit") -> string  (min east | IANA)
fragment(entry) -> string
frame(id) -> Geometry  (action)
go(r, url) -> Router
graphemes(text) -> {segment, index}[]
s.includes(x) -> bool  (text|list)
s.indexOf(x) -> number
s.isEmpty() -> bool
isIdeographic(text) -> bool
xs.join(sep) -> string
langOf(id) -> string
s.length -> number  (text|list)
log(x) -> number
xs.map(x => U) -> U[]
max(a, b) -> number
measure("id") -> Geometry  (action)
min(a, b) -> number
text.normalize("NFKC"?) -> string
open(r, url) -> Router
params(router, name) -> string[]
parseNumber(text) -> number?  ("12px": none)
performanceNow() -> number  (since launch)
pow(x, y) -> number
push(r, url) -> Router
querySelectorAll(selector) -> string[]
range(n) -> number[]
rangeFrame(id, start, end) -> Geometry  (action)
relativeTime(ms, unit?) -> string
replace(r, url) -> Router
text.replaceAll(find, with) -> string
replaceCovered(r, visit, url) -> Router
reset(r, url) -> Router
round(n) -> number  (half up)
scrollMetrics(id) -> ScrollMetrics?
searchParam(entry, name) -> string
select(router, tab) -> Router
sharedFiles(entry, name) -> SharedFiles
sin(rad) -> number
s.slice(start, end?) -> text|list
sortBy(xs, x => key, "desc"?) -> T[]
text.split(sep) -> string[]
sqrt(x) -> number
stack(router) -> Entry[]
text.startsWith(prefix) -> bool
sum(xs) -> number
t("key", name=value) -> string
timestampAt(day, "05:00", timeZone) -> number?
n.toFixed(digits) -> string
text.toLowerCase() -> string
top(router) -> Entry
x.toString() -> string
text.toUpperCase() -> string
text.trim() -> string
utcOffsetAt(ms, timeZone) -> number?
pending(subject)  current(resourceOrCollection)  failed(subject)  failure(subject)  path("route", args…)  localId("field")  empty(field=value, …)  some(expr)  DeclaredShape(field=value, …)  pendingMore(feed)  failedMore(feed)  failureMore(feed)  hasMore(feed)  capped(feed)

tags: attributes; on events. CSS and colours in `vocab <style>`
view box row column main nav article aside section header footer hr table caption thead tbody tfoot tr th td dl dt dd: id testId role title tabindex; on press hover keydown keyup focus blur contextmenu dblclick
template: id width scale
text "…": markup; on selectionchange
image "…": alt; on load
button: disabled buttonStyle destructive; on press
link: href; on press
input: value type inputmode min max step maxlength placeholder enterkeyhint autocomplete autocapitalize autofocus disabled readonly checked name accept multiple; on input change submit select selectionchange beforeinput
textarea: value placeholder maxlength enterkeyhint; on input change select selectionchange beforeinput
select: value disabled multiple; on change
option "…": value
time: datetime format
progress: value max start end
list: listStyle virtualized refreshing scroll-start; on reachstart reachend refresh
scroll: scrollTop navigationScroll keyboardDismissMode; on scroll scrollend
dialog: closedby; on cancel close

parts: use X from "exact:content"; an option is none or some(…)
SummaryCard(label="Streak", value="12", detail="days", progress=some(0.4), symbol=some("symbol:star"))
StatBar(label="Fat", value="82 g", fraction=0.7, tint=none)
RingProgress(label="Steps", value="6,200", fraction=0.62, tint=none)
DoneMark(caption="Mon", done=true)
EmptyState(symbol="symbol:sparkles", title="No habits yet", message="Add one.")
RowText(title="Oat milk", detail="2 in stock", value=some("$3.50"))
Badge(label="New", tint=some("#fdf1d8"), ink=some("#8a5800"))
Count(value=3, prominence="increased")
RoundButton(label="Start", tint=some("-exact-system-green"), press=toggle, disabled=false, testId="start")
AnswerTile(label="Paris", status="idle", press=pick("Paris"), testId="paris")

test steps (app.test.contract; contract/reference/docs/contract-grammar.md)
expect refusal "saved"
tap "id" (… contextmenu)
tap "id" action "name"
type "id" "text"
type "id" key "Enter"
expect text "id" == "…"
expect name "id" == "…"
expect tree has "id" (missing) · expect disabled "id" (enabled) · expect focused "id" · expect state draft == ""
clock data · clock settle · clock +5000 · reload
expect layout "row" top == layout "header" bottom + 8 within 0.5
size 320x480, resize 500x600
back
fail fetch "<prefix>", pass fetch …
request POST "/items" {…} as grace expect 409
at "/item/7#moves", epoch, time-zone, locale, seed, before data

ops: exact <verb> [web|ios] (target = test ID)
  open <url> · press <target> · type <target> --text <text> · back · scroll <target> --to end
  show [<target>] · requests · answer <ticket> --body <file>|--failed <why> · clock +<ms>|settle
  wait [<target>] --shows <text> --within <ms> · why <subject> · inspect [<target>] · reopen <checkpoint> · close
  test [web|ios] [<file>] (default hostless)
  record [ios] [<span> --frames start|stop] (live iOS frames or hostless turns)
  no host: checkpoint · verify [--depth <n>] [--states <n>]

how
a second screen, a sheet: Bind Cancel to `navigationBack` (`pattern list-detail`).
  routes nav:
    home "/":
      edit "/edit"
  action open:
    nav = push(nav, "/edit")
  action back:
    nav = back(nav)
  action save:
    nav = back(nav)
  main(navigationKey=`${top(nav).id}`, navigationBack="back"):
    for e in stack(nav) key=e.id:
      if e.name == "home":
        column(navigationKey=`${e.id}`, position="absolute", inset=0):
          header:
            text("Notes", role="heading", aria-level=1)
            button("New", press=open)
      if e.name == "edit":
        column(navigationKey=`${e.id}`, navigationPresentation="modal", position="absolute", inset=0):
          header:
            button#back(press=back, aria-label="Cancel"):
              image("symbol:close")
            text("New", role="heading")
            button(press=save, buttonStyle="bordered-prominent", aria-label="Save"):
              image("symbol:checkmark")
a confirmation: Or `showModal(id)`.
  state n = 1
  action remove:
    n = 0
  button("Remove", commandfor="remove", command="show-modal")
  dialog#remove(role="alertdialog", aria-label="Delete it?"):
    button("Delete", press=remove, destructive=true, commandfor="remove", command="close")
    button("Cancel", commandfor="remove", command="close")
a timer: `every(ms, act)` repeats, `after(ms, act)` once. `vocab timers`: `wait=frame|update|scrollend|idle`, `max`, `tolerance`.
  state now = 0
  task tick mount:
    every(1000, step)
  action step:
    now = performanceNow()
  text(`${now}`)
keeping a value: Root `state` ≤16 KB (number, string, bool, option, list). Store records in a source (`files-and-grants`).
  state units = "C" persist
colour: Keep default accents, controls. Prefer roles to hex: `label`, `secondary-fill`.
  main:
    text("Total", color="-exact-secondary-label")
    view(padding=12, background-color="-exact-secondary-background"):
      text("Over", color="-exact-system-red")
reading and writing data: Draw rows while `current(x)`; `match` (`Ok`, `Pending`, `Failed`, `Idle`) hides them on failure. `then act` needs a reply. `added is Pending` guards retries.
  type Reply = { ok: bool }
  api store:
    url "https://api.example/items"
    source items() -> string[]:
      method "GET"
    source add(name: string) -> Reply:
      method "POST"
  resource items = store.items()
  mutation added as shape Reply refreshes items
  action save:
    send added = store.add("Milk")
  column:
    if failed(added):
      button("Retry", press=save)
    if current(items):
      text(items.join(", "))
    if failed(items):
      text("Failed")
a dated record: `formatDay` says Today. `time.utcOffset` is now's: stored times take `time.timeZone`.
  state days = []
  resource time = exactTime()
  action log:
    let at = time.epochAtZero + performanceNow()
    days = days.concat([formatDate(at, time.utcOffset, "iso")])
a test, and verify: Tests start empty. `clock data`/`settle` land replies/transitions; `reload` keeps storage. `exact verify` walks screens, URLs, replies (`--depth`, `--states`).
  test "it stays":
    tap "pick"
    clock data
    reload
    expect text "n" == "1"
composing a screen: Main action: `buttonStyle="filled"`. `input(type="search")` in `header`, forms in `grouped-form`, an empty list's `button` in `EmptyState:`.
  use DoneMark from "exact:content"
  column:
    button("Log", popovertarget="d", buttonStyle="filled")
    box(id="d", popover="auto"):
      DoneMark(caption="Mon", done=true)

rules
- Payload comes last: text (field/select/date), string[] (multiple; option selected), bool (checkbox), number (range), none (press/submit). `change=set(id)` calls `set(id, payload)`.
- Text `input`/`change` may add `InputEvent`.

```contract
component App:
  state low = ""
  state on = false
  action edit(v: string, e: InputEvent):
    low = v
  view:
    column:
      input(value=low, input=edit, inputmode="decimal", min=-40, aria-label="Low")
      input(type="checkbox", switch, bind=on, aria-label="On")
```
- `select(value=v, change=set)` holds `option("A", value="a")`. Tabs: `row(role="tablist")` + `button(role="tab", aria-controls="panel-x", aria-selected=…, press=…)`, panel `column(role="tabpanel", id="panel-x")`; `routes nav:`, `tab`, `select(nav, name)`.
- A negative `min` adds ± to `inputmode="decimal"`.
- `type T = { ... }`, `enum E = A | B`, `x with { f: v }`, `T?`, `x?.f`, `x ?? d`, `.find`/`.some`/`.every`, `elif`, `tag#id`, view `let`, `style=[...]`, `api`, `data x: T from "./f"`, `pages=…`, `assert`, `preview`.
- `"symbol:<role>"`, or `symbol:sf/<name>` on Apple.
- Not in Contract: abs sort reduce contains padStart parseInt.
idioms (vocab): scroll snap rich-text loading plural choice select screen notfound modal confirm date persist form guard swipe task mutation resource source match for if let fn shape props inject store derive action stepper native-stepper color-picker gradients menu search keyboard menubar icon-menu selection-menu text-range ::placeholder glass bar-buttons haptics status-bar toast titlebar showFile share use members camera svg env safe-area var media css cache rtl data pages aria aria-actions aria-details files
symbol roles: back close compose add microphone send search copy select-text more delete forward home person messages notifications settings repeat activity bookmark document select reorder list cart sort filter heart reply share ellipsis photo play pause skip-back-15 skip-forward-15 skip-back-30 skip-forward-30 speaker speaker-mute moon pin link checkmark forward-chevron at hashtag follow sign-out quote feeds calendar book layers lock people stop circle alert minus-circle pencil waveform info camera star minus chart sparkles refresh menu adjust chooser download install open-app download-pending package mail emoji translate bag phone smartphone article radio history archive; with <role>-fill: bookmark select heart home notifications person play pause stop star alert info bag
````
