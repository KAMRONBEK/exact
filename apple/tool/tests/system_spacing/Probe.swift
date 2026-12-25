// Prints what SwiftUI puts between views, and the height of the text: a line for each text style,
// or for each size of plain system text, at each text size and display scale.
import SwiftUI

let styles: [(String, Font)] = [
  ("large-title", .largeTitle), ("title1", .title), ("title2", .title2), ("title3", .title3),
  ("headline", .headline), ("subheadline", .subheadline), ("body", .body), ("callout", .callout),
  ("footnote", .footnote), ("caption1", .caption), ("caption2", .caption2),
]
let sizes: [CGFloat] = [8, 11, 14, 19, 27, 40, 60]
let fonts = styles + sizes.map { ("\(Int($0))", Font.system(size: $0)) }

struct Probe: Layout {
  let label: String

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    let box = subviews[0].spacing
    let down = { (a: ViewSpacing, b: ViewSpacing) in Double(a.distance(to: b, along: .vertical)) }
    let across = Double(box.distance(to: box, along: .horizontal))
    print(label, "box", down(box, box), across, 0.0, 0.0)
    for (view, font) in zip(subviews.dropFirst(), fonts) {
      let text = view.spacing
      let height = Double(view.sizeThatFits(.unspecified).height)
      let below = down(subviews[1].spacing, text)
      print(label, font.0, down(box, text), down(text, box), below, height)
    }
    return .zero
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {}
}

@MainActor func width(_ view: some View) -> Double {
  #if os(macOS)
    return Double(NSHostingView(rootView: view).fittingSize.width)
  #else
    return Double(
      UIHostingController(rootView: view).sizeThatFits(in: .init(width: 500, height: 500)).width)
  #endif
}

@main @MainActor struct Main {
  static func main() {
    #if os(macOS)
      _ = NSApplication.shared
      let (categories, scales) = ([DynamicTypeSize.large], [1, 2])
    #else
      let (categories, scales) = (DynamicTypeSize.allCases, [1, 2, 3])
    #endif
    for (index, category) in categories.enumerated() {
      for scale in scales {
        let probe = Probe(label: "\(index) \(scale)") {
          Rectangle()
          ForEach(0..<fonts.count, id: \.self) { Text("Ag").font(fonts[$0].1) }
        }
        _ = width(probe.dynamicTypeSize(category).environment(\.displayScale, CGFloat(scale)))
      }
      let padded = Color.red.frame(width: 50, height: 50).padding().dynamicTypeSize(category)
      print(index, 1, "padding", (width(padded) - 50) / 2, 0.0, 0.0, 0.0)
    }
  }
}
