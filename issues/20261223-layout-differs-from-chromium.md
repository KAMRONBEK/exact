# Layouts that differ from Chromium by choice

**Status** Open · 2026-12-23

**Systems** Layout (`layout/grid/src/lanes.rs`, `layout/grid/src/lib.rs`)

**Related** LLP 1186

The cold and general solvers agree on each case, and follow the specification where Chromium 156
does not.

## How often each occurs

Random trees that differ from Chromium, of every 10,000 with a grid, a block or grid lanes at the
root. The trees nest up to three containers of any of these kinds and flex, and use percentages,
sizing keywords, spans, baselines, right-to-left text and absolute boxes far more often than pages
do. A rate below 1 comes from 100,000 trees or more.

| Difference | Grid | Block | Lanes |
|---|---|---|---|
| Percentage inset of a relative item in a lane | 34 | 30 | 299 |
| `justify-self: baseline` in a right-to-left container | 4 | 6 | 38 |
| Static position of an absolute box in an aligned lanes item | 0 | 0 | 23 |
| Percentage padding or height in an item stretched along its lanes | 0 | 0 | 2 |
| `auto-fit` in lanes | 0.2 | 0 | 1.5 |
| Rows repeated to fill a height that the parent assigns | 0.7 | 0 | 0.3 |
| Baseline alignment with percentages | 0.2 | 0 | 0.1 |
| Baseline space beside an authored minimum in lanes | 0 | 0 | 0.5 |
| Sparse placement after an item over several rows | 0.1 | 0 | 0 |
| Free space shared among implicit tracks | 0.1 | 0 | 0 |
| Lanes with a negative automatic height | 0 | 0.1 | 0.1 |

Without these cases no block, grid or lanes difference is left in 200,000 trees of each kind. What
still differs there is inside flex containers: 9, 4 and 5 trees of the 200,000.

The trees above have no wrapping flex columns. With them, 14 flex, 5 grid, 1 block and 1 lanes tree of
10,000 differ, nearly all in the width of an item of such a column. Firefox agrees with Exact on each
it can lay out.

Trees with `calc()`, `min()`, `max()` and `clamp()` in place of half their percentages differ no more
often than trees without.

The trees also have no floats, tables, vertical text, subgrids, scroll bars, fragmentation or
`flow-tolerance` other than 0. The gaps that LLP 1186.000 names are not counted.

Trees with images or aspect ratios differ more often. Of 10,000 of each kind, without the differences
in the table:

| Trees with | Grid | Block | Lanes | Flex |
|---|---|---|---|---|
| Aspect ratios | 44 | 30 | 32 | 20 |
| Images | 8 | 0 | 0 | 1 |

"Images and aspect ratios" below names the causes.

A second search makes trees as an app does, from its own tags and styles: tables with spans and
captions, buttons, images, ratios, scroll containers, sticky boxes, right-to-left text, sizing keywords
and `calc()`. Of 260,000 such trees 317 differ, and 231 of these have a wrapping flex column with an item
as wide as its line. The pages of 52,000 more trees then got the same edits and resizes as Exact, in
199,700 turns. 87 trees differed after one. In 25 of them Chromium kept boxes that a new page with the same
content does not have, and 40 of the others are trees of tables. The causes are listed here.

One more difference is in the cold path alone; the general solver agrees with Chromium. An item of a
wrapping column can be widened by a percentage width or maximum around a box of fixed width that
grows. Chromium then breaks the column's line at its content height, and the cold path keeps it
(LLP 1186.001): 2 of 100,000 trees made for this shape.

## Each difference

- A percentage inset of a relatively positioned item in a lane, `left` or `right` in column lanes and
  `top` or `bottom` in row lanes, resolves against the lane, which is the item's containing block in
  that axis (CSS Grid 3 §4.4). Chromium resolves it against the container's size, but the item's own
  size against its lane.
- A percentage padding or height in an item that stretches along its lanes resolves against the
  item's containing block (CSS Box 4 §4, CSS Sizing 3 §5.1). Chromium lays the item out again with
  the item's own size in place of its containing block.
- The static position of an absolute box in an item moves with the item when the item aligns along
  its lanes (CSS Position 3 §4.1). In Chromium it stays where the item was before.
