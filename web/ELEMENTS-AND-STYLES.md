<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Contract elements and styles on the web

The [website guide](AUTHORING.md) shows how to publish an app. Each row below gives the web projection for an authored element or style.

Use `clip-path="inset(50%)"` to clip a whole box while preserving its layout size. A binding such as `clip-path=(clipped ? "inset(50%)" : "none")` changes which points can receive pointer input. The button keeps its accessible name and keyboard focus behavior.

iOS refuses that binding. Outside an SVG, it accepts only a literal `inset()` with square corners, or `none`, on a `button` or on a `text` that is not inside a button or another `text`. See [Clip a control and keep its name](../docs/site/pages/accessibility.md#clip-a-control-and-keep-its-name).

To animate a sibling as a card scrolls into view, set `timeline-scope="--card"` on a common ancestor, `view-timeline="--card block 20px"` on the card and `animation-timeline="--card"` on the sibling with the animation. The inset moves both edges of the visible range inward by 20 CSS pixels.

A `scale` can give separate horizontal and vertical factors, as in `scale="0.4 0.55"`, on a box and in a keyframe. A single factor applies to both axes. With `animation`, the browser runs the rule as CSS.

A `transform` on a box takes up to 8 of CSS's 2D functions in any order, as in `transform="skewX(-3deg) scaleY(1.06)"`, and is written to the page as CSS. It animates with `transition="transform 300ms ease"` and in a keyframe.

On a `row`, `column` or `box`, `transform="perspective(800px) rotateY(6deg)"`, `transform="rotateY(6deg)"`, `transform="perspective(600px) rotateX(30deg)"` or `transform="rotateX(30deg)"` tilts the box about its vertical or horizontal axis. Write a literal, or a choice between literal tilts and `"none"`. Exact refuses other functions in the same `transform`, a literal or chosen `transition` of `transform` or `all`, and `transform` in the keyframes of a literal or chosen `animation` or `-exact-exit-animation`. The box can still have its own `translate`, `rotate` and `scale`. See the card in [Gestures and pointer events](../docs/site/pages/interactions.md#gestures-and-pointer-events) for a tilt that follows a drag.

Use `-exact-exit-animation="fade 200ms linear both"` with a `keyframes fade` rule that ends at `opacity=0`. Use a literal or choose between complete strings.

A finite exit works in nested `if` branches, keyed rows, routed pages and embedded views. Exit keyframes take the same properties as entry keyframes, including border colors, `box-shadow` and `font-variation-settings`.

The replacement takes input at once. An inert copy plays the outermost exit at the old position, inside the same parent. The parent's clip, opacity, filter, mask, material and transform apply to it, and in a `scroll` or `list` it scrolls with the content. If the same `if` or row key brings the element back during the exit, the copy disappears. The new element picks up the copy's opacity, transforms and any other properties the exit animates. Reduced motion and page transitions skip exits.

An exit on a `dialog` or a `popover` plays when it closes. The dialog stays modal and takes no input until the exit ends. Then the browser sends `close` and returns focus. A popover closes at once and leaves only its picture.

A parent that clips cuts the copy at its new edge. If the parent takes its height from the departing element, it shrinks at once and hides the copy. Give such a parent a size of its own.

Keep the box free of video, canvas, embedded frames and custom views. A copy cannot show them, so the element disappears immediately and `web.motion-ignored` identifies the exit declaration.

`-exact-layout-transition="250ms ease-out"` plays when an update or typing gives the element another place in its parent or another size. The browser lays the page out once. The box moves by a transform, so its text never wraps again on the way. The background, border and shadow change size behind the content, and an element with `overflow="hidden"` clips its content to the visible box. An image or a drawing scales. A change in the middle goes on from the visible place, and a spring keeps its speed. Reduced motion, a resized window and an image that loads place the box immediately. A `dialog`, a popover and a row of a virtualized list also change immediately.

Both styles establish a containing block for absolutely positioned descendants. Exact draws a default button with a layout transition or a color-changing exit. Passing either style through a prop expands the shared component for each use.

On the web, define an SVG `filter id="raised"` inside `defs` and apply it with `filter="url(#raised)"`. A fixed filter needs no script. To move a shadow, bind its offset to numeric state with `feOffset dy=shift`. A horizontal path has a bounding box of zero height. Use `filterUnits="userSpaceOnUse"` and give the filter a region that covers the stroke, such as `x=0 y=0 width=160 height=80` for a `viewBox="0 0 160 80"` drawing. Each copy of a component and each row of a `for` can define its own `filter`, gradient, `mask` or `clipPath` under one literal id.

## Text, dates, images and lists

Write numeric `line-height` without quotes.

Place a `link` beside the heading it relates to. For an inline link in a `text` paragraph, put `href` on the `text` run. That run renders as an `<a>` element. Use `rel` on the same run to specify HTML link types.

```contract
text:
  text("See ")
  text("details", href="https://example.org/details", rel="noopener noreferrer")
  text(" here.")
```

The web publisher rejects `rel` on a run without `href` (`<span>`) and on standalone `text` (`<div>`), even with `role="tab"`.

For a static list, use `column role="list"` with `role="listitem"` on each row.

When a list changes, give each item a stable key. In this example, Save adds a heading and inserts Tea before Bread. If the browser interrupts the update, press Save again. The page matches Bread by its key and shows each item once.

```contract
type Window = { width: number }
component App:
  resource window = exactViewport() as shape Window
  state saved = false
  action save:
    saved = true
  view:
    column:
      button "Save" press=save
      if saved:
        text (window.width < 480 ? "Saved" : "Shopping list saved")
      for item in (saved ? ["Tea", "Bread"] : ["Bread"]) key=item:
        text item
```

A virtualized list can fetch pictures before their rows appear. For example, serve 60 photos at `/photos/0.jpg` through `/photos/59.jpg` and give each row a height of 200 pixels.

```contract
component App:
  view:
    list virtualized=true listStyle="none" height=400 estimated-item-height=200 overflow-y="auto":
      for n in range(60) key=n:
        column height=200:
          image `/photos/${n}.jpg` width=180 height=180 alt=""
          text `Photo ${n + 1}`
```

The list shows two rows. It waits up to two seconds for idle time, then requests the next photos at low priority from the current scroll position. Each pass looks ahead at most 24 rows and 2,500 pixels past the visible area. A hidden page or a browser with data saving on skips this step.

For a virtualized listbox, give the list a fixed role and put `role="option"` on the root of each row. The browser can then read the option’s name and its position among all the options, including those outside the window.

```contract
component App:
  state picked = 1
  action pick(i: number):
    picked = i
  view:
    list virtualized=true role="listbox" aria-label="Options" height=200 estimated-item-height=24:
      for i in range(200) key=i:
        text `Option ${i + 1}` role="option" aria-selected=(i == picked) press=pick(i)
```

On the web, `listbox`, `menu`, `tree`, `tablist`, `radiogroup` and `feed` put `aria-posinset` and `aria-setsize` on each row. A `grid` or `treegrid` puts `aria-rowindex` on the row and `aria-rowcount` on the list. Positions start at 1. You can supply any of these values yourself, for example when the app has loaded just one page of results. An ordinary list keeps the position and size on the `listitem` wrapper. A list of sections with a `listStyle` has no generated positions, so write them on its rows if it needs them.

Use `text markup="markdown"` for constant text or baked static `data` fields. When the publisher renders Markdown at build time, including text settled on a static page or rows baked at publication, headings become `<h1>` through `<h6>`, lists become `<ul>` or `<ol>` with `<li>` items, and quotations become `<blockquote>`. A numbered item keeps its source number. If the publisher cannot match the reader's paragraphs to their runs, it publishes the whole value without this structure. [Markdown that changes](DATA.md#preview-a-selected-markdown-document) uses the same elements.

In a resource row, standalone `text` with a fixed `role="heading"` renders as `<h2>` if you omit `aria-level`. With that role fixed, a constant `aria-level` from 1 to 6 selects `<h1>` through `<h6>` and a constant level above 6 fails the build.

When the role or level can change, Exact updates the `role` and `aria-level` attributes you supply on the existing element. For example, `text row.title role=(row.head ? "heading" : "note") aria-level=2` keeps the same `<div>` when a refresh changes the role of a keyed row.

Each possible role must be a constant string. The web publisher rejects `role=(row.head ? "heading" : row.title)` because `row.title` can contain arbitrary response text. This check also applies when the level can change.

To show a local date, bind epoch milliseconds with `time datetime=event.at`. Add `format="relative"` for a live age. The browser sets the UTC `datetime` and updates the label. For a page without script, use formatted `text`.

Describe each file image and standalone symbol with `alt="A train approaching the station"` or `alt=caption`. Use `alt=""` for decoration.

A symbol or file image inside a named control needs no `alt`, as in `button aria-label="Save"` around `image "/image.svg"`. Unless it has `aria-hidden=true`, that image still needs an `alt` when it sets its own `role`, `tabindex`, `title` or `aria-hidden`. Local PNG, JPEG, WebP and GIF assets supply intrinsic dimensions and scale proportionally when you set one axis. Use `loading="eager"` for a hero image above the fold.

For a local image that changes, give the publisher each complete path. For example, `image(name == "red" ? "assets/red.png" : "assets/blue.png", alt="Swatch")` publishes both files. A template such as `` `./assets/${name}.png` `` can also publish the file selected by the initial state. The publisher treats `assets/`, `./assets/` and `/assets/` as the same app directory. It checks images and video posters in the initial HTML. A path first computed after a press can still be missing.

The name of a symbol can come from a record or a state, as in `image tab.icon alt=""`. The page carries a drawing for each symbol that the app's source names. Any other symbol name leaves an empty square. If the source names no symbol at all, a name from a server is a missing picture, so give the image an `alt`.

To show a format that the browser cannot read, such as HEIC outside Safari, give a module of the app [a decoder](../modules/AUTHORING.md#decode-pictures-on-the-web).

A `video` is one HTML video element. When the app [changes the part of a file](../modules/BUILTINS.md#play-video-and-audio) that plays, the page can use two video elements in one box.

To change the color of a local image, name the file in `app.json` with `"web_image_templates": {"badge": "assets/badge.svg"}`. Use a PNG, or an SVG with a pixel `width` and `height`. Then write `image "badge" alt="Verified" width=24 height=24 object-fit="contain" -exact-tint-color="currentColor"`. Omit the tint, or set it to `"unset"`, to show the original colors. A tinted image can choose among declared names, as in `image (done ? "check" : "badge")`. For a tint that comes from state, write `color=ink -exact-tint-color="currentColor"`. Without a tint the name can also come from data. These images do not take `loading`, `decoding` or `fetchpriority`.

The web publisher writes `content-visibility` (`visible` or `auto`) and `contain-intrinsic-height` (`none` or `auto <n>px`) as authored. Other hosts ignore them. A native list lays out only the rows it shows. While the browser skips a row, it uses the declared height and clips the row to its box. Check rows that paint outside their boxes or differ from the declared height, since they can look different on the web.

## Form controls

To label a field, wrap a nonempty `text` title and one `input`, `textarea` or `select` in a `label`. The title gives the control its accessible name. Clicking the title focuses a text field or toggles a checkbox.

```contract
component App:
  state email = ""
  view:
    label:
      text "Email"
      input bind=email border="1px solid -exact-separator" padding=8
```

Keep links, buttons and other labels outside the `label`. Put conditions, loops, `let` and `with style` outside it too. A `select` can still use them for its options.

If the title sits elsewhere, give that `text` an `id` and set `aria-labelledby` on the field to that ID. The browser uses `aria-labelledby` first, then a nonempty `aria-label`, then the wrapping label’s title.

A fixed single-line input can offer [several hints](../docs/site/pages/controls.md#text-fields), as in `input type="search" aria-label="Search books" placeholder=["Search by title or author", "Search"]`. The HTML starts with “Search”. The browser measures the hints in order using the `::placeholder` font and the space inside the padding. It chooses again when the field, font or hints change.

To disable a group of controls while saving, put them in a `fieldset disabled=saving` block. When `saving` is true, the fieldset disables every `button`, `input`, `textarea` and `select` inside it except those in its first `legend`. Links stay available. A control’s own `disabled` condition and any outer fieldset’s rules still apply.

To let a person open and close a section, use `details` with a `summary` as its first child:

```contract
component App:
  state expanded = false
  state draft = ""
  action changed(e: ToggleEvent):
    expanded = e.newState == "open"
  view:
    details open=expanded toggle=changed:
      summary (draft == "" ? "Add note" : draft)
      textarea bind=draft aria-label="Note"
```

A click, Space or Enter on the summary runs `toggle` once. A button, link or field in the summary keeps its own press. When the browser opens the section itself, for a search in the page or a link to a fragment inside it, it runs `toggle` once too. The section opens and closes with the state, so an action that leaves `expanded` alone keeps it as it is. A change of `expanded` in another action runs no `toggle`. The content stays in the page while it is closed and keeps its text. Without `open` and `toggle`, the browser keeps the state and the section needs no script.

A `text` in the summary stands beside the browser's marker. With `line-clamp=1` it ends in an ellipsis. `display="flex"` on the summary removes the marker.

Quick taps on a row of small buttons, such as a stepper, zoom the page in Safari on iPhone. Set `touch-action="manipulation"` on the row to prevent that on the web. iOS, Linux and Windows refuse the value. For an app that also runs there, put it in [a style for the web only](../docs/site/pages/styles.md#give-a-platform-its-own-styles).

To let a person show a password, change the field's type between `text` and `password`, as in `input type=(shown ? "text" : "password")`. The field keeps its value and selection.

Put each `legend` directly inside its `fieldset`. If the fieldset has a `disabled` attribute, keep its first `legend` unconditional. Put conditions, loops, `let` and `with style` inside that `legend`.

For saved logins, put a single-line input with `autocomplete="username"` or `autocomplete="email"` before an `input type="password" autocomplete="current-password" submit=signIn`. The password field can also use `type=(shown ? "text" : "password")`. Keep both fields in the same branch and autofill section. They can be in separate columns or reusable components. An ordinary text field such as a company name can sit between them. Each login gets its own form, and Enter runs only the focused field’s `submit` action.

A field with `submit` can have any `id`. If the id is a name that the page’s scripts use on a form, such as `children`, `remove` or `style`, the page publishes it with an ending, as `children@field`. Other names, such as `name` and `title`, stay as written. Commands and references in Contract keep using `children`, and outside repeated rows focus events and `querySelectorAll` do too. A link to the field’s fragment needs `#children@field`. The ending `@field` is reserved: do not give one field the id `children` and another `children@field`.

Bind a string to `input type="date"` or `input type="time"`. Use `YYYY-MM-DD` for a date and `HH:mm` for a time in minutes. The browser’s native picker sends its local value through `input` and `change`.

A date, time or number that is only partly typed reaches `input` as `""`, so an action can ignore it. A date or time field keeps what the person types and shows your state’s value when they press Enter or leave the field. This lets an action correct a value, such as an end before its start, without interrupting the typing. A number field does the same for an empty or equal value, such as `-` or `1.0`, and shows a different number at once.

To fill a compact cell with a native color well, set `appearance="none" padding=0 border-width=0` on the color input, give it the cell’s width and height, and set `border-width=0` inside its `::color-swatch` block.

A native range input has three parts you can style.

- `::slider-track` accepts `height` and `background-color`.
- `::slider-fill` accepts `background-color`. The fill follows the current value and bounds, including updates from another control.
- `::slider-thumb` accepts `width`, `background-color` and `box-shadow`. Its width sets the diameter of the round thumb.

Use `:hover::slider-thumb` and `:active::slider-thumb` to change the shadow on hover and drag. Inside `::slider-thumb`, `transition="box-shadow 110ms ease"` animates the shadow unless the user requests reduced motion or forced colors.

## Themes and animation

Leave `color-scheme` unset to inherit the scheme. Use `light` or `dark` to fix a subtree’s scheme, or call `setScheme("system" | "light" | "dark")` inside an action to build a theme toggle. Form controls use browser defaults unless you set `background-color` or `color`. A button that draws its own background [fades while it is disabled](../docs/site/pages/controls.md#buttons).

To set the accent for the whole page, declare `AccentColor` in the [`theme` block of `app.forma`](../docs/site/pages/forma.md#write-a-design). Checkboxes, switches, sliders and progress bars use that accent. So do links in the default link color and text and fills that use `AccentColor`. Without a declared accent, `AccentColor` is a dark blue in light mode and a light blue in dark mode. Put `AccentColorText` on it, which is white and then black, instead of a fixed white.

A page follows the reader’s light or dark mode if one of its colors has a value for each, such as `light-dark(#fff, #111)` or `-exact-background`. It also does if it uses system colors such as `Canvas`, `-exact-link`, `-exact-symbol` or a material such as `glass`, and no fixed color. Any other page stays light. Set `userInterfaceStyle` in `app.json` to fix one scheme.

To change the accent for a group of controls, set `accent-color="#224466"` on their container. Text and fills that use `AccentColor` in that group also take the local color. The default link color stays the same.

`background-color` can read a string from a state or a record, as in `background-color=row.fill`. The app can write any colour there, and `exact check web` refuses a literal that is not one. A string from a server must be `#RRGGBB`. Any other string throws, and the page undoes the action that would show it. `color` and `border-color` need their choices in the view, as in `color=(row.late ? "#b00020" : "#1c1c1e")`.

To dim the page behind an open dialog, set `background-color="light-dark(#00000066, #00000099)"` in a `::backdrop` block on the dialog or in its style. A hex color or a Forma color token works too. The backdrop follows the dialog’s scheme without closing the dialog or resetting its fields.

To blur what lies behind a box, name a material: `backgroundMaterial="glass"`, or another name from `contract vocab glass`. The box takes the material’s tint for the page’s color scheme, unless it has its own `background-color`. A material replaces a `backdrop-filter` on the same box. A modal route keeps its opaque ground, so put the material on a box inside it. `backgroundMaterial="progressive-blur"` fades from a blur at the top of the box to nothing at its bottom, as in a header over a scrolling list. Set `progressiveBlurRadius` on that same box to choose the blur at the top. The radius requires the progressive blur material. When the reader asks for reduced transparency or forced colors, the box loses the blur and its default tint becomes the opaque page color.

Use `::selection` with `color` and `background-color` on the editor that owns a selection theme. For a scrolling panel, `scrollbar-color="rail.ink transparent"` sets the thumb and track. These colors accept Forma color tokens, inherit through the subtree and yield to forced colors.

To change a hover color with selection, declare a Forma token such as `tool-hover` with values for `selection=idle` and `selection=selected`. Set `-exact-mode=(on ? "selection=selected" : "selection=idle")` on the button and use `background-color="var(--tool-hover)"` in its `:hover` block.

On macOS, `-webkit-font-smoothing="antialiased"` requests grayscale smoothing. Omit it to use the browser default or set `"auto"` to reset an inherited choice. Browsers that do not support the property ignore it.

Use a Contract `keyframes` declaration and the `animation` shorthand on a standalone page (for example `animation="appear 200ms ease-out both"`). A state binding can switch between that shorthand and `"none"`, and a constant animation can ship zero JavaScript. See the [two-animation example](../contract/corpus/keyframes.contract).

<!-- Generated admission table -->

## Elements

| Contract element | Web projection |
|---|---|
| `card`, `container` | Contract spelling — a box is `view` (or `column`, `row`), styled by a `style` declared in this file. |
| `divider` | Contract spelling — a divider is `hr`. |
| `div` | Contract spelling — a flex container is `column` or `row`, and a plain box `view`. |
| `grid` | Contract spelling — a grid is `view display="grid"` with `grid-template-columns`, or a `column` of `row`s. |
| `heading` | Contract spelling — a heading is `h1` (to `h6` for the level). |
| `flex`, `hstack`, `stack`, `vstack` | Contract spelling — a horizontal stack is `row`, a vertical one `column`. |
| `br` | Contract spelling — a line break is a new `text`, or `\n` in a string with `white-space="pre-line"`. |
| `a` | Contract spelling — a link is `link`. |
| `meta`, `title` | Contract spelling — a page's title and description are `head title=… description=…`. |
| `spacer` | Contract spelling — a spacer is `view flex=1` in a `row` or `column`. |
| `icon` | Contract spelling — an icon is `image "symbol:<role>"`, or an `svg`. |
| `img`, `picture` | Contract spelling — an image is `image`. |
| `code`, `paragraph`, `pre`, `small`, `subtitle` | Contract spelling — text is `text`, styled by its attributes (`font-size`, `font-family`, `white-space`). |
| `b`, `i`, `span` | Contract spelling — text is `text`. |
| `form` | Contract spelling — there is no `form`: a field's Enter is its `submit` (`input … submit=save`), and a `button`'s `press` acts. |
| `head` | Document metadata |
| `canvas` | Drawing only. Otherwise refused because a drawing surface needs its renderer and lifecycle. |
| `article`, `aside`, `audio`, `button`, `caption`, `datalist`, `dd`, `details`, `dialog`, `dl`, `dt`, `em` | HTML element of the same name |
| `fieldset`, `footer`, `h1`, `h2`, `h3`, `h4`, `h5`, `h6`, `header`, `hr`, `iframe`, `input` | HTML element of the same name |
| `label`, `legend`, `li`, `main`, `nav`, `ol`, `optgroup`, `option`, `progress`, `section`, `select`, `source` | HTML element of the same name |
| `strong`, `summary`, `table`, `tbody`, `td`, `textarea`, `tfoot`, `th`, `thead`, `time`, `tr`, `ul` | HTML element of the same name |
| `video` | HTML element of the same name |
| `input type="radio"` | Refused. control Radio projection: radio needs controlled group selection; use a select. |
| `circle`, `clipPath`, `defs`, `ellipse`, `feBlend`, `feColorMatrix`, `feComponentTransfer`, `feComposite`, `feConvolveMatrix`, `feDiffuseLighting`, `feDisplacementMap`, `feDistantLight` | SVG element of the same name |
| `feDropShadow`, `feFlood`, `feFuncA`, `feFuncB`, `feFuncG`, `feFuncR`, `feGaussianBlur`, `feMergeNode`, `feMerge`, `feMorphology`, `feOffset`, `fePointLight` | SVG element of the same name |
| `feSpecularLighting`, `feSpotLight`, `feTile`, `feTurbulence`, `filter`, `foreignObject`, `g`, `line`, `linearGradient`, `marker`, `mask`, `path` | SVG element of the same name |
| `pattern`, `polygon`, `polyline`, `radialGradient`, `rect`, `stop`, `svg`, `symbol`, `tspan`, `use` | SVG element of the same name |
| `link` | `<a>` |
| `blockquote`, `box`, `column`, `list`, `p`, `row`, `scroll`, `template`, `text`, `view`, `widget-surface` | `<div>` |
| `remote-surface` | `<exact-slot>` |
| `image` | `<img>` |
| `input type="checkbox"`, `input type="date"`, `input type="datetime-local"`, `input type="file"`, `input type="range"`, `input type="time"` | `<input>` |

## Styles

| Contract style | Web projection |
|---|---|
| `-exact-additional-safe-area`, `-exact-control-size`, `-exact-glass-tint`, `-exact-safe-area-ignore`, `-exact-safe-area-padding`, `-exact-safe-area`, `-exact-scroll-edge-effect-hidden`, `-exact-scroll-edge-effect-style`, `-exact-scroll-edge-effect` | Accepted without effect (a native host's behaviour, with no CSS property) |
| `translate` | CSS `translate` for x and y offsets. Static pages refuse a nonzero z offset |
| `--exact-safe-area-inset-bottom`, `--exact-safe-area-inset-left`, `--exact-safe-area-inset-right`, `--exact-safe-area-inset-top`, `-webkit-font-smoothing`, `-webkit-text-stroke-color`, `-webkit-text-stroke-width`, `-webkit-touch-callout`, `accent-color`, `align-content`, `align-items`, `align-self` | CSS property of the same name |
| `animation-range`, `animation-timeline`, `animation`, `appearance`, `aspect-ratio`, `backdrop-filter`, `backface-visibility`, `background-attachment`, `background-clip`, `background-color`, `background-image`, `border-bottom-color` | CSS property of the same name |
| `border-bottom-left-radius`, `border-bottom-right-radius`, `border-bottom-style`, `border-bottom-width`, `border-left-color`, `border-left-style`, `border-left-width`, `border-right-color`, `border-right-style`, `border-right-width`, `border-spacing`, `border-top-color` | CSS property of the same name |
| `border-top-left-radius`, `border-top-right-radius`, `border-top-style`, `border-top-width`, `bottom`, `box-shadow`, `box-sizing`, `break-after`, `break-before`, `break-inside`, `caret-color`, `clip-path` | CSS property of the same name |
| `clip-rule`, `color-interpolation-filters`, `color-scheme`, `color`, `column-count`, `column-fill`, `column-gap`, `column-rule-color`, `column-rule-style`, `column-rule-width`, `column-width`, `contain-intrinsic-height` | CSS property of the same name |
| `content-visibility`, `corner-shape`, `cursor`, `cx`, `cy`, `direction`, `display`, `dominant-baseline`, `dynamic-range-limit`, `field-sizing`, `fill-opacity`, `fill-rule` | CSS property of the same name |
| `fill`, `filter`, `flex-basis`, `flex-direction`, `flex-grow`, `flex-shrink`, `flex-wrap`, `flood-color`, `flood-opacity`, `font-family`, `font-feature-settings`, `font-optical-sizing` | CSS property of the same name |
| `font-size`, `font-stretch`, `font-style`, `font-variant-caps`, `font-variant-ligatures`, `font-variant-numeric`, `font-variation-settings`, `font-weight`, `grid-auto-flow`, `grid-column`, `grid-row`, `grid-template-columns` | CSS property of the same name |
| `grid-template-rows`, `height`, `hyphens`, `image-rendering`, `inset-block-end`, `inset-block-start`, `inset-inline-end`, `inset-inline-start`, `interpolate-size`, `isolation`, `justify-content`, `justify-items` | CSS property of the same name |
| `left`, `letter-spacing`, `lighting-color`, `line-height`, `margin-bottom`, `margin-inline-end`, `margin-inline-start`, `margin-left`, `margin-right`, `margin-top`, `marker-end`, `marker-mid` | CSS property of the same name |
| `marker-start`, `mask-image`, `mask-type`, `mask`, `max-height`, `max-width`, `min-height`, `min-width`, `mix-blend-mode`, `object-fit`, `opacity`, `order` | CSS property of the same name |
| `orphans`, `outline-color`, `outline-offset`, `outline-style`, `outline-width`, `overflow-wrap`, `overflow-x`, `overflow-y`, `overscroll-behavior-x`, `overscroll-behavior-y`, `padding-bottom`, `padding-inline-end` | CSS property of the same name |
| `padding-inline-start`, `padding-left`, `padding-right`, `padding-top`, `paint-order`, `perspective-origin`, `perspective`, `pointer-events`, `position-area`, `position-try-fallbacks`, `position`, `r` | CSS property of the same name |
| `resize`, `right`, `rotate`, `row-gap`, `rx`, `ry`, `scale`, `scroll-behavior`, `scroll-margin-bottom`, `scroll-margin-left`, `scroll-margin-right`, `scroll-margin-top` | CSS property of the same name |
| `scroll-padding-bottom`, `scroll-padding-left`, `scroll-padding-right`, `scroll-padding-top`, `scroll-snap-align`, `scroll-snap-stop`, `scroll-snap-type`, `scroll-timeline-axis`, `scroll-timeline-name`, `scrollbar-width`, `shape-margin`, `stop-color` | CSS property of the same name |
| `stop-opacity`, `stroke-dasharray`, `stroke-dashoffset`, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`, `stroke-opacity`, `stroke-width`, `stroke`, `text-align`, `text-anchor`, `text-box-edge` | CSS property of the same name |
| `text-box-trim`, `text-decoration-color`, `text-decoration-line`, `text-fit`, `text-indent`, `text-overflow`, `text-shadow`, `text-transform`, `text-underline-offset`, `text-wrap-style`, `timeline-scope`, `top` | CSS property of the same name |
| `touch-action`, `transform-box`, `transform-origin`, `transform`, `transition`, `user-select`, `vector-effect`, `view-timeline-axis`, `view-timeline-inset`, `view-timeline-name`, `visibility`, `white-space` | CSS property of the same name |
| `widows`, `width`, `writing-mode`, `x`, `y`, `z-index` | CSS property of the same name |
| `::placeholder color` | Color of the field’s `::placeholder` |
| `-webkit-text-stroke`, `border-bottom`, `border-color`, `border-left`, `border-radius`, `border-right`, `border-style`, `border-top`, `border-width`, `border`, `column-rule`, `columns` | Expands to CSS longhands |
| `flex`, `font`, `gap`, `inset`, `margin-block`, `margin-inline`, `margin`, `marker`, `overflow`, `overscroll-behavior`, `padding-block`, `padding-inline` | Expands to CSS longhands |
| `padding`, `scroll-margin`, `scroll-padding`, `scroll-timeline`, `text-box`, `text-decoration`, `view-timeline` | Expands to CSS longhands |
| `-exact-mode` | Forma mode selection |
| `-exact-hit-slop-bottom`, `-exact-hit-slop-left`, `-exact-hit-slop-right`, `-exact-hit-slop-top`, `-exact-hit-slop`, `-exact-press-opacity-to` | Literal value on the control’s CSS state or part |
| `-exact-drag-timeline` | Names the drag of an element, for the animations that follow it |
| `press_background_color`, `press_color`, `press_cursor`, `press_scale` | No direct style attribute |
| `-exact-exit-animation` | Plays a finite animation on an inert copy of the departing element, or on a closing dialog or popover |
| `-exact-layout-transition` | Plays when an ordinary element takes another place or size. A dialog or popover changes immediately |
| `-exact-allows-tightening`, `-exact-content-transition`, `-exact-corner-style`, `-exact-hover-effect`, `-exact-max-text-size`, `-exact-smart-invert`, `-exact-symbol-color-rendering-mode`, `-exact-symbol-effect`, `-exact-symbol-palette`, `-exact-symbol-rendering`, `-exact-symbol-scale`, `-exact-symbol-value` | Refused by the CSS projector (a native host's behaviour, with no CSS property) |
| `-exact-symbol-variable-value-mode`, `-exact-symbol-variant`, `-exact-tint-adjustment` | Refused by the CSS projector (a native host's behaviour, with no CSS property) |
| `-exact-press-opacity` | Refused by the CSS projector (a pressed look the host applies while a press is held) |
| `shape-outside` | Refused by the CSS projector (a structured value needing a dedicated CSS printer and browser cases) |
| `wrap-flow` | Refused by the CSS projector (absolute exclusions need layout integration; Chrome does not implement wrap-flow) |
| `vertical-align` | Refused by the CSS projector (inline image and atom paint rows need the paragraph atom projection) |
| `-exact-translate-velocity` | Refused by the CSS projector (motion the engine runs; a static page carries none) |
| `-exact-animation-trigger` | Refused by the CSS projector (starting an animation when a virtualized row first appears requires tracking its visibility) |
| `zoom` | Refused by the CSS projector (zoom needs a web preview size and zoom projection) |
| `-exact-press-haptic` | Requests vibration on primary pointer-down on an enabled control when the browser supports it |
| `-exact-view-that-fits` | Shows the first child that fits the width (`horizontal`), the height after wrapping (`vertical`) or each sibling control’s available width together (`horizontal-group`) |
| `-exact-animation-start-time` | Starts the element’s animations at a time of `performanceNow()` |
| `line-clamp` | `-webkit-line-clamp` |
| `animation-delay`, `animation-direction`, `animation-duration`, `animation-fill-mode`, `animation-iteration-count`, `animation-name`, `animation-play-state`, `animation-timing-function` | `animation` |
| `-exact-tint-color` | `color` |
| `outline` | `outline-style` |
| `text-wrap` | `text-wrap-style` |
