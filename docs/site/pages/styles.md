# Styles, fonts and icons

An attribute such as `padding=16` styles one element. A named style lets you share the same padding across cards and change their appearance on hover or press. The tables show which styles each host draws and which `exact check <host>` refuses. For named colours and lengths, see [Design tokens with Forma](forma.md). For transitions and animations, see [Motion and gestures](motion.md).

## Reusable styles

A `style` block names a set of attribute rows, written as on an element. A line can hold several rows. `class=Name` applies a style to an element.

- `style Raised = Card with:` starts from `Card`'s rows and adds its own.
- `style Badge(urgent: bool):` takes parameters, and a row can compute from them.
- `style=[Card, Badge(true)]` applies several styles, with arguments for a parameterized one. A later style wins over an earlier one, and the element's own attributes win over every style.
- `use Card from "./styles.contract"` brings in a style that another file declares. With `by platform` at the end of the line, a platform can have [rows of its own](#give-a-platform-its-own-styles).
- `with style(...)` gives the elements inside it attributes that children inherit: `color`, `font-size`, `font-weight`, `font-family`, `font-style`, `line-height`, `letter-spacing`, `text-align`, `color-scheme`, `direction` and `accent-color`. As in a browser, an `input` or `textarea` does not inherit `letter-spacing`. Set it on the field itself. On the web, a `textarea` takes the font family around it but not the size. An `input`, a `select` and a button with the browser's look keep the browser's font. Give any of them `font-family` and `font-size` to change it.

```contract
style Card:
  padding=16  border-radius=12  gap=8
  background-color="light-dark(#f1f3f5, #1c1f24)"

style Raised = Card with:
  border-width=1  border-style="solid"  border-color="light-dark(#d4dbe2, #2e4052)"

style Badge(urgent: bool):
  padding=4  border-radius=6
  background-color=(urgent ? "light-dark(#fee2e2, #7f1d1d)" : "light-dark(#dbeafe, #1e3a8a)")

component App:
  view:
    column gap=12 padding=16:
      column class=Raised padding=24:
        text "A raised card with its own padding"
      text "New" style=[Card, Badge(true)]
      with style(color="-exact-secondary-label", font-size="max(13px, 0.8125rem)"):
        text "Updated today"
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows.

`exact check` refuses a `class=` that names no style in the file or its imports (`lower-unknown-class`), a parameterized style without arguments or a plain one with parentheses (`syntax-style-args`), a computed row in a style without parameters (`contract-style-literal`), a row written as CSS, such as `padding: 8` (`syntax-expected-attr`), `@media (prefers-color-scheme: dark)` in place of `light-dark()` (`syntax-media-unsupported`), and an attribute in `with style(...)` that children do not inherit (`syntax-with-style-non-inherited`).

`exact check` checks computed values even in styles no element uses. In `width=w`, `w` must be a style parameter. An expression such as `width=(w + GAP)` can also read a file-level `data` value. To use a component's state or prop, pass it as an argument. Reading it directly in the style gives `type-unknown-name`.

### Leave a property to the class

Pass a `number?` or `string?` to a CSS property that takes that kind of value. With `some(64)`, the card below is 64 pixels wide. With `none`, the class supplies its width of 120 pixels. If neither a class nor an earlier declaration sets the property, the element keeps its usual value.

```contract
style Card:
  width=120

component App:
  state maybeWidth: number? = none
  action narrow:
    maybeWidth = some(64)
  action reset:
    maybeWidth = none
  view:
    column:
      column class=Card width=maybeWidth height=8 background-color="blue"
      button "Narrow" press=narrow
      button "Reset" press=reset
```

You can also write `top=(open ? some("3px") : none)`. Use one kind of present value, either numbers or strings. A quoted `"none"` is a CSS keyword, as in `display="none"`. Each host's limits on computed values still apply.

On the web, a row can choose its colour from a list of fields with different string enums. Every member of both enums must be a colour, including members the initial state leaves unused.

```contract
type A = {first: enum<"red", "blue">}
type B = {second: enum<"green", "gold">}
component App:
  state a = A(first="red")
  state b = B(second="green")
  view:
    column:
      for x, i in [a.first, b.second] key=i:
        text "Colour" color=x
```

A choice can give a property a number in one arm and `"unset"` in another. For example, given `enum Status = Ready | Busy`, use `opacity=(match status { case Ready => "unset", case Busy => 0.5 })` to dim a busy control and restore its usual opacity when ready.

Use `display=(shown ? "block" : "none")` to show or hide a paragraph, a button with one caption, an input, a text area, a progress bar, an image or an SVG. For example, `input aria-label="Name" display=(hidden ? "none" : "block")` hides the field when `hidden` is true. Keep the button and its caption in normal flow. Omit `flex-basis` and use numeric sizes if you set them.

A state can also clip what is inside a box or a text, as in `overflow=(open ? "visible" : "hidden")`. The clip can choose between `visible`, `hidden` and `clip`. To remember the choice with `persist`, save the `bool`.

To scroll a text, give it a size and set `overflow="auto"`, as in `text "A long passage" width=160 height=60 padding=8 overflow="auto"`. The padding scrolls with the words. You can also set `overflow-x` or `overflow-y` to `"auto"` or `"scroll"`. To switch between scrolling and clipping, put the two versions under an `if`.

With `display="flex"` or `display="inline-flex"`, the words of a text form one item. For example, `text "AB" display="flex" width=80 height=80 align-items="center" justify-content="center"` centres the letters in the square. With `display="grid"`, the words go in the first available cell. Each child is a separate item. When only the children hold words, give each child its own paragraph styles such as `line-clamp` and `text-decoration`. Write the keyword in the attribute, also in a choice such as `display=(open ? "flex" : "none")`. On a native host, a text whose `display` is only the name of a state or a `derive` keeps its words in a block.

A `scroll` or a virtualized list inside a part that `display="none"` hides keeps its place on the web, iOS, macOS and Android. A person who switches between two such parts finds each where they left it.

### Size a component where it is used

A component can let each use set its size. It declares `style: sizing?` and writes `style=[style]` on its one outer element. The use passes a named style.

```contract
style Grow:
  flex=1  min-width=0

component App:
  view:
    column:
      row:
        Title(value="Japanese", style=[Grow])
        text "128"
      Title(value="Japanese")

component Title(value: string, style: sizing?):
  view:
    text value style=[style] white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
```

The first title fills the space beside the count and ends in an ellipsis when it does not fit. The second has its natural width. No element is added around either.

- The style may set `width`, `height`, their `min-` and `max-` forms, `aspect-ratio`, `flex`, `flex-grow`, `flex-shrink`, `flex-basis`, `align-self`, `grid-column` and `grid-row`. Any other property is refused (`syntax-sizing-style`): set it inside the component.
- Conditions work as on an element: `style=[wide ? Grow : none]`. A parameterized style may compute a number, as in `style=[Column(width)]`. A percentage or a keyword is a literal or a choice between literals.
- In the component, a later style in the list wins over an earlier one, and the element's own attributes win over the style from the use. Write `style=[Default, style]` for a size that a use may replace.
- A component that starts with another component passes the style on: `Title(value=name, style=[style])`.
- No style of the app can be named `style` (`syntax-sizing-name`).
- `style` goes on one element that is always there (`syntax-sizing-place`). Put a `column` around a view that starts with an `if`, a loop or several elements.

To end a long title with dots, put `white-space="nowrap" overflow="hidden" text-overflow="ellipsis"` on the same `text`. With the default visible overflow, a browser lets the line run past its box even when a native label shows dots. For `white-space="nowrap"` or `"pre"`, `exact check` points to the attribute or class that sets the ellipsis.

For a wrapping paragraph, use `line-clamp=2` to show at most two lines. Exact supplies the clipping and ellipsis. Leave out `overflow="visible"` so the browser keeps that clipping.

On iOS, adding `user-select="text"` keeps the ellipsis on the last visible line. Set `line-height` to reserve the same height for each line even when an emoji uses another font. Here each line gets 60 px (40 × 1.5). The font determines how many letters fit before the ellipsis.

```contract
component App:
  view:
    text "H H H H H 😀" width=110 font-size=40 line-height=1.5 line-clamp=2 user-select="text"
```

The number can change with state. Here the text shows as many whole lines as the card has room for:

```contract
component App:
  state height = 0
  derive lines = max(1, floor(height / 12))
  action resized(w: number, h: number):
    height = h
  view:
    column height="40vh" resize=resized:
      text "Bone is the hard tissue that supports the body, protects its organs and lets the muscles move it." font-size=10 line-height=1.2 line-clamp=lines
```

The number must be whole and not negative, so round it with `floor` and give it a lower bound with `max`. `0` sets no limit. An update that computes any other number is refused, and the screen keeps its last state.

### Keep the end of a long file name

On iOS, macOS, Android and Linux, `-exact-middle` puts the ellipsis in the middle of a line that is too long, so names that differ at the end stay apart.

```contract
component App:
  view:
    column width=200:
      text "https://example.org/courses/2026/autumn/lesson-01.pdf" white-space="nowrap" overflow="hidden" text-overflow="-exact-middle"
      text "https://example.org/courses/2026/autumn/lesson-02.pdf" white-space="nowrap" overflow="hidden" text-overflow="-exact-middle"
```

The `text` needs a literal `white-space="nowrap"` and no elements inside it. Screen readers and copied text have the whole line. The web, Windows and the terminal refuse the value: give the file name a `text` of its own there.

### Tighten a line before it is cut

On iOS and macOS, `-exact-allows-tightening=true` draws the letters of a line a little closer when it misses its box by a few points. The line is cut only when that is not enough. The font size and the baseline stay as they are, and a line that fits is drawn as before.

```contract
component App:
  view:
    text "Wednesday" font="-exact-body" width="5rem" white-space="nowrap" overflow="hidden" text-overflow="ellipsis" -exact-allows-tightening=true
```

Without the style, macOS tightens letters that have no `letter-spacing`, and iOS tightens none. Use `true` to allow tightening even with letter spacing on a Mac, or `false` to turn tightening off. A boolean state can supply the value. Set the style on the `text` itself. The web, Android, Linux and Windows refuse it.

### Break a long word

A name or a link can be one word that is wider than its box. Give the `text` a `max-width` and `overflow-wrap="break-word"`:

```contract
component App:
  view:
    column width="12rem" align-items="flex-start":
      text "LongUnbrokenNameContinuesPastTheEdgeOfTheCard" max-width="100%" overflow-wrap="break-word"
```

- Without `max-width`, a text in a box with `align-items="flex-start"` is as wide as its longest word. A text that its box stretches, as a `column` does by default, needs no `max-width`. In a `row`, give the text `min-width=0`.
- Without `overflow-wrap`, the word runs past the edge of the text on the web. iOS, macOS and Android break it there.
- On the web and Android, `overflow-wrap="break-word"` on the root covers every text of the app. iOS refuses it there, so an app that also runs on iOS writes it on each `text` that can hold a long word.
- `overflow-wrap="anywhere"` needs neither `max-width` nor `min-width`. `exact dev macos` compiles another host for it, which takes a few minutes the first time.

### Change a style with the width of the window

Give a style other values in a narrow or a wide window with `@media (max-width: …)` and `@media (min-width: …)`. The width is in pixels, and a window of exactly that width matches.

```contract
style Card:
  padding=16  border-radius=12
  background-color="light-dark(#f1f3f5, #1c1f24)"
  @media (max-width: 480px):
    padding=8  border-radius=0
  @media (min-width: 1024px):
    padding=32

component App:
  view:
    column class=Card testId="card":
      text "Milk" testId="milk"
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. In a window that does not match, a row in `@media` changes nothing: a `column` with `flex-direction="row"` for wide windows is a column in a narrow one. An element's own attributes win over the rows in `@media`, as they win over the rest of the style. An element also takes `@media` directly, among its attributes. iOS, Android, macOS, Linux and Windows refuse a `grid-template-columns` or `grid-template-rows` in `@media` (`style-binding.computed`). Write one list that fits its columns to the width, such as `repeat(auto-fill, minmax(160px, 1fr))`, or put a grid for each width under an `if`, as below. To show other elements in a narrow window, read `width` from [`exactViewport()`](../../@main/modules/BUILTINS.md#viewport-fields) and branch on it with `if`.

Use `vw` for a length that grows with the window. The card below has an 8-pixel corner radius in a 400-pixel window and a 12-pixel radius in a 600-pixel window. Its border follows the root font size (`rem`). Use `em` to follow the card’s own font size.

```contract
component App:
  view:
    scroll height=240 scroll-padding="max(8px, 2vw)":
      column border-style="solid" border-width="0.125rem" border-radius="max(8px, 2vw)" padding=16 scroll-margin="calc(1vw + 2px)":
        text "Gallery" font-size="min(6vw, 24px)" letter-spacing="0.25vw"
```

On native hosts, calculate a corner radius with pixels, percentages and viewport lengths. A radius such as `1rem` also works on its own.

Use at most two decimal places for a native grid track’s percentage, as in `grid-template-columns="33.33% 1fr"`. After simplification, a native track calculation must give one length in `px` or `rem`, a percentage, or `min()` of two such values. A sum such as `calc(1rem + 2px)` needs the web, even inside `min()`. So do `max()` and `clamp()` when their result still depends on the available space. To divide the width into three equal parts, write `grid-template-columns="repeat(3, 1fr)"`.

This grid caps the first column at 12rem and gives the rest of the width to the second column.

```contract
component App:
  view:
    box display="grid" grid-template-columns="min(50%, 12rem) 1fr":
      text "Item"
      text "Description"
```

### Choose a style from state

Use `class=(selected ? Selected : Plain)` to choose between two styles. For more choices, nest conditions in either arm. Each arm names a style or uses `none` to leave the element unstyled. An element's own attributes still apply.

```text
text "Label" class=(size == "sm" ? Small : size == "md" ? Medium : none)
```

A choice can have up to 16 arms, including repeated names and `none`. The compiler checks every style name, even when a literal prop determines the choice at build time. If a style sets a prop such as `buttonStyle`, set it in every possible style or on the element itself.

Use `style=[Badge(urgent)]` to pass state to a parameterized style. iOS, Android, macOS and Linux accept both forms. On the web, run `exact check web` to see which rows can change with state.

### Set the height of a line

Omit `line-height` to let each line use the heights of its fonts, including the gap the font reserves between lines. Making the text selectable keeps the same baselines on iOS and macOS. An inline button contributes the height of its label. A [symbol](#put-a-symbol-in-front-of-a-word) beside a word leaves the line height alone on those hosts, unless the app uses the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer).

With Poppins Regular in `assets/Poppins-Regular.ttf`, the middle line here grows to 48 px. The other two stay at 25 px each.

```contract
font "Poppins" = "assets/Poppins-Regular.ttf"

component App:
  view:
    text user-select="text" white-space="pre-line" font-family="Poppins" font-size=16:
      text "One\n"
      text "two" font-size=32
      text "\nthree"
```

A bare number in `line-height` is a multiple that each element applies to its own font size. `em` and a percentage are a length of the element that has the property, and the elements inside inherit that length, as in CSS.

| `line-height` on a 20 px `column` | Its own lines | A 40 px `text` inside |
|---|---|---|
| `1.5` | 30 px | 60 px |
| `"1.5em"` or `"150%"` | 30 px | 30 px |
| `"24px"` | 24 px | 24 px |

A number suits text of several sizes.

On iOS and macOS, use `line-height="-exact-tight"` or `line-height="-exact-loose"` to let a system text style choose the distance between baselines. The first baseline stays in place. The adjustment follows the text size and applies to selectable text too. A font without the requested adjustment keeps its normal spacing. In a widget, omit `line-height` or use a multiple such as `1.5`.

```contract
component App:
  view:
    column width="9rem" gap=12:
      text "A short note below the photo." font="-exact-footnote" line-height="-exact-tight"
      text "The train runs every half hour on weekdays." font="-exact-body" line-height="-exact-loose" user-select="text"
```

On iOS, macOS and Android, and in a `text` outside a button on Windows, `line-height="-exact-gap(4px)"` puts room between lines and leaves each line the height that its text style or font gives.

```contract
component App:
  view:
    column gap=12 padding=16 font="-exact-body" line-height="-exact-gap(4px)":
      text "山"
      text "山\n川\n海" white-space="pre-line"
```

The first label is as high as without the gap, and the second is 8 px higher, at every text size. Lines that wrap get the same room. The elements inside inherit the gap. As with any `line-height`, an element with its own `font` or `line-height` starts anew. `1lh` is then the height of a line and the gap after it. `exact check` refuses the value for the web and Linux, where `line-height=1.5` gives every line a height.

Android rounds the gap down to whole device pixels and keeps the remainder in the box. If you trim the end to the alphabetic baseline, the box ends at the last drawn baseline and drops that remainder.

### Reserve room for lines of text

In a size, padding, margin or inset, `lh` is the line height of the element that has the property. A label with `min-height="2lh"` keeps two lines of room in its own font, so a control under it stays in place when the text is empty, short or wrapped.

```contract
component App:
  state meaning = ""
  action show:
    meaning = "Bone"
  view:
    column gap=8 padding=16:
      text meaning font="-exact-body" line-clamp=2 min-height="2lh"
      button "Show" press=show
```

The room follows the reader's text size, a `line-height` that the element sets, and a font that changes under the same text. `min-height="calc(2lh + 4px)"` adds to it. `line-clamp` stays a limit of its own: without it a longer text takes the lines it needs. A text that it cuts ends in an ellipsis on the web, iOS, macOS, Android, Linux and Windows. In a terminal app `lh` is one row of cells. In other properties, such as `gap`, `1lh` is 16 px.

### Offer the full text when a label is cut

`truncationchange` on a `text` or `p` runs an action with `true` when `line-clamp` or `text-overflow` cuts words from it, and with `false` when all of them show.

```contract
component App:
  state meaning = "The hard tissue that supports the body, protects its organs and lets the muscles move it."
  state cut = false
  state open = false
  action check(truncated: bool):
    cut = truncated
  action toggle:
    open = !open
  view:
    column gap=8 padding=16:
      if open:
        text meaning
        button "Show less" press=toggle
      else:
        text meaning line-clamp=2 truncationchange=check
        if cut:
          button "Show full meaning" press=toggle
```

The action runs once when the text mounts and then each time the answer changes, even if the box keeps its size. A longer text, a narrower box or a larger text size can cut words. The opposite change can show them again. A text hidden by `display="none"` reports `false`.

- Use `line-clamp` for a paragraph. For a line that does not wrap, use `white-space="nowrap"` or `"pre"` with `overflow="hidden"` and `text-overflow="ellipsis"`. A line that can overflow visibly reports `false`.
- With `text-fit`, the answer is that of the text at its smaller size.
- Put the event on the whole paragraph. An inline run cannot report it.
- On iOS and macOS, a single line that fits with `-exact-allows-tightening` reports `false`, even when the letters move closer together. It reports `true` when an ellipsis replaces letters.
- Keep the button from changing the width of the text. If the button makes the text narrower, the two can turn each other on and off. For a button on the same line, [show the first version that fits](#show-the-first-version-that-fits).
- Each mounted row of a virtualized list reports for itself, each time it comes into the list and when its answer changes.
- The web, iOS, macOS, Android, Linux and Windows report it. An iOS app that uses a collection, draws a canvas or declares a game world does not, and `exact check ios` says so.

In a hostless test, widths and line breaks are those of the test's own font, not of a device.

### Show the first version that fits

`-exact-view-that-fits="horizontal"` on a `view` shows the first of its children that fits its width, or the last one if none does. This row has a button only while the whole label does not fit:

```contract
component App:
  state label = "Pacific Coast Highway"
  state open = false
  action toggle:
    open = !open
  view:
    column gap=8 padding=16:
      view -exact-view-that-fits="horizontal":
        text label white-space="nowrap"
        row gap=8 align-items="baseline":
          text label flex=1 min-width=0 white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
          button "More" press=toggle
      if open:
        text label
```

Each child is one version. Put your preferred version first. With `"horizontal"`, a version fits when its natural width, including margins, is at most the width inside the box's padding. Text counts with its longest unwrapped line. A percentage in the width, margin or padding of a version adds nothing to its natural width.

Use `-exact-view-that-fits="horizontal-group"` inside sibling buttons to change their contents together. Put one such view directly inside each button. Marked views with the same grandparent share a choice. A button hidden with `display="none"` takes no part. A second row makes a separate group.

```contract
component App:
  state status = ""
  action save:
    status = "Saved"
  action send:
    status = "Sent"
  view:
    column:
      row gap=8:
        button appearance="none" flex=1 min-width=0 padding=4 press=save aria-label="Save draft" aria-keyshortcuts="F3":
          view -exact-view-that-fits="horizontal-group":
            row gap=8:
              text "↓"
              text "Save draft"
            row gap=2:
              text "↓"
              text "Save"
        button appearance="none" flex=1 min-width=0 padding=4 press=send aria-label="Send now" aria-keyshortcuts="F2":
          view -exact-view-that-fits="horizontal-group":
            row gap=8:
              text "↑"
              text "Send now"
            row gap=2:
              text "↑"
              text "Send"
      text status
```

Each button offers its content width after padding. If either first row needs more room, both buttons show their second rows. Widen the pair and both first rows return as soon as they fit. Focus, shortcuts and press handlers stay on the buttons. On the web, enable shortcuts with `"web_shortcuts": {}` in `app.json`.

With more than two versions, the group tries each position in order until every view fits. A view that reaches its last child keeps that fallback for all later positions.

Use `-exact-view-that-fits="vertical"` to choose by height. In this panel the button keeps its place and its focus. The picture appears only when the message fits below it.

```contract
component App:
  state message = "We need your permission to continue. Check the settings on this device."
  action next:
    message = "Thanks for checking."
  view:
    column height=240:
      view -exact-view-that-fits="vertical" flex=1 min-height=0:
        column gap=8:
          image "symbol:star" alt="" width=64 height=64
          text message
        scroll:
          text message
      button "Continue" press=next
```

The box gets the space left after the button. Exact wraps each version at the available width and compares its height, including margins, with the height inside the box's padding. A `scroll` directly inside a vertical box fills that space unless you give the scroll a height or maximum height. Give the box a height or use `flex=1 min-height=0` in a column with a height limit. Without a height constraint the box can grow with its first version.

- The choice is part of layout. It is made again when the box, a text, a font or the reader's text size changes, and no frame shows two versions.
- Only the version on screen is drawn, takes presses and focus, and is read by a screen reader. If the focus is in a version that goes away, it is lost.
- All versions stay mounted, so a counter, a typed text or a request in one keeps its state while another is on screen. This differs from `if`, which starts anew. Keep state that two versions share in the component around them.
- The box is as wide as an empty `view` would be: in a column or a `view` it fills the line. Where a box takes its width from its contents, as in a `row`, that is the width of the first version. It gets narrower if there is less room, and it never follows the choice.
- Write the value as a literal, on a `view`. `row`, `column` and a `view` with `display="flex"` or `"grid"` refuse it. A `table`, `thead`, `tbody`, `tfoot` and `tr` refuse it too: put it on a `view` and give each version its own `table`. The box can be hidden with `display=(open ? "block" : "none")`. A `dialog`, a `popover` and a child with `display="none"` are not versions.
- On the web, a page without scripts shows the first version. Widgets, watch apps and terminal apps refuse it by name.

### Shrink a text to its box

`text-fit="shrink 50%"` draws a text that is too large for its box at the largest size that fits, down to half of its font size.

```contract
component App:
  state sentence = "A long flashcard sentence that wraps across lines and should shrink to fit"
  view:
    column width=200 gap=12 padding=16:
      text "1,204,331 ml" font-size="2rem" white-space="nowrap" text-fit="shrink 50%"
      text sentence font-size="1.5rem" line-clamp=2 text-fit="shrink 50%"
      text sentence font-size="1.5rem" max-height="4rem" text-fit="shrink 50%"
```

| Host | A line with `white-space="nowrap"` | A text that wraps |
|---|---|---|
| Web, iOS, macOS, Linux | shrinks | shrinks |
| Android, Windows | shrinks | `exact check` refuses `text-fit` |

A text that wraps shrinks until three things hold:

- It has no more lines than its `line-clamp`.
- It is no higher than its box, if the box has a `height` or a `max-height`. In a `column` of a fixed height, `min-height=0` on the text lets the column bound it.
- No word is wider than the box, unless `overflow-wrap` lets a word break.

A text that is still too large at the limit is cut off there. The `text` elements inside a paragraph shrink by the same share as the paragraph. iOS, macOS and Linux refuse `markup` and images in it. The size follows the words, the box and the reader's text size.

To scroll through the rest, give the `scroll` a height and the text the same `min-height` in points. A positive minimum in points gives `text-fit` a target. The text can grow past it. Leave off `height`, `max-height` and `line-clamp` on the text.

```contract
component App:
  state panel = 96
  state words = "A long flashcard sentence that wraps across lines and should shrink to fit\nLast line"
  view:
    scroll height=panel:
      text words white-space="pre-wrap" font-size=24 min-height=panel flex-shrink=0 text-fit="shrink 75%" user-select="text"
```

Here the text shrinks from 24 to 18 points. If the lines still need more than 96 points, `flex-shrink=0` keeps the paragraph at its full height so you can scroll to the last line. Widen the window and the same paragraph fits again at a larger size.

With `box-sizing="border-box"`, the minimum height includes the padding and border. On all four sides, percentage padding uses the width of the containing block. For a grid item, that width is the width of its grid area.

```contract
component App:
  view:
    view width=120:
      text "a\nb\nc\nd" white-space="pre-wrap" line-height=1 font-size=24 text-fit="shrink 75%" min-height=96 box-sizing="border-box" padding="10% 0"
```

The 12 points of padding above and below leave 72 points for four lines. Each line fits at 18 points. If the parent is 180 points wide, each edge takes 18 points. The text stays at its 18-point limit and the box grows to 108 points.

The host measures a text that wraps 15 to 35 times to find its size, and again only when one of these changes. In a virtualized list, that happens for the rows near the screen.

The title of a native button can shrink on iOS and macOS, and in part on the web: see [Buttons](controls.md#buttons).

A browser shrinks only a line that does not wrap ([CSS Text 5](https://drafts.csswg.org/css-text-5/)). For a text that wraps, Exact adds a script to the page. The text then has the largest size that fits even in a browser without `text-fit`. Without scripts it keeps its font size and is cut off.

### Fit a corner to the box around it

On iOS, macOS, Android, Linux and Windows, `border-radius="-exact-concentric"` gives a box corners that run parallel to the corners of the card it stands in.

```contract
component App:
  view:
    column border-radius=24 padding=8 background-color="-exact-secondary-background":
      view height=160 border-radius="-exact-concentric" background-color="AccentColor"
```

The inner radius is 16, the radius of the card less the 8 points between the two edges. It changes with the padding and with the card.

- The nearest box around with a round corner counts, also the card of a grouped list. Boxes between the two only add distance.
- Inside a card, each corner has its own distance to the two sides that meet there. Where they differ, the corner is an ellipse.
- A corner as far away as the radius is square. For a least radius, write `border-radius="max(6px, -exact-concentric)"`.
- A `dialog` or a popover does not follow the box that declares it. Transforms and scrolling change no radius.
- `exact check` refuses the value on the web and in the terminal. Write the difference there, such as `border-radius=16`.

On iOS 26 and later, use `viewport-fit="cover"` to extend the page to the window edges. A panel with no rounded box around it can then follow the window corners. On macOS 27 and later, this works in Mac windows with or without a collection. Put the panel beside the list so it stays in place when the list scrolls.

```contract
component App:
  state away = false
  action move:
    away = !away
  view:
    column viewport-fit="cover" height="100%":
      view height=96
      button "Move" press=move
      view position="absolute" left=8 right=8 bottom=(away ? 96 : 8) height=140 backgroundMaterial="glass" overflow="hidden" border-radius="max(24px, -exact-concentric)":
        text "Playing"
```

With a 62-point window corner, the bottom corners of the glass and its child clip have a radius of 54. Press **Move** to lift the panel and all four corners take the 24-point minimum. Press again to return it to the edge.

A window corner stays circular. When both edges reach the curve, iOS subtracts the larger gap and macOS subtracts the smaller one. A panel beyond the curve keeps its minimum. So does a panel in a host that takes no window measurements. On a Mac with a 16-point window radius, try a 4-point minimum to see the bottom corners change from 8 to 4.

### Follow the corners of the display

A card near the edge of the screen looks right when its corners run parallel to those of the display. On iOS 26 and later and Android 12 and later, `env(-exact-display-corner-radius)` is the largest corner radius of the display, in the same points as every length.

```contract
component App:
  view:
    column viewport-fit="cover" height="100%" padding=8:
      column flex-grow=1 background-color="-exact-secondary-background" border-radius="max(16px, env(-exact-display-corner-radius, 0px) - 8px)"
```

On a display with corners of 48 points, the card's radius is 40: the display's radius less the 8 points between the two edges. Where the radius is not known, the length after the comma applies, and `max()` keeps the card at 16.

- It is one number for all four corners. It changes when the window moves away from a corner, as in split screen.
- In a corner, use it alone, in `calc()` with numbers and pixels, or in `max()` with them. A percentage is a fallback only for the name alone. `width`, `padding` and the other lengths take it too.
- On iOS 26 and later a square window reports zero, even with a nonzero fallback.
- Versions before iOS 26 or Android 12, macOS, Windows, Linux and the web do not report a radius, so the fallback applies. Without a fallback the corner is square.

### Cast a shadow from text or artwork

`box-shadow` follows the box of an element. To follow the letters of a label, use `text-shadow`. To follow everything that an element draws, including its children, use `filter` with `drop-shadow()`.

```contract
component App:
  view:
    column gap=16 padding=16:
      text "12" font="-exact-title1" text-shadow="0 1px 3px light-dark(#00000066, #000000cc)"
      row gap=8 filter="drop-shadow(0 2px 4px #00000066)":
        image "symbol:add" alt=""
        text "New"
```

The web and iOS draw both shadows. Android draws one `text-shadow` on a standalone `text` with visible overflow and no filter. The shadow follows the letters without changing line breaks or the size of the label. Android refuses `drop-shadow()`.

If the Android label uses a colour role such as `AccentColor`, an omitted shadow colour gives black in the light scheme and white in the dark scheme. Set the shadow colour explicitly to choose another colour.

macOS draws one `text-shadow` on a standalone `text` with visible overflow. `exact check macos` refuses the shadow in these cases:

- **On a container, a button or an image.** For a container or a custom button (`appearance="none"`), put `text-shadow` on the `text` inside it, or `box-shadow` on the box. A native button refuses `text-shadow` on its `text` too.
- **On a `text` inside another `text`, or a `text` with elements inside it.** Use a separate `text` for the words with the shadow.
- **On a `text` with any `overflow` other than `visible`.** Keep the overflow visible.
- **On a `text` whose digits roll with `-exact-content-transition`.** Remove one of the two.

macOS refuses `drop-shadow()`. Use `text-shadow` on a label or `box-shadow` on a box. Windows and Linux draw both shadows in an app with the [uniform renderer](platforms/windows.md#before-you-ship). There, what scrolls inside the element is not in its `drop-shadow()`. In their other apps and in a terminal, set the text on a contrasting `background-color`.

iOS draws one of these shadows for each element:

- Put `text-shadow` on a `text` that is not inside another `text` and has no elements inside it. For a button, a container or a `text` with elements inside it, put `drop-shadow()` on the outer element. iOS refuses both shadows on a `text` inside another `text`.
- To stack two shadows, put a `drop-shadow()` on an element around the one that has the first shadow.
- To combine a shadow with `blur()`, put the `blur()` on the inner element and the `drop-shadow()` on an element around it. iOS refuses a `blur()` around an element that has a shadow.
- An element that clips or scrolls cannot cast either shadow. This includes `scroll`, `list` and any `overflow` other than `visible`. Put a `drop-shadow()` on an element around it.

For a caption over video, give the letters a contrasting outline. On the web, on standalone iOS and macOS labels, and on Linux and Windows with the [uniform renderer](platforms/windows.md#before-you-ship), `-webkit-text-stroke` draws the outlines before filling the letters. This keeps the fill visible even where letters touch. Half of the stroke extends outside the letters, so leave room around them. A width of `0` removes it.

```contract
component App:
  view:
    text "On the air" font-size=36 color="light-dark(#ffffff, #101010)" -webkit-text-stroke="6px light-dark(#101010, #ffffff)" text-shadow="0 1px 3px #00000066"
```

Use a width in pixels and a colour or a `light-dark()` pair. The two colours above swap roles in dark mode. On iOS, macOS, Linux and Windows, use a single horizontal `text`. Keep it outside buttons and other text, without selection, markup, an ellipsis or rolling digits. For Android, and for other Linux and Windows apps, omit the stroke. The web also accepts an explicit `paint-order`.

### Blur a picture

Put `filter="blur(16px)"` on an `image` to blur it. This works on the web, iOS, Android, and Windows and Linux with the [uniform renderer](platforms/windows.md#before-you-ship). Here a button switches between the blurred picture and the sharp one:

```contract
component App:
  state clear = false
  action toggle:
    clear = !clear
  view:
    column gap=12 padding=16:
      image "https://example.com/cover.jpg" alt="" width=320 height=180 object-fit="cover" filter=(clear ? "none" : "blur(16px)")
      button (clear ? "Blur" : "Show") press=toggle
```

- Write each value out, as above. `exact check` refuses a radius computed from state that changes, such as ``filter=`blur(${size}px)` ``, on the web, iOS, Android, Windows and Linux.
- On iOS, Android, Windows and Linux, use a single `blur()` with a radius from 0px to 64px.
- On iOS, Windows and Linux, `blur()` also works on a standalone `text` that has no handlers, padding, background or border.
- On iOS, Windows and Linux, `blur()` also works on an empty box. The box can set only `width`, `height`, `background-color`, `align-self`, `opacity` and one `border-radius` for all corners, as a fixed length and not a percentage. Write its `filter` as one fixed value, and give it no handlers. `exact check` refuses `blur()` there on a `button` and on a box with children.
- Android accepts `filter` only on an `image` that is not a `symbol:` icon, and only to blur it.
- To blur a background on iOS, Android, Windows or Linux, blur an `image` behind the content.
- `exact check` refuses `filter` on macOS and in other Windows and Linux apps, and a terminal app cannot draw it. There, use a picture file that is already blurred.

### Show something while a picture loads

Give an `image` a `placeholder` to show while its picture loads. Set `fadeDuration` in milliseconds to fade the picture in over the stand-in.

```contract
component App:
  view:
    column padding=16:
      image "https://example.com/cover.jpg" placeholder="https://example.com/cover-small.jpg" fadeDuration=250 alt="A lake at dawn" width=320 height=180 object-fit="cover"
```

- Use a file of the app or an `https:` address for `placeholder`. The web, iOS, macOS and Android also accept a `data:` address. A tiny blurred copy of the picture as a `data:` address needs no second request. A `symbol:` icon is ready at once, so it takes neither attribute.
- Both pictures have the same box and `object-fit`. Give a small copy the proportions of the picture. On the web, a stand-in with `none` or `scale-down` fits inside the box until the size of the picture is known.
- A picture in memory shows at once. On iOS and macOS it skips the stand-in request. A picture that arrives within 50 ms skips the fade. So does any picture when the viewer prefers reduced motion.
- `load` runs for the picture, not for the stand-in. If the picture fails, the stand-in stays and `error` runs.
- On iOS, macOS and Android, the address of an `image` or its `placeholder` can redirect up to five times, each time to an `https:` address. A sixth redirect, or one to an `http:` address, stops that picture from loading. Linux and Windows follow no redirect for a picture. There, or if the server redirects more often, use the final address.
- An `image` with either attribute takes no `background-image`. Put it on a box around the image.
- Firefox replaces the stand-in without a fade, and fades in a picture that has none.

Use both attributes on the web, on iOS and macOS, and on Android. Linux shows the stand-in and then the picture, without a fade. Windows refuses both attributes. There, put a smaller `image` under the picture.

### Layer gradients behind a container

`background-image` takes up to four gradients, separated by commas. The first one paints above the others. This card puts a glow over a diagonal gradient:

```contract
component App:
  view:
    view height=160 background-image="radial-gradient(circle at 25% 50%, #ffffff66, transparent 70%), linear-gradient(45deg, navy, teal)"
```

This app passes `exact check` on the web, iOS, macOS and Android. Each host takes different gradients:

- **All four** draw `linear-gradient()` and `radial-gradient()`, with stops in percent.
- **The web, iOS and macOS** also draw `conic-gradient()`, `repeating-linear-gradient()` and stops in `px`. A stop at `20px` stays there when the element changes size. On iOS and macOS, a stop can be at most 16,777,216 px before or after the start.
- **The web** also draws system colors such as `AccentColor` in a stop, and an `in <space>` interpolation clause (such as `in oklch`) between plain sRGB colors.
- **Windows and Linux** take the gradients of iOS in an app with the [uniform renderer](platforms/windows.md#before-you-ship).
- **Other Windows and Linux apps and terminal apps** refuse `background-image`. Use `background-color` instead.

On iOS, macOS and Android, each gradient can expand to at most 16 stops (stops after `0%` or before `100%`, `transparent` stops and transitions between different nonzero alphas add extra stops). Use fixed colors, `light-dark()` or [tokens with a platform colour](forma.md). On iOS and macOS, both renderers resolve each named stop before mixing the colours. On Android, write stop positions as percentages or omit them. These hosts accept `background-image` only on box containers such as `view`, `column` or `row`, and refuse it on other elements such as `text`, `button` or `scroll`. Put it on a container around the element.

Write each `background-image` as a complete literal. To switch gradients, choose between complete literals, as in `background-image=(on ? "linear-gradient(45deg, navy, teal)" : "linear-gradient(90deg, navy, teal)")`. `exact check` refuses an interpolated angle or color on the web, iOS and Android, a built macOS app cannot parse one at run time, and the web also refuses a gradient read from a string state. iOS and Android also refuse a `match` between gradients. Write a condition such as `saved == none` instead.

## Give a platform its own styles

Declare the style for every platform in one file, and again in a file beside it that is named after the platform:

```text styles.contract
style Surface:
  background-color="-exact-secondary-background"
```

```text styles.ios.contract
style Surface:
  backgroundMaterial="glass"
  background-color="transparent"
```

A `use` line with `by platform` loads the platform's file when there is one:

```contract
use { Surface } from "./styles.contract" by platform

component App:
  view:
    column class=Surface padding=16:
      text "Hello"
```

An iOS build reads `styles.ios.contract`, and every other build reads `styles.contract`. The suffix is `ios`, `macos`, `tvos`, `android`, `web`, `linux` or `windows`. Both files must declare each name in the line, and a style takes the same parameters in both. Any declaration that a `use` line can name works in the same way: a component, a `fn`, a `type`, an `enum`, `data` or `keyframes`. A `fn` can have another body, and `data` other content.

A platform's file can also `use` a package that the other files do not. List the package in `packages` in `app.json`. A build links it only if its own files use it.

To test a platform's own file, [run the tests as that platform](testing.md#run-the-tests-as-another-platform).

## Share one glass shape between buttons

On iOS and macOS, give neighbouring glass buttons the same `-exact-glass-union` name. They then share one glass shape, and every other button keeps its own:

```contract
component App:
  state at = 0
  state stacked = false
  action previous:
    at = at - 1
  action next:
    at = at + 1
  action turn:
    stacked = !stacked
  view:
    column padding=24 align-items="flex-start":
      row flex-direction=(stacked ? "column" : "row") gap=8:
        button "Previous" buttonStyle="glass" -exact-glass-union="pages" press=previous disabled=(at == 0) width="5.5rem" height=44
        if at < 9:
          button "Next" buttonStyle="glass" -exact-glass-union="pages" press=next width="5.5rem" height=44
        button "More" buttonStyle="glass" press=turn width="5.5rem" height=44
```

- The shape stays in one piece while Previous is disabled or pressed. On the last page, Next disappears and the glass shrinks to fit Previous. Press Previous and the glass expands to cover both buttons again.
- The glass animates when a button joins or leaves. With Reduce Motion on, it changes size immediately. A change in layout, such as turning the row into a column with More, always takes effect immediately.
- The gap plays no part, so More stays apart at the same distance.
- Each button keeps its own action, disabled look and VoiceOver element.
- The name joins only children of the same element. Every row of a list can use `"pages"` again.
- The name can be an expression. An empty name or `"none"` joins nothing.
- The buttons need `buttonStyle="glass"` or `"clear-glass"`. The first one gives the shape its style, and its `border-radius` if it has one with `appearance="auto"`. Otherwise the shape is a capsule. On macOS a glass button on its own has 8-point corners, so give More `-exact-corner-style="capsule"` to match.

Before iOS 26 and macOS 26, the buttons share one blurred background. Other hosts refuse the attribute. For an app that also runs there, put the background on a row around the buttons instead:

```text
row gap=8 backgroundMaterial="glass" border-radius=999 glassInteractive=true:
  button "Previous" buttonStyle="plain" press=previous disabled=(at == 0) width="5.5rem" height=44
  button "Next" buttonStyle="plain" press=next width="5.5rem" height=44
```

On a container, `glassGroup=12` asks the system to blend nearby glass surfaces with a spacing of 12 points. It goes by distance and cannot select a pair by name.

## Publish a value to a web stylesheet

Declare a [CSS custom property](https://www.w3.org/TR/css-variables-1/) on a built-in element that takes styles. On an SVG, put it on `svg` itself. Shapes inside it cannot declare one. On an app-owned native view such as `map-view`, `--accent` is a module prop.

The web build publishes the property in the element's style. A stylesheet can read it on that element or a descendant, and a browser test can read it with `getComputedStyle(element).getPropertyValue("--slider-progress")`.

```contract
component App:
  state progress = 42
  action advance:
    progress = 75
  view:
    column:
      box width=200 --slider-progress=`${progress}%`:
        box id="fill" height=4 background-color="AccentColor"
      button "Advance" press=advance
```

Put `#fill { width: var(--slider-progress, 0%) }` in `assets/slider.css` and add `{"link":{"rel":"stylesheet","href":"/assets/slider.css"}}` to `host.web.head` in `app.json`. The fill starts at 84 pixels and grows to 150 when you press Advance.

- Use lowercase letters, digits and hyphens after `--`. Exact reserves `--exact-*` and `--x-*`. Navigation and sheets also reserve `--route-width`, `--sheet-width`, `--sheet-height`, `--sheet-side`, `--sheet-end` and `--sheet-clear`.
- Supply a string, a unitless number or an option of either. For a constant percentage, write `box width=200 --slider-progress=42%:` above the child. Use `none` or `""` to remove the declaration. For a boolean, write `--dragging=(dragging ? 1 : 0)`.
- Choose the value on the element. Keep the declaration outside `style`, `@media`, state blocks such as `:hover` and parts such as `::backdrop`.
- Give one CSS value with balanced quotes and brackets. Functions, parentheses, brackets and braces can nest up to 64 levels. Omit `<` and top-level `;`, `}` and `!`. The compiler refuses an invalid literal. The page omits an invalid computed value, including text with a NUL character.

If a component writes `box --badge=tint`, passing `tint="var(--ink)"` leaves `var(--ink)` for the browser to resolve. This also works through an imported component.

To draw the fill on every host, give the inner box `width="var(--slider-progress, 0%)"`. The same declaration on the outer box supplies the percentage. You can omit the stylesheet and its link.

A style row reads the nearest declaration on its element or an ancestor, through components and slots. Write the read in the row, or pass `"var(--slider-progress)"` as a component argument or prop default for the row that uses the prop. A `derive`, state, function, `let` or `for` has no element to read from, so Exact refuses a row that gets the reference from one. Text that no style row uses is left as written.

To refer to another property in a declaration, write the reference in a string literal, as in `--fill="var(--slider-progress)"` or `--fill="calc(var(--slider-progress) + 1px)"`. The reference reads the value where `--fill` is declared. Exact refuses cycles, and a reference inside a computed value such as `? :` when a style row reads the property.

When a value is `none` or `""`, Exact tries the next declaration outward, then a [design token](forma.md) of that name, then the fallback. If none supplies a value, the row clears. If the property is declared only in another branch, provide a fallback or a token. A name the app never declares is an error even with a fallback.

`contract migrate` keeps declarations and reads as written, in [older files](migrate.md#update-contract-files) too.

## States

A state block restyles an element while it is in that state. Write it in a style or under an element, as `:hover:` on its own line with its rows indented below.

| State | When | Rows |
| --- | --- | --- |
| `:hover`, `:focus-visible` | The pointer is over the element, or it has keyboard focus. | `background-color`, `color`, `border-color`, `opacity`, `box-shadow`, `scale`, `outline` and its longhands |
| `:active` | The element is pressed. | `background-color`, `color`, `cursor`, `opacity`, `scale`. A row can follow your app's state. |
| `:has(:active)` | A descendant is pressed. | A literal `background-color` |
| `:disabled`, `:checked`, `:destructive` | The matching flag is true. `:checked` also reads `aria-checked`, `aria-selected` and `aria-pressed`. | `background-color`, `color`, `border-color`, `opacity`, `box-shadow`, `-exact-tint-color` |

Edit and Delete can share one button style. Put `:destructive:` in the style and write `destructive=true` on Delete. If the flag changes, the style follows it. Where several states set the same property, `:disabled` wins over `:checked`, which wins over `:destructive`. Only a `button` can use a style with `:destructive:`.

On the web, `:hover` rows apply only on a device whose pointer can hover, so a tap on a phone doesn't leave them on. `:hover` and `:focus-visible` rows are literals. In `:active`, `opacity` and `scale` also take a number that your app works out, such as `opacity=(1 / level)`, and a colour or a cursor takes a choice between literals. Keep the scale above 0: the page reports another number as an error and keeps the last one. `:focus`, a combined state such as `:hover:active`, and a second block for the same state are refused (`syntax-state`).

```contract
style Tool:
  padding=8  border-radius=8  background-color="light-dark(#f1f3f5, #1c1f24)"
  :hover:
    background-color="light-dark(#e5e7eb, #2a2f36)"
  :focus-visible:
    outline="2px solid AccentColor"
  :active:
    background-color="light-dark(#d1d5db, #374151)"

component App:
  state count = 0
  action cut:
    count = count + 1
  view:
    button class=Tool press=cut:
      text "Cut"
```

With the default renderer, all five hosts in the table below draw the button's `light-dark()` background under a pointer. A tap on a touchscreen leaves the resting colour in place. You don't need a [`hover` action](interactions.md#gestures-and-pointer-events). The web and iPadOS draw the outline in this `:focus-visible` block. macOS and Linux keep the system focus ring when you change the background.

On Android and Linux, `:hover` shows while a pointer is over the element or anything inside it, and none of your app's code runs for it. On Android the pointer is a mouse, a trackpad or a stylus, so a tap never leaves the look on. The look follows the content: when a list scrolls under a still pointer, the row that arrives takes it. A disabled element doesn't show one. While the element is pressed, its `:active` rows go over its `:hover` rows. On Linux, `:focus-visible` rows go between the two.

On an iPad with a hardware keyboard or on a Mac, press Tab or Shift-Tab to move to a custom button or focusable tile. Each property in the box’s `:focus-visible` block overrides the same property in `:hover`. On macOS, enable Keyboard Navigation in System Settings or set `host.macos.keyboardNavigation` to `true` to include ordinary buttons. The focus style disappears while another window has the keyboard. Pressing any mouse button in the window clears the look even when the control keeps focus. While you hold the button down, `:active` overrides `:hover`.

On iPad, a touch anywhere in the window clears the keyboard style. If the control becomes hidden, disabled or inert, the next control keeps its resting style until you navigate with the keyboard again. For a focus background, use a literal colour or a `light-dark()` pair.

On iPad, leave out `outline` to keep the system ring. With `outline="2px solid"`, the line uses the card’s text colour (`currentcolor`) and follows its corners even with `overflow="hidden"`. You can also specify a literal colour, a `light-dark()` pair or `AccentColor` to follow the control’s tint. Set `outline-offset=4` to leave a four-pixel gap. To size the line with the text, use `outline-style="solid"` with `outline-width="0.2em"` and `outline-offset="0.2em"`. Use `rem` for the root font size. Use `outline="none"` only if the control has another clear focus indicator.

This button turns blue under the pointer and gold on keyboard focus. On iPad it also draws a two-pixel outline in the accent colour.

```contract
component App:
  state opened = false
  action openCard:
    opened = true
  view:
    button appearance="none" press=openCard padding=12:
      background-color="light-dark(#e5e7eb, #1c1f24)"
      :hover:
        background-color="light-dark(#9ac6ff, #264160)"
      :focus-visible:
        background-color="light-dark(#facc15, #854d0e)"
        outline="2px solid AccentColor"
        scale=1.02
      text "Open card"
```

On Linux, `:focus-visible` shows on an element that took the focus after a key, such as Tab, and not after a click. A text field shows it for any focus, as on the web.

On iOS and macOS the look changes at once. With the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) a `transition` eases the background. For a hover background on both, use a literal colour such as `#9ac6ff` or a `light-dark()` pair. macOS draws only colour roles that your design sets. iOS also draws system roles. If the app sets `accent-color`, both hosts leave the resting background in place for `AccentColor`, even if your design sets it. On iOS this also applies to roles that follow the accent, such as `Highlight` and `LinkText`, unless your design sets those roles.

On the web, Android and Linux it changes at once unless the element has a [`transition`](motion.md#animate-a-change-with-transition) for that property. On Android that eases `opacity` and `scale` only, and the colours change at once. On these three hosts a `color` in `:hover` also reaches the text inside that inherits it. Android and Linux don't draw a state block on a `text` inside another `text`.

| State | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `:hover` with `background-color` | Yes | Yes, with the `accent-color` limit above | Literal, `light-dark()`, or a role your design sets (except `AccentColor` with `accent-color`) | Yes | Yes |
| `:hover` with `opacity` or `scale` | Yes | Yes | Yes | Yes | Yes |
| `:hover` with `color` or `border-color` | Yes | Not yet | Not yet | Yes | Yes |
| `:hover` with `box-shadow` or `outline` | Yes | Not yet | Not yet | Not yet | Not yet |
| `:hover` with `#name:`, a child's rows | Yes | Not yet | Not yet | Yes | Yes |
| `:focus-visible` with `background-color`, `opacity` or `scale` | Yes | Yes, with a literal colour or `light-dark()` | Yes, with the same colour limits as `:hover` | Not yet | Yes |
| `:focus-visible` with `color`, `border-color` or `#name:` | Yes | Not yet | Not yet | Not yet | Yes |
| `:focus-visible` with `outline` | Yes | Solid or `none` | Not yet | Not yet | Not yet |
| `:focus-visible` with `box-shadow` | Yes | Not yet | Not yet | Not yet | Not yet |
| `:active` with `background-color` | Yes | Yes | Yes | Yes | Yes |
| `:active` with `opacity` or `scale` | Yes | Yes | Yes | Yes | Yes |
| `:active` with `color` or `cursor` | Yes | Refused | Refused | Refused | Refused |
| `:active` with `#name:`, a child's rows | Yes | Yes | Not yet | Yes | Yes |
| `:has(:active)` | Yes | Yes | Refused | Refused | Refused |
| `:disabled`, `:checked`, `:destructive` | Yes | Yes | Yes | Yes | Yes |

The table describes the default renderer and leaves out Windows:

- **With either renderer,** Windows draws `:disabled`, `:checked` and `:destructive`. It refuses `:has(:active)`, and `#name:` in `:active`.
- **With the default renderer,** Windows accepts `:hover` and `:focus-visible` without drawing them. In `:active` it draws `opacity` and `scale`, and a `transition` eases both. It refuses the other rows of `:active`, also `background-color`.
- **With the [uniform renderer](platforms/windows.md#before-you-ship),** Windows draws `background-color`, `color`, `border-color`, `opacity` and `scale` in `:hover` and `:focus-visible`, also under `#name:`. In `:active` it draws `background-color`, `opacity` and `scale`, and refuses the other rows. A `transition` eases the background, the opacity and the scale.

To highlight a whole row while either button is held, put `:has(:active)` on the row. Use `appearance="none"` so the buttons let the background show through. They keep their own actions and accessibility labels.

```contract
component App:
  state chosen = "none"
  action mark:
    chosen = "pie"
  action openEntry:
    chosen = "entry"
  view:
    row height=60 background-color="#ffffff":
      :has(:active):
        background-color="#b9ddff"
      button "Pie" press=mark width=60 appearance="none"
      button "Entry" press=openEntry flex=1 appearance="none"
```

On iOS the fill follows the buttons as you drag out and back in. It clears when the last press leaves, ends or is cancelled. The web uses the browser’s `:has(:active)` selector.

### A child in its parent's state

A state block under an element can also restyle something inside it, such as the dot of a row while the row is pressed. Give the child an `id`, and write its rows under `#` and that name:

```contract
component App:
  state chosen = "Small"
  action choose(size: string):
    chosen = size
  view:
    column role="radiogroup" aria-label="Size":
      for size in ["Small", "Large"] key=size:
        row press=choose(size) role="radio" aria-checked=(chosen == size) aria-label=size gap=8:
          :hover:
            #dot:
              opacity=0.7
          :active:
            #dot:
              background-color="GrayText"
              scale=0.8
          view#dot width=16 height=16 border-radius=8 background-color=(chosen == size ? "AccentColor" : "ButtonFace")
          text size
```

Each row restyles its own dot, and so does each use of a component. The child can be any depth inside the element, in an `if` too, but it is written in the same component and not in a `for` of its own. A name that isn't there is refused, with the names that are (`syntax-state`).

A child takes the rows of `:hover`, `:focus-visible` and `:active` from the table above, as literals. `:disabled`, `:destructive` and `:checked` are states your app knows, so choose the child's value there, as the dot's colour does here. If the child has the same state block itself, its own rows win on the web. On Android and Linux such a child takes only the rows of its own block. A native control's states restyle no child, a list's row restyles a child in `:active` only, and a named child can't be a native control, a run inside a paragraph or a shape in an `svg` (`lower-state-target`). Put one of those in a `view` with the name.

A component that you use more than once needs a name that nothing else refers to: an `id` that `aria-labelledby` or a link points at has to be the only one on the page.

The child's `opacity` and `scale` replace the ones it rests at, so a dot with `scale=0` can appear when the row's `:active` says `scale=1`. iOS, Android and Linux play the press without running a line of your app. They show one press on an element, so `exact check` refuses `:active` rows of its own on a child that an element's `:active` names, and a child that two elements name. A child's pressed `scale` is one number from 0 up there.

A press eases `opacity` and `scale` in and out over 120 ms, or changes them at once with reduced motion. On the web, a `transition` on the element replaces that timing. On Linux, and on Windows with the [uniform renderer](platforms/windows.md#before-you-ship), only a `transition` eases a press.

"Not yet" means that `exact check` accepts the look and the host shows the resting style. A native button, one without its own background, border or corner radius, keeps the platform's states: it takes `:active` only, and other states on it are refused with `lower-state-target`. So is `:checked` on `input type="checkbox"`. The [controls reference](controls.md) says when a button is native.

### Colour a selected row like the system

Use `SelectedItem` for the fill of a selected row and `SelectedItemText` for the text on it:

```contract
component App:
  state active = "Inbox"
  action pick(name: string):
    active = name
  view:
    column:
      for name in ["Inbox", "Sent"] key=name:
        button press=pick(name) aria-pressed=(active == name) background-color=(active == name ? "SelectedItem" : "transparent"):
          text name color=(active == name ? "SelectedItemText" : "CanvasText")
```

- On macOS, the row has the system's emphasized selection colours in the window that takes the keys, and the quieter ones in every other window. Moving the focus inside the window changes neither.
- On the web, the browser chooses the two colours.
- iOS, Android, Linux and Windows show a blue fill, with white text in light mode and black text on a lighter blue in dark mode.

In a Windows contrast theme, the selected row takes the theme's window and text colours, like the rows around it. Mark it in another way too, such as with a symbol.

## Parts

A part block styles a piece of an element that has no element of its own. Write it like a state, with two colons: `::placeholder:`.

| Part | On | Rows |
| --- | --- | --- |
| `::placeholder` | A text field, not `input type="color"` | `color`, and `font-size` on the web, iOS, macOS, Linux, Windows and Android |
| `::selection` | Text | `color`, `background-color` |
| `::slider-track`, `::slider-fill` | `input type="range"` | `background-color`, and the track's `height` |
| `::slider-thumb` | `input type="range"` | `width`, `background-color`, `box-shadow`, and a `transition` of `box-shadow`. `:hover::slider-thumb` and `:active::slider-thumb` take `box-shadow`. |
| `::backdrop` | `dialog` | `background-color`, `backdrop-filter` |
| `::color-swatch` | `input type="color"` | `border-width`, `border-radius` |
| `::view-transition-new`, `::view-transition-old` | The element with a route's `navigationKey` | `animation`. See [how a screen opens and closes](motion.md#choose-how-a-screen-opens-and-closes). |

Slider parts take a literal `#RRGGBB` or `#RRGGBBAA` for `background-color`. Widths, heights and radii are whole pixels. `::before` and `::after` are refused (`syntax-part`).

```contract
component App:
  state query = ""
  action search(v: string):
    query = v
  view:
    column gap=12 padding=16:
      input value=query input=search placeholder="Search" aria-label="Search":
        ::placeholder:
          color="light-dark(#6b7280, #9ca3af)"
      text "Select this text":
        ::selection:
          background-color="light-dark(#bfdbfe, #1e3a8a)"
```

A placeholder colour can follow state, such as `color=(invalid ? "#bc002d" : "#6b7280")` for an empty field that fails a check.

This app passes `exact check` on the web, iOS, Android and macOS. Linux refuses `::selection`.

Give a search hint a fixed size while the entered text follows the reader’s body size. Here the hint stays at 16 points on iOS and macOS, 16dp on Android and 16px on Linux and the web. The field’s `letter-spacing` applies to both the hint and the entered text. Clear the field to see the hint again. Omit the size to use the editor’s font size.

```contract
component App:
  state query = ""
  action change(value: string):
    query = value
  view:
    input value=query input=change placeholder="Search by title or author" aria-label="Search" font="-exact-body" letter-spacing=1:
      ::placeholder:
        font-size=16
```

On Android, iOS and macOS, you can write `field-sizing="fixed"` on the search input above. This is the default. The field stays on one line, and the size of the hint does not change the field’s height.

On iOS, macOS and Linux, use a whole number from 1 to 127 on a text input or a textarea. A one-line hint shares the entered text’s baseline. A textarea hint starts at the top of the text area and wraps at its own size. Leave out the hint size in a system search bar or a field with `field-sizing="content"`.

On Android, use a whole number from 1 to 127 on a text input or textarea. With `field-sizing="content"`, an empty textarea or vertical input wraps the hint at its own size and keeps room for at least one line of entered text. A unitless `line-height` multiplies the hint’s size. A length such as `"24px"` sets the same line height for both. Here the hint stays at 16dp when the reader changes the body size and uses the line height ratio of `-exact-body`. Type to size the field from the entered text. Clear it to size it from the hint again.

```contract
component App:
  state query = ""
  action change(value: string):
    query = value
  view:
    textarea value=query input=change field-sizing="content" width="12rem" placeholder="Search by title or author" aria-label="Search" font="-exact-body":
      ::placeholder:
        font-size=16
```

Windows accepts the same range on text inputs, password inputs and textareas, and places the hint as on iOS and macOS. A one-line hint is cut at the padding of the field, so make the field taller if the hint is much larger than the text. The hint above is 16px on Windows, and the system’s text size enlarges it together with the entered text and the rest of the page.

On the web, set `font-size` in `::placeholder` on an `input` or `textarea`, directly or in a shared `style`. A relative size such as `"0.875rem"` or a text style such as `"-exact-footnote"` lets the hint scale too.

Use a length token with one value across app modes and platforms. A choice on the field can mix a number and a token, as in `font-size=(small ? 14 : "regular")`. If a shared style sets the hint size, `class=(small ? Compact : none)` restores the editor’s size when `small` is false. This button changes only the hint.

```contract
theme:
  compact="14px"
  regular="16px"

component App:
  state query = ""
  state small = false
  action change(value: string):
    query = value
  action toggle:
    small = !small
  view:
    column:
      input value=query input=change placeholder="Search by title or author" aria-label="Search" font="-exact-body":
        ::placeholder:
          font-size=(small ? "compact" : "regular")
      button "Toggle hint size" press=toggle
```

| Part | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| `::placeholder` | Colour and size | Colour and fixed size | Colour and fixed size | Colour and fixed size | Colour and fixed size | Colour and fixed size |
| `::selection` | Yes | Not yet | Not yet | Not yet | Refused | Refused |
| `::slider-*` | Yes | Not yet | Not yet | All but `box-shadow` and `transition` | Refused | Refused |
| `::backdrop` | Yes | Painted panels | Panel previews | Yes | The colour | Yes |
| `::color-swatch` | Yes | Not yet | Not yet | Not yet | Refused | Refused |
| `::view-transition-new`, `::view-transition-old` | One client stack | Yes | At once | Yes | At once | At once |

"Not yet" means that `exact check` accepts the part, but the host does not draw it. A terminal app draws a hint in its `::placeholder` colour, or the nearest one that the terminal has.

### Dim the page behind a dialog

Set `background-color` in a `::backdrop` block on the dialog or in a reusable style. The same colours work as on the panel, including hex values, `light-dark()` pairs and [Forma colour tokens](forma.md). A row on the dialog overrides the same row in its style. For blur, set `backdrop-filter` to a single `blur()` from 0px to 64px.

```contract
style Editor:
  ::backdrop:
    background-color="light-dark(#00000066, #00000099)"
    backdrop-filter="blur(6px)"

component App:
  action show:
    showModal("editor")
  view:
    column:
      button "Open" press=show
      dialog id="editor" class=Editor aria-label="Edit draft" background-color="light-dark(#eeeeee, #111111)" width="14rem" min-height="10rem" padding=16:
        input aria-label="Draft" placeholder="Draft"
        button "Done" command="close" commandfor="editor"
```

The backdrop follows the dialog’s colour scheme. Switching to dark changes the tint from 40% to 60% black while the field keeps focus and its draft. Set `color-scheme="dark"` on the dialog to keep the darker tint in both schemes.

To match a system colour, replace the `background-color` line above with a platform colour or a token that names one.

```text
background-color="-exact-platform-color(ios systemTealColor, macos controlAccentColor, light-dark(#30b0c7, #40c8e0))"
```

The iOS panel uses the system teal. The macOS panel preview follows the system accent. Both update while the dialog stays open. The final pair supplies the colour on other hosts and when a named asset is missing. These colours are opaque. Use a translucent pair as in the first example to keep the page visible.

On native hosts, open the dialog with `showModal()` or `command="show-modal"`.

- iOS draws the backdrop when the dialog has a visible background colour and no sheet detents or explicit grabber.
- macOS sheets keep the system’s dimming. The panel preview draws the backdrop over the document.
- On both Apple hosts, any positive blur uses the system’s thinnest material under the colour. Reduce Transparency leaves the colour alone.
- Android 12 and later blur the page by the radius. An older version, or a device that has window blurs turned off, shows the colour alone. A `backdrop-filter` without a colour goes over Android's own dimming.
- Windows blurs the page under the colour when desktop composition and Transparency effects are on. With battery saver on or either effect off, Windows draws the colour alone.
- Linux draws the colour without a blur. `exact check` accepts the `backdrop-filter` row and points out the missing blur.
- In high contrast, Windows and Linux keep their own dimming.
- Alerts, action sheets, page sheets and popovers keep their system appearance. `exact check` explains this at the block.
- For a native backdrop, use a named colour such as `red`, a hex, `rgb()`, `hsl()` or `hwb()` colour, a `light-dark()` pair of them, or a token with such a value. `exact check` accepts a theme token that holds an `oklch()` colour but refuses `oklch()` written directly in the block.

## Style or press words in a paragraph

Put `text` inside a `text`. Each inner `text` keeps its own font, color and action, and the words wrap as one paragraph:

```contract
component Entry:
  state shown = false
  action show:
    shown = !shown
  view:
    column padding=16 gap=12:
      text:
        text "Read the "
        text "house rules" role="link" color="LinkText" press=show
        text ", fill in the "
        text "marked" font-weight=600 background-color="light-dark(#ffe58f, #5c4a00)"
        text " fields, or ask for "
        text "help" href="https://example.com/help"
        text "."
      if shown:
        text "No shoes on the mats."
```

A `text` with `press` needs a `role`. A `button` or `link` cannot go inside a `text`.

| On an inner `text` | Web, iOS, macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- |
| Font, weight, `color`, underline | Yes | Yes | Yes | Yes |
| `background-color` | Yes | Yes | Yes | Yes |
| `padding-left`, `padding-right` | Yes | No | Yes | No |
| `border` | Yes | No | Yes | No |
| `href`, or `press` with a `role` | Yes | Yes | No | Yes |

On Android and Windows, this padding makes room only where Exact breaks the lines itself: in every text of an Android app that justifies or balances one of its texts, and in an app with the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer). The background covers that room with the uniform renderer only.

`exact check` does not report the missing ones yet. On iOS, macOS and Linux, a percentage and the padding above and below an inner `text` have no effect. iOS and macOS draw only `solid` and `inset` borders there, and `exact check` refuses the others. Linux draws only `solid` borders, on any element, and `exact build linux` refuses the others. With the [uniform renderer](platforms/windows.md#before-you-ship) it also draws `dashed` and `dotted` borders on boxes, texts and buttons. That renderer draws the `border` of an inner `text` on Android and Windows too. To open a card beside a word under the pointer, see [Place a card beside the hovered element](interactions.md#place-a-card-beside-the-hovered-element). On Linux, put a `button` or `link` beside the paragraph.

A native app can wrap the whole paragraph by the `white-space` of the outer `text`, whatever an inner `text` says. A line can then break inside an inner `text` with `white-space="nowrap"`, which the web keeps together. Put a no-break space, `"\u{a0}"`, between words that must stay on one line.

### Make the links of a Markdown text work

A `text` with `markup="markdown"` shows `[the walk](https://example.org/walk)` as a link on the web and on Linux, where it opens in the browser. On iOS and macOS it shows only the words, which look like the rest and cannot be pressed. To make them links there, declare `"data": ["markdown-links"]` in `app.json` and write `user-select="text" data-markdown-links="true"` on the `text`. They then have the system's link colour, and on macOS an underline. With the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) they have the web's link colour and an underline on both. `exact check ios` and `exact check macos` warn about a link written in the app's own code. They cannot see one that arrives in state or in a reply, so set the attributes on each text that can hold a link.

### Colour an underline or a strike

Put a colour beside the line in `text-decoration`, before or after it. The letters keep their own colour:

```contract
component Price:
  view:
    column padding=16 gap=12:
      text text-decoration="underline light-dark(#245c46, #7fd1ae)":
        text "Free delivery "
        text "this week" font-weight=600
      text "$48" color="-exact-secondary-label" text-decoration="line-through light-dark(#c0392b, #ff8a7a)"
```

`text-decoration-color` sets the colour alone, for example from state: `text-decoration-color=(late ? "light-dark(#c0392b, #ff8a7a)" : "currentcolor")`. Without a colour, or with `currentcolor`, the line has the colour of the letters. Both take a token from a theme. On iOS and macOS, a [token with a platform colour](forma.md) can give the line its own system colour with either renderer. The line then follows the colour scheme, an [app mode](forma.md#app-modes) and a [dial that changes while the app runs](forma.md#let-a-person-change-a-dial). In a native app the token cannot name a system colour, such as `-exact-label`, in any of its modes, and `exact check` refuses one that does.

An inner `text` stands on the line of the `text` around it, in that line's colour. The caption of a `button` stands on the underline of the button in the same way.

If a `column`, a `button` or another `text` underlines the words inside it, an inner `text` can add a second line. Each underline keeps the colour, font size and offset of the element that declares it. Give them different offsets so the inner line leaves the outer one visible.

```contract
component Reply:
  view:
    column padding=16 font-size=20 text-decoration="underline #245c46" text-underline-offset="4px":
      text line-height=2:
        text "Please read "
        text "the last point" text-decoration="underline #c0392b" text-underline-offset="9px"
        text " again."
```

In this example the green line runs under the whole sentence. The red line starts under “the” and ends under “point”.

On iOS, macOS and Android, a strike through a label keeps the colour and size of the element that declares it. A smaller word can add its own underline. The green strike in this example continues across both words, even when they wrap. The blue underline belongs to “today” alone.

```contract
component Offer:
  view:
    text font-size=24 color="#245c46" text-decoration="line-through":
      text "Ends "
      text "today" font-size=18 color="#222222" text-decoration="underline #245bcc"
```

On Linux and Windows, set the strike colour explicitly if the letters change colour. Each run places the strike using its own font and shows only the innermost strike.

A box with `position="absolute"` or `position="fixed"` shows its own underline and none of the boxes around it.

Every host draws the colour. On Linux and Windows, the line is as opaque as the letters above it, and high contrast draws it in their colour.

`text-underline-offset` moves an underline away from the letters. It takes a length, a percentage of the font size, or a calculation of both, such as `max(2px, 10%)`. A negative one moves the line up:

```contract
component Terms:
  view:
    column padding=16:
      text "Read the terms" font-size=20 line-height=1.6 text-decoration="underline #245c46" text-underline-offset="4px"
```

The offset is the distance from the baseline of the letters to the top of the line. `auto`, the default, leaves the line where the font puts it. An inner `text` inherits the offset for an underline of its own, and a strike does not move. All hosts draw the offset on each line when text wraps.

Give the line room below the letters with `line-height`, as in the example. On iOS a native button keeps the font’s placement for an underline it gets from a surrounding element. On macOS a native push button omits that underline. For a custom distance on either host, put the decoration and offset on the button itself and omit `buttonStyle` and `appearance="auto"`.

On iOS, macOS and Android, `exact check` refuses an offset that reads `env()`.

On Android, a line with its own colour or offset casts no blurred `text-shadow` when the text wraps. The letters keep their shadow.

### Put a symbol in front of a word

On the web, iOS, macOS and Linux, an `image` with a `symbol:` source can stand inside a `text`, or inside one of its inner `text`s:

```contract
component Status:
  view:
    text:
      text "The build is "
      text background-color="-exact-fill" border="1px solid -exact-separator" border-radius=6 padding="0 6px 0 4px":
        image "symbol:star" width=12 height=10 color="AccentColor" aria-label="Starred"
        text " ready"
      text "."
```

Write `width` and `height` in px. The symbol stands on the baseline of its line and wraps with the word behind it. On iOS and macOS, a symbol taller than the letters makes its line taller only with the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer). Screen readers say its `aria-label`, and copied text leaves it out.

On iOS, macOS and Linux, `exact check` refuses any other image there, and a margin or an action on the symbol. Android and Windows refuse every `image` inside a `text`. Put those images beside the `text`.

## Font sizes

A plain number, such as `font-size=14`, is the same size on every host and ignores the reader's text size. A size in `rem` follows it, where the host has one. `1rem` is the platform's body size: 16 on the web and Android, 17 on iOS and 13 on macOS, before the reader changes it. The same `rem` text is therefore smaller on a Mac, like the text of other Mac apps. To set a floor, write `font-size="max(14px, 0.875rem)"`. That is never smaller than 14 and grows with the reader's text size. On iOS it starts at 14.9.

To give a face a base size and a reference text style on iOS and macOS, write a positive `px` length and the style name in `-exact-scaled()`.

```contract
component App:
  view:
    column:
      text "東京駅" font-family="HiraginoSans-W3, serif" lang="ja" font-size="-exact-scaled(20px, -exact-title2)"
      text "駅前" font-family="HiraginoSans-W3, serif" lang="ja" font-size="-exact-scaled(21px, -exact-headline)"
```

On iOS these labels measure 20 and 21 points at Large and 29 and 32 points at the first accessibility size. Changing the text size remeasures both labels. The reference style supplies only the scaling curve. The face keeps its weight and line metrics, and a fallback face gets the same point size. On macOS the labels keep their base sizes. For other targets use a fixed size or a named style such as `font-size="-exact-title2"`.

`exact check` for the web, iOS or Android warns once when most of an app's text sizes, and at least 10, are plain numbers (`lower-fixed-text`). It names the first one. A size that has to stay, as in a badge of a fixed width, can say so with `font-size="14px"`.

It also warns once about buttons with a `height` that is a plain number from 20 to 63 around a title that grows with the reader's text (`lower-fixed-height`). Write `min-height=46` in place of `height=46`, and the button grows with its title. A button with only an icon and a square one are not named. A height that has to stay can say so with `height="46px"`.

To scale a word with its split column, write `text "東京駅" font-size="clamp(28px, 15cqw, 96px)"`. At 400 points wide the column gives the word a size of 60 points. At 600 it gives 90. Use `vw` when the window should set the size. Without a fixed pane width, `cqw` falls back to the viewport.

## Font smoothing on a Mac

macOS thickens the strokes of text as it smooths them. To draw text without that, set `-webkit-font-smoothing="antialiased"` on the text or on a box around it. Set `"auto"` on a box inside to bring the thicker strokes back.

```contract
component App:
  state note = ""
  view:
    column -webkit-font-smoothing="antialiased" padding=20 gap=12:
      text "Thinner strokes"
      input bind=note placeholder="Thinner too" aria-label="Note"
      column -webkit-font-smoothing="auto":
        text "As the system draws it"
```

On the web and in a macOS app this covers text, inputs, text areas and their placeholders. The titles of native macOS buttons and selects keep the system's drawing. iOS, Android, Linux and Windows accept the property and draw text the same with or without it.

## Small capitals

`font-variant-caps="small-caps"` draws lowercase letters as small capitals, and `"all-small-caps"` draws capital letters that way too. The style applies to all text inside the element. `"normal"` brings the ordinary letters back.

```contract
component App:
  view:
    column gap=8:
      text "Read Later" font="-exact-body" font-variant-caps="small-caps"
      column font-variant-caps="all-small-caps":
        text "Chapter 12"
        text "Read Later" font-variant-caps="normal"
```

The text itself keeps its case, so a copy and a screen reader have "Read Later". On iOS and macOS the small capitals come from the font. The system font has them, and a font without them shows its ordinary letters, as do scripts without case. A browser can scale capitals down for such a font. Native buttons, inputs and text areas start again with `normal`, as they do with their fonts. Android, Linux and Windows refuse the style.

## Bundled fonts

Declare a `font` outside any component. Exact checks every declaration and ships every face of it, also when no style selects the family: a canvas, a module or your own style sheet can ask for it by name. Remove the declaration to leave its files out.

Set `font-family` in a style or on an element. Follow the family name with a fallback such as `system-ui`, `ui-sans-serif`, `sans-serif`, `ui-serif`, `serif`, `ui-monospace`, `monospace` or `ui-rounded`.

```contract
font "Inter" = "assets/fonts/InterVariable.ttf"

style Body:
  font-family="Inter, system-ui"  font-size="max(16px, 1rem)"

component App:
  view:
    column gap=8 padding=16:
      text "Chapter one" font-family="Inter, system-ui" font-weight=700
      text "The text of the chapter, in Inter." class=Body
```

This app passes `exact check` on the web, iOS, Android, macOS, Windows and Linux.

- The one-line form reads the weights from a variable font's `wght` axis. A font without that axis is weight 400.
- A font with an `opsz` axis draws each text for its size.
- The block form, `font "Inter":`, gives one file per line for a weight or a range of weights, with `italic` for an italic face: `400 = "assets/fonts/Inter-Regular.ttf"`, `700 italic = "assets/fonts/Inter-BoldItalic.ttf"` or `100 900 = "assets/fonts/InterVariable.ttf"`.
- `app.json` needs no entry. A Forma `family` token can name the bundled family: `family.text = "Inter", system-ui`.

`exact check` refuses a path that is absolute, uses `..` or is outside `assets/` (`lower-font-path`), a file that is not TTF or OTF, such as WOFF2 (`lower-font-format`), a missing file (`lower-font-unreadable`), a family that repeats a generic or declared family (`lower-font-duplicate`), and a weight outside 1 to 1000 or a range that runs backwards (`syntax-font-weight`).

To switch families at run time, return a literal list from each arm of a conditional or a `match`. You can call a function in an arm and pass the result through a component prop. Here the button switches the greeting to the system font.

```contract
font "Inter" = "assets/fonts/InterVariable.ttf"

enum Language = English | Arabic
fn greetingFont(lang: Language) -> string = match lang { case English => "Inter, system-ui", case Arabic => "system-ui, sans-serif" }

component App:
  state lang = Language.English
  action arabic:
    lang = Language.Arabic
  view:
    column:
      Greeting(family=greetingFont(lang))
      button "AR" press=arabic

component Greeting(family: string):
  view:
    text "Hello" font-family=family
```

Exact checks the faces in every arm, including arms the app skips at launch. Windows and the web require a finite choice. Where a host accepts a runtime string, it can name only installed and generic fonts. If a literal arm names a bundled family alongside an open choice, `exact check` points to that arm (`lower-font-runtime-bundled`). Return a literal fallback such as `"system-ui"` in place of the open value.

Declare the TTF or OTF file even if you have a WOFF2 copy. The web build encodes each face as WOFF2 and loads it with `@font-face` and `font-display: swap`. It also splits a TTF face into Latin, Greek, Cyrillic and all other characters, and a browser downloads only what a page draws. iOS and macOS register the files with Core Text. Keep font files in `assets/fonts/` so macOS (`ATSApplicationFontsPath`) and Android bundle them. Android takes up to 32 MiB a face and 128 MiB in all. Windows reads the files from the app's package, installs nothing on the computer and takes up to 32 MiB a face. A list there has to start with a bundled family, `system-ui` or `sans-serif`. A character that the first font lacks comes from the next one that has it, and then from the system. `exact build linux` puts the files beside the app, which gives them to Fontconfig when it opens.

## Reserve space for changing text

### Show a loading placeholder

Keep the title visible. Give each sample its final font and put the fill on the surrounding column. Hiding the column would hide the fill too.

```text
row align-items="baseline" gap=6:
  text "Distance"
  if loading:
    column background-color="-exact-tertiary-fill" border-radius=4:
      text "888" font="-exact-large-title" visibility="hidden"
    column background-color="-exact-tertiary-fill" border-radius=4:
      text "km" font="-exact-body" visibility="hidden"
  else:
    text value font="-exact-large-title"
    text "km" font="-exact-body"
```

Each sample keeps its width and baseline while staying out of the accessibility tree. The [numeric readout](../../@main/contract/reference/docs/recipes/numeric-readout.md#show-a-loading-placeholder) replaces both samples with readable text.

On Linux with the default renderer, some parts of an app rule out `visibility`, such as an action that calls `copyText`. [Animate a change with `transition`](motion.md#animate-a-change-with-transition) lists them. In such an app, use `progress aria-label="Loading distance"` in the loading branch.

### Keep a button as wide as its longest title

Name the titles a native button can show in `-exact-sizing-titles`. It takes a list of one-line strings, written or computed.

```text
button (revealed ? "Hide" : "Reveal character") press=toggle
  -exact-sizing-titles=["Hide", "Reveal character"]
```

The button is as wide as the longest of these titles and its own, in its current font, style and control size. On iOS, macOS, Android and Windows its height comes from the tallest. On the web, every space in a named title counts. An authored `width` wins. On the web, iOS, macOS, Android and Windows, `text-align` places the shown title. VoiceOver, copy and Find read only the shown title. The button must show one `text`, itself or in an `if`. It can show one symbol beside the text, and the width holds the symbol and the `gap` you write once. The symbol has to stay the same: write the `image` outside every `if`, with one literal source. A Linux button already has one size for every title, and iOS sizes a button in a native bar itself. See the [exercise row](../../@main/contract/reference/docs/recipes/content-design.md#keep-the-next-button-in-place). If the button can take all the remaining space in a full-width row, use `flex=1 min-width=0`.

For a custom button whose labels use different weights, put both labels in the same grid cell. Each contributes its width in its own font. Changing opacity keeps both in layout, so Next stays in place when playback starts or stops.

```contract
component App:
  state playing = false
  state french = false
  derive play = french ? "Lire" : "Play"
  derive pause = french ? "Mettre en pause" : "Pause"
  action toggle:
    playing = !playing
  action translate:
    french = !french
  view:
    row align-items="center":
      button "Previous" disabled=true
      button appearance="none" display="grid" padding=8 press=toggle aria-label=(playing ? pause : play):
        text play grid-row=1 grid-column=1 text-align="center" opacity=(playing ? 0 : 1) aria-hidden=true
        text pause grid-row=1 grid-column=1 text-align="center" font-weight=700 opacity=(playing ? 1 : 0) aria-hidden=true
      button "Next" disabled=true
      button "Translate" press=translate
```

Press Translate to size the cell for the French labels. The button has one hit target. Its `aria-label` names the current action, and `aria-hidden=true` keeps both text nodes out of the accessibility tree.

## Icons and symbols

`image "symbol:<name>"` draws an icon. `color` paints it, and `font` sets its natural size: `font="-exact-title1"` follows the reader's text size. `width` and `height` size its box. A symbol comes from one of three sources:

- `symbol:<role>` names an icon that each host draws from its own set, such as `add`, `search` or `heart-fill`. Run `contract vocab symbol` for the full list. An unknown role on an `image`, or in an arm of its `?:` or `match`, is refused with `lower-attr-value`. In data that an image may read, such as a record's field, it warns with `lower-symbol-unknown`. Another name for a role, such as `gearshape`, warns with `lower-symbol-alias` in either place.
- `symbol:sf/<name>` names an SF Symbol. If the name matches a Forma icon or a role, the compiler uses that icon or role and warns with `lower-symbol-alias`. For example, `symbol:sf/gearshape` becomes `symbol:settings`. For other SF Symbols, `lower-symbol-platform` warns that a target may leave the image blank. This warning is advisory. The web build checks the artwork separately. If the image has no portable glyph, `exact check web` and the build fail with `web.static-required`.
- `symbol:icon.<name>` is an icon token from the `icons` block of `app.forma` (see [Design tokens with Forma](forma.md)), such as `icon.split = icon(sf "rectangle.split.2x1", svg "icons/split.svg")`. `sf` names an SF Symbol, and `svg` names a file under `assets/` by its path there.

On iOS and macOS, a symbol that points along the line, such as `symbol:forward-chevron`, points left under `direction="rtl"`, in a native button and in a pill too. On Linux, `symbol:back` and `symbol:forward` turn around there too. Android, Windows and the web draw the same symbol in both directions. There, swap the symbol yourself. For Android, write `image (rtl && page.platform == "android" ? "symbol:back" : "symbol:forward-chevron") alt=""`, with `page` from [`exactPage()`](../../@main/modules/BUILTINS.md) and a `rtl` that your app sets.

`symbol:forward` is the curved arrow for forwarding a message, on Android too. For the next page or a row that opens one, use `symbol:forward-chevron`.

To change a symbol, write each one in the image's source, as in `image (liked ? "symbol:heart-fill" : "symbol:heart") alt=""`. On the web, the name can also come from [a state, a record](../../@main/web/ELEMENTS-AND-STYLES.md#text-dates-images-and-lists) or a function call. To choose between a symbol and a file, use two images and an `if`, because the web can refuse a source that lists both.

On macOS, the first `role="tablist"` in a route’s `header` puts the tabs in the window toolbar. Set `font-size` on the symbol to choose its point size, even when a row wraps the symbol and its text. Leave the size out to use the system size. Selecting a tab keeps each symbol at its own size.

A native `button role="tab"` can also take equal positive numbers for `width` and `height` on a fixed symbol directly inside the button. Write both roles as literals for this form. Use `font-size` if the symbol changes or appears inside an `if`.

Here the 16-point star stands alone, so `aria-label` names its tab. The 18-point calendar appears beside its tab’s text.

```contract
routes nav:
  home "/"
component App:
  state tab = "saved"
  action pick(name: string):
    tab = name
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      column navigationKey=`${top(nav).id}`:
        header:
          h2 "Events"
          row role="tablist" aria-label="Show":
            button role="tab" aria-label="Saved" aria-selected=(tab == "saved") press=pick("saved"):
              image "symbol:star" width=16 height=16 aria-hidden=true
            button role="tab" aria-selected=(tab == "today") press=pick("today"):
              image "symbol:calendar" font-size=18
              text "Today"
        text (tab == "today" ? "Today’s events" : "Saved events")
```

On iOS and macOS, set `-exact-symbol-variant="fill"` on a container to request filled symbols for its images. A component can take an icon without knowing the name of its filled form.

```contract
component App:
  state selected = false
  action toggle:
    selected = !selected
  view:
    button press=toggle -exact-symbol-variant=(selected ? "fill" : "none"):
      Filter(icon="symbol:star", title="Starred")
      Filter(icon="symbol:sf/wifi", title="Nearby")

component Filter(icon: string, title: string):
  view:
    row gap=8 align-items="center":
      image icon aria-hidden=true
      text title
```

The star is filled while the button is selected. Wi-Fi has no filled form and stays as it is, and so does a name that already has `fill` in it. Colour, rendering mode and accessible name do not change. `-exact-symbol-variant="none"` on an image or a box inside keeps the names as written. The icons of a tab bar follow the system. Symbols in native toolbars and inline text keep their original names. SVG files have no variants. The web, Android, Linux and Windows refuse the style.

On iOS and macOS, `-exact-symbol-scale` draws a symbol `small`, `medium` or `large` beside its text. The font size does not change, so the symbol stays centred on the capital letters and follows the reader's text size. Write it on the image. Leave it out for the platform's default. The other hosts refuse the style.

```contract
component App:
  view:
    row gap=8 align-items="center":
      image "symbol:star" -exact-symbol-scale="large" aria-hidden=true
      text "Starred"
```

On iOS 26 and macOS 26, choose how a symbol shows progress and how the system shades its colors. Set either style or both on the image.

```contract
component App:
  state progress = 0.5
  view:
    row:
      image "symbol:heart" alt="Progress" -exact-symbol-value=progress -exact-symbol-variable-value-mode="draw"
      image "symbol:sf/flame.fill" alt="Streak" color="-exact-system-orange" -exact-symbol-color-rendering-mode="gradient"
```

- `-exact-symbol-variable-value-mode="draw"` draws more of the symbol as `-exact-symbol-value` increases from 0 to 1. Use `"color"` to reveal layers at their thresholds. Symbols without draw layers use color.
- `-exact-symbol-color-rendering-mode="gradient"` asks the system to shade the symbol in the current appearance. Use `"flat"` for solid colors. You can still choose the layers with `-exact-symbol-rendering`.
- Use `"preferred"` to let a Mac user’s accent override the symbol’s `color`. See [sidebar icons](navigation.md#show-the-list-as-a-sidebar).

Omit either style or set it to `"auto"` for the system default. Earlier Apple systems ignore both styles. The web, Android, Linux and Windows refuse them.

To keep an SF Symbol on Apple devices and use an existing role elsewhere, pair `sf` with `role` in `app.forma`. Apple devices draw `hand.tap` for Gestures. Other hosts draw their own pencil. The compiler checks the role at its declaration. Use either `role` or `svg` for the fallback.

```forma
forma icons

icons
  icon.split = icon(sf "rectangle.split.2x1", svg "icons/split.svg")
  icon.gestures = icon(sf "hand.tap", role "pencil")
```

```contract
component App:
  view:
    row gap=16 padding=16 align-items="center":
      image "symbol:add" aria-label="Add"
      image "symbol:icon.split" aria-label="Split view" font="-exact-title1"
      image "symbol:icon.gestures" aria-label="Gestures" font="-exact-title1"
      image "symbol:icon.split" aria-label="Split view" width=24 height=24 color="AccentColor"
```

With a template SVG at `assets/icons/split.svg`, this app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. A template SVG holds filled `<path>` elements in one opaque colour under the `<svg>`'s `viewBox`, all with one `fill-rule` (`nonzero` or `evenodd`), and no stroke, transform, opacity or other element. It is at most 64 KiB. When `app.json` lists hosts under `host`, `exact check` refuses an icon that one of them cannot draw (`forma-icon-missing`): an icon with `sf` needs a `role` or `svg` for the web, Android, Linux and Windows. A check or a build that names Android also refuses an `svg` that is no template (`forma-icon-svg`), because Android would leave it blank. For an icon drawn with strokes, outline the strokes into filled paths.

| Source | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| `symbol:<role>` | Yes | Yes | Yes | Yes | Yes | Yes |
| `symbol:icon.<name>` with `sf` and `role` | Yes | Yes | Yes | Yes | Yes for literals and fixed lists. A `state` list needs a declared data origin. | Yes |
| `symbol:icon.<name>` with an `svg` | Yes | Yes | Yes | Yes | Yes | Yes |
| `symbol:sf/<name>` with no matching icon or role | Refused | Yes | Yes | Not yet | Refused | Refused |

### Animate a change of symbol

When an `image` changes from one symbol to another, iOS and macOS can animate the change in place. Set `-exact-symbol-effect="replace"` on the `image` itself, also inside a `button`. `exact check` refuses it on the `button` or on another container.

```contract
component App:
  state playing = false
  action toggle:
    playing = !playing
  view:
    button press=toggle aria-label=(playing ? "Pause" : "Play"):
      image (playing ? "symbol:pause-fill" : "symbol:play-fill") -exact-symbol-effect="replace"
```

The animation needs iOS 17 or macOS 14. On earlier versions, and for a person who has turned on Reduce Motion, the new symbol appears at once. `"none"`, the default, turns the effect off.

These symbols also change at once:

- An icon drawn from an SVG file.
- An icon in a native tab bar or toolbar.
- On macOS, a symbol in a disabled native button, or one with `-exact-safe-area-extend`.

The web, Android, Linux and Windows refuse the property, even with `"none"`. For an app that also runs there, set it in a style that only the iOS and macOS files declare with it, as in [Give a platform its own styles](#give-a-platform-its-own-styles). On the other platforms, the symbol changes without an animation.

### Scale a symbol and badge with Dynamic Type

Set `font` on the `row` because a font on `text` alone leaves its siblings unchanged. Leave `width` and `height` off the symbol so it takes its natural size from the row’s font size and weight.

```contract
component App:
  view:
    row font="-exact-headline" gap=8 align-items="center":
      image "symbol:mail" aria-hidden=true
      text "Unread mail"
      view width="1em" height="1em" border-radius="0.5em" background-color="AccentColor"
```

From the default to the largest text size on iOS 27.3, the `1em` badge grows from 17 to 53 points with `-exact-headline` and from 12 to 43 with `-exact-caption1`.

## Spacing that follows text direction

Use `padding-inline` and `margin-inline` to give both sides one value or to set the start and end separately. Start is left in `ltr` and right in `rtl`. Each element inherits `direction` unless it sets its own.

```contract
component App:
  view:
    column direction="rtl":
      column padding-inline="12px 4px" margin-inline-start=8:
        text "Account"
```

The inner column has 12px of padding and 8px of margin on the right, with 4px of padding on the left. Changing the outer column to `direction="ltr"` swaps the sides.

An app can compute the value, as in `direction=(arabic ? "rtl" : "ltr")`. An open page then turns when `arabic` changes. On iOS and macOS the page keeps its scroll position, and a field that a person is editing keeps the focus and the text.

On the web, iOS, macOS, Android, Linux and Windows, `direction="rtl"` also mirrors sliders, progress bars and switches. A slider then has its lowest value at the right, and a drag to the left raises the value. On iOS, macOS, Linux and Windows it mirrors selects too, and from iOS 17 on the two buttons of a stepper. In an Android app with a [strings table](contract.md#translated-text) for a right-to-left language, the menu of a right-to-left select opens from the right edge of its button when no option has a [second line](controls.md#explain-an-option-under-its-title).

To set one side, use `padding-inline-start`, `padding-inline-end`, `margin-inline-start` or `margin-inline-end`. For a positioned element, use `inset-inline-start` or `inset-inline-end`. Keep each pair in one coordinate system. For example, `margin-inline-start` can share an element with `margin-top`, but either `margin-left` or `margin-right` could address the same edge.

## Size a box to its content

Use `min-width="max-content"` to keep a row at least as wide as its unwrapped contents. A short row can still fill the available space. In a narrow window, the row below scrolls sideways.

```contract
component App:
  view:
    scroll overflow-x="auto" overflow-y="hidden":
      row min-width="max-content" gap=12:
        text "Overview"
        text "Recent activity"
        text "Account settings"
```

On every host, `width`, `min-width` and `max-width` take three [CSS sizing keywords](https://www.w3.org/TR/css-sizing-3/#sizing-values).

- `min-content` measures the width with every allowed soft wrap.
- `max-content` measures the width without soft wraps.
- `fit-content` takes the available width, bounded by those two measurements.

A flex item with `width="max-content"` can shrink. Set `min-width="max-content"` to keep it from shrinking below that width. To switch a bound from state, choose between literal values, as in `max-width=(capped ? "max-content" : "none")`.

For `height`, `min-height` and `max-height`, all three keywords use the content height after wrapping at the chosen width. A scroller sized by one of them, in `height` or `max-height`, can still grow as tall as its contents. Give it a limit such as `max-height=400` to make longer content scroll.

### Center a box in a wide window

Give the box a `max-width` and two automatic margins. This works in a `scroll`, a `view`, a `row` and a `column`:

```contract
component App:
  view:
    scroll height="100%":
      column max-width=860 margin-left="auto" margin-right="auto" padding=16 gap=8:
        text "Overview" role="heading"
        text "Recent activity"
```

`align-self="center"` centers a child of a `column` or a grid. A `scroll` and a `view` are `display: block`, where [CSS gives `align-self` no effect](https://www.w3.org/TR/css-align-3/#align-self-property), so the box stays at the start. `exact check` warns about that with `lower-align-self-on-block`.

## Calculated sizes, padding and offsets

Most styles that take a number can read one that changes. Write the state or the calculation in its place:

```contract
component App:
  state level = 1
  action fade:
    level = level / 2
  view:
    column gap=12:
      button "Fade" press=fade
      text "Hello" opacity=level letter-spacing=(level * 2)
```

On the web, a number that the style refuses as a literal, such as a negative `padding-top` or a fraction for `z-index`, undoes the action that set it. The last valid style stays.

`space.xl` defaults to 35 points on iOS and 32 on macOS and Android. The same scale applies to `gap`, `padding`, `width` and `border-radius`. Both `gap="calc(space.xl + 1px)"` and `gap=(wide ? "calc(space.xl + 1px)" : "4px")` give 36 points on iOS and 33 on macOS and Android when `wide` is true. On those three hosts, `gap` cannot use a changing number, so choose between complete lengths that resolve to points. On every host, a literal `gap` calculation refuses percentages and viewport units.

For sizes and offsets, put a changing number in a `calc()`, `min()`, `max()` or `clamp()` template. The number can carry `px`, `%`, `rem`, a viewport unit or a container unit, or it can multiply or divide a length. This works for width, height, their minimum and maximum values, `flex-basis`, padding, margins and the four offsets. You can pass the result through a component prop, return it from a helper, or place it inside another calculation.

```contract
component App:
  state gap = 2
  view:
    column width=320:
      view width=`calc(50% - ${gap}px)` height=12
```

The view is 158px wide. For a lower bound of zero, write `` width=`max(0px, ${gap}px)` ``. A bare `0` inside the comparison needs a unit.

To leave a changing gap below the safe area, write `` padding-top=`calc(env(safe-area-inset-top) + ${gap}px)` ``. With a 34px inset and a 7px gap, the scroll view has 41px of top padding. Only 34px counts toward safe-area clearance.

**Limits.** The web, Linux and Windows accept several changing numbers in one template. On iOS, macOS and Android, a template holds one, or two that one sum adds or subtracts in the same unit, as in `` width=`calc(50% - ${gap}px - ${inset}px)` ``. Combine others inside one slot, as in `` width=`calc(50% - ${gap + inset + edge}px)` ``.

Return the template directly. A string operation such as `.trim()` on the result, or a copy kept in a record or a list, can hide the calculation from the native linker. The app can then pass `exact check` and fail to open.

## SwiftUI's spacing

In an iOS or macOS app, `gap="-exact-system"` stands the boxes of a `column` or a `row` as far apart as SwiftUI's stacks do, and `padding="-exact-system"` is what SwiftUI's `.padding()` adds on a side.

```contract
component App:
  view:
    column gap="-exact-system" padding="-exact-system":
      view height=96 background-color="AccentColor"
      text "Tonight" font="-exact-headline"
      text "Doors open at eight" font="-exact-caption1"
      button "Buy a ticket"
```

Use the same attributes in a shared view or style. On the web, Android, Linux and Windows, the compiler gives `-exact-system` the fixed values `gap=8` and `padding=16`. The gap also applies between wrapped rows. You can use the word on either axis with `row-gap` or `column-gap`.

Set `-exact-default-gap="-exact-system"` on a container to give it and its descendants system spacing wherever a `row` or `column` omits the gap. This includes stacks inside components and adds no padding. A `button`, `link` or `summary` can also set the default for stacks inside it.

```contract
component App:
  view:
    column -exact-default-gap="-exact-system":
      Heading()
      row gap=0:
        text "First"
        text "Second"

component Heading:
  view:
    column:
      text "Account" font="-exact-headline"
      text "Visible to other members" font="-exact-caption1"
```

Here the title and caption get system spacing. The two labels in the row touch. A `gap`, `row-gap` or `column-gap` on a stack, including one from a class, overrides the default for that stack alone. To stop the default for a whole subtree, set `-exact-default-gap=0` on its container. Controls keep their internal spacing. If a stack’s role can be `radiogroup` or `tablist`, the compiler leaves its gap alone even when the role is conditional.

On iOS and macOS, the distance in a column depends on the two boxes that meet. It follows the size of the text next to it, also when the reader changes the text size:

| Above | Below | iPhone, default text size | Mac, Retina display |
| --- | --- | --- | --- |
| A box that is not text | A box that is not text | 8 | 8 |
| A box that is not text | `-exact-headline` | 6.4 | 4.7 |
| `-exact-headline` | `-exact-caption1` | 2 | 1.5 |
| `-exact-caption1` | A box that is not text | 7.5 | 6.2 |

SwiftUI measures from the letters, so these points do not include the space that a text style's line height leaves above and below them. In a `row`, any two boxes are 8 points apart. The padding is 16 points.

Exact has these numbers in a table, read from iOS 27.0 and macOS 27.2. They change with a release of Exact, not with the user's system.

- On iOS, text without a font declaration uses the spacing of `-exact-body` and keeps its font’s natural line height. On macOS, it stands 0 points below other text. Write `font="-exact-body"` for body spacing on both platforms. A numeric `font-size` or an explicit `line-height` gives a distance of 0 points below other text.
- Text with a height counts as a box that is not text. Text with padding or a border counts as one on the side that has it.
- A nested `column` or `row` shows its neighbors what it contains, as SwiftUI's stacks do. A `column` shows its first box above and its last box below. A `row` of only text counts as its largest text. A `row` with text beside another box stands from a box as its text does, and from text as a box does. A stack counts as a box too when it has a height, wraps, grows in its column or has nothing in it. With padding or a border it counts as one on that side.
- The distance adds to the margins of the two boxes. A box with `display="none"` or `position="absolute"` takes none.
- A flex row (`row` or `view display="flex"`) leaves 8 points between wrapped lines, and a flex column must stay on one line to use the system gap. Write it in the attribute or in a style. The compiler does not check it in a state or a `derive`.

To give two buttons equal widths, reserve half the 8-point gap in each button's `flex-basis`. Set `min-width="max-content"` so that each button needs room for its whole title.

```contract
component App:
  state mode = ""
  action choose(value: string):
    mode = value
  view:
    column:
      row flex-wrap="wrap" gap="-exact-system":
        button "Learn new cards" press=choose("new") flex-grow=1 flex-basis="calc(50% - 4px)" min-width="max-content"
        button "Review" press=choose("due") flex-grow=1 flex-basis="calc(50% - 4px)" min-width="max-content"
      text mode
```

If either button needs more than its half, the second button moves to the next line. Each button then grows to fill its line. Resizing keeps both buttons in place in the view tree, so there is only one copy of each action. A title wider than the whole row still needs more room.

To keep the buttons side by side on standalone iOS and macOS, run `exact module install fit-actions` in the app directory. Give each action a distinct `id` and the same number of titles, in order of preference.

```contract
use { fit-actions, FitAction } from "local/fit-actions"

component App:
  state picked = ""
  derive choices = [
    FitAction(id="hard", disabled=false, titles=["Beaucoup trop difficile", "Trop\ndifficile"], symbol=some("minus")),
    FitAction(id="easy", disabled=false, titles=["Trop facile", "Trop\nfacile"], symbol=none),
  ]
  action choose(value: string):
    picked = value
  view:
    column:
      fit-actions items=choices activated=choose width="100%" min-height=1
      text picked
```

The row divides its width equally after spacing the buttons 8 points apart. Set `spacing` to change that distance. The row tries the first titles together, including symbols and button insets. If any button needs more room, the whole row tries the next titles. If the last set still needs more room, its titles wrap and the row grows to the tallest button. The gap disappears when it would take up the entire row. Use `\n` for an explicit line break.

Set `disabled` on each action. For example, use `disabled=saving` on both grades while saving, or `disabled=(saving || !canUndo)` on Undo alone. A disabled button keeps its share of the row and still counts when the row chooses titles. The native button reports that it’s disabled and sends no `activated` event.

Widening the row restores the first set that fits. Each button keeps its first title as its accessible name. A focused button keeps focus while it stays enabled. On macOS, Tab visits enabled buttons when Keyboard Navigation is enabled in the app or system settings. A press sends the action's `id` to `activated`.

## Pin a header or button to the window

Use `position="fixed"` to keep a box in view while the page, or a `scroll` around it, moves. It works on the web and in Linux windows. The header takes no space in the page, so give `main` enough top padding to show the first line below it.

```contract
component App:
  view:
    column:
      header position="fixed" top=0 left=0 right=0 height=56 z-index=10 background-color="Canvas":
        text "Header"
      main padding-top=56:
        column height=3000
      button "Add" position="fixed" bottom=16 right=16 width=48 height=48
```

A fixed box creates a stacking context. Set `z-index` on the box to place it above other content. Use `inset=0` to fill the viewport or `inset-inline-end=16` to follow the reading direction.

An ancestor with a transform (`translate`, `scale`, `rotate` or `transform`) or a transition of one contains its fixed descendants. So does a dialog, popover or sheet. The fixed boxes move with that ancestor when the page scrolls. On the web, perspective, filters, backdrop filters and transitions of filters also contain fixed boxes. To pin a button to the window, put it outside these containers and beside any virtualized `list`.

iOS, Android, macOS and Windows refuse `position="fixed"`. There, use `position="absolute"` directly inside a viewport-sized root and put the scrolling content in a `scroll` beside the pinned box.

## Safe areas and layout regions

`env()` reads an inset that the host reports. Use it alone, or inside `calc()` or `max()`. `<edge>` is `top`, `right`, `bottom` or `left`.

| Name | Inset |
| --- | --- |
| `safe-area-inset-<edge>` | The safe area. |
| `-exact-layout-margins-inset-<edge>` | The platform's layout margins, at least the safe area. |
| `-exact-readable-content-inset-<edge>` | A width comfortable for reading, inside the margins. |
| `-exact-safe-area-corners-inset-<edge>`, `-exact-layout-margins-corners-inset-<edge>`, `-exact-readable-content-corners-inset-<edge>` | The same region, also clear of the display's or window's corners. |
| `titlebar-area-x`, `-y`, `-width`, `-height` | The title bar's area beside the window's controls. |
| `-exact-display-corner-radius` | The largest corner radius of the display. See [below](#follow-the-corners-of-the-display). |

An unknown name is refused with `lower-attr-value`, which lists the names. There is no `env(keyboard-inset-height)`: `exactViewport()` reports the keyboard's height as `keyboardHeight`, and the safe area as `safeAreaTop`, `safeAreaRight`, `safeAreaBottom` and `safeAreaLeft`. On an iPhone without `viewport-fit="cover"`, the page and its dialogs already start inside the safe area, so do not add these as padding. They are 0 there, or still the window's insets, as in an app with tabs. With `cover`, the page and [a dialog with a background of its own](interactions.md#dialogs-menus-and-sheets) start at the edges of the window.

Do not add `keyboardHeight` to an iOS or Android page as padding. The page already ends at the keyboard, and `keyboardHeight` still counts the whole keyboard, so the space would be there twice. On iOS only a `modal` route needs it: in an app that reads `keyboardHeight`, that page keeps its height. To make the room yourself, write `interactive-widget="resizes-visual"` on the app's root. The page then keeps its height on iOS and Android, as in a browser, and `padding-bottom=viewport.keyboardHeight` lifts what stands at its end. Linux refuses that value. On an iPhone without `viewport-fit="cover"` that leaves 34 points more than needed, because the page ends above the home indicator.

```contract
style Screen:
  padding-top="env(-exact-safe-area-corners-inset-top)"
  padding-bottom="calc(env(safe-area-inset-bottom) + 16px)"
  padding-left="max(env(safe-area-inset-left), env(-exact-readable-content-inset-left))"
  padding-right="max(env(safe-area-inset-right), env(-exact-readable-content-inset-right))"

component App:
  view:
    column class=Screen gap=8:
      text "Each line keeps to a width that is comfortable to read."
```

Use the same style on a full-width row and a nested row to line up their contents with the margins of the page, sheet or pane.

```contract
style PageMargins:
  padding-inline="var(--exact-container-margins-inset-start, 16px) var(--exact-container-margins-inset-end, 16px)"

component App:
  view:
    column gap=8:
      row class=PageMargins:
        text "Across the page"
      column padding=10:
        row class=PageMargins:
          text "Inside a box with 10 pixels of its own"
```

On macOS and on iOS 26 and later, each side gets the part of the system margin that the parent hasn't already supplied. If the left margin is 20 points, the first row gets 20 points and the nested row gets 10. Both start at 20. If the parent already clears the margin, that side gets zero. The two margins can differ and change as the phone turns. On a Mac, moving the divider or hiding the sidebar moves both rows with the detail pane’s margin.

A vertical `scroll` around a row preserves the margins. In a horizontal `scroll`, each full-width page gets the margins. Narrower cards move across the screen, so they read zero. To inset the whole strip, put the style on the `scroll` itself.

Each value needs a fallback in pixels. On iOS before 26, Android, Linux, Windows and the web, the fallback is fixed, so the nested row starts 10 pixels further in.

These apps pass `exact check` on the web, iOS, Android, macOS and Linux. iOS 26 and later report each region (earlier iOS versions fall back to the safe area). Android reports the window's insets as the safe area. On a host that reports no regions, every region is the safe area.

On the web, set `background-color` on the app's full-width root to extend it behind the iPhone status bar, below a short page and into the area revealed by overscrolling. Use an opaque color in both light and dark mode. If the color is dark in both modes, also set `color-scheme="dark"` there: colors that you leave unset, such as a link's, follow the scheme and not the background. A background on an inset or rounded panel or on an individual route stays inside it. If a media query controls the root’s background or width, the background also stays inside the root.

An iPhone or iPad app also continues the root's background behind the status bar and the home indicator. The background must be opaque with square corners, and the root must cover the screen. On the same conditions, a [`background-color` on the outer element of a page in the main stack](navigation.md#hide-the-bar-or-make-it-clear) takes the place of the root's. To fill both strips on a `fullscreen` route, give its outer element square corners and a `background-color` that's opaque in both light and dark mode. The element must cover the content area at full opacity. The root's color does not carry over. You don't need extra padding.

### Extend a picture or a chart under a bar

On iOS 26, macOS 26 and later, `-exact-safe-area-extend` continues an `image`, `column`, `row` or `view` into the safe area beside it, such as the strip under a bar. The box and its children keep their place and size. Only a reflection of them fills the strip.

```contract
component App:
  view:
    column width="10rem" -exact-safe-area-extend="start":
      row:
        view width="6rem" height=20 background-color="AccentColor"
      text "12 days"
```

Place the box against the edge of the safe area. The reflection starts at the box's own edge and reaches as far as the safe area's inset on that side. Where the inset is 0, there is no reflection.

Write the edges as a literal list of `top`, `end`, `bottom` and `start`, such as `"top start"`, or write `"none"`. `start` and `end` follow the reading direction. Put the attribute on the element itself, because a `style` cannot hold it.

Other versions and platforms differ:

- **Earlier versions of iOS and macOS:** the box shows without the reflection.
- **Web and Android:** an `image` shows without the reflection. `exact check` refuses the attribute on a `column`, `row` or `view`, even with `"none"`.
- **Linux and Windows:** `exact check` refuses the attribute on all four elements, even with `"none"`.

For an app that also runs where the attribute is refused, put the element in a component of its own. Write the attribute only in that component's iOS and macOS files, and load them with `by platform`, as in [Give a platform its own styles](#give-a-platform-its-own-styles).

## Foldables

On an Android device whose two screens differ in density, folding or unfolding [recreates the activity](data.md#keep-a-value-with-its-window). Write `restore` on a root `state` that must stay, such as a search or a selection.

`exactViewport()` reports how a foldable device is held. `devicePosture` is `"folded"` or `"continuous"`, and `horizontalViewportSegments` and `verticalViewportSegments` count the screen's segments on each axis. `env(viewport-segment-<side> x y)` reads an edge of the segment in column `x` and row `y`, counted from 0. `<side>` is `top`, `right`, `bottom`, `left`, `width` or `height`. For the numbers in Contract, declare `segments` as a list of records with `x`, `y`, `width` and `height`. The list is empty while the display is undivided. This app places its pane on the second of two side-by-side segments:

```contract
type Viewport = {
  devicePosture: string,
  horizontalViewportSegments: number,
}

component App:
  resource viewport = exactViewport() as shape Viewport
  derive book = viewport.horizontalViewportSegments == 2
  view:
    main width="100%" height="100%" position="relative":
      column position="absolute" top=0 bottom=0 padding=16:
        left=(book ? "env(viewport-segment-left 1 0)" : "0px")
        width=(book ? "env(viewport-segment-width 1 0)" : "100%")
        text `Posture: ${viewport.devicePosture}`
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. Android reports a fold, iOS 27.1 and later reports it in an app built with Xcode 27.1 or later, and on the web the browser reports it. macOS, Linux and Windows report one segment and a `continuous` posture.

### Let iOS arrange two panes

On iOS 27.1 and later, UIKit can arrange two panes and move them apart when the device folds. Inside a route, give a `column` the `arranged-panes` hatch and exactly two direct children. Use a `column`, `row` or `view` for a fixed pane and a `scroll` for a scrolling pane. For example, a drawing pad in a fixed pane receives drags without a parent scroller. Choose a layout with `data-pane-layout`:

```contract
routes nav:
  home "/" render=build
  notfound render=build

component App:
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` id="page" position="absolute" inset=0:
          column hatch="arranged-panes" data-pane-layout="split" flex=1 min-height=0:
            scroll id="transcript" flex=1 min-height=0 min-width=0:
              text "Transcript"
            scroll flex=1 min-height=0 min-width=0:
              text "Player"
```

Declare the hatch and the data key in `app.json`:

```json app.json
{
  "app": { "id": "com.example.transcript", "name": "Transcript" },
  "hatches": { "arranged-panes": ["ios"] },
  "data": ["pane-layout"]
}
```

- `automatic` and `split` divide the box between the panes, and UIKit chooses the axis. Leaving out `data-pane-layout` does the same.
- `automatic 25% 33% 45% / 20% 40% 50%` lets UIKit choose the axis. The second pane asks for 33% of the width beside the first, between 25% and 45%, or 40% of the height below it, between 20% and 50%. Give each minimum, preferred and maximum in order from 0% to 100%.
- `horizontal` places the panes side by side, and `vertical` stacks them.
- `split fit` and `vertical-fit` require a `scroll` as the second pane and ask for its content height where the panes are stacked. `split fit` lets UIKit choose the axis, and `vertical-fit` only stacks.
- `overlay` places the first pane over the second, and separates them in a partial fold. `overlay horizontal` separates them only in a fold like a book, and `overlay vertical` only in a fold like a laptop. While the panes overlap, an opaque first pane hides the second.
- `overlay bottom trailing` gives the first pane a preferred edge for portrait, then landscape. When the panes separate, the first prefers the bottom in portrait and the trailing side in landscape. Choose `top`, `bottom`, `leading` or `trailing` for each. UIKit mirrors `leading` and `trailing` in right-to-left layouts.
- `css` keeps the app's own layout.

To adapt the transcript to its position, read `exactGeometry("transcript")`. When UIKit arranges the panes, `arrangement.inFront` tells you whether the transcript overlaps the player from above. In a split, `arrangement.axis` is `"horizontal"` or `"vertical"`. In an overlay the axis is `none`. Without a mounted arrangement, `arrangement` is `none`.

To follow a pane's size class on iOS, add `horizontalSizeClass: string?` or `verticalSizeClass: string?` to the shape of its `exactGeometry` reading. Each is `"compact"` or `"regular"`, and is absent before the pane is mounted or when UIKit leaves it unspecified. For example, after `resource pane = exactGeometry("transcript") as shape Pane`, show action labels when `(pane.horizontalSizeClass ?? "compact") == "regular"`.

- An iOS app with a `canvas` that its `data/` crate draws refuses both fields.
- The web, Android, macOS, Linux and Windows refuse both fields. To support these hosts, put the labels in a component and [give iOS its own file](#give-a-platform-its-own-styles) with the reading. In the shared file, branch on the window's `width` from `exactViewport()`.

Read `exactGeometry("page")` on the route’s root. On iOS 27.1 and later, `chrome.verticalBarEdge` gives UIKit’s [preferred edge](https://developer.apple.com/documentation/uikit/uitraitcollection/verticalbaredge), even when the bar is hidden. Resolve it in the controller view’s effective layout direction.

| Preferred edge | Left to right | Right to left |
| --- | --- | --- |
| `"leading"` | Left | Right |
| `"trailing"` | Right | Left |
| `"unspecified"` | No preference | No preference |

On [iPhone Duo](https://developer.apple.com/design/human-interface-guidelines/designing-for-iphone-duo#Vertical-controls), keep the same pose and switch from English to Arabic. A rail on the right stays there as the preferred edge changes from `"trailing"` to `"leading"`. Read `observations.bar.left` and `observations.bar.right` for the width in points of the tab rail or sidebar beside the page. Both are zero if there is none. An absent measurement means the width is unknown.

Use the safe area to keep content clear. Unequal insets alone cannot tell you whether a bar is visible. Adding the bar width to the safe area can count the same space twice.

To position your own bar on iOS 27.2 or later with the iOS 27.2 SDK or later, use `observations.barGuide`. Its four insets measure from the page edges to the space UIKit reserves for a bar, even when no bar is visible. The guide sits at the bottom when the side is unspecified. If the guide is absent, use the safe area.

Build on a Mac with Xcode 27.1 or later and a CLI built from an Exact checkout. There, `exact build ios --sdk simulator` and `exact build ios --sdk device --unsigned` link the whole app with the hatch. The Simulator app is written to `.exact/build/ios/simulator/`.

The prebuilt iOS hosts cannot hold this hatch. With an installed toolchain or `--host-pack`, both builds stop with `build.stamp-refused`. The hatch alone does not make `exact dev ios` [link the whole app](platforms/ios.md#link-the-whole-app-from-a-checkout). It opens this app in its prebuilt development host, which lacks the hatch.

This app passes `exact check` on the web, iOS, Android, macOS and Linux. Earlier iOS versions and the other four hosts use the app's own layout. Windows refuses `hatch` and `data-pane-layout`. To support it too, put the panes in a component and [give Windows its own file](#give-a-platform-its-own-styles) without the two attributes.

`exact check ios` warns (`analyze-arranged-panes`) about an unknown layout name written in the source, an unsupported pane type, a fixed second pane in a fitted layout, or a box that cannot have two panes. In those cases iOS uses the app's own layout. It does the same in an app without `routes`, without warning about the missing `routes`.
