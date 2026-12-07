# Recipe: moving an app to content owners and local safe areas

Exact lays out each route, sheet, tab panel, split column and arranged pane in its content root:
the owner's area less its safe area, as a `UIView` pinned to the safe-area layout guide. The
route's background still fills under the bars, and a scroller at an edge reaches into the band
there and takes it as its content inset, as a `UITableView` does. Nothing is added to a route's
padding.

## The forms

`bun exact.mjs contract migrate app.contract` rewrites these; the build refuses the earlier forms.

| Earlier form | Now |
|---|---|
| `-exact-safe-area="none"` | `-exact-safe-area-ignore="container"` |
| `-exact-safe-area="left right"` (any edges) | `-exact-safe-area-ignore="container left right"` |
| `env(-exact-<region>-inset-<edge>)` | `var(--exact-<region>-inset-<edge>)` |
| `-exact-scroll-edge-effect="soft"` | `-exact-scroll-edge-effect-style="top right bottom left soft"` |
| `-exact-scroll-edge-effect="none"` | `-exact-scroll-edge-effect-hidden="top right bottom left"` |

Move a `--exact-safe-area-inset-*` override by hand: `-exact-safe-area-ignore` or
`-exact-additional-safe-area` on the box, or a property of your own, as
`--sheet-foot="var(--exact-safe-area-inset-bottom)"` read with `var(--sheet-foot)`.

## What reads differently

- A box inside a route reads `var(--exact-safe-area-inset-top)` as 0: the content root cleared it.
  To pad by it yourself, put `-exact-safe-area-ignore="container top"` on the route first.
- `env(safe-area-inset-*)` is the document's inset, 0 inside a route under `viewport-fit="auto"`.
- A scroller's last row rests above the home indicator; do not add `env(safe-area-inset-bottom)`.
- A hero under the bar: put `-exact-safe-area-ignore="container top"` on the scroller, and pad
  the hero by `var(--exact-safe-area-inset-top)`. On the route alone, the scroller still insets
  its content by the bar.
- A box placed by its own reading, as `top="var(--exact-safe-area-inset-top)"`, settles part
  way in. Capture the inset on its parent, as `--sheet-foot` above, and place the box by that.
- A row of controls over a list is content. For a bar the list scrolls under, put
  `-exact-safe-area-bar="bottom"` (or `top`) on the row.
- Margins and readable content are the box's own. The web has none, so give a fallback:
  `var(--exact-readable-content-inset-left, 16px)`.
- Corner variants (`--exact-*-corners-inset-*`) adapt only where the box's frame at scroll
  offset 0 meets display corners; capture one on the route to share a gutter across list rows.

## Checking a screen

Build with `--json --errors-only`, then drive the screen where the side bands are not 0, as an
iPhone Duo unfolded or a phone held sideways: `bun exact.mjs agent ios tree "screenshot out.png"`.
Backgrounds and pictures reach the display's edges; text and controls stay inside the safe area.
On an iPhone Duo, `bun exact.mjs verify ios` reads each pose and names what lies under a bar,
the hinge or the keys.
