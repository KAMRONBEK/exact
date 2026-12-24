# Two wrong layouts of multi-column boxes

**Status** Open · 2026-12-24

**Systems** Layout, columns (`layout/columns/src/cut.rs`)

**Related** LLP 1093, LLP 1186 S10

No native app reaches either: the core refuses `columns`
([a native build refuses `columns` late](20261223-columns-refused-late-in-native-builds.md)). On the web
the browser lays columns out.

## A text appears twice

A text whose first line fits in one column and whose second does not can be painted again from its first
line in a later column.

It needs a box before the text that is cut by the same break, with a negative margin after it, so that
the text starts beside the rest of that box. The column after the break holds only the end of the box
before. The text is in that column's `Resume::open`, the list of boxes the last break cut, but no piece of
it stands there, and `column_in` lists for the next column only the boxes it has cut itself. The next
column no longer knows that the text has begun, and places it whole.

A box in `open` with no piece in a column should stay in the list for the next one. Browsers were not
asked where the rest of the text belongs.

To see it, `stale.sh WORKTREE INLINE=1 ONLY=1850597791 SHOW=1` shrinks the tree: a block 40px wide and
45px high with one column, a float, a block with a bottom margin of -5px that holds two inline blocks, and
a text of three lines. The boxes agree with a fresh layout, which has the same fault. The search finds it
because two boxes then have the same scene key. Seed 1860357607 is
another such tree.

## An edit leaves a box in the wrong column

`stale.sh WORKTREE INLINE=1 ONLY=1860436726 SHOW=1` shrinks to a block 60px wide and 10px high with one
column. It holds a block without content whose margins are 12px above, 3px right, 40px below and -5px left.
A second box is then added after the first. Laid out afresh, the first box stands at y -12 in the first
column. After the edit it stands at the top of the second, and the added box is one column further too. The
cause is not known.
