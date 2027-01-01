# Design tokens with Forma

An app's colours, lengths and other design values can live in `app.forma`, next to `app.contract`. A view names a token instead of writing a value, so one change in `app.forma` reaches every element that uses it. `contract forma check` checks the design, and `exact check <host>` reports styles the host refuses.

Forma's commands are in the `contract` executable. From the checkout, `cargo build --locked -p contract --bin contract` writes `target/debug/contract`.

## Write a design

The first line names the design. Blocks follow it: `theme` for tokens, and optionally `dials`, `axes`, `icons`, `params` and `exports`. Unlike Contract, a Forma block's header has no colon. Indent with spaces.

```forma
forma pulse

dials
  roundness: length = 12px  in 0px..24px  step=1

theme
  AccentColor = light-dark(#c8102e, #ff453a)
  surface.card = light-dark(#f6f1ea, #1f1b17)
  text.muted = light-dark(#6b5e52, #a89a8c)  pair=surface.card
  brand.fill = #c8102e  scheme=fixed
  ink.on-brand = #ffffff  scheme=fixed
  radius.card = roundness
  space.row = 12px
```

A style attribute takes a token's name where it takes a value. `var(--surface.card)` names it too.

```contract
component App:
  action dark:
    setScheme("dark")
  action system:
    setScheme("system")
  view:
    column padding=16 gap="space.row":
      column background-color="surface.card" padding=12 gap=4 border-radius="radius.card" testId="card":
        text "Tonight" font="-exact-headline"
        text "3 patterns" color="text.muted"
      row background-color="brand.fill" color="ink.on-brand" padding=12 border-radius="radius.card":
        text "Now playing"
      row gap=8:
        button press=dark testId="dark":
          text "Dark"
        button press=system testId="system":
          text "System"
      column color-scheme="dark" background-color="surface.card" padding=12:
        text "Always dark"
```

