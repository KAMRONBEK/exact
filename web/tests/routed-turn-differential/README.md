# Routed-turn differential

```sh
CARGO_INCREMENTAL=0 bun test web/tests/routed-turn-differential-browser.test.mjs
```

Set `EXACT_ROUTED_TURN_SEEDS=80` to run ten times the default eight
pseudorandom schedules per generated shape and publication.
`EXACT_ROUTED_TURN_REPORT` sets the Markdown report path. The check writes
a JSON report beside it. Chromium uses the browser setup in
`tools/browser/launch.mjs`.

The generator crosses zero, two and three tabs, eight and sixty-four list
rows, and retained and retired route frames. Each stack has three reachable
depths. The Contract sources include parameterised detail routes, shared
cart and query slots, a visit-owned draft, item and visit derives, an
unscoped derive, query and resource sections, a navigation frame binding
and selected viewport and select cases. Cold opens cover every generated
destination. Fixed families cross navigation with edits, refusal, late
delivery, reload and tab history. Random schedules range from one to eight
steps. The runner discovers the home actions of the public Back fixture.
The Back family gives each generated row action a fresh return journey.

The runner replays the same Contract plans through its event, navigation
and resource entry points. Chrome supplies browser history destinations.
The comparison reads the address, the router stamped by the publication,
the runner's accepted slots and their authored DOM projections, visible
bindings, the membership and order of lists and sections, mounted visits
and the autofocus target of the runner's modal command. The runner's
accepted state seeds independent cold publications at the same address.
Their activated DOM is compared with live DOM, and their published DOM is
compared with their activated DOM. Changed-state rebuilds share one release
reference across release and development journeys. Settled resources
supply the fixture's known answer when rebuilding. Live resource turns use
HTTP through Chromium, with the test server holding the answer until the
schedule releases it.

`awaited.json` groups the shortest failing prefixes by cause and class.
An added or stale signature fails the check. The report keeps the
shortest observed prefix even when a longer default-run signature is
pinned for reproducible expanded runs.

## Browser-owned observations

| Step | What the browser owns | Companion check |
| --- | --- | --- |
| Authored Back and tab change | Confirmation, entry identity, outgoing focus and scroll samples | [History commits](../routes/history-commits.mjs) |
| Browser Back and Forward | Traversal, focus and scroll restoration, and return from the back-forward cache | [History commits](../routes/history-commits.mjs) |
| Reload | Native document restoration and browser-held focus or offsets | [History commits](../routes/history-commits.mjs) |
| Typing and select changes | Native input delivery, editing gestures and control properties | [Control differential](../control-differential/README.md) |

## Publisher faults

The test server applies each substitution to one checked emitted anchor.
The clean and seeded cases run through the same comparison in release and
development. The release matrix also runs directly from publisher bytes.
Development and diagnostic release pages count exceptions at the existing
`turn.error` assignment. The intentional divide-by-zero action exercises
the refusal path, and a real request aborted before its delayed answer
exercises the delivery path.

| Fault | Shortest prefix | Refusal |
| --- | --- | --- |
| Parse the unscoped derive's empty key during pruning | Other tab, type | The runner accepts the edit. Chrome catches an unexpected end of JSON input and refuses the turn. |
| Omit the query slot from the section cache inputs | Type | Eight members remain where the runner retains four. |
| Omit the selected route from the frame binding cache inputs | Other tab | The frame label remains `home` instead of becoming `other`. |

## Instrument work

For a frame with *N* DOM records carrying test IDs, the snapshot reads
exactly *N* records. The fixture bound is `2R + 32 + 6(1 + 3 max(T, 1))`,
where *R* is the authored row count and *T* is the tab count. The two
row families contribute at most *R* records each. The remaining terms
cover global controls and the mounted visit frames. There is one live
snapshot per generated step and one at entry, at most one runner commit
per input, and two browser snapshots per unique cold publication,
address and state. The excess-read seed repeats the DOM walk at eight
and sixty-four rows. The same check refuses both doubled observations.

## Awaited observations

| Class | Cause | Default prefixes | Expanded prefixes |
| --- | --- | ---: | ---: |
| UNDECIDED | A page has no rows for a read over a list, where the app opens with a stand-in for each item | 2 | 2 |
| UNDECIDED | The static viewport binding shows the baked default until Chromium measures the window | 12 | 12 |

The accepted Back property has 290 witnesses across both publication modes.
The expanded schedules also exercise Back from a parameterised leaf, then
reload the parent. The canonical parent URL keeps the visit sequence readable
from its browser entry.

## Reload

A browser reload starts a fresh app session because the document initializes
transient app state and starts its resource requests again. The differential
reboots its expanded routes with the router value as the sole carry.

`bun test web/tests/routes/browser.test.mjs -t 'routed browser reload'` checks
release and development. Expanded routes write zero app snapshot bytes when
typing into password, one-time-code, payment and opted-out fields, ignore a
foreign `accepted` field, and request the resource again after a logic change.
