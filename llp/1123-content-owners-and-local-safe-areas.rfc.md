# LLP 1123: Content owners and local safe areas

**Type:** RFC
**Status:** Reference design. The properties below state the measured scope.
**Systems:** Layout, Contract, UIKit, AppKit, web
**Related:** LLP 1115, LLP 1245.000 S1–S4, LLP 1263, LLP 1263.000, LLP 1263.001, LLP 1263.002, LLP 1263.004
**Governs:** `kernel/schema/src/safe_area.rs`, `kernel/style/src/style/env.rs`, `engine/core-engine/tests/layout_env_1245/`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1123/owner` | D2 and D3 clear the route and sheet once and retain the document allocation. | `cargo test -p exact-core-engine --test all layout_env_1245::owners::caltrain_cover_and_sheet_clear_once` | holds |
| `1123/edge` | D4 lets a descendant take an adjacent edge without displacing its siblings. | `cargo test -p exact-core-engine --test all layout_env_1245::owners::descendants_take_only_adjacent_edges_without_displacing_siblings` | holds |
| `1123/keyboard` | D7 accounts for host placement once while preserving the reported keyboard height. | `cargo test -p exact-core-engine --test all layout_env_1245::owners::host_placement_clears_the_keyboard_once_without_changing_its_reported_height` | holds |
| `1123/stationary-reader` | D9 keeps map badges clear while the hero reads the window. | `cargo test -p exact-core-engine --test all layout_env_1245::owners::landmarks_badges_clear_the_controller_while_the_hero_reads_the_window` | holds |
| `1123/feedback` | D6 refuses a self-moving inset reader without publishing intermediate positions. | `cargo test -p exact-core-engine --test all layout_env_1245::owners::self_moving_local_inset_refuses_without_publishing_intermediate_positions` | holds |
| `1123/header` | D12 moves fixed rows without measuring text when only top clearance changes. | `cargo test -p exact-core-engine --test all layout_env_1245::scroll_resize::safe_area_padding_translates_fixed_rows_without_measuring_text` | holds |
| `1123/panes` | D16 holds the hinge fixed when the keyboard covers either segment. | `cargo test -p exact-core-engine --test all layout_env_1245::local_regions::duo_panes_keep_the_hinge_fixed_as_the_keyboard_covers_each_segment` | holds |
| `1123/mac-scroll` | D14 preserves native scroll range and indicator clearance on AppKit. | `cargo test -p exact-macos --test navigation_insets appkit_navigation_scroll_keeps_native_range_and_indicator_clearance` | holds |
| `1123/web-edges` | D17 emits inherited local values, explicit zeroes and independent sibling overrides in both web products. | `cargo test -p exact-static-web --test dimensions local_inset_owners_publish_inherited_edges_and_keep_siblings_independent` | holds |

## Which rectangle to use

A session has one document. A content owner is a native container that
allocates space to part of that document. A box reads what reaches it
inside that allocation. These three rectangles can change independently.

In `caltrain_cover_and_sheet_clear_once`, a 390-point sheet sits over a
402-point document. Its 20-point left and 10-point right insets leave
360 points for a child at 100% width. A length of 100vw still means
402 points. As the sheet’s top inset falls from 106 to 47 points, the
form moves up 59 points. Its first control reads zero local top overlap
in both positions. The presenter stays put.

Use LLP 1245.000 for the host transaction and LLP 1263.000 for the
available Contract spellings, diagnostics and host-specific support.
The case numbers below identify scenarios. A passing property covers
only its stated observations.

## Document, owner and box

### D1 — One viewport per session

A screen fits only the sessions it owns. An embedder places its own
session and can reserve space with the child controller’s
`additionalSafeAreaInsets`. Measure the session view after fitting.
Viewport units, document segments and `env(safe-area-inset-*)` belong to
that document. With `viewport-fit="cover"`, use the full bounds and
report the exposed edges. With automatic fit, an ordinary document
fits the safe rectangle.
A native primary container can occupy the full bounds and fit its own
content. Keep automatic document insets at zero in both cases. A modal
presentation, the scale of its presenter and the current title height
cannot select root fit.

### D2 — Content owners

A route, tab page, sheet or arranged pane gets its allocation from the
mounted view. Sample bounds, insets and keyboard overlap together in
its coordinates. Identify a report by node and generation. Coalesce
pending callbacks, resample after cancellation and discard detached
reports. Withdrawing one owner must leave its neighbours intact.

### D3 — The content root

For contained content, subtract the remaining clearance once to obtain
the containing block for percentages and positioning. Author padding
is inside that block. A covering owner exposes the full allocation.
Choose coverage per owner. A covering window can present a contained
sheet. Its background can fill the sheet while the form clears its bars.

### D4 — Taking an edge

`-exact-safe-area-ignore="container top"` lets an adjoining box take
the top band. Retain the other edges and the keyboard region. Resolve
logical edges in the reader's direction. The controller decides where
its view extends under bars and which side carries a vertical bar.
Taking a region changes neither that decision nor a sibling’s allocation.

### D5 — Lengths

Use `max(16px, var(--exact-safe-area-inset-left, 0px))` on a box taking
the left edge for a minimum of 16 points. Adding the two terms asks for
16 points *beyond* the obstruction. Keep observations as distinct terms
through arithmetic. Equal numbers from different edges cannot pay for
one another.

### D6 — Reading geometry in logic

Prefer percentages and container units for sizing. Where logic needs
geometry, publish a coherent committed sample (LLP 1263.000 D5).
Bound feedback. A box that moves itself out of the band it reads must
never expose the oscillating intermediate frames. A later independent
change can start evaluation again.

### D7 — Presentations and keyboards

Use the immediate presenter for nested sheets. Follow the presented
controller through detents, adaptation and dismissal. Determine docking
at the screen controller. A floating keyboard can span a narrower
child and touch its bottom. Convert the docked rectangle into the
child’s coordinates before intersecting it with the child’s bounds. When
the system has already enlarged or moved the sheet, clear only the
remaining overlap. A 34-point bottom band inside 200 points of docked
overlap requires 200 points in total. An undocked keyboard is an
occluding rectangle for reveal. It cannot reserve an entire edge.

During an interactive Back transition the docked guide can move to the
side with the outgoing controller. When an editor in the same window has
focus and the reported keyboard still spans that window, use the live
guide’s vertical extent. Release the space when focus leaves the session
or the notification moves offscreen. The viewport, fold and local guide
readers use the same rectangle (LLP 1263.002 D2).

In Duo Lab, an explicit return request transfers first responder with
UIKit’s transition coordinator. Only the returning field can claim
focus from the editor on the outgoing page. Its ancestors stay covered
until Back commits. On cancellation restore the cover and the editor.
Plain Back and explicit dismissal request no transfer. Check which
field receives the next character in `duo_keyboard_handoff`.

### D8 — Margins and readable content

Read the target view’s resolved margins and readable guide. Keep
directional and physical input distinct and honour controller minima
where enabled. In a grouped list, charge only the margin remaining
inside the column. A change of column can change that amount.

### D9 — What a box reads

`var(--exact-safe-area-inset-top, 0px)` reads local overlap. For a bar
106 points deep, a stationary overlay reaching the top reads 106 and
a child already below it reads zero. Put padding on that overlay and
leave the map under it. Use `env(safe-area-inset-top)` for a photo
whose height should follow the window while the title collapses.
Use the mounted native chain for raw ancestor measurements. A missing
target takes the fallback. A measured zero wins over the fallback.

### D10 — Layout regions

Keep the region and physical edge in the length operand. Document
`env(-exact-<region>-inset-<edge>)` readings distinguish corner-safe
bounds, margins and readable content. Local observations clip the
requested guide to the reading box. Observe only requested inputs.

## Reservations and native controls

### D11 — Reservations

Keep the source of additional clearance. Apply a controller’s additional
insets through the controller. Its reported safe area already reflects
that reservation. Remove any contribution made by the layout itself
before deriving a new contribution. Descendants pay only what reaches
them. Withdrawing a reservation must restore the original edges.

### D12 — Bars

Projected headers and toolbars occupy their native positions once.
Preserve the scroller and let the host move the bar. When an edge only
translates a document, reuse the measured rows. In the D12 check, move
the top through 106, 98, 90, 82, 47 and 106 points with a 96-point
padding floor. Require zero text measurements and zero solver work at
82 and 47, where the used padding stays fixed. Narrowing the available
width must still allow text to wrap.

### D13 — Reach and extension

A background can extend into a band without moving its label or changing
its hit target. A scroller can extend its native frame to an adjoining
edge while keeping its first item clear. A composer or another pane
between the scroller and the edge breaks that adjacency. Check drawing,
hit testing and the visible accessibility frame separately.

### D14 — Scroll insets and edge effects

Give each scroll view one writer. Start with the host’s automatic
adjustment. Compare it with the obstruction at the final port and
credit matching padding once. Preserve refresh space, the current
reader position and the host’s edge effects. Do not copy content
padding into the indicator tracks.

A window can narrow before its content owner during a fold. For each
overhanging side, limit the automatic indicator contribution from the
owner’s native band to the current window band at the scroll view. Deduct
the part UIKit clears. Keep the content and accessibility clearance,
independent reservations and authored track margins. Fixed tracks retain
their own values. Resume using the owner’s full band as soon as it fits.
Check `foldingIndicators` in `s1_fold_host`.

LLP 1263.000 D5.1 specifies the five independent inputs on `scroll`
and `list`. The `-exact-scroll-` prefix takes `inset-adjustment`,
`content-inset`, `indicator-adjustment`, `vertical-indicator-insets`
and `horizontal-indicator-insets`. Withdrawing an override returns
that property to host policy. On AppKit check both ends of the native
scroll range as well as the scroller clearance.

### D15 — Native views and containers

A map, text view or collection keeps its native behaviour. Measure its
own guide before imposing more clearance. A split column, inspector
or tab page has its own owner. Keep the selected page mounted through
changes to the bar. A modal presentation contains focus and hit testing.
An explicitly undimmed stop permits interaction behind it.

### D16 — Containers, folds and windows

Use the window allocation for the document and the actual column
for container sizing. Moving a Duo strip between edges can change
layout even at constant width. The hinge separates segments and stays
fixed during keyboard movement. A sensor occlusion, an aspect-fit guide
and overscan each need their own observation. Read UIKit’s divisions
and occlusions on the view that owns the allocation. A region’s frame
includes its margins and can extend past that view. Its kind alone
does not identify a particular sensor. Keep the system’s activity bit
even when the region is inactive (LLP 1263.000 D5).

On AppKit distinguish the content view’s safe rectangle, the window
content layout rectangle and the screen’s safe area (LLP 1263.000 D2).
Only the session installed as the window’s content view controls the
title bar. An embedded session takes its allocation from its parent
and its safe edges from AppKit (LLP 1252 D3).

### D17 — Web and other hosts

Use browser environment values at the document and inherited custom
properties for local overrides. An explicit `0px` stops inheritance
on that edge. A sibling still reads its own ancestors. A modal dialog or
open popover takes viewport defaults even inside a cleared parent.
A detented route sheet follows its placement (LLP 1263.000 D2).
On other hosts use their reported system bars and occlusions. A known
unobstructed edge is zero. Leave an unavailable measurement absent.

## Cases and checks

The last column gives a way to investigate a case. Where it names a
test, start there and verify the rest on the indicated host. In
particular a simulated owner sample cannot establish native placement,
animation, focus or pixels.

| Cases | Observable behaviour | Check or remaining observation |
|---|---|---|
| C1, C2, C3 | Portrait bands, landscape sides and status bar changes clear once. | LLP 1245.000 S3 root fit, including a visibility change at fixed width. |
| C4, C5 | Rotation and tiled windows use coherent view bounds. | Rotate an open sheet and resize the containing window independently of the display. |
| C6 | The embedder places the session and reserves space through the child controller. | In `s1_fold_host`, resize a child session inside a screen and vary the child controller’s insets at fixed size. Check the allocation, local edges and unchanged outer session. |
| C7, C8, C9, C10 | Inline title, large title, cancelled pop and search preserve the visible row. | D12, LLP 1263.002 and LLP 1263.004. Sample the first and cancelled transition frames. |
| C11, C11a, C11b | Tab placement, minimisation and a projected toolbar follow the selected controller. | Duo Lab Moving Edge. Repeat in a collapsed split. |
| C12, C12a, C13, C14 | A projected header vacates its slot. A vertical bar, cover strip and inner bars clear the reported edge. | LLP 1245.000 S4. Change orientation and strip side independently. |
| C14a, C15 | Active camera occlusion and fold segments have separate coordinates. | D16 checks controller-local activity through a fold. Camera activation still needs a separate observation. |
| C16, C17, C23 | The document keeps its size during a cancelled drag on one segment and through dismissal. | `duo_page_sheet_keeps_the_document_allocation` checks that the page travels and returns while its scroll view follows the local guide. |
| C18, C24a, C26 | Changing stops changes local bounds, background interaction and residual keyboard clearance. | `duo_sheet_detents_follow_the_live_presentation` checks the undimmed stop and types into the Medium sheet. Compare each scroll view with its own guide and the keyboard. |
| C19, C20 | Floating and compact-height sheets follow their own guides. | `duo_form_sheet_follows_the_window_edge` and `duo_sheet_detents_follow_the_live_presentation` check floating placement and edge attachment through rotation. |
| C21, C22 | Full-screen and nested presentations resolve the immediate owner. | `duo_fullscreen_clears_the_window_and_restores_the_presenter` and `duo_nested_sheets_follow_the_immediate_presenter`. |
| C24, C24b, C24c | Content-sized sheets, adapting popovers and fitted panes settle against native placement. | `fit_sheet_measures_children_while_owner_updates_edges_and_width` covers the sheet. Measure the popover arrow and fitted pane independently. |
| C25, C27, C28, C29, C29a | Docked, floating and hardware keyboards preserve reveal, resize policy and tracking. | D7 and `geometry_keyboard_tracking_is_measured_independently_of_frame_and_depth`. Check caret visibility with each keyboard. |
| C30, C31, C32 | Artwork can reach an edge while its controls honour an opt-out and minimum padding. | D4, D5 and LLP 1263.001. Compare the image and control frames separately. |
| C33, C33a, C40 | Adjacent and contained scrollers keep content, tracks and effects independent. | D14 and LLP 1245.000 S3. Insert a composer and repeat at both ends. |
| C34, C35, C36 | Margins, logic and reservations follow the reader’s own column. | LLP 1263.000 D5. Change only the column minimum, then withdraw it. |
| C37, C38, C39 | Edge bars, controller extension and surface reach have distinct effects. | D11–D13. Check adjoining and separated surfaces with opaque and transparent bars. |
| C41, C42, C43 | Ancestor readings, embedded views and split columns follow native containment. | LLP 1263.000 D6 and LLP 1263.001. Collapse a column and check for stale ancestors. |
| C44 | Feedback settles or refuses without an intermediate frame. | D6. Retry with an independent input. |
| C45, C46 | Aspect fit and television overscan leave the document independent. | Measure the standalone guide and focused control on their respective hosts. |
| C47 | Window chrome and screen exclusions can change independently. | `window_content_and_display_do_not_follow_view_clearance` and the D14 AppKit check. |
| C48 | Mobile browser viewport, local overrides and segments follow the browser. | D17. Compare computed edges on the cover and inner screens with a dialog open. |
| C49, C49a | Other hosts report their own insets. A painted app bar clears content once. | Compare system and app bars separately on Android and test an unobstructed host. |
| C50 | Modal focus enters and returns. Reached controls expose their visible accessibility frames. | `duo_sheet_buttons_move_the_same_controller` checks published buttons through detent changes. Check focus order and frames with VoiceOver. |
