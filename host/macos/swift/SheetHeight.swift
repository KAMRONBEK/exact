// AppKit sheets have one resting height and no grabber. Use the first admitted
// height relative to the presenting content, including inside a route sheet.
enum MacSheetHeight {
  case automatic
  case fit
  case points(CGFloat)
  case share(CGFloat)

  init?(_ detents: String) {
    let first = detents.split(separator: " ", maxSplits: 1).first ?? ""
    switch first {
    case "": self = .automatic
    case "medium": self = .share(0.5)
    case "large": self = .share(1)
    case "fit-content": self = .fit
    default:
      let percent = first.hasSuffix("%")
      guard let value = Double(percent ? first.dropLast() : first), value.isFinite,
        value > 0, !percent || value <= 100
      else { return nil }
      self = percent ? .share(CGFloat(value / 100)) : .points(CGFloat(value))
    }
  }

  func resolve(content: CGFloat, available: CGFloat, clearance: CGFloat = 0) -> CGFloat {
    let height: CGFloat
    switch self {
    // The document has already limited this height. See `AppRoutePane.room`.
    case .automatic: return max(120, content > 0 ? content + clearance : 240)
    case .fit: height = content > 0 ? content + clearance : 240
    case .points(let points): height = points
    case .share(let fraction): height = available * fraction
    }
    return max(1, min(available, height))
  }
}
