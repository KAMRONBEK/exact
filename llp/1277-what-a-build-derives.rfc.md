# LLP 1277: What a build derives, and what it learns by running

**Type:** RFC
**Status:** Implemented, 2026-12-26; D7, 2026-12-30; D9, 2027-01-01
**Systems:** Contract lowering, virtualized lists, the native release recipe
**Related:** LLP 1010 §6, LLP 1172 (P9, P13, P18), LLP 1172.006 (E10, §5, §6), LLP 1190 (C8, C9), LLP 1242
**Scope:** Values that change how fast an app is and not what it means. Implementer: the toolchain lane. Consumers: `apps/files`, `apps/player` and `apps/notes` for D2; the iOS, Mac and Android releases of `apps/notes` for D3; every app that links the engine for D5 and D6; the iPhone and Mac releases of every app for D7, per-app iOS releases for D8, and the iPhone and Mac releases of apps whose engine breaks the lines of text for D9.
**Governs:** `apple/tool/src/build/core_archive.rs`, `apple/tool/src/build/core_product.rs`, `contract/lower/src/collection.rs`, `kernel/sort/`, `toolchain/device/release.toml`, `toolchain/device/remap-rustc`, `engine/core-cost/tests/deciding.rs`, `loop/tables/units/core-cost-deciding-hourly.toml`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1277/derived-estimate` | A vertical virtualized list with no estimate takes its row root's literal `height`, held between its literal `min-height` and `max-height`; an authored estimate and a grouped list's estimate stand. | `cargo test -p contract --test it -- row_estimate` | holds |
| `1277/shipping-recipe-cost` | Each Rows and Notes operation holds its instruction bound when the shipping recipe compiles the engine crates. | `cargo test --release --config toolchain/device/release.toml -p exact-core-cost --test deciding -- --ignored --exact rows_within_their_bounds notes_within_their_bounds consecutive_turns_within_their_bounds notes_consecutive_turns_within_their_bounds --test-threads=1` | holds |
| `1277/one-sort` | The shared sort gives the order of the standard library's stable sort for the lengths 0 to 69, 255 to 257 and 1,000, with few and many equal keys. | `cargo test -p exact-sort` | holds |

## Problem

Some values depend on what a program does, not on what its author means. Two of them are guessed today:

- **A row's size before it has a layout.** The author writes `estimated-item-height`, or the engine uses 32 points. It sets how many rows a list builds first: `ceil(512 / estimate)`, from 1 to 16.
- **Which engine crates need speed.** `toolchain/device/release.toml` compiles eleven engine crates, chosen by hand, at level 3 and the others at level "z". It ships to iOS, the Mac and Android. The instruction bounds of LLP 1190 C9 are read from the workspace's own release profile, which compiles every crate at level 3. So nothing measures the recipe that ships.

An author should not have to measure either. If the build can find a value, the value belongs in the build and not in the source.

## Evidence

**Row estimates.** `apps/` has 24 virtualized lists outside the web fixtures, each with an authored estimate. For 17 of them the row root's literal `height` or `min-height` is the same number. Two more are collection windows, which must keep a literal. In one, a child of the root has the literal height. In four the height depends on content.

A wrong estimate costs time. The table opens a list of 200 rows in an 800-point port on the portable engine, then fills the port with `prepare_list_viewports`, as the Apple and Linux hosts do before their first frame (M4 Mac mini, median of 199 openings after one warm-up).

| Row height | Estimate 32, the default | The row's height | Four times the row's height |
|---|---:|---:|---:|
| 40 | 443 µs | 336 µs | 530 µs |
| 120 | 478 µs | 178 µs | 257 µs |

The first frame holds the same rows in every column. A low estimate builds rows that the frame does not need, and a high one makes the engine fill the port in more steps. These are engine times, without the host's views.

**The recipe that ships.** The 24 paths of `rows_within_their_bounds`, `cost_rows_turns` and `notes_within_their_bounds` were compiled by the shipping recipe, with more crates at level 3. The counts are retired instructions on arm64 macOS. The size is the executable of `apps/notes` for an iPhone by the store recipe.

| At level 3 as well | One-row reply, 1,000 notes | Mean of 24 paths | Other paths | `apps/notes`, B |
|---|---:|---:|---:|---:|
| Nothing: the eleven crates alone | 6,392,821 | | | 4,599,816 |
| `exact-core-fetch` | −45 % | −20 % | 0 to −52 % | +32,768 |
| and `exact-plan` | −49 % | −21 % | under 2 % more | +49,152 |
| and `exact-scene` | −49 % | −22 % | under 2 % more | about +115,000 |
| and the crate that joins the engine to its product | −49 % | −27 % | press, typing and Back −12 % | +376,832 |

Each size is the growth over the row above it. `exact-core-http` at level 3 changes no path by more than 0.4 %.

At level "z", `exact-core-fetch` doubles the cost of a reply. It holds the matcher that reads a reply beside the rows already on screen. The bounds of the workspace's profile cannot show it.

In time, on four Notes workloads with 1,000 rows, `exact-core-fetch` at level 3 ran a reply 1.11 times as fast and an open 1.04 times as fast. Typing and a press did not change. These times include the test's own host. `apps/apple-list` grows by the same 32,768 B, from 5,300,752.

**A compiler profile.** Rustc's profile-guided optimization was trained on two of those four workloads and used with the shipping recipe. It gave 1.04 to 1.07 times the speed for 7 % more code in that test program. The same profile, summed by crate, ranked `exact-core-http` above `exact-core-fetch`, although compiling the first for speed changes nothing.

**Allocators.** An allocator with size classes chosen from the app's own allocations was compared with one with power-of-two classes on four Notes workloads. Neither was more than 1 % faster than the other. The chosen classes used 5 to 7 % less peak memory. Both test allocators serve one thread and never return memory to the system.

## D1. Take a value from the cheapest source that is right

A build takes a value from the first of these that works:

1. **The source states it.** The compiler derives it. It costs nothing to keep and is never out of date.
2. **Exact's own workloads show it.** It is measured in Exact and written once in Exact's build. A check holds it. Every app gets it, and no author runs anything.
3. **The engine measures it at run time.**
4. **Only a run of that app shows it.** This needs a recorded run, a file beside the source and a rule for when the file is out of date.

What the author writes wins. A value found this way changes how much work an app does. It never changes the size or place of a row that has been laid out. An estimate also stands for the rows that have not been, so it moves the scroll extent until they are measured, as an authored one does.

This RFC uses the first two. It does not use the fourth: the first already covers most lists, and only four apps have authored tests that could serve as a recorded run.

## D2. Derive a row's estimate

When a vertical `list virtualized=true` has no `estimated-item-height`, lowering reads the root element of its row template, with that element's class rows applied. The estimate is its literal `height`, no more than its literal `max-height` and no less than its literal `min-height`, which is how CSS combines them. A literal `min-height` alone is enough. The value is rounded to the 1/64 point that the size index counts in. With neither a `height` nor a `min-height`, nothing is written and the engine's 32 stands.

Lowering writes the value as the ordinary `estimatedItemHeight` property. The engine, the web and every host read it as an authored one, so no host changes.

- Padding, borders and margins are not added. A row's measured size replaces the estimate.
- A grouped list keeps its own estimate of 512. Its children are sections, and a section takes no height.
- A row list, whose axis is horizontal, still takes an authored `estimated-item-width`.
- A collection's window still needs a literal estimate, because the type checker requires one before lowering.

The 17 estimates in `apps/` that the compiler now derives to the same number are removed, and the guides stop asking for one where the row states its height.

## D3. Compile `exact-core-fetch` for speed

`toolchain/device/release.toml` compiles `exact-core-fetch` at level 3. It is the only crate added.

The others stay at "z", and each can be changed on its own if its price becomes worth paying:

- `exact-plan` would take 6 % off three of the Notes paths and under 2 % off each other path, for 49,152 B.
- `exact-scene` would take under 2 % off each path, for about 115,000 B.
- The crate that joins the engine to its product is `exact-apple-session` on Apple. Generic engine code is compiled there, so level 3 would take about 12 % off a press, a typed character and Back. They cost about 0.8, 0.15 and 0.3 million instructions. The price is 376,832 B. Only 22 KB of that is the session's own code, so a separate crate for the generic code would save little of it.

## D4. Read the bounds from the recipe that ships

`core-cost-deciding-hourly` compiles its test with `--config toolchain/device/release.toml`, through the snapshot of `remap-rustc` that the Apple tool publishes for every device build, and the row's paths include `toolchain/device`. Each bound is set again to 5 % above its reading under that recipe, as LLP 1190 C9.1 sets them. The growth laws do not change. The readings are up to 21 % above those recorded for the workspace's profile. An installed app already pays that difference. The test refuses to run when the recipe did not compile it, since the new bounds would hide a slower path in a faster build.

This is what keeps D3 true. When hot code moves to a crate that the recipe compiles for size, a bound fails and names the operation. No crate list has to be reviewed by hand, and no profile has to be stored or kept current.

The row reads the engine crates as the recipe compiles them. In the test, `exact-core-cost` takes the place of the crate that joins the engine to its product, at the same level "z". The test links the prebuilt standard library, which is compiled at level 3 as a release compiles its own. The host and its views are not in the readings.

It adds no check. One hourly row measures the recipe people install instead of one that nobody does.

## D5. One sort for every element type

The standard library compiles its sort again for every element type and comparison, at 2 to 12 KB each. `apps/notes` linked 210,880 B of these copies for 65 element types, most of them on paths that sort a few rows. The engine, the layout and the plan sort through `kernel/sort` instead. `exact-core` depends on no crate, so it compiles the same file as a module. The sort has one body, which reaches the elements through an indirect call, and adds two short functions for each type. `collect` into an ordered map or set sorts too, so where the entries are few, `small_map` and `small_set` insert them.

A map or set built directly by insertion needs no sort. Nested row writes,
sibling positions and scene entry keys use that path so that each iterator
does not bring its own sort into the product.

The sort is stable. It inserts up to 16 elements in place. On longer slices it reverses a strictly decreasing run at the start, then fixes adjacent inversions in place. It makes one longer insertion if that finishes the sort, and otherwise merges the remaining runs. The work before the merge is linear. Only the merge allocates, once at three words per element. On 100 rows, an adjacent swap in the middle takes 100 comparisons and a reversal takes 99 (`kernel/sort/tests/order.rs`).

For an iPhone, `apps/notes` goes from 4,650,192 B to 4,469,968 B, and a fixed text from 764,568 B to 731,800 B. Over the 108 readings of D4 the instructions rise by 0.21 % on average and by 1.19 % at most, and every bound holds without a change.

Use the standard sort where a measured path needs it. `route/src/project.rs` and `scene/src/snapshot_fast.rs` do: their tests limit allocations, and the standard unstable sort makes none. A standard library built for size also has a small sort, but it needs a nightly compiler (LLP 1177.002).

## D6. Copy fewer functions into their callers

`toolchain/device/release.toml` sets `-inlinehint-threshold=100`. LLVM copies a function marked `#[inline]` into its caller while its estimated cost is under a threshold, 325 by default. Thresholds of 50 and 25 give the same size as 100.