- `auto-fit` keeps the repeated tracks that items can fill (CSS Grid 2 §7.2.3.2). With implicit
  tracks before the first line, Chromium keeps tracks at the end of the repetition instead. An item
  that the lanes place also sizes each track it could take (CSS Grid 3 §3.4); in Chromium it does not
  size the repeated tracks that only an item with a set place keeps.
- An item with `justify-self: baseline` in a right-to-left container is measured at its used width
  (CSS Grid 2 §11.5). Chromium measures it at its max-content width.
- Row lanes with `repeat(auto-fill, ...)` rows, inside other row lanes, get their width from the
  number of rows that fit their own row's height, which is definite by then (CSS Grid 2 §6.2, §7.2.3.2).
  Chromium's lanes measure that width as if one repetition fitted, so two 200px texts in two lanes
  are in a box 400px wide. A grid around the same lanes gives 200px in Chromium too.
- An item placed automatically goes to the first free place after the one before it (CSS Grid 2
  §8.5, "sparse"). After an item over several rows whose column was automatic too, Chromium can skip a
  row that has room: in three columns, with an item in the first, one over three rows, and one at
  column 2 and row 2, an item over two columns fits row 3. Chromium puts it in row 4.
- An implicit track is maximized by itself (CSS Grid 2 §12.6). Chromium first shares the free space
  among groups of equal tracks and counts a run of implicit ones as one group: in 320px, a `1fr`
  column, a 200px text and a 200px text over three implicit columns get 0, 120 and 200px here, and
  20, 100 and 200px there.
  What an item over several tracks adds to them is shared the same way.
- Grid lanes are never less than 0px high (CSS Sizing 3 §2.1). In Chromium, items whose negative
  margins take more than the gap after them give their lanes a negative automatic height, which moves
  the boxes below up. At -1px it also drops their `min-height`.
- `justify-self: baseline` leaves an item's percentage margins and padding to resolve against its area
  (CSS Box 4 §3, §4). Chromium lays such an item out with the size it had while they were unknown: with
  `margin-bottom: 10%` in a row 74px high and 320px wide it stretches to 74px, not to 42px. The same
  happens to an item with `align-self: baseline` in row lanes when a `max-width` or padding of the
  lanes, or a margin or width of the item, is a percentage.
- The space that sharing a baseline puts before an item counts in lanes as it does in a grid, where it
  does not add to an authored minimum. Chromium adds it to one in lanes if the lanes place the item, or
  the one it shares the baseline with.
- The flex base size of a grid is its content's size without its `min-width` or `min-height` (CSS
  Flexbox 1 §9.2, step 3). Chromium stretches the grid's automatic tracks to that minimum (CSS Grid 2
  §12.8) and takes the result as the base: in a column 200px high, a grid at `min-height: 60px` and a
  box, both with 20px of content and `flex-grow: 1`, are 120 and 80px high there, and 100px each here
  and in Firefox. This is about 1 of 10,000 trees with flex at the root.
- An item of a wrapping flex column that does not stretch fits its content into the container's width
  (CSS Flexbox 1 §9.4, step 7). In Chromium it can be as wide as its line: next to a box 150px wide in a
  column 136px wide, a 200px text is 150px wide there, and 136px here and in Firefox.
- A scroll bar takes no room, as on iOS, Android and a Mac with a trackpad, where it is drawn over
  the content. Chromium on Linux and Windows takes 15px from a box with `overflow: scroll`, and from one
  with `overflow: auto` whose content is larger. Whether hosts with such bars should take the room is
  open.

## Images and aspect ratios

Of 80,000 trees, with a grid, lanes, flex or block at the root and either ratios or images, 135 differed
from Chromium when these causes were counted. Firefox agreed with Exact on 69. It has no grid lanes and
does not align blocks with `justify-self`, and where it differs from both the line says so.

- 45 trees: lanes and grids with a ratio can be higher than it gives, since they are no less high than
  their content (CSS Sizing 4 §4.3). `align-content` shares the space of that final height. Chromium
  uses the height from the ratio: 80px of text in lanes 60px wide at 3:2 starts at -40px with
  `align-content: end`.
