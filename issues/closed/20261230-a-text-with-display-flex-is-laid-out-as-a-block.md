# A text with `display: flex` or `grid` is laid out as a block

**Status** Closed · 2027-01-01

**Resolution** A flex or grid text gives its words an anonymous item. The layout tests in
`contract/cli/tests/it/overflow.rs` check alignment, the longest word and the first grid column.

**Systems** Layout (`engine/core-layout/src/convert.rs`), Contract warnings
(`contract/lower/src/warnings/container.rs`)

**Related** LLP 1186.000 S2.3

In a flex or grid container, text directly inside becomes an anonymous item
([CSS Flexbox 1 §4](https://www.w3.org/TR/css-flexbox-1/#flex-items),
[CSS Grid 1 §6](https://www.w3.org/TR/css-grid-1/#grid-items)). In Exact, `text`, `p`, `h1` to `h6`,
`strong` and `em` are measured leaves. They keep the `display` that is written on them, but no item is
made, and the text is laid out as in a block:

- `align-items` and `justify-content` do not place it. In `text "AB"` with `display="flex"
  align-items="center" justify-content="center" width=80 height=80`, the letters stand at the top left.
  Chromium and Firefox centre them. Contract gives no warning.
- Its lines break at the width of the box, even where a word is wider. The automatic minimum of the item
  ([§4.5](https://www.w3.org/TR/css-flexbox-1/#min-size-auto)) makes the lines as wide as the longest
  word. With letters 10px wide and high, "a abcd abc abcdefg" in a flex row 24px wide is 40px high here
  and 30px in both browsers.
- In a grid with columns, it takes the width of the grid, not that of the first column.

A box around the text is right: `view`, `row`, `column`, `button`, `link` and `li` make a box, and the
text in it is an item. The words of `button "AB"` and `link "AB"` get such a box too. No app in `apps/`
writes `display: flex` or `grid` on a text. To centre a text, write

```
row align-items="center" justify-content="center" width=80 height=80:
  text "AB"
```

A cure in the measured leaf alone would make things worse: the Linux host breaks the lines again at the
width of the box when it draws them (`content_width` in `host/linux/src/paint.rs`), so it would draw four
lines in a box that is three lines high. The engine would have to make a box with the text inside. Until
then, Contract could warn about these properties on a text, as `lower-flex-on-block` does for a box.
