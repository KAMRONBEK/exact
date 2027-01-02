import UIKit

func colour(_ colour: UIColor?, in view: UIView) -> [CGFloat] {
  guard let colour = colour else { return [] }
  var r: CGFloat = 0
  var g: CGFloat = 0
  var b: CGFloat = 0
  var a: CGFloat = 0
  guard colour.resolvedColor(with: view.traitCollection).getRed(&r, green: &g, blue: &b, alpha: &a)
  else { return [-1] }
  return [r, g, b, a]
}
func appearance(_ view: UIView) -> [String: Any] {
  let label = view as? UILabel
  let field = view as? UITextField
  let font = label?.font ?? field?.font
  let weight =
    (font?.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any])?[.weight]
    as? NSNumber
  return [
    "font": font.map { [$0.fontName, $0.pointSize, weight ?? 0] as [Any] } ?? [],
    "ink": colour(label?.textColor ?? field?.textColor, in: view),
    "background": colour(view.backgroundColor, in: view),
    "alpha": view.alpha, "opacity": view.layer.opacity, "isHidden": view.isHidden,
    "clips": view.clipsToBounds, "direction": view.effectiveUserInterfaceLayoutDirection.rawValue,
  ]
}
// Render the settled public content surface. Crop only visible bars. A hidden bar can keep its last frame.
func contentPixels(_ host: SessionView) -> Data {
  let top =
    host.navigation.values.filter { !$0.isNavigationBarHidden }.map {
      $0.navigationBar.convert($0.navigationBar.bounds, to: host).maxY
    }.max() ?? 0
  let area = CGRect(
    x: 0, y: max(0, top), width: host.bounds.width, height: max(1, host.bounds.height - max(0, top))
  )
  let format = UIGraphicsImageRendererFormat()
  format.scale = 1
  format.opaque = true
  format.preferredRange = .standard
  let image = UIGraphicsImageRenderer(size: area.size, format: format).image { context in
    (host.backgroundColor ?? host.superview?.backgroundColor ?? .systemBackground).setFill()
    context.fill(CGRect(origin: .zero, size: area.size))
    context.cgContext.translateBy(x: -area.minX, y: -area.minY)
    host.drawHierarchy(in: host.bounds, afterScreenUpdates: true)
  }
  return image.pngData()!
}
func renderingSeed(_ host: SessionView) {
  if host.seed == "zero-first-paint", host.snapshot?.header.revision == 1 {
    for layer in host.layers.values { layer.frame = .zero }
  }
  guard let label = host.views.keys.sorted().compactMap({ host.views[$0] as? UILabel }).first else {
    return
  }
  switch host.seed {
  case "field-keeps-enabled":
    for field in host.views.values.compactMap({ $0 as? UITextField }) { field.isEnabled = true }
  case "drops-joined-tail":
    for control in host.views.values.compactMap({ $0 as? UIControl }) {
      control.accessibilityLabel = control.accessibilityLabel?.components(separatedBy: " ").first
    }
  case "render-font-name": label.font = UIFont(name: "Courier", size: label.font.pointSize)!
  case "render-font-size": label.font = label.font.withSize(label.font.pointSize + 4)
  case "render-font-weight": label.font = .systemFont(ofSize: label.font.pointSize, weight: .bold)
  case "render-ink": label.textColor = .clear
  case "render-background": label.backgroundColor = .red
  case "render-alpha": label.alpha = 0.4
  case "render-opacity": label.layer.opacity = 0.4
  case "render-hidden": label.isHidden = true
  case "render-clips": label.clipsToBounds.toggle()
  case "render-pixels":
    let mark = CALayer()
    mark.frame = CGRect(x: 0, y: 0, width: 12, height: 12)
    mark.backgroundColor = UIColor.red.cgColor
    label.layer.addSublayer(mark)
  default: break
  }
}
func environment(_ facts: [String: Any], on host: SessionView) throws {
  if let size = facts["contentSize"] as? String {
    let category = UIContentSizeCategory(rawValue: size)
    guard #available(iOS 17.0, *) else {
      throw NSError(
        domain: "content-size fixture needs view trait overrides; run on iOS 17 or newer", code: 1)
    }
    host.traitOverrides.preferredContentSizeCategory = category
    host.font = Float(
      UIFont.preferredFont(forTextStyle: .body, compatibleWith: host.traitCollection).pointSize)
  }
  if let scheme = facts["scheme"] as? String {
    host.overrideUserInterfaceStyle = scheme == "dark" ? .dark : .light
  }
  if let direction = facts["direction"] as? String {
    host.semanticContentAttribute = direction == "rtl" ? .forceRightToLeft : .forceLeftToRight
  }
  if let width = facts["width"] as? NSNumber, let height = facts["height"] as? NSNumber {
    host.frame.size = CGSize(width: width.doubleValue, height: height.doubleValue)
  }
  host.setNeedsLayout()
  host.layoutIfNeeded()
}

// Independently rendered UIKit glyphs can differ by one channel level at an edge.
// Decode pixels rather than comparing PNG compression; all authored properties compare exactly.
func samePixels(_ left: Data, _ right: Data) -> Bool {
  guard let a = UIImage(data: left)?.cgImage, let b = UIImage(data: right)?.cgImage,
    a.width == b.width, a.height == b.height, a.bytesPerRow == b.bytesPerRow,
    a.bitsPerPixel == b.bitsPerPixel, a.bitsPerComponent == 8, b.bitsPerComponent == 8,
    let x = a.dataProvider?.data, let y = b.dataProvider?.data
  else { return false }
  let first = x as Data
  let second = y as Data
  return first.count == second.count
    && zip(first, second).allSatisfy { abs(Int($0) - Int($1)) <= 2 }
}
