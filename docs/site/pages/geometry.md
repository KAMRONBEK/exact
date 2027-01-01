# Measure elements in an action

An action can read where an element is on screen and how big it is. Use it to scroll only when a row is out of view, to place a panel beside a button, or to put a toolbar over selected text.

Reach for layout first. A popover, `position="sticky"` or a grid needs no measuring, and it follows the page when the window changes size. A measured position is a number that you have to read again.

## Scroll only when a row is out of view

```contract
component App:
  state moved = 0
  action show(id: string):
    let row = frame(id)
    let port = frame("list")
    if row.y < port.y || row.y + row.height > port.y + port.height:
      scrollIntoView(id, block="nearest")
      moved = moved + 1
  view:
    column padding=16 gap=8:
      button "Show 9" press=show("row-9") testId="show-9"
      button "Show 0" press=show("row-0") testId="show-0"
      scroll id="list" height=160:
        for n in range(20) key=n.toString():
          text `Row ${n}` id=`row-${n}` height=40
      text moved.toString() testId="moved"
```

This app passes `exact check` on the web, iOS, macOS, Android, Linux and Windows.

## The functions

| Function | Returns | Hosts |
| --- | --- | --- |
| `frame(id)` | The element's box as the person sees it, with scrolling and transforms applied | All six |
| `measure("id")` | The element's height. See [Natural height](#natural-height). The `id` must be a literal. | All six |
| `rangeFrame(id, start, end)` | The box around some of a text field's characters | Web, iOS, macOS and Linux |
| `querySelectorAll(selector)` | The `id`s of the elements that carry a word you declared | Web |
| `langOf(id)` | The language of the text there. See [the language of a section](contract.md#the-language-of-a-section) | All six |
| `scrollMetrics(id)` | Where a scroller is and how much it holds. See [Is there more below?](#is-there-more-below) | All six |
| `elementFromPoint(x, y)` | The `id` of the element in front at a point. See [What is under the pointer?](#what-is-under-the-pointer) | Web, Android and Linux |
| `elementsFromPoint(x, y)` | The `id`s of all elements at a point, front to back | Web, Android and Linux |

`frame`, `measure` and `rangeFrame` return a `Geometry`:

| Field | Type | Meaning |
| --- | --- | --- |
| `x`, `y` | `number` | The top left corner, measured from the top left of the window |
| `width`, `height` | `number` | The size, in CSS pixels on the web and points on a device |
| `unavailable` | `bool` | `true` when there is nothing to measure, and the numbers are 0 |
| `provisional` | `bool` | `true` when the browser gave `rangeFrame` an estimate |

## Rules

- **Actions only.** In a view, a `derive` or a `fn`, the compiler reports `type-geometry-outside-action`. To keep a measurement, store it in state.
- **A read sees the layout from before the action.** If an action makes a box taller and then calls `frame`, it gets the old height. Read first, then write.
- **A missing `id` does not fail.** All four numbers are 0 and `unavailable` is `true`, and `langOf` gives the page's language. The compiler warns `lower-geometry-id` when no element can have the `id`. It cannot tell when an element's whole `id` is computed.

## Natural height

On the web, `measure` gives the height the element would have if its `height` were `auto`, so you can open a collapsed box to its full size. On the other hosts and in `exact test`, it gives the height the element has now. A box held at 50 pixels around 90 pixels of content measures 90 on the web and 50 elsewhere.

## Is there more below?

`scrollMetrics(id)` answers for a `scroll`, a `list`, or a box with `overflow`. Its `scrollLeft`, `scrollTop`, `scrollWidth`, `scrollHeight`, `clientWidth` and `clientHeight` mean what they mean in a `scroll` event, and an action can read them before anybody scrolls. This works on all six hosts.

Here `resize` runs once when the feed appears, and again when its size changes. Windows accepts `scrollend` but not `resize`. Leave `resize` out there, and call `look` from a button or another action to get an answer before the first scroll and after the size of the feed changes:

```contract
component App:
  state more = false
  action look:
    more = (match scrollMetrics("feed") { case some(m) => m.scrollTop + m.clientHeight < m.scrollHeight, case none => false })
  action sized(width: number, height: number):
    look()
  view:
    column:
      scroll id="feed" height=300 resize=sized scrollend=look:
        for i in range(40) key=i:
          text `Row ${i}`
      if more:
        text "More below"
```

- The answer is `none` when nothing on the screen with that `id` scrolls.
- At the end, `scrollTop + clientHeight` is exactly `scrollHeight`. In a `scroll` event the sum can differ from it by less than 1, because a browser or a device can stop a fraction of a pixel before or after the end. Allow for that when you compare them there.
- A virtualized list answers with its whole height, the rows it has measured and its estimate for the rest.
- On iOS and macOS, the part of a scroller behind a bar or the keyboard counts neither as content nor as `clientHeight`. The `scroll` event counts it in both, so do not compare a height from one with a height from the other.
- Everywhere except on the web, a scroller that moves both down and across answers with one offset, as its `scroll` event does, and 0 for the other. It answers `scrollTop`, unless it sets only `overflow-x` or lays its content out in a row.
- To follow the position while it changes, use the `scroll` event.
- In a standalone iOS app, a component can also read whether a finger rests on a scroller or the scroller still coasts. Declare `exactGeometry(id)` as a resource whose shape has an optional `scroll` record with `phase: string`, as in [this example](interactions.md#hold-new-rows-while-a-finger-drags-a-list). `phase` is `"idle"`, `"tracking"` (a finger rests on it before a drag), `"interacting"` (a drag), `"decelerating"` (it coasts) or `"animating"` (an animated scroll).
- `exact check` refuses `phase` on the other five hosts. On the web, Android, macOS and Windows, use the `scrollend` event to learn when a scroll has ended.

## Follow the size of an element

`exactGeometry(id)` is a resource that follows an element after each layout. Declare the readings you need as optional fields of its shape. Here the `size` of the bar sets the space below the text:

```contract
type Size = { width: number, height: number }
type Box = { size: Size? }
component App:
  state open = true
  resource bar = exactGeometry("bar") as shape Box when open
  derive space = open ? (match bar.size { case some(s) => s.height, case none => 0 }) : 0
  action toggle:
    open = !open
  view:
    column:
      column padding-bottom=space:
        text "Notes"
      button "Toggle" press=toggle
      if open:
        row id="bar" padding=12:
          text "Draft"
```

- iOS, macOS and Android measure `size`. The web accepts the field, but it stays `none` there. For a size on the web, use the [`resize`](contract-grammar.md) event, which gives an action the width and height.
- Linux and Windows refuse `size`. They support `exactGeometry` only for [the rows that show in a virtualized list](interactions.md#know-which-rows-show), which the web reports too.
- With a `when`, the reading stops while the condition is false. `current(bar)` is then `false`, and `bar` keeps its last value, so test the condition or `current` before you use it.

## What is under the pointer?

Put a handler on the element itself when you can: it then runs only for that element, on every host. When a drag crosses many elements, ask for the one under the pointer. This works on the web, Android and Linux, and in `exact test`:

```contract
component App:
  state picked = "none"
  action pick(e: PointerEvent):
    if e.buttons == 1:
      picked = (match elementFromPoint(e.clientX, e.clientY) { case some(id) => id, case none => picked })
  view:
    column gap=8:
      row pointerdown=pick pointermove=pick testId="cells":
        for n in range(5) key=n:
          view id=`cell-${n}` width=32 height=32 background-color=(picked == `cell-${n}` ? "Highlight" : "ButtonFace")
      text picked testId="picked"
```

- `elementFromPoint` returns the `id` of the front element, or of the nearest element around it that has an `id`. A press on the text in a row gives the `id` of the row. It returns `none` when no element there has one.
- `elementsFromPoint` returns the `id`s of all elements at the point, front to back, with the elements around them. It leaves out elements without an `id`.
- `x` and `y` are `clientX` and `clientY` of a pointer event: measured from the top left of the window, as `frame` is.
- Both see what a pointer would hit. They pass over an element with `pointer-events="none"` and the parts that a scroller cuts off. While a modal dialog is open, they see only the dialog. On Android, the same is true of a [route shown as a sheet](contract.md#routes-and-overlays).
- On Android and Linux, both functions and `frame` find an open dialog, popover or route sheet where the window shows it. On Android, `frame` does so only in an app that also uses one of the two functions. The system arranges the buttons of an [alert](interactions.md#dialogs-menus-and-sheets) itself, so for a point on one they can name another element.
- During an animation on Linux, all three use the place where it ends.
- In an app that is embedded in another page, `elementFromPoint` returns `none` where an element of that page is in front.

## Place a panel beside a button

Read the button's `frame`, store the position, and draw the panel in a root that fills the window:

```contract
component App:
  state open = false
  state x = 0
  state y = 0
  action place:
    let r = frame("more")
    x = r.x
    y = r.y + r.height + 4
    open = !open
  view:
    main position="relative" width="100%" height="100%":
      column padding=16 gap=8:
        button "More" id="more" press=place testId="more"
        text "Notes"
      if open:
        column position="absolute" left=x top=y padding=12 border="1px solid CanvasText" background-color="Canvas" testId="panel":
          text "Placed under the button"
```

This example passes `exact check` on all six hosts. The panel is an ordinary element, so a press outside does not close it, as it closes a [popover](interactions.md#popovers). Measure only for a layout that a popover cannot give you.

## Put a toolbar over selected text

`selectionchange` reports the selection, and `rangeFrame` says where it is. This works on the web, iOS and macOS. Linux has `rangeFrame` but no `selectionchange`, so call it from another action there:

```contract
component App:
  state draft = "Meet at noon by the lake"
  state x = 0
  state y = 0
  state shown = false
  action edit(v: string):
    draft = v
  action selected(e: InputEvent):
    let r = rangeFrame("draft", e.selectionStart, e.selectionEnd)
    if r.unavailable || e.selectionStart == e.selectionEnd:
      shown = false
    else:
      x = r.x
      y = max(0, r.y - 40)
      shown = true
  view:
    main position="relative" width="100%" height="100%":
      column padding=16 padding-top=64:
        textarea id="draft" testId="draft" value=draft input=edit selectionchange=selected aria-label="Note" height=160
      if shown:
        row position="absolute" left=x top=y height=32 gap=8 testId="toolbar":
          button "Bold"
          button "Link"
```

- The offsets count UTF-16 units, as JavaScript does. Two equal offsets give the position of the caret.
- Any range of the text works, also one that nobody selected and one in a word that an input method is still composing. A range over several lines gives the box around all of them.
- A password field is `unavailable`, and so is a range past the end of the text.
- On Linux, an offset inside an emoji is `unavailable`. So is a range in a read-only field with `markup="markdown"`, which shows the text without its marks. While an input method is composing, a range that reaches past the caret is `unavailable`, and in an `input` so is one with right-to-left letters in or before it, or with no letters up to its end. A Linux window that shows a `collection` refuses `rangeFrame`.

## Find elements by a word

On the web, `querySelectorAll` lists the elements that carry a `data-*` word. Select the word with `[data-paint~="accent"]`, the only form of selector it takes:

```contract
component App:
  state found = 0
  action count:
    found = querySelectorAll("[data-paint~=\"accent\"]").length
  view:
    column gap=8:
      text "Title" id="title" data-paint="accent"
      text "Link" id="link" data-paint="accent"
      button "Count accents" press=count testId="count"
      text found.toString() testId="found"
```

Declare the word in `app.json`:

```json app.json
{
  "app": { "id": "com.example.accents", "name": "Accents" },
  "data": ["paint"]
}
```

It returns the `id`s of the elements on screen, in page order, and skips an element that has no `id`.

## Test it

Save this test in `app.test.contract` beside the scrolling example. Run `exact test` to lay out the rows and check when the action scrolls.

```contract-test
test "a row below the fold scrolls into view, and a visible one stays put":
  tap "show-9"
  clock settle
  expect text "moved" == "1"
  tap "show-9"
  expect text "moved" == "1"
```

In a test, a closed popover or a `display="none"` element is not `unavailable`, as it is on the web. The test runner refuses `querySelectorAll`.
