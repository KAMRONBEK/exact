# LLP 1070: Nested and horizontal virtualized lists

**Type:** RFC
**Status:** Implemented in part, 2026-12-28
**Systems:** Windowed lists, layout, the web window, UIKit, AppKit, GTK, Windows, the test runner
**Related:** LLP 1172.002, LLP 1172.002.001, LLP 1070.000
**Scope:** A virtualized list that scrolls horizontally builds only the items near its port. The public text for a virtualized list inside another list's row (N1 to N6) is pending.

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1070/strip-window` | A strip of 2,000 items mounts fewer than 20 of them at its start, middle and end, each where a strip that builds them all puts it (H2). | `cargo test -p exact-core-plan --lib a_strip_mounts_only_the_items_near_the_port` | holds |
| `1070/strip-anchor` | On the way back from a jump, measuring an unequal item moves the item under the finger by at most half a point (H3). | `cargo test -p exact-core-plan --lib unequal_items_stay_under_the_finger_on_the_way_back` | holds |
| `1070/strip-gtk` | In a GTK window, a strip of 2,000 items has widgets for fewer than 20 of them. A scroll, a keyed reveal, an insertion in front and a new item width put each where a strip that builds them all does, and a focused field keeps the focus. A strip that starts at the right mirrors this, and a change of direction keeps the first card in view (H6). | `xvfb-run -a cargo test -p exact-linux --lib --features context-menus scroll::strip_tests -- --ignored --test-threads=1` | holds |
| `1070/strip-windows` | In the window code of the packaged Windows program, a strip of 1,000 items mounts fewer than 30. The arrow keys reach the last one and return to the first. A measured, inserted or widened item leaves the first visible one in place, and the focused item keeps the focus. A strip that a wider window moved to its end returns when the window shrinks (H6). | `cargo test -p exact-windows-app --features web,modules --test scrollers` | holds |
| `1070/strip-mirror` | A strip that starts at the right mounts the same items as one that starts at the left, each at the mirrored place, after the same scrolls, keyed reveals, insertions and new item widths. A change of direction keeps the first visible item (H2, H3). | `cargo test -p exact-core-plan --lib across_tests && cargo test -p exact-windows-app --features web,modules --test scrollers a_strip_from_the_right && bun test --timeout 60000 web/tests/leftward-list-browser.test.mjs` | holds |
| `1070/strip-snap` | On the web, a snapping strip or pager of 2,000 items mounts fewer than 20 of them. A drag, a fling, a jump, a resize and an insertion leave it on an item (H7). | `bun test --timeout 60000 web/tests/snapping-strip-browser.test.mjs` | holds |

## H2. A horizontal list is a flex row

```contract
list virtualized=true display="flex" height=96 gap=8 estimated-item-width=96:
  for photo in photos key=photo.id:
    image photo.thumb width=96 height=96 alt=photo.caption