With `exact-layout-flex` at level "s", which D7 replaces, the setting takes 60,450 B from `apps/notes` for an iPhone. The instructions of D4 rise by 0.03 % on average and by 2.7 % at most, on a repeated list reply. The recipe also builds the Mac releases and, on Android, the fixed-text release and the library that draws surfaces. If a later LLVM drops the option, the build stops with an unknown argument.

These settings are not taken:

- `exact-layout-block` at "s" doubles the longest step of a paragraph's layout, from 137,000 to 276,000 instructions, for about 20,000 B.
- `exact-layout` at "s" passes four more bounds, for 23,634 B.
- `exact-core-regions` and `exact-core-eval` at "s" pass 29 more bounds, for 32,879 B.

The readings of D4 lay out few paragraphs. A change to a layout crate's level is also measured by `bounded_runs` in `exact-layout-block`, run with this recipe.

## D7. Compile layout for speed

`exact-layout-flex` and `exact-layout-grid` compile at level 3, as `exact-layout` and `exact-layout-block` do. Layout runs on each first frame, resize and edit, and its speed was chosen over the size of the shipped code (2026-12-30).

Retired instructions of a layout by this recipe, with both crates at level 3 against flex at "s" and grid at "z", on the benchmark trees (x86-64, with the engine's own text leaf and stored text widths). No tree needs more:

| | Median | Mean |
|---|---:|---:|
| First layout | −9.4 % | −11.1 % |
| Resize | −10.4 % | −10.8 % |
| Text edit | −6.9 % | −7.1 % |
| Text edit and resize in turn | −7.0 % | −8.0 % |

In the iPhone archives of `apple/ledger.toml`, flex grows by 41,604 to 44,416 B and grid by 85,636 B. `exact-layout` shrinks by 5,136 to 7,736 B. The code of a product grows by about 35 KB, and that of Notebook, the only one with grid, by 123 KB. The fixed-text Android release links neither crate and keeps its size.

## D8. Build the plan reader for speed on large iOS binding tables

An iOS release with generated Core links and at least 65,536 binding rows builds `exact-plan` at level 3. This uses the row threshold for reusing validation on large flat tables as a proxy for launch work. Padding the code pool alone cannot select it. Smaller plans keep `z`. Compiling every reader at level 3 grows the Hello device executable from 682,024 to 698,408 bytes, above its 688,128-byte limit.

A release probe opened a mapped 53,095,142-byte plan with 666,197 flat bindings, booted Core and checked the first text. Each of 20 pairs started fresh processes in alternating order after warmup. On the iPhone 17 Pro simulator with iOS 27.0, the median time from process start to the first display target for a label fell from 511.5 to 491.3 ms. Level 3 won 16 pairs. The executable shrank by 72,160 bytes. On an M5 Ultra the same Core call retired 4.18 and 3.75 billion instructions respectively. The probe uses dynamic iOS links and omits the worker and full window layout. The Notes, Shop and Apple Tabs plans showed no consistent launch gain across the two hosts.

## D9. Compile text for speed

`exact-text` compiles at level 3. It finds the words and the glyphs of a text and breaks its lines, in an app whose engine does that and not Apple's own text. Every app with the uniform renderer is one.

Retired instructions of the engine for a scroll of 300 points, by this recipe on an M5 Pro, from the host's report to the measured rows:

| | At "z" | At level 3 |
|---|---:|---:|
| 20,000 paragraphs of 360 letters | 2.95 M | 2.75 M |
| A document of 3 MB, drawn by a Markdown reader | 13.64 M | 12.40 M |
| 20,000 rows with two words each | 3.69 M | 3.70 M |

For an iPhone, an app with one list of paragraphs and the uniform renderer grows from 12,741,656 to 12,807,192 B, 75,808 B of it in `exact-text`. `apps/apple-list`, which has Apple's own text, keeps its 5,328,752 B. A Markdown reader for the Mac grows by 82,080 B.

`harfrust`, `read-fonts` and `exact-scene` at level 3 take at most another 0.4 % off these. `exact-scene` also takes 14 % off a revision of the document, 0.3 M, for about 0.7 MB, and stays at "z".

## Not proposed

- **A stored compiler profile.** Against D3 it gained less on a reply (1.06 against 1.11 times the speed), 3 to 5 % more on the other three workloads, and cost more code. It would need a training run, a file of 235 KB or more, and a rule for when it is out of date.
- **An allocator for each app.** LLP 1172.006 §5 rejects compiling Exact for each app. The evidence above gives no reason to change that.
- **Recorded row heights.** They would serve the four lists whose height depends on content. An author's estimate serves those now.
- **An estimate learned from measured rows at run time.** The size index could use the mean of the measured rows for the others. The scroll extent would then move as a person scrolls, so it needs a design of its own.
