import Foundation

/// The narrowest width of a label is its longest piece that cannot break. Every Apple text
/// measurer runs this table, on and off the main thread.
private struct NarrowestWidth {
  let name: String
  let runs: [String]
  /// The piece whose natural width is the answer.
  let piece: String
  let lines: Float
  var white = SceneKernelWhiteSpace.normal
  var clamp: UInt32 = 0
  var wrap: UInt32 = 0
}

private let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}"
private let narrowestWidths = [
  NarrowestWidth(name: "latin", runs: ["One two three four"], piece: "three", lines: 4),
  NarrowestWidth(
    name: "a word in two runs", runs: ["One two thr", "ee four"], piece: "three", lines: 4),
  NarrowestWidth(name: "Japanese without spaces", runs: ["日本語版"], piece: "日", lines: 4),
  NarrowestWidth(
    name: "a long word", runs: ["A pneumonoultramicroscopic hat"],
    piece: "pneumonoultramicroscopic", lines: 3),
  NarrowestWidth(name: "nowrap", runs: ["One two"], piece: "One two", lines: 1, white: .nowrap),
  NarrowestWidth(
    name: "a clamp that hides it", runs: ["One two three"], piece: "three", lines: 2, clamp: 2),
  NarrowestWidth(
    name: "a one-line clamp", runs: ["One two three"], piece: "three", lines: 1, clamp: 1),
  NarrowestWidth(name: "emoji", runs: ["a \(family)\(family) b"], piece: family, lines: 4),
  NarrowestWidth(
    name: "a soft hyphen", runs: ["extra\u{AD}ordinary cat"], piece: "ordinary", lines: 3),
  NarrowestWidth(
    name: "line feeds", runs: ["One two\nthree"], piece: "three", lines: 3, white: .preline),
  NarrowestWidth(name: "overflow-wrap anywhere", runs: ["wide"], piece: "w", lines: 4, wrap: 2),
  // The same word, so a cache must tell the wrapping modes apart.
  NarrowestWidth(name: "one word", runs: ["wide"], piece: "wide", lines: 1),
]

#if canImport(UIKit)
  // UIKit draws a hint after the slash of pre-wrapped text. AppKit breaks there.
  private let platformWidths = [
    NarrowestWidth(
      name: "a pre-wrapped path", runs: ["see src/main"], piece: "src/main", lines: 2,
      white: .prewrap)
  ]
#else
  private let platformWidths = [
    NarrowestWidth(
      name: "a pre-wrapped path", runs: ["see src/main"], piece: "main", lines: 3, white: .prewrap)
  ]
#endif

/// Measure the table and describe each wrong answer.
func narrowestWidthFaults(
  _ measurer: String,
  _ measure: (
    UnsafeBufferPointer<ExactSceneMeasureRun>, ExactSceneMeasureParagraph,
    UnsafeBufferPointer<UInt8>, Float
  ) -> ExactSceneMetrics
) -> [String] {
  let line: Float = 26
  return (narrowestWidths + platformWidths).compactMap { label in
    func ask(_ texts: [String], _ offer: Float) -> ExactSceneMetrics {
      var style = ExactSceneResolvedStyle()
      (style.size, style.weight) = (20, 400)
      (style.line_height_set, style.line_height) = (1, line)
      var arena: [UInt8] = []
      let runs = texts.map { text in
        var run = ExactSceneMeasureRun()
        (run.style, run.text_offset) = (style, UInt32(arena.count))
        arena += Array(text.utf8)
        run.text_count = UInt32(arena.count) - run.text_offset
        return run
      }
      var p = ExactSceneMeasureParagraph()
      (p.strut, p.whitespace, p.clamp, p.wrap) = (
        style, label.white.rawValue, label.clamp, label.wrap
      )
      return runs.withUnsafeBufferPointer { runs in
        arena.withUnsafeBufferPointer { measure(runs, p, $0, offer) }
      }
    }
    // Layout offers -0 for the narrowest width, and no bound to a label that never wraps.
    let narrowest: Float = label.white == .nowrap ? .infinity : -0.0
    let got = ask(label.runs, narrowest)
    let whole = ask(label.runs, .infinity)
    let again = ask(label.runs, narrowest)
    // The worker of iOS reports whole points.
    let want = ceil(ask([label.piece], .infinity).width)
    if ceil(got.width) == want && got.height == label.lines * line && again.width == got.width
      && (whole.width > got.width || label.lines == 1)
    {
      return nil
    }
    return "\(measurer): \(label.name) measured \(got.width)x\(got.height), then \(again.width), "
      + "not \(want)x\(label.lines * line) of \(whole.width)"
  }
}
