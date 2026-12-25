import UIKit

// The bar and region settings that the iOS 27.1 SDK declares.

@MainActor func barPolicy(_ page: UIViewController) -> [Int]? {
  guard #available(iOS 27.0, *) else { return nil }
  let bar = page.navigationItem.navigationBarMinimization
  return [bar.minimizationBehavior.rawValue, bar.safeAreaAdjustment.rawValue]
}

@MainActor func verticalBar(_ page: UIViewController, opening: Bool) -> [String: Any] {
  guard #available(iOS 27.1, *) else { return [:] }
  var reading: [String: Any] = [
    "verticalDisabled": page.preferredVerticalBarBehavior == .disabled,
    "compression": page.navigationItem.verticalBarCompressionBehavior.rawValue,
    "verticalEdge": page.traitCollection.verticalBarEdge.rawValue,
  ]
  if opening {
    // A phone without a vertical bar can keep automatic for every request.
    let reference = UINavigationItem()
    let choices: [UIVerticalBarCompressionBehavior] = [
      .automatic, .prefersBarItems, .prefersTabBar,
    ]
    reading["nativeCompression"] = choices.map {
      reference.verticalBarCompressionBehavior = $0
      return reference.verticalBarCompressionBehavior.rawValue
    }
  }
  return reading
}

@MainActor func regionActivity(_ owner: UIView?) -> [String] {
  guard #available(iOS 27.1, *), let owner else { return ["Unavailable"] }
  let kinds: [(UIView.ReservedRegion.Kind, String)] = [
    (.division, "division"), (.occlusion, "occlusion"),
  ]
  return kinds.flatMap { kind, name in
    owner.reservedRegions(kind: kind, options: .includeInactive).map {
      name + ($0.isActive ? " active" : " inactive")
    }
  }.sorted()
}
