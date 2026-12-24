// Lines of a font with a gap. Arial has one. The system fonts have none.
private func gapFont(_ family: UInt32, _ size: CGFloat) -> UIFont {
  family < 8
    ? .systemFont(ofSize: size)
    : UIFont(name: family == 8 ? "ArialMT" : "Arial-BoldMT", size: size)!
}
func resolveCustomMeasureFontHook(
  _: StyledTextMeasurer, _ family: UInt32, _ size: CGFloat, _: UInt32, _: UInt32
) -> UIFont? { gapFont(family, size) }
func resolveWorkerCustomFontHook(
  _: WorkerCoreTextMeasurer, _ family: UInt32, _ size: CGFloat, _: UInt32, _: UInt32
) -> CTFont? { family < 8 ? nil : gapFont(family, size) as CTFont }

func drawsItsOwnText(_: UIView) -> Bool { false }

struct GapRun {
  let text: String
  var family: UInt32 = 8
  var size: Float = 64
}
@MainActor var gapRuns: [GapRun] = []
// Build the label's paragraph as the inline host does.
@MainActor func inlineParagraph(
  _: SessionView, _: UInt32, _ label: UILabel?, _ height: CGFloat?,
  _ direction: NSWritingDirection, _ hyphenate: Bool, _ white: UInt32
) -> NSAttributedString? {
  guard gapRuns.count > 1, let label else { return nil }
  let content = NSMutableAttributedString()
  for run in gapRuns {
    content.append(
      NSAttributedString(
        string: run.text,
        attributes: lineAttributes(
          gapFont(run.family, CGFloat(run.size)), height, .natural, label.lineBreakMode, 0,
          direction)))
  }
  return paragraphText(content, white)
}

extension MultilineLineHeightMain {
  static func gapMeasure(
    _ runs: [GapRun], _ paragraph: ExactSceneMeasureParagraph, height: Float? = nil,
    worker: Bool = false
  ) -> ExactSceneMetrics {
    var arena: [UInt8] = []
    let records = runs.map { run in
      defer { arena += Array(run.text.utf8) }
      return ExactSceneMeasureRun(
        style: ExactSceneResolvedStyle(size: run.size, family: run.family),
        text_offset: UInt32(arena.count), text_count: UInt32(run.text.utf8.count))
    }
    var (p, out) = (paragraph, ExactSceneMetrics())
    p.strut = records[0].style
    if let height { (p.strut.line_height_set, p.strut.line_height) = (1, height) }
    records.withUnsafeBufferPointer { runs in
      arena.withUnsafeBufferPointer { bytes in
        if worker {
          out = WorkerCoreTextMeasurer().measure(runs, p, bytes, 80)
        } else {
          measureStyledText(
            runs.baseAddress, runs.count, &p, bytes.baseAddress, bytes.count, 80, &out)
        }
      }
    }
    return out
  }

