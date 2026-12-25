# Two Apple text measurers give a wrong min-content width

**Status** Closed · 2026-12-24

**Resolution** Every Apple measurer takes this width from `fittingWidth` (`apple/swift/FittingWidth.swift`).
`apple/tests/coretext_single_line_cache.rs` holds the measurers of iOS and macOS, on and off the main
thread, to one table of labels. A definite width of 0 still counts as unbounded in the worker.

**Systems** Apple hosts (`apple/worker/CoreTextMeasure.swift`, `host/macos/swift/Text.swift`)

**Related** LLP 1250.001, LLP 1252 D4, LLP 1186

Found by reading the source. Nothing was run, because it needs a Mac.

A text's min-content width is that of its longest word (CSS Sizing 3 §5.1). It is the least width of a
text in a flex row, so a wrong one shows in ordinary rows. Rust asks for it as a width of -0, to tell
it from a definite 0 (`fill_styled` in `apple/src/text.rs`). UIKit's measurer on the main thread tests
the sign (`fittingWidth` in `apple/swift/TextMeasurement.swift`). Two others do not:

| Measurer | Line | Answer | In a row that is too narrow |
|---|---|---|---|
| The engine worker, on iOS and macOS | `CoreTextMeasure.swift:183`: `offer == 0 ? .infinity : offer` | the width of the whole text | the text does not shrink, and the row overflows |
| macOS on the main thread | `Text.swift:519`: `max(1, width)`, then `min(maxW, maxLineW)` | 1pt | the text can shrink to 1pt |

A definite width of 0 also reaches the worker as infinite, and gives a text one line where it has one
for each word.

## Where the worker runs

- **iOS** (`worker_engine_enabled` in `apple/tool/src/build/row_raster.rs`): by default in release builds
  for a device, for an app with styled text and recycled rows, measured buttons, or transforms on a
  clock. Text fields, Tier 2 text, `ibex` calls, worlds, a window host and some native hints turn it off.
  `EXACT_APPLE_WORKER` or `/apple/workerEngine` in `app.json` overrides the default.
- **macOS** (`s.worker_engine` in `host/macos/src/select.rs`): by default in release builds that scroll and
  have a virtual list or a workspace. `/workerEngine` in the configuration turns it off.

A development build and a simulator use the main thread, so the iOS fault does not show there.

## Proof on a Mac

Add this to the end of `checkLabelMeasurements` in `host/macos/tests/mail/WeightsWindow.swift`:

```swift
let words = Array("Several words".utf8)
var word = ExactSceneMeasureRun()
word.style.size = 13
word.style.weight = 400
word.text_count = UInt32(words.count)
var plain = ExactSceneMeasureParagraph()
let longest = NSAttributedString(string: "Several", attributes: [.font: font]).size().width
words.withUnsafeBufferPointer { buffer in
  withUnsafePointer(to: &word) { r in
    #if TEST_WORKER_ENGINE
      let least = worker.measure(.init(start: r, count: 1), plain, buffer, -0.0)
    #else
      var least = ExactSceneMetrics()
      measureStyledTextMac(r, 1, &plain, buffer.baseAddress, buffer.count, -0.0, &least)
    #endif
    precondition(abs(CGFloat(least.width) - longest) <= 1, "min-content \(least.width), not \(longest)")
  }
}
```

Then run both measurers:

```sh
cargo test -p exact-macos --test appkit_hardware system_label_widths -- --ignored
```

Both tests should fail with "min-content". `fittingWidth` gives the right width, and both measurers could
use it. `overflow-wrap: anywhere` must keep the small one (CSS Text 3 §5.5).