```

`display="flex"` makes a virtualized list one row that scrolls sideways, as
[CSS lays out a flex container](https://www.w3.org/TR/css-flexbox-1/). `height`
is a number of points, literal or computed: the tallest mounted item cannot give
it, because the mounted items change with every scroll. `estimated-item-width`
stands for the width of an item that has not been measured.

A window takes one unwrapped row in key order. The row starts at the right
where the list's computed direction is `rtl`. The window always measures from
the first key, so one index serves both directions and a change of direction
keeps the first visible item. A host counts from the left edge: for a strip
starting at the right, subtract its offset from the maximum and reverse the sign
of corrections and distances.
An item can take `100%` of the port width. Other percentages have no fixed
basis because the wrapper fits the item.

On native hosts, `estimated-item-width="fit(N)"` makes the wrapper and the
index use the same width. For a positive integer N, subtract the inline padding
and N − 1 gaps from the port width, divide by N and round down to a layout
unit, with a minimum of one unit. A child of width `100%` fills that wrapper.
Each key reserves its slot even when its child is hidden. A change of width
or gap replaces even the measured widths and preserves the first visible key.
If the leading edge falls in a gap, keep the following card at the same
distance from that edge, up to the new gap. The web requires a numeric estimate.

## H3. One window for both axes

The size index is a list of extents along the scroll, whichever axis that is.
`Session::list_port` gives the horizontal window a port with
its sides exchanged, and `Options::size_edge` names the side of a row's frame
that the index records. The window, the anchor, both reached edges, pinned rows,
reveals and the placement at the end share one path. To report visible keys,
compare row boxes with the physical clip and return the interval in which
those keys stay visible as distances from the first key. Use the same
distance to find the first visible key and its offset in a `ScrollEvent`.
Only `scrollLeft` and the handler’s x argument take the CSS sign.
To restore a key and offset in a strip starting at the right, subtract the
distance from the document's right edge to the clip's right edge and the
saved offset from the maximum travel.

A keyed reveal takes its edge from `inline`, whose default is `nearest`. `block`
names the edge of a vertical list. A reveal keeps clear the scroll padding of the list and
the scroll margin of the item. Resolve percentage scroll padding against
the current scrollport width for left and right and its height for top and
bottom. The web uses the same dimensions when it adjusts a smooth scroll
after measurement and when it checks for arrival. The shared cases in
`engine/core-plan/src/state/list/reveal.csv` give the positions for a
300-point scrollport. On either axis, align the item's border box.
Ordinary margins affect the distance between items. They add no clearance.
On native hosts and in the test runner a key names a wrapper, so subtract
the distance from each wrapper edge to the item from that edge's scroll margin.
Apply this rule even on the first placement of a list in an authored test.
An explicit `offset`, including zero, counts from the indexed start of the row
before its ordinary margin. It bypasses alignment and scroll spacing.
The same rule places a window opened directly at a key with offset zero.

On the web, a document list reads the root's scroll padding at each jump,
including styles added after publication. A reveal checks scrollers across
shadow boundaries to report movement of the page. A vertical list mounts the
target before the jump and keeps it mounted while a smooth scroll follows its
measurements.

A strip first builds the item and puts it in its measured place. Without an
offset it calls the item's own `scrollIntoView` with the arguments the app
gave. Scroll padding, scroll margins and surrounding scrollers count as for
any element. With an offset it scrolls the strip to the saved position and
calls `scrollIntoView` on the strip itself. This moves the scrollers around
the strip without aligning the card a second time. The completion action waits
for all of them (LLP 1070.000). A list that mounts every item measures
the item's outer margin in place of an index. If a vertical list grows with
the page, the offset counts from that margin in the enclosing scrollport.
Clamp the result to its scroll range. An omitted offset still uses the
browser's alignment, including scroll padding and scroll margin.

## H4. The gap belongs to the index

Every extent in the index includes the gap that follows it, and the length of the
list leaves out the last one. As in CSS, an item without width keeps its gap, and
one with `display="none"` takes none. The index records which items have no box,
since a width of zero does not tell. A change of the gap keeps the measured
widths and the item under the finger.

Standalone iOS and macOS release apps link the gap field only when they use a strip.
A strip evaluates its width estimate before it builds the index and chooses
the first window. Unless the app sets `initial-item-count`, that window covers
512 estimated points, rounded up to a whole card and limited to 16 cards.
A computed width estimate subscribes to the cells it reads. When it changes,
one pass updates unmeasured and invalidated widths.
Measured cards keep their widths and hidden cards stay hidden. The window
restores the reading key and measures the mounted cards. A refused turn
restores the previous estimate and widths.

## H5. The web

The page's window script reads and writes one axis. A page with a horizontal list
gets the same script with each vertical property replaced by the list's own
(`ACROSS` in `web/src/list_window.rs`). Other pages keep the script they had.

A page where a strip can start at the right also gets the replacements of
`LEFTWARD`. In an app built with `--embed` or `--fragment`, that includes each strip
without a written direction, which takes the direction of the page around it. They read the list's computed direction and measure from its start
edge. There [`scrollLeft`](https://drafts.csswg.org/cssom-view/#dom-element-scrollleft)
counts down from 0. An empty element that has a width in one direction only lets a
`ResizeObserver` hear a change of direction before the page is painted. A script's
`scrollTo` or `scrollBy` checks for a change first. Chromium moves a running
smooth scroll by what the content grows at its left, so the content keeps its
width until `scrollend`. Browsers without that event let it grow at once.

An item stands in an absolutely positioned slot, which is a flex row of its own.
Some lists keep all their items in the page, where `content-visibility` skips
those out of view:

- a list with `scroll-snap-type` whose items do not meet the conditions of H7
- an item whose width, margin or padding is a percentage, except a width of `100%` in a pager (H7)
- an item that grows, has a `flex-basis` or aligns to a shared baseline
- an item with an `order` or an automatic margin, which moves its siblings. The
  test runner builds every item of a strip with an `order` too.

## H6. The hosts

The web, the test runner, Linux and Windows apps and standalone UIKit, AppKit and
Android apps window a horizontal list. An iOS or Mac app with a collection, and an
iOS app whose Canvas `data/` draws, report `list.window-axis`. The AppKit test `horizontal_list_placement` checks
both engine owners in a hidden window. Fewer than 20 of 2,000 fields
are mounted at the start, middle and end. After a keyed jump, a width
change and a gap change, inserting a card before the focused field
preserves its position and its editor.

`lists::can_run_left` tells whether a strip can start at the right: its own
`direction` or the nearest one around it can be `rtl`, or neither is written and
the app has a strings table for a right-to-left language. Every host that windows a strip
accepts either direction, including UIKit and AppKit with or without
`reorderdrop` (LLP 1215.004 D4). A `direction` elsewhere in the app
counts only if the app uses components, whose content can stand inside it.

A reveal by element measures the target from the start of its card and the
card from the start of the content. In a strip that starts at the right,
both distances run from the right edge. The size index already counts from
that edge.

The native hosts use the axis of the published scroll extent
for placement, and UIKit includes the leading and trailing insets. Only list
placement restores that axis after an edit. On iOS a status bar tap leaves a
strip alone. An `x` snap port with aligned cards describes even unmounted
targets as runs of equal strides. The stride includes the gap, which the snap
area excludes. Runs advance from left to right. For a strip starting on the
right, emit the last key first and exchange start and end alignment.

An Android build compiles the horizontal axis into its scroll code
(`placement/ListStrip.kt`) only for a plan with a horizontal window. Other
builds get `ListStripStub.kt`, whose constant removes it. Only a plan with a
strip that can run left selects `placement/RtlStrip.kt`. During a drag the
host measures a surviving card from the right edge of the viewport, including
when the viewport changes width in the same update as the cards.

On Linux, GTK shows every plan with a horizontal window, and the presenter that
draws straight to a Wayland surface leaves such a plan to GTK. One GTK scroller
serves both axes. `Port::across` names the axis along which it holds the mounted
items in view until the next ones arrive, applies the anchor's shift and reports
the offset. A keyed reveal reads the same axis from `RowAim::across`. GTK counts
from the left. A strip that starts at the right therefore keeps its distance from
the right edge when the content grows, and the anchor's shift adds to that distance. Snap
targets come from the mounted items only. The strip settles once its scroll has
been still for 120 ms, usually after the items there arrive. A strip with
`reorderdrop` reports `list.window-axis`.

On Windows, the painted window keeps an offset for each axis. For a strip, the
offset across is the one that it reports, that follows the anchor when a card is
measured, inserted or resized. A wider window can move the end in front of that
offset. The offset then stays at its card, and the strip returns there when the
window shrinks. The new cards are mounted before the frame is painted, so no card
is held in place meanwhile. The arrow keys, Tab, Shift with the wheel, a
horizontal wheel or touchpad and the scroll bar move the strip. A keyed reveal
reads the axis from `RowAim::across`, as on Linux. The offset across is kept as
a distance from the start edge, and the reports and `RowAim` count from the left. Every packaged program except
the plain one links keyed reveals, and an app that uses one gets such a program.
Snap targets come from the mounted items, and a strip with `reorderdrop` reports
`list.window-axis`.

## H7. Snapping lists and pagers on the web

A browser [stops a snapping scroll](https://drafts.csswg.org/css-scroll-snap-1/#snap-concepts)
only at an element that exists, and chooses where a fling ends when the finger
lifts. So the list holds an empty element, a mark, with the item's
`scroll-snap-align`, `scroll-snap-stop` and scroll margins at the place of each
item near the reader. Marks reach at least 8,000 pixels each way, past the end of
the fastest fling. The first and last items always have one, and a script that
scrolls the list, with `scrollTo`, `scroll` or `scrollBy` or by writing the offset,
first puts marks at its destination.
A mark is as long as its slot, so its scroll margins leave out the item's margins.
Strips and vertical lists share this code, which `ACROSS` turns as in H5.

A mark belongs to the key of its item. The browser stays on the mark when the item
is built or removed, and follows it when a resize or an insertion moves it.
`scrollsnapchange` names the item, not the mark.

When the index knows the size of every item, the rail uses `contain: size layout`
so inserting an item during a wheel step does not make WebKit snap twice.
A measured rail lets its last items extend the scroll range as they grow.
The marks sit outside the rail so the browser can still choose a destination
past the mounted items. A keyed reveal keeps a mark on the destination item
even when it lies outside the current bands.

The items of a list are exact if they all have the same length along it:

- a number of points
- a computed number that the size estimate repeats
- `100%`, which the page reads from the list. A strip takes it without
  `scroll-snap-type` too. A vertical list has to have a height of its own.

An exact item has no margin, minimum or maximum along the list. With padding, a
border or a `border-style` there it has `box-sizing="border-box"`, because a content
box is longer than its `width` or `height`. The page measures no exact item. When a
resize gives exact items another length, the item at rest keeps its place at the
start, center or end of the list. The browser has moved the offset by the time the
page learns the new length, so the window uses the offset of its last band. A script
that scrolls the list first lets the window take in new items and lengths.

Other items are measured, and their marks move with the index. Two rules keep a
scroll on its items while that happens:

- A write to the offset ends a running scroll at the nearest item. So a correction
  during a scroll moves the content instead (`windowSlip`), and one write at rest
  returns it to its place.
- The browser chose the end from the estimates and stops there, which can be between
  two items by then. At `scrollend` the window asks the browser to snap again
  (`windowSettle`). It requests a point a quarter of a device pixel before the
  stop because WebKit ignores a request for the current offset. The window
  treats positions within one CSS pixel as the same stop because Firefox
  answers with another `scrollend`.

Unless `scroll-snap-stop="always"` ends it sooner, a fling ends within half an
estimated item of its natural end, plus the error of the estimates of any items that
it passed unmeasured. A browser without `scrollend`
corrects the offset at once.

The list keeps all its items in the page if the snap styles of an item depend on
state, if its margins or scroll margins are not in pixels, if an element inside it
has a `scroll-snap-align`, if its items are sections, or if an item of `100%` is not
exact. Three more lists keep them, because slots would draw their items elsewhere:

- a vertical list whose items have a margin on both sides. A block layout keeps only
  the larger of the two margins between items.
- a vertical list with a margin inside an item that [collapses](https://www.w3.org/TR/CSS22/box.html#collapsing-margins)
  through the item. A slot stops that margin, and the item then rests beside its mark.
- a strip of measured items that can start at the right, since marks at measured places
  assume a left start.

A list whose items have no `scroll-snap-align` or the value `none`, or whose
`scroll-snap-type` is `none`, has no marks.
