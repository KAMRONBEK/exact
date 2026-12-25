import UIKit

private func alphaShadow(_ snapshot: Snapshot, _ id: UInt32) -> ShadowLayer? {
  guard snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil else { return nil }
  let wire = stringBytes {
    exact_snapshot_side_text(snapshot.raw, SceneTable.boxshadow.rawValue, UInt64(id), $0)
  }
  return ShadowWire.decode(wire)?.first(where: \.drop)
}

func shadowNeedsView(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  alphaShadow(snapshot, id) != nil
}

func castsTextShadow(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  alphaShadow(snapshot, id)?.glyph == true
}

func castsDropShadow(_ snapshot: Snapshot, _ id: UInt32) -> Bool {
  alphaShadow(snapshot, id)?.glyph == false
}

struct AlphaShadow {
  private weak var caster: CALayer?
  private var spec: ShadowLayer?

  mutating func update(_ layers: [ShadowLayer]) {
    spec = layers.first(where: \.drop)
  }

  @MainActor mutating func mount(_ view: UIView?) -> Bool {
    let next = spec == nil ? nil : view?.layer
    guard caster !== next else { return false }
    caster?.shadowOpacity = 0
    caster?.shadowColor = nil
    caster = next
    next?.shadowPath = nil
    return true
  }

  func paint(_ apply: (CALayer, ShadowLayer) -> Void) {
    if let caster, let spec { apply(caster, spec) }
  }
}