- 31 trees: a `box-sizing: border-box` with a ratio, padding or a border and no content is as wide as
  its padding and border when it is sized to its content (CSS Sizing 3 §5.1). In Chromium it is as wide
  as the ratio makes its vertical edges: `padding: 10px 0` at 2:1 gives 40px, and 0 here.
  An item of a grid or lanes is an exception: such a box holds its column at the width from the ratio
  here too. In a block it does not: `padding: 3px 1px 3px 2px` at 3:1, in a block in each column of
  `2fr 1fr 2fr` in 54px, gives columns of 18px each in Chromium, and 21.6, 10.8 and 21.6px here and in
  Firefox. Firefox gives these also without the block.
- 27 trees: the percentage rows and row gaps of a grid with a ratio keep the size they have at the height
  that the ratio gives. Chromium resolves them again against the final height: at 60px and 3:2,
  `grid-template-rows: 50% auto` with 80px of text gives a first row of 20px here and 50px there.
- 13 trees: a grid item with a ratio, holding a box with a ratio and a percentage height, keeps the
  width of its column. Chromium takes the inner box's width as the item's minimum and lays both out
  again larger: in a 320px column, a 1:2 item around `height: 50%` at 3:2 is 480 by 960px there and
  320 by 640px here. Where the item is a grid or lanes, all three can differ: each width follows a height
  that follows a width, and the specification does not say where to stop.
- A percentage height in a box with a ratio resolves against the height that the box has in the end.
  Its content can raise that above the ratio's height, which Chromium uses: a box 120px wide at 2:1
  around 67.5px of content and a box with `min-height: 100%` is 127.5px high, and the inner box as high here
  and in Firefox, and 60px high in Chromium.
- A box with a ratio, a width of its own and a flex basis widens its row by its automatic minimum, which
  follows the height of the row (CSS Flexbox 1 §4.5). In Chromium the row can be 0px wide around it: in a
  column that does not stretch, a row 87px high around `width: 20px; flex-basis: 0` at 3:1 is 20px wide
  here and in Firefox, and 0px there. In a row inside another row, all three can differ.
- An automatic row stays as high as its content where a `max-height` cuts the grid. Chromium does this
  too, but sizes the rows again, lower, where an image in an item has a percentage minimum height:
  in a grid of at most 40px, a 30px text with `min-height: 0` above a box around such an image of 30px is
  30px high here and in Firefox, and 10px there.
  CSS Grid 2 §12.6 makes such rows lower in every grid, which neither browser does.
- A percentage height without a basis gives a flex container or a grid with a ratio no minimum height
  from its content. This follows Chromium, as blocks do. CSS Sizing 4 §4.3 gives the minimum, and so
  does Firefox for blocks and grids.
- Without a width, a grid takes the percentages of repeated tracks from its minimum width, as
  Chromium does. CSS Grid 2 §7.2.3.2 names no basis, and Firefox takes none.
- `align-content` in a flex container can differ by up to 0.25px, from another order of rounding.
- An image with `max-width: 100%` adds nothing to a `min-content` grid or an automatic lane
  (CSS Sizing 3 §5.2.2). In Chromium it adds its natural width if it has `width: max-content`, and
  nothing with any other width.
- An item that a flex container stretches leaves room for its percentage margin. Where a ratio and a
  maximum height make the container 3px wide at first and 40px in the end, Chromium moves the item by the
  final margin, 4px, but takes only 0.3px from its height.

One case is wrong here, since Firefox agrees with Chromium: an image with `width: min-content` and a
percentage maximum, directly in a wrapping column that has a maximum height and is as wide as its content.
The image of 40 by 20px at `max-width: 50%` is 20px wide in both browsers, and 7.5px here beside a box of
15px.

Not settled, since all three differ and the specification leaves it open, one tree each unless it says
otherwise:

- 2 trees: `min-block-size: max-content` on a grid with a box that has a ratio.
- A box at 3:2 in two automatic columns of a grid that grows to 180px in a flex column of
  `min-height: 180px`: 295, 240 and 160px wide here, in Chromium and in Firefox. Chromium gives 295px too if
  the grid has the height itself.
- Lanes in a flex container around boxes of 2:1 and 1:3, whose widths follow the lanes' height and the
  other way round.
