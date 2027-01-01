<!--
`contract vocab` with no name prints the card (LLP 1116.010 D1): what a builder looks up one call at a
time, in one read, at most 12 KB (`contract/cli/tests/it/vocab.rs` holds it). `contract/reference/CARD.md` is the same
text checked in for builders that read files and for the docs site (LLP 1116.011 D1; a test keeps the two identical). `card.rs` generates it from
the tables: the functions from the roster and the grammar, the parts from `exact:content`'s calls, the
steps from docs/recipes/tests.md, the session's commands from contract/reference/operations.txt (each verb checked against cli/tables/operations.toml), the symbols from the
schema. This file holds what no table says, and a test checks it against them: every tag, attribute and
event named below exists, every function it rewrites exists, every `contract` block compiles.

A section is `## name`. `functions`: `name: text` replaces that function's generated line, `name: (text)`
adds words to it. `tags`: `tag tag | attribute attribute | event event`, checked word by word. `how`: a
`### title`, its rule, one fence: `contract` lines of an app without its frame (a test puts the file-level lines,
the component's and the view's in place and compiles it) or `contract-test` (parsed); the `--flags` a rule names
are checked against cli/tables/operations.toml.
-->

## intro
`contract vocab <name> … | --all`

## functions
at: xs.at(i) -> T?  (-1: last)
calendarAdd: calendarAdd(day, n, "days"|"months"|"years") -> string?  (YYYY-MM-DD)
calendarDiff: calendarDiff(from, to, "years"|"months"|"days") -> number?
concat: xs.concat(ys) -> T[]
elementFromPoint: elementFromPoint(x, y) -> string?
filter: xs.filter(x => bool) -> T[]
flat: xs.flat() -> T[]
first: first(xs) -> T?
formatShortcut: formatShortcut(chord) -> string
formatDate: formatDate(msOrDay, offset|zone, "medium"|"month-year"|"month-day"|"iso"|"weekday"|"weekday-narrow"|"month"|"month-short"|"weekday-short"|"full") -> string
formatDateRange: formatDateRange(from, to, "medium"|"month-year"|"month-day") -> string
formatDay: formatDay(then, now, offset|zone, "day"|"day-time"|"list"|"section") -> string
formatDecimal: (cents to "12.34")
formatDuration: formatDuration(ms, "short"|"long", units?) -> string
formatNumber: formatNumber(n, "compact"|"file"|"decimal"|"percent"|"currency", "USD"|digits?) -> string
formatTime: formatTime(ms, offset|zone, "short"|"2-digit") -> string  (min east | IANA)
frame: (action)
go: go(r, url) -> Router
graphemes: graphemes(text) -> {segment, index}[]
includes: s.includes(x) -> bool  (text|list)
indexOf: s.indexOf(x) -> number
isEmpty: s.isEmpty() -> bool
join: xs.join(sep) -> string
length: s.length -> number  (text|list)
map: xs.map(x => U) -> U[]
measure: (action)
normalize: text.normalize("NFKC"?) -> string
open: open(r, url) -> Router
params: params(router, name) -> string[]
parseNumber: parseNumber(text) -> number?  ("12px": none)
performanceNow: (since launch)
push: push(r, url) -> Router
rangeFrame: (action)
relativeTime: relativeTime(ms, unit?) -> string
replace: replace(r, url) -> Router
replaceCovered: replaceCovered(r, visit, url) -> Router
reset: reset(r, url) -> Router
round: (half up)
scrollMetrics: scrollMetrics(id) -> ScrollMetrics?
slice: s.slice(start, end?) -> text|list
select: select(router, tab) -> Router
sortBy: sortBy(xs, x => key, "desc"?) -> T[]
split: text.split(sep) -> string[]
t: t("key", name=value) -> string
timestampAt: timestampAt(day, "05:00", timeZone) -> number?
toString: x.toString() -> string
utcOffsetAt: utcOffsetAt(ms, timeZone) -> number?

## tags
view box row column main nav article aside section header footer hr table caption thead tbody tfoot tr th td dl dt dd | id testId role title tabindex | press hover keydown keyup focus blur contextmenu dblclick
template | id width scale
text | markup | selectionchange
image | alt | load
button | disabled buttonStyle destructive | press
link | href | press
input | value type inputmode min max step maxlength placeholder enterkeyhint autocomplete autocapitalize autofocus disabled readonly checked name accept multiple | input change submit select selectionchange beforeinput
textarea | value placeholder maxlength enterkeyhint | input change select selectionchange beforeinput
select | value disabled multiple | change
option | value
time | datetime format
progress | value max start end
list | listStyle virtualized refreshing scroll-start | reachstart reachend refresh
scroll | scrollTop navigationScroll keyboardDismissMode | scroll scrollend
dialog | closedby | cancel close

## rules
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

## how
### a second screen, a sheet
Bind Cancel to `navigationBack` (`pattern list-detail`).
```contract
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
```
### a confirmation
Or `showModal(id)`.
```contract
state n = 1
action remove:
  n = 0
button("Remove", commandfor="remove", command="show-modal")
dialog#remove(role="alertdialog", aria-label="Delete it?"):
  button("Delete", press=remove, destructive=true, commandfor="remove", command="close")
  button("Cancel", commandfor="remove", command="close")
```
### a timer
`every(ms, act)` repeats, `after(ms, act)` once. `vocab timers`: `wait=frame|update|scrollend|idle`, `max`, `tolerance`.
```contract
state now = 0
task tick mount:
  every(1000, step)
action step:
  now = performanceNow()
text(`${now}`)
```
### keeping a value
Root `state` ≤16 KB (number, string, bool, option, list). Store records in a source (`files-and-grants`).
```contract
state units = "C" persist
```
### colour
Keep default accents, controls. Prefer roles to hex: `label`, `secondary-fill`.
```contract
main:
  text("Total", color="-exact-secondary-label")
  view(padding=12, background-color="-exact-secondary-background"):
    text("Over", color="-exact-system-red")
```
### reading and writing data
Draw rows while `current(x)`; `match` (`Ok`, `Pending`, `Failed`, `Idle`) hides them on failure. `then act` needs a reply. `added is Pending` guards retries.
```contract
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
```
### a dated record
`formatDay` says Today. `time.utcOffset` is now's: stored times take `time.timeZone`.
```contract
state days = []
resource time = exactTime()
action log:
  let at = time.epochAtZero + performanceNow()
  days = days.concat([formatDate(at, time.utcOffset, "iso")])
```
### a test, and verify
Tests start empty. `clock data`/`settle` land replies/transitions; `reload` keeps storage. `exact verify` walks screens, URLs, replies (`--depth`, `--states`).
```contract-test
test "it stays":
  tap "pick"
  clock data
  reload
  expect text "n" == "1"
```
### composing a screen
Main action: `buttonStyle="filled"`. `input(type="search")` in `header`, forms in `grouped-form`, an empty list's `button` in `EmptyState:`.
```contract
use DoneMark from "exact:content"
column:
  button("Log", popovertarget="d", buttonStyle="filled")
  box(id="d", popover="auto"):
    DoneMark(caption="Mon", done=true)
```
