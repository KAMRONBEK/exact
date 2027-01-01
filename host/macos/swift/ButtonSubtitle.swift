/// Divides the two texts. The text of one title can hold a newline.
private let macLineBreak: Character = "\u{2029}"

/// The two texts that a native button stacks: its title and a subtitle under it.
@MainActor struct MacButtonStack {
  let title: String
  private let texts: [UInt32]

  init?(_ host: SessionView, _ snapshot: Snapshot, _ id: UInt32, _ spec: MacButtonFaceSpec?) {
    // The scene places the image of a button in a column above or below its texts.
    guard let spec, spec.imagePlacement == 3 || spec.imagePlacement == 4 else { return nil }
    texts = snapshot.subtree(snapshot.children(id)).filter {
      snapshot.node($0)?.kind == SceneKind.text.rawValue
        && !host.captionText(snapshot.text($0)).isEmpty
    }
    guard texts.count == 2 else { return nil }
    title = texts.map { host.captionText(snapshot.text($0)) }.joined(
      separator: String(macLineBreak))
  }

  /// A line without a colour of its own takes the one that AppKit picks for the bezel.
  func show(
    _ face: MacButtonFace, _ host: SessionView, _ snapshot: Snapshot, _ fonts: inout MacUpdateFonts
  ) {
    let cell = face.cell
    let paragraph = NSMutableParagraphStyle()
    paragraph.alignment = cell.alignment
    paragraph.lineBreakMode = cell.lineBreakMode
    let lines = NSMutableAttributedString()
    for (id, line) in zip(texts, title.split(separator: macLineBreak)) {
      var font = cell.font!
      if id == texts[1] {
        let style: ExactSceneTextStyle? = snapshot.row(id, .textstyle)
        // The size of AppKit's footnote style, which core measures too. A mini title is smaller.
        let size = snapshot.font(id) ?? (cell.controlSize == .mini ? 9 : 10)
        font = fonts.resolve(size: CGFloat(size), weight: style?.weight ?? 0, slant: 0, numeric: 0)
      }
      var attributes: [NSAttributedString.Key: Any] = [.font: font, .paragraphStyle: paragraph]
      let row: ExactSceneTextColour? = snapshot.row(id, .textcolour)
      if let ink = platformCaption(host, snapshot, row) {
        attributes[.foregroundColor] = macButtonInk(face, ink)
      }
      markLanguage(&attributes, snapshot, id)
      let text = id == texts[0] ? "\(line)\(macLineBreak)" : String(line)
      lines.append(NSAttributedString(string: text, attributes: attributes))
    }
    guard cell.attributedTitle != lines else { return }
    cell.usesSingleLineMode = false
    cell.attributedTitle = lines
    face.invalidateDisplay()
  }
}

typealias MacTitleCell = MacStackCell

/// AppKit leaves the second line out of a cell that is a point too short for both.
class MacStackCell: MacCaptionCell {
  override func drawTitle(
    _ title: NSAttributedString, withFrame frame: NSRect, in view: NSView
  ) -> NSRect {
    var frame = frame
    let size = title.size()
    if size.height > frame.height, title.string.contains(macLineBreak) {
      // Such a frame is also only as wide as the first line. Widen it from the edge it is at.
      let wider = max(0, min(size.width.rounded(.up), view.bounds.width - 12) - frame.width)
      let part: CGFloat = alignment == .left ? 0 : alignment == .right ? 1 : 0.5
      frame.origin.x -= wider * part
      frame.size.width += wider
      frame = frame.insetBy(dx: 0, dy: (frame.height - size.height) / 2)
    }
    return super.drawTitle(title, withFrame: frame, in: view)
  }
}

/// Only the flexible bezel grows with a second line.
func fitMacStack(_ cell: NSButtonCell) -> Bool {
  guard cell.title.contains(macLineBreak) else { return false }
  cell.bezelStyle = .flexiblePush
  return true
}

// An app with `lang` links the concrete overload.
@inline(__always) private func markLanguage<T>(_: inout T, _: Snapshot, _: UInt32) {}
