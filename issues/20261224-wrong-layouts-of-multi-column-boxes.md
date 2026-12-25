# Two wrong layouts of multi-column boxes

**Status** Open · 2026-12-24

**Systems** Layout, columns (`layout/columns/src/cut.rs`)

**Related** LLP 1093, LLP 1186 S10

No native app reaches either: the core refuses `columns`
([a native build refuses `columns` late](20261223-columns-refused-late-in-native-builds.md)). On the web
the browser lays columns out.

## A box stands in the column before its own

A break cuts a box, and a negative margin starts the next box above that break. The next box belongs into
the column with the rest of the cut one, since breaks follow the flow (CSS Fragmentation 3 §3). Chromium
and Firefox place it there: after a box 60px high with `margin-bottom: -20px` in columns 45px high, a text
starts 5px above the top of the second column. Here it starts at 40px in the first column, since `column_in`
in `cut.rs` fills the columns by position.

Where the next break comes before that box, the box would stand in two columns. The cut refuses this by
name. To place the box right, a break inside one box must send everything after it to the next column, and
the choice of a break must follow the flow and not the position.

## An edit leaves a box in the wrong column

`stale.sh WORKTREE INLINE=1 ONLY=1860436726 SHOW=1` shrinks to a block 60px wide and 10px high with one
column. It holds a block without content whose margins are 12px above, 3px right, 40px below and -5px left.
A second box is then added after the first. Laid out afresh, the first box stands at y -12 in the first
column. After the edit it stands at the top of the second, and the added box is one column further too. The
cause is not known.
