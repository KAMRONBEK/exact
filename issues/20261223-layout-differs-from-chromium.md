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

The trees above have no wrapping flex columns. With them, 8 more grid, 2 more block and 4 more lanes
trees of 10,000 differ. About half of the grid trees are one open difference: Chromium sizes a grid's
tracks again when such a column's width depends on its row's height (CSS Grid 2 §12.1, step 3), and
Exact does not. In the rest the flex container itself differs, in the width of its items.

The trees also have no floats, tables, images, aspect ratios, vertical text, subgrids, scroll bars,
fragmentation or `flow-tolerance` other than 0. The gaps that LLP 1186.000 names are not counted.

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