With an `app.json` that sets `app.id` and `app.name`, this app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. [Windows](platforms/windows.md#what-windows-shows) takes the same colours, lengths and [bundled fonts](styles.md#bundled-fonts). It draws a `box-shadow` on a box, written out or from a token, only in an app with the [uniform renderer](platforms/windows.md#before-you-ship). With either renderer, [transitions and keyframes](platforms/windows.md#move-an-awning) on a box can animate `opacity`, `translate`, `scale`, `rotate`, `transform`, `visibility` and `background-color`. Neither renderer plays them on a text field.

To keep an SF Symbol on Apple devices and choose portable artwork for other hosts, add an `icons` block to the design.

```text
icons
  icon.gestures = icon(sf "hand.tap", role "pencil")
```

Use `image "symbol:icon.gestures" aria-label="Gestures"` in the view. Choose a role from `contract vocab symbol`. Forma checks the name at the declaration. To supply your own artwork, replace `role "pencil"` with `svg "icons/gestures.svg"` and put the file under `assets/icons/`. See [Icons and symbols](styles.md#icons-and-symbols) for the SVG requirements and host support.

## Tokens

A token's line is its name, `=`, and its value. A name is words joined by dots, such as `surface.card`. A token can name another token, a dial or a colour role (`text.muted = -exact-secondary-label`). Forma infers the kind from the value. A shadow has to state it: `shadow.card: box-shadow = 0 1px 2px rgb(0 0 0 / 0.2)`.

| Kind | Example | Hosts |
| --- | --- | --- |
| Colour | `#c8102e`, `rgb(200 16 46)`, `light-dark(#ffffff, #000000)` | All |
| Colour that folds to a fixed value per scheme | `oklch(…)`, `color(display-p3 …)`, a mix of fixed colours | All |
| System colour | `-exact-secondary-label` | All |
| Colour that follows the tint | `-exact-link` | Web |
| Length | `12px`, `1rem` | All |
| Length that names one base length | `corner.card: length = radius.lg`, `card.inset: length = space.xs` | Web and iOS |
| Number | `0.6`, or a ratio of two `px` lengths with its kind written out: `scale: number = calc(space.row / 4px)` | All, in `opacity`, `flex-grow`, `font-weight` and `line-height` |
| Box shadow | `box-shadow` | All; on Linux and Windows, only with the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) |
| Text shadow | `text-shadow` | Web |
| Duration and easing | `150ms`, `ease-out`, `cubic-bezier(0.2, 0, 0, 1)` | All (in transitions the host accepts) |
| Type | A `font` shorthand, such as `-exact-body/1.35 system-ui` | Web |
| Family | A font stack, such as `"Georgia", serif` | All. On Windows, start the list with a [bundled font](styles.md#bundled-fonts), `system-ui` or `sans-serif`. |

"Web" means that `exact check` refuses the token on iOS, Android, macOS, Linux and Windows.

To use a system colour for a label and a swatch, name the colour on each platform and put a fallback last. For example, add this token under `theme` in `app.forma`.

```text
  board.dot = -exact-platform-color(ios systemTealColor, macos systemTealColor, light-dark(#30b0c7, #40c8e0))
```

```text
column color="board.dot":
  text "Grid colour"
  box width=48 height=24 background-color="board.dot"
```

The label inherits the column's colour. UIKit and AppKit draw the label and swatch in system teal for the current appearance and contrast. Other hosts use the light or dark fallback. You can also write the whole `-exact-platform-color(…)` value directly in a text's `color` or a box's `background-color`. On iOS, use `ios tintColor` to follow the nearest `accent-color`.

Use the same token for an underline or a gradient stop. Add a second token to the theme for the letters and the far end of the gradient.

```text
  board.edge = -exact-platform-color(ios systemOrangeColor, macos systemOrangeColor, light-dark(#ff9500, #ff9f0a))
```

```text
component Board:
  view:
    column gap=12:
      text "Grid colour" color="board.edge" text-decoration-line="underline" text-decoration-color="board.dot"
      box height=48 background-image="linear-gradient(to right, board.dot, board.edge)"
      box height=48 background-image="linear-gradient(to right, board.dot 25%, color(display-p3 1 0 0) 75%)"
      box height=80 background-image="radial-gradient(circle, board.dot, transparent)"
```

On iOS and macOS, both the native and uniform renderers draw the underline in system teal and the letters in system orange. Change the appearance or increase contrast and the lines and gradients follow the system colours. Each stop takes its colour before mixing, whether its neighbour is another token, a Display P3 red or `transparent`. Android uses the light or dark fallback for the line and the gradient.

You can use the same token for a native button's title and for the background of a word, including a word in selectable text.

```text
button buttonStyle="plain" color="board.dot" press=showGrid:
  image "symbol:star-fill"
  text "Show grid"
text user-select="text":
  text "Show the "
  text "grid" background-color="board.dot"
```

Set `color` on the button or its title. A subtitle can have its own colour. UIKit and AppKit resolve each name again when the appearance or contrast changes. If a named asset is missing, the light or dark fallback applies.

On iOS and macOS, put a background on a group of words by wrapping them in `text`. A word can supply its own background. Here “Grid” takes the wrapper’s magenta and “dots” takes cyan, even when Exact balances the lines.

```contract
component Grid:
  view:
    column:
      text text-wrap-style="balance" width=240 font-size=30:
        text background-color="#ff00ff":
          text "Grid"
          text " dots" background-color="#00ffff"
```

In an SVG, the web, iOS and macOS draw a system colour written as a literal `fill`, `stroke` or `color`, except that iOS refuses `SelectedItem` and `SelectedItemText`. Android, Linux and Windows refuse a system colour written that way, also through a token. For those hosts, write a hex colour or a pair such as `light-dark(#ffffff, #1c1c1e)`.

iOS, macOS, Android, and Windows and Linux with the [uniform renderer](../../@main/contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) refuse a `text-shadow` token but draw a `text-shadow` that you write on a label. To share the colour between labels, define a token with a fixed colour for each scheme, such as `ink.shadow = light-dark(#00000066, #000000cc)`, and write `text-shadow="0 1px 3px ink.shadow"` on each label. See [Cast a shadow from text or artwork](styles.md#cast-a-shadow-from-text-or-artwork).

For a native release, the compiler clips each fixed colour to 8-bit sRGB after folding the expression. The web keeps its CSS colour space. Duration and easing tokens go in a `transition` or `animation`, as in `transition="opacity duration.fast easing.out"`: their names must contain a dot (`forma-motion-name`), and they cannot have `when` lines (`forma-motion-axis`).

A number token can also set the `opacity` and `scale` of an `:active` block on the web, iOS, macOS, Android, Linux and Windows with the [uniform renderer](platforms/windows.md#before-you-ship), and `-exact-press-opacity` on those five native hosts. The `scale` of a child that the block names takes a number only.

On iOS, `border-radius="corner.card"` uses the same scale as `border-radius="radius.lg"` when `corner.card` names `radius.lg`. If the app defines `radius.lg`, both use that definition. Keep the alias free of axes, `when` lines and role overrides. A token such as `card.inset: length = calc(space.xs * 2)` still fails `exact check ios`.

Two settings can follow a value, after two spaces:

- `scheme=fixed` marks a colour that is the same in light and dark on purpose, such as white text on a brand fill. Without it, `exact check` warns about a colour that is the same in both (`lower-colour-one-scheme`).
- `pair=<token>` names the background a text colour sits on. `contract forma check` warns when the pair's contrast is below 4.5:1 in either scheme.

A token named for a colour role replaces the role in the app, as `AccentColor` does above. On the web, it colours checkboxes, switches, sliders, progress bars, links in the default link colour, and text and fills that use `AccentColor`. `AccentColorText` is then black or white, whichever has more contrast with it, unless the design sets that role too.

For `box-shadow` on the web, use a plain colour or a `light-dark()` pair. The web publisher refuses colour roles such as `AccentColor` in a `box-shadow`.

`exact check` warns when `AccentColor` is below 3:1 under the white label of a prominent button.

## Override a package token

Use the full token name in the app's `app.forma`. For example, a package called `ui` might supply a button fill, its label and a corner radius.

```forma
forma shop

theme
  ui.primary = light-dark(#3050b0, #8090f0)
  ui.primary-foreground = light-dark(#ffffff, #101020)  pair=ui.primary
  ui.radius-md = 12px
```

The app replaces each whole declaration. Changing just the fill keeps the package label's contrast check. When changing the label colour too, repeat its `pair` to keep the check. Include any scheme annotation you still need. A separate hover colour keeps its own value until you change it.

Remove an override to restore the package default. The installed files stay unchanged.

## Share a text field across hosts

Put the field colours in `app.forma`. Both sides of `light-dark()` can use OKLCH, including opacity.

```forma
forma palette

theme
  surface.field = light-dark(oklch(90% 0.01 70), oklch(25% 0.04 80 / 80%))
  ink.field = light-dark(#121212, oklch(98% 0.01 60))
```

Use the same tokens on an ordinary input in `app.contract`. The host keeps its native editor.

```contract
component App:
  view:
    input aria-label="Label" background-color="surface.field" color="ink.field" border-radius=8 padding=8
```

## Light and dark

`light-dark(light, dark)` gives a colour for each scheme. The app follows the system's scheme until an action calls `setScheme("light")`, `setScheme("dark")` or `setScheme("system")`. On the web, `setScheme` needs `app.id` in `app.json` to name its scheme cookie. `color-scheme="dark"` on an element draws that subtree in dark, whatever the app's scheme. On iOS, the outer element of a screen also gives its scheme to the native navigation bar and toolbar of that screen, pushed or in a sheet.

On Linux, the system's scheme is that of the GTK theme that a person uses. A theme with a light and a dark look follows the desktop's preference, and `setScheme` changes the look of GTK's own controls too. Some themes have only one look, and so has a theme that `GTK_THEME` names, such as `Adwaita:dark`. If your app then asks for the other scheme, its page, text, fields, buttons, panels, menus, dialogs and sidebar change. Checkboxes, sliders, lists, the title bar and buttons with a prominent `buttonStyle` keep the theme's look.

## App modes

An app can offer its own modes, such as a dim and a black dark theme. `axes` declares each mode's values, and the first value is the default. `under scheme=dark` limits an axis to the dark scheme. A `when` line under a token gives its value in a mode.

```forma
forma modes

axes
  dark-style = black | dim  under scheme=dark

theme
  surface.page = light-dark(#ffffff, #000000)
    when dark-style=dim: light-dark(#ffffff, #15202b)
  text.primary = light-dark(#0f1419, #e7e9ea)
```

`setMode("dark-style", "dim")` sets the window's mode. `-exact-mode="dark-style=black"` pins a subtree to a mode. The value can also come from state, a row or a component's prop, as in `-exact-mode=theme.pin`. A pin sets the mode, not the scheme, so a preview that is always dark also needs `color-scheme="dark"`.

```contract
component App:
  action dim:
    setMode("dark-style", "dim")
  action black:
    setMode("dark-style", "black")
  view:
    column background-color="surface.page" color="text.primary" padding=16 gap=12:
      row gap=8:
        button press=dim testId="dim":
          text "Dim"
        button press=black testId="black":
          text "Black"
      column -exact-mode="dark-style=black" color-scheme="dark" background-color="surface.page" padding=12:
        text "Always Black"
```

`axes`, `setMode` and `-exact-mode` work on every host. In a native app, a mode changes only colour tokens. If a `when` line changes a length, a number or a shadow, `exact check` names the token and refuses the app on iOS, Android, macOS, Linux and Windows. On an axis without a scheme condition, a mode can select a tint role. For example, `when density=compact: AccentColor` follows the local accent while compact mode is active. The app opens in the default modes. An axis cannot be named `scheme`, `contrast` or `color-scheme`, because the host sets those.

## Dials

A dial lets you tune a value that tokens read, such as a corner radius or an accent colour. When you give a length or number dial a numeric value, declare its range, as in `roundness: length = 12px  in 0px..24px  step=1`. Forma refuses values outside the range. A colour dial has no range. Every dial must be read by at least one token.

A dial set to `inherit` leaves the host's own value in place: an attribute that reads it is left out, so a native control keeps its platform look until the dial gets a value.

```forma
forma starter

dials
  accent: color = inherit
  roundness: length = inherit

theme
  control.accent = accent
  control.radius = roundness
```

### Let a person change a dial

A dial with `runtime` can change while the app runs, so a slider can set the hue of the whole design. Only a number dial takes the word. It needs a range, a step above 0 and a default on a step, and the range ends on a step. It can have at most 1,000 values.

```forma
forma appearance

dials
  hue: number = 295  in 0..360  step=1  runtime persist

theme
  bg.page = light-dark(oklch(0.985 0.005 hue), oklch(0.17 0.015 hue))
  text.primary = light-dark(oklch(0.25 0.03 hue), oklch(0.93 0.015 hue))  pair=bg.page
  primary.fill = light-dark(oklch(0.54 calc(0.11 + 0.1 * pow(max(0, cos((hue - 295) * 1deg)), 3)) hue), oklch(0.8 0.15 hue))
  primary.on-fill = light-dark(#ffffff, oklch(0.2 0.03 hue))  pair=primary.fill
```

`dial("hue")` is the dial's number in any expression. `setDial("hue", value)` is a statement of an action. Every component can use both.

```contract
component App:
  action pick(value: number):
    setDial("hue", value)
  view:
    column background-color="bg.page" color="text.primary" padding=16 gap=12:
      input type="range" min=0 max=360 step=1 value=dial("hue") input=pick aria-label="Hue" testId="hue"
      row background-color="primary.fill" color="primary.on-fill" padding=12:
        text `Hue ${dial("hue")}`
```

`setDial` keeps the value in the range and rounds it to a step. A value that is not a number changes nothing. An action reads the value from before it ran, so it cannot read `dial("hue")` after it sets it (`analyze-read-after-assign`).

`persist` keeps the choice, by the rules of [`state … persist`](data.md#save-a-small-value): the web keeps it in the browser's `localStorage` under `app.id`, and each page opens in the saved colours from its first frame. Without the word the app opens with the default each time. A kept value stays when a later release has another default. To offer a reset, set the default again with `setDial`.

Only colours can follow the dial, through the hue and the chroma of `oklch()`:

- The hue is `hue`, `calc(hue + 60)` or `calc(hue - 60)`.
- The chroma is a constant, or `calc(c0 + c1 * pow(max(0, cos((hue - peak) * 1deg)), n))`, which adds up to `c1` near the hue `peak`. `n` is a whole number from 1 to 8.
- `color-mix()` takes two colours, and each is fixed or one of the forms above: `color-mix(in oklab, oklch(0.62 0.15 hue) 85%, #16a34a)` pulls a fixed green towards the accent. A mix cannot be mixed again.

A token, together with its `pair`, can follow one such dial. `contract forma check` checks the contrast of each `pair` at every value of the dial.

`AccentColor` can follow the dial too, and then the controls take the colour a person picks:

```forma
forma appearance

dials
  hue: number = 295  in 0..360  step=1  runtime persist

theme
  AccentColor = light-dark(oklch(0.54 calc(0.11 + 0.1 * pow(max(0, cos((hue - 295) * 1deg)), 3)) hue), oklch(0.8 0.15 hue))
```

Checkboxes, switches, sliders, prominent buttons, links and the iOS text cursor change where they take the design's accent. [Accent colour on controls](controls.md#accent-colour-on-controls) lists those that keep the platform's. Text, fills and borders in `AccentColor` change with them, and `AccentColorText` stays black or white, whichever has more contrast. An element with its own `accent-color` keeps it. No other colour role can follow a dial: `exact check` names the role and asks for a token with a name of its own.

A run-time dial works on the web, iOS, macOS, Linux, Android and Windows. A native app saves a kept value with the app's own data, and its first frame has the saved colours.

On Android, iOS and macOS, use fixed colours for an `atom` and for the `color` and `backgroundColor` of an `AtomFace`. A `decoration` also needs a fixed colour on these three hosts.

Use fixed colours in iOS widgets and Live Activities. If an entry uses a colour token that follows a dial, `exact check ios` names the token. `AccentColor` is the exception: a widget, a Live Activity, a notification and the app icon show it at the dial's default.

On Android, the handles and the highlight of a text selection keep the system's colours.

## Component parameters

A component can declare design parameters under `params:`, each with a token as its default, and read them as `param.<name>`. This component uses two tokens from the `pulse` design above.

```text
component App:
  view:
    PostButton(label="Post")

component PostButton:
  props:
    label: string
  params:
    fill: color = "brand.fill"  control="color"  priority=1
    radius: length = "radius.card"  range="0..40"  step=1  control="slider"
  view:
    button background-color="param.fill" border-radius="param.radius" testId="post":
      text label
```

Append this block to `app.forma` to give `PostButton` a 20 px radius while other elements keep using `radius.card`.

```text
params
  PostButton.radius = 20px
```

## Check a design

Run `contract forma check .` in the app directory. The original `pulse` design gives this summary.

```text
./app.forma: 7 tokens, 0 axes (1 tuple): checked
```

If you change the dark value of `text.muted` to `#333333`, the checker prints a warning before the summary.

```text
./app.forma:9:3: forma-contrast: `text.muted` on `surface.card` is 1.35:1 in dark: below 4.5:1, WCAG's ratio for text
```

`exact check` measures `AccentColor` where the app uses it. It warns below 3:1 under the white label of a prominent button, and below 4.5:1 as the text of a link that has no `color` of its own. If the accent follows a dial, each warning gives the lowest ratio and the value of the dial that has it.

A refusal has the same form and exits with status 1. Run `exact check <host>` as well to catch styles the host refuses.

## Bring in a CSS theme

For a stylesheet with `:root` and `.dark`, run `contract forma import shadcn theme.css --app .`. The JSON proposes `light-dark()` pairs in `ops` and lists optional role overrides in `offers`. Review the pairs before adding them to the `theme` block in `app.forma`. The command leaves the file alone. Use `contract forma import css` for `:root` with an optional `@media (prefers-color-scheme: dark)` instead.

| CSS variables | What to keep in the app |
| --- | --- |
| `--primary`, `--primary-foreground` | Keep a brand fill and its label together. Set `pair=shadcn.primary` on `shadcn.primary-foreground` to check contrast in both schemes. A tint override can leave a platform button with a white label on a light fill. |
| `--radius`, chart colours | Use tokens where the brand specifies a corner or a chart palette. |
| `--background`, `--foreground`, `--card`, `--popover`, `--input`, `--ring` | Leave system surfaces, labels, fields and focus rings to the host. |
| `--secondary`, `--muted` | Keep a custom fill with its matching foreground for branded controls. |
| `--muted-foreground`, `--border` | For system text and separators, write `color="-exact-secondary-label"` and `background-color="-exact-separator"` on the elements, or name these roles in tokens. |
| `--destructive` | Keep the host's destructive action styling. Check a custom warning fill against its own label colour. |
| `--accent` | Use it for a hover background. Keep the platform tint separate. |

Run `contract forma check .` after merging. The host chooses the light or dark value. Reserve axes for extra modes the app selects itself.

## Commands

For `<app>`, give an app directory, an `app.contract` or a `.forma` file.

| Command | What it does |
| --- | --- |
| `contract forma check <app>` | Checks the design. |
| `contract forma eval <app> [--mode axis=value] [--json]` | Prints each token's value, in a mode if you name one. `--json` prints an object for a build script. |
| `contract forma ir <app> [-o file]` | Prints the design as JSON: axes, dials, tokens, icons and exports. |
| `contract forma fmt <app> [--check]` | Formats `app.forma`. `--check` exits with status 1 when the file is not formatted. |
| `contract forma gen ts\|rust\|swift\|kotlin <app> [-o dir]` | Writes token names for code in another language, in `.exact/forma/` by default. With an `exports` block, only the tokens it lists. |
| `contract forma export dtcg <app> [-o file]` | Writes the design as [Design Tokens](https://www.designtokens.org/tr/2025.10/format/) JSON. |
| `contract forma import css <file> [--app dir]` | Copies a stylesheet's custom properties into the design, between `// forma:import <file>` and `// forma:end`. A second import rewrites that block. |
| `contract forma import shadcn\|tailwind <file>`, `dtcg <file or dir>`, `pen <file>`, `astryx <file>` (`[--app dir] [--prefix prefix]`) | Prints the tokens it would add as JSON, without writing the design. |
| `contract forma serve --stdio <app dir>` | Serves the design to an editor as JSON lines on standard input and output. |

To read the tokens in a build script, run `contract forma eval . --json`. The result is an object keyed by token name. Each value has a `kind` and its `css` text. For icons, the sources `sf`, `material`, `svg` and `role` take the place of `css`. Warnings go to standard error.

- Colors give light and dark `fallback` strings. For a color the design resolves without a host, `rgba` gives both sets of sRGB channels from 0 to 1, clipped to that range without rounding to bytes. For a color written as `rgb()`, `hsl()` or `hwb()`, a host draws the 8-bit value in `css`, and `rgba` has the channels before that rounding.
- Shadows give a `fallback` string with each layer's fallback color.
- A fixed pixel length gives its number in `px`. A type token gives `font-size`, `line-height`, `font-weight`, `font-family` and `font-style`.
- A token that reads a dial set to `inherit` has only `kind` and the `css` text `inherit`.

Without `--json`, `eval` prints the folded values:

```text
AccentColor = light-dark(#c8102eff, #ff453aff)
surface.card = light-dark(#f6f1eaff, #1f1b17ff)
text.muted = light-dark(#6b5e52ff, #a89a8cff)
brand.fill = #c8102eff
ink.on-brand = #ffffffff
radius.card = 12px
space.row = 12px
```

## Edit a running app

`exact set-style` and `exact set-token` change a running app's source and print the changed lines. Run these commands in the directory of the [first example](#write-a-design).

```sh
exact open /
exact set-style card --property padding --value 16
exact set-token roundness --value 16px
```

`set-style` adds or replaces a literal on the element with that test ID, in the Contract file that declares it. Omit the test ID to edit the held selection. Use `--remove` to delete an attribute or `--expect` to check its current spelling. To change a token, use `set-token`.

`set-token` writes a token's or a dial's new value in `app.forma`. A dial's value must fit its range. On the web, `--in low..high` (with optional `--step`) supplies a range when giving an `inherit` numeric dial its first value.

Both commands take `web` or `ios` to edit the app on that host, or no host for the session's engine. To change a token in several states of an app at once, use [Exact Studio](studio.md).
