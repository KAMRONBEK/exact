// Lines without an authored height.
extension MultilineLineHeightMain {
  static func naturalHeights() {
    let heading = "Landmarks"
    for size: Float in [17, 33] {
      let font = UIFont.systemFont(ofSize: CGFloat(size))
      for text in [
        heading, "A🧩Z", "Guest Anderson photographs extraordinary mountains near Yosemite",
      ] {
        let label = UILabel()
        label.numberOfLines = 0
        label.attributedText = NSAttributedString(string: text, attributes: [.font: font])
        for width: Float in [137, 2200] {
          let fit = label.sizeThatFits(
            CGSize(width: CGFloat(width), height: .greatestFiniteMagnitude))
          let measured = measure(text, fontSize: size, lineHeight: nil, width: width)
          check(
            measured.height == Float(fit.height),
            "natural height \(text) size \(size) width \(width) measured \(measured.height) native \(fit.height)"
          )
        }
      }
    }

    // Reuse the same request across display changes, including a return to the first screen.
    let font = UIFont.systemFont(ofSize: 17)
    let raw = (heading as NSString).size(withAttributes: [.font: font]).height
    for scale: CGFloat in [3, 2, 1, 3] {
      UITraitCollection(displayScale: scale).performAsCurrent {
        let measured = measure(heading, fontSize: 17, lineHeight: nil, width: 2200)
        check(
          measured.height == Float(ceil(raw * scale) / scale), "natural height at scale \(scale)")
      }
    }
  }
}