  static func lineGaps() {
    let scale = UIScreen.main.scale
    let font = gapFont(8, 64)
    let gap = font.leading.rounded()
    let line = font.ascender.rounded() - font.descender.rounded() + gap
    let first = font.ascender.rounded() + floor(gap / 2)
    check(gap > 1, "the fixture needs a line gap")

    let view = SessionView()
    let label = TypographyLabel()
    (label.font, label.textColor) = (font, .black)
    let word = GapRun(text: "H")
    let words = [GapRun(text: "H "), GapRun(text: "H ", family: 9), word]
    let small = GapRun(text: " ", family: 0, size: 40)
    for (runs, clamp, lines): ([GapRun], UInt32, Int) in [
      ([word], 0, 1), ([GapRun(text: "H H H")], 0, 3), ([GapRun(text: "H H H")], 2, 2),
      (words, 0, 3), (words, 2, 2), ([GapRun(text: "H "), word, small], 0, 2),
    ] {
      let name = "\(runs.map(\.text)) clamped to \(clamp)"
      var p = ExactSceneMeasureParagraph()
      p.clamp = clamp
      let m = gapMeasure(runs, p)
      check(
        m.height == Float(line) * Float(lines) && m.baseline == Float(first),
        "line gap over \(name) measured \(m.height) at \(m.baseline)")
      // The worker measures inline runs before white space collapses.
      if runs.last!.text != " " {
        let off = gapMeasure(runs, p, worker: true)
        check(
          off.height == m.height && off.baseline == m.baseline,
          "worker line gap over \(name) measured \(off.height) at \(off.baseline)")
      }

      gapRuns = runs
      view.snapshot!.style.clamp = clamp
      view.applyTypography(label, 1, text: runs[0].text)
      label.bounds = CGRect(x: 0, y: 0, width: 80, height: CGFloat(m.height))
      let last = first + CGFloat(lines - 1) * line
      let (ink, expected) = (inkEdge(label, scale), inkEdge(label, scale, baseline: last))
      check(expected > 0 && ink == expected, "line gap drew \(name) at \(ink), not \(expected)")

      p.trim = SceneKernelTextBoxTrim.trimend.rawValue
      p.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
      check(gapMeasure(runs, p).height == Float(last), "line gap below the trimmed edge of \(name)")
    }

    // An authored height fixes every line of the runs, on and off the main thread.
    for height: Float in [48, 120] {
      let (on, off) = (
        gapMeasure(words, ExactSceneMeasureParagraph(), height: height),
        gapMeasure(words, ExactSceneMeasureParagraph(), height: height, worker: true)
      )
      check(
        on.height == 3 * height && off.height == on.height && off.baseline == on.baseline,
        "worker line height \(height) measured \(off.height) at \(off.baseline), label \(on)")
    }

    // Without a common line, keep the height UILabel gives the runs.
    let mixed = [word, GapRun(text: "H", family: 0, size: 40)]
    gapRuns = mixed
    view.snapshot!.style.clamp = 0
    let native = UILabel()
    native.numberOfLines = 0
    native.attributedText = inlineParagraph(view, 1, native, nil, .natural, false, 0)
    let fit = native.sizeThatFits(CGSize(width: 80, height: CGFloat.greatestFiniteMagnitude))
    let own = gapMeasure(mixed, ExactSceneMeasureParagraph())
    check(
      own.height == Float(ceil(fit.height * scale) / scale),
      "mixed line gap measured \(own.height), UILabel \(fit.height)")

    // Editors keep the lines of their controls.
    let area = UITextView()
    (area.font, area.text, area.textContainerInset) = (font, "H H H", .zero)
    area.textContainer.lineFragmentPadding = 0
    let editor = area.sizeThatFits(CGSize(width: 80, height: CGFloat.greatestFiniteMagnitude))
    var p = ExactSceneMeasureParagraph()
    p.field = 2
    let edited = gapMeasure([GapRun(text: "H H H")], p)
    check(
      edited.height == Float(editor.height) && editor.height < 3 * line,
      "text area measured \(edited.height), UITextView \(editor.height)")
    p.field = 1
    let single = gapMeasure([word], p)
    #if NATIVE_HINTS
      let input = UITextField()
      (input.font, input.text) = (font, "H")
      let control = input.intrinsicContentSize.height
    #else
      let control = ceil(font.lineHeight * scale) / scale
    #endif
    check(
      single.height == Float(control) && control < line,
      "input measured \(single.height), its control \(control)")

    let worker = WorkerCoreTextMeasurer()
    let faults =
      narrowestWidthFaults("main thread") { runs, p, bytes, offer in
        var (p, out) = (p, ExactSceneMetrics())
        measureStyledText(
          runs.baseAddress, runs.count, &p, bytes.baseAddress, bytes.count, offer, &out)
        return out
      } + narrowestWidthFaults("off-main", worker.measure)
    check(faults.isEmpty, faults.joined(separator: "\n"))
    print("LINE_GAP_PASSED")
    exit(0)
  }
}