- A table with a percentage padding in a wrapping column that is reversed: at 78px high and with the line
  at 6px it starts at -72px here, since the line begins at the column's main end (CSS Flexbox 1 §9.5). Chromium
  makes the table 6px high, and Firefox puts it at 0.

## Controls, canvases and positioned boxes with a ratio

Unless the line says otherwise, these are gaps and not choices.

- A border that an author writes on a checkbox: Chromium and Firefox draw their own checkbox and leave
  the border out. A web page made by Exact does so too, and a native host should show the border.
- A height limit of a canvas does not reach its automatic width: `max-height: 30px` gives 300 by 30 px,
  and 60 by 30 px in both browsers; `min-height: 200px` gives 300 by 200 px, not 400 by 200. With
  `box-sizing: border-box` its limits are off by the padding. Without a width it is not stretched across
  a flex column, and a width of `min-content` or another keyword differs.
- By choice, a range 10px wide at 2:1 keeps the height of the platform's range. The browsers make it 5px
  high.
- An absolute box with a width, a height and a ratio is at least as wide as its content:
  `width: 10px; height: 20px` at 16:9 around a box 44px wide is 44px wide. Chromium does this too, and
  Firefox gives 10px, as CSS Sizing 4 §4.3 does, since the ratio does not set the width. For a control,
  and with `overflow: clip`, both browsers give 10px.
- By choice, an absolute control with `top`, `bottom` and a ratio but no width is at least as wide as its
  content, as other boxes are in Chromium. Both browsers give the control the width from the ratio.

## Paragraphs with styled runs

Of 6,471 random paragraphs of a few runs, with every property that a run takes, 123 differ from
Chromium: 49 only in where the text stands, the others also in a box. The causes are these. The first two are
gaps, and the others choices.

- A run that holds only runs adds no line height of its own, since a paragraph is a flat list of runs
  here. `font-size: 20px` around a run at 5px gives a line 10px high here and 20px in both browsers.
- Two `nowrap` runs beside each other stay on one line. In both browsers a line can break between them
  where the paragraph wraps, for example after `ab-`. Exact cannot tell them from two runs inside one
  `nowrap` run, which stay together in the browsers too.
- `text-wrap-style: balance` leaves it to the browser how to balance (CSS Text 4 §6.4). Of two divisions
  that are equally even, Chromium and Exact can take different ones, and Firefox a third.
- A newline in a hidden line of a `line-clamp` text ends a line that does not count for the max-content
  width (LLP 1186.000 S11.4). The browsers count it.
- A preserved space at a line's end hangs also when a collapsible space follows it (CSS Text 3 §4.1.3). In
  both browsers it then takes room, which shows with `text-align: end`.
- A line does not break before a space that opens a `nowrap` run. Firefox agrees. Chromium breaks there
  after a run inside a run, and after a `nowrap` run that is too wide it gives that space no line height.
- A line can break after `!` before a letter, as in `a!b`, and between `)` and `+`, as in `(a)+7`, by the current
  UAX #14 (LB31, LB25). Firefox does the first too. Chromium does neither.

To close the two gaps, the list of runs that the core makes (`OwnedTextRun`) must say which run holds which.
Two readers use the list:

- Exact's own paragraphs, in iOS, macOS and Android builds whose plan needs them (`engine/core-layout/src/inline.rs`).
  They make one inline box for each entry, and would make the outer ones too. This closes both gaps there.
- The measurement of a text by the platform, on Apple, Android, Windows, Linux and in the terminal. It gets a copy
  of each entry's text, font, line height and letter spacing (`engine/core/src/layout_seam/points.rs`), so nothing changes
  on a host that is not told of the outer runs. There a paragraph has one `white-space`, so the second gap
  does not arise. The first stays until each host adds the outer run's line height both where it measures and
  where it draws.

## Tables

- A box that is narrower than the caption around it stands at the caption's start. Chromium centers it,
  and Firefox does not.

## Out of an app's reach

A table keeps its size when a `tbody` or `tr` is removed and the boxes in it are not. No turn an app
can make does this: a removed row takes everything in it along (`retire_row` in
`engine/core/src/keyed.rs`). Only a direct call of `Turn::remove` with that one box can.
