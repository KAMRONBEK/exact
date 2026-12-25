# Text measurements that could be skipped

**Status** Open · 2026-12-24

**Systems** The fast paths (`layout/flex/src/simple_inline`, `layout/api/src/job/cold.rs`), the leaf
(`engine/core-layout/src/leaf.rs`), text hosts

**Related** LLP 1186.001

The fast paths ask a text for its minimum width only where its box may be narrower than the
unwrapped text. The counts below are of first layouts: the 78 benchmark trees ask 17,779
measurements in all, and the 86 trees of real pages 21,391.

## The minimum of a text that wraps between words

842 measurements on the benchmark trees, 761 of them in the feeds, and 835 on the pages. A flex item
gets less room than its text needs unwrapped, so the line asks for the text's minimum width, and then
measures the text at the width it gets. The second answer would do for both if every line of it fits:
the longest word is then no wider than the item.

A host's answer does not show that. Where a word is wider than the item, a host may break inside the
word, and the lines fit then too. The minimum would have been the whole word, and the item too
narrow. A host would have to report with each measurement at a width whether it broke inside a word.

## Both widths of a text in one question

A host is asked for a text's unwrapped width and for its minimum width in two calls, and most hosts
shape the text again for the second. One question for both would cost about one shaping:

- **iOS**, `apple/swift/TextMeasurement.swift`: the unwrapped width shapes the text once. The minimum
  builds a typesetter, which shapes it again, and then lays the text out at the minimum for a height
  that the layout does not read. The typesetter could give both widths.
- **macOS**, `apple/canvas/min_content.rs`: the minimum is a call for each word.
- **Android**, `android/hybrid/src/measure.rs`: `measureText`, then a `StaticLayout` one pixel wide.
- **Linux**, `host/linux/src/desktop/text.rs`, and **Windows**: a second layout at a width of one.

The layout asks many texts for their unwrapped width alone, so it would have to say when it may need
the minimum too.

## The baseline of a text whose width and height are given

36 measurements in first layouts of the benchmark trees, up to three a tree. No box depends on the
text's size, but its layout carries its baselines and how far its lines stick out, so the text is
measured. A text area that fills its column, as in `fieldnotes/home-desktop`, is measured again on
every resize for this reason. Nothing in that tree reads its baseline.

To skip these, a layout would ask for a baseline and the overflow only when something reads them.
Every reader would then need the text's host.
