# Multi-column layout awaiting support

## Refused by name

The cutter refuses, before anything is published, content whose division
it does not implement (`UnsupportedFragmentation`, LLP 1186 §1). Counts in
the generated `columns` family, development and held-out (500 each):

| Refusal | Development | Held-out |
|---|---:|---:|
| a cloned box decoration across a column boundary | 28 | 37 |
| a float across a column boundary | 26 | 16 |
| a nested multi-column container across a column boundary | 8 | 10 |
| a nested multi-column container in a balanced row | 25 | 20 |
| side-by-side flex or grid items across a column boundary | 39 | 29 |

The pinned browser divides each: a float and a nested container across
the column end, the items of a side-by-side row in parallel flows that
resume independently, and a cloned box with its decorations on every
piece. Nine controls in `controls/columns.rs` retain their refusal keys:
two placed floats, three populated nested flows and four parallel-flow
cases. An empty nested container and simple parallel empty items can
divide at a shared outer cut. Two additional 79 px nested controls in
`column_context.rs` require a new inner layout across the outer break.

A single row places an absolute box at its static position using the
stored cut origins. Static placement across spanners, the multi-column
container’s own text, cuts deeper than 64 boxes, and a balanced row that
has not fitted after 64 candidate heights retain named refusals.

## Differing, by cause

Development differs in 14 documents, each reduced by the pinned browser
to one minimal document in `layout/corpus/data/columns/development-clusters.tsv`
(its control: the document, the browser's frames and the engine's). Held-out
differs in 21. Every one is in a class the solver implements:

- **A break that a box avoids, beside a paragraph**: 14309, 14302, 14347.
  The solver breaks the paragraph one line earlier and keeps the next box
  with that line, as CSS Fragmentation 3 §4.4 asks: it gives up `orphans` and
  `widows` before `avoid`. The browser does so only in the paragraph's first
  column. Inside a box with `break-inside: avoid` the solver breaks after
  fewer lines than `orphans`, where the browser breaks before the paragraph.
- **How high balanced columns grow** for a paragraph with fewer lines than
  `orphans` and `widows` together, after another box: 14372.
- **Floats beside a break or under right-to-left placement** (a float the
  break leaves in the column, in-flow content beside it): 14468,
  14484, 14228, 14178, 14054, 14249, 14058, 14194.
- **Zero-height containers and their rows** (a 1 px column against a box
  that does not fit, a spanner in a zero-height container, a nested
  one-column container in a scroller): 14108, 14134.

## Source lines over the ceiling

The suspended ceiling check counts 2,546 source lines in
`layout/columns` against its 408-line ceiling. LLP 1177.010 W2
suspends the verdict until M2. The ordinary pieces suite checks the
declarations and seeds.

## Bytes a tree without columns pays

The Linux release link map for the block-only example attributes zero
text and read-only data bytes to the columns crate. The standalone
block-only executable is 834,072 bytes. A column-free tree carries the
optional column style pointer and the inherited `orphans` and `widows`
values. A tree with no positioned pieces reads no cut starts to place
them.
