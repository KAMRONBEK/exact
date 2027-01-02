import UIKit

@inline(__always) func isImageSceneKind(_ kind: UInt32) -> Bool {
  kind == SceneKind.image.rawValue
}

@MainActor
func menuSymbol(_ host: SessionView, _ scene: Snapshot, _ id: UInt32, render: Bool)
  -> (key: String?, image: UIImage?, alternative: String)
{
  for node in scene.children(id) {
    guard let row: ExactSceneImageSource = scene.row(node, .imagesource) else { continue }
    let state = (scene.row(node, .authored) as ExactSceneAuthored?)?.state ?? 0
    guard state & SceneState.displayNone == 0 else { continue }
    let alt = state & SceneState.hidden == 0 ? menuTitle(scene, node) : ""
    let source = host.currentImageSource(scene, node)
    if row.kind == 1 {
      guard menuPicturesLinked else { return (nil, nil, "") }
      let traits = host.traitCollection
      let scale = max(1, traits.displayScale)
      let key =
        "picture \(source.utf8.count):\(source) \(traits.userInterfaceStyle.rawValue) \(scale) \(alt)"
      guard render, let cg = menuPicture(host, source, pixels: 20 * scale) else {
        return (key, nil, alt)
      }
      let image = UIImage(
        cgImage: cg, scale: CGFloat(max(cg.width, cg.height)) / 20, orientation: .up)
      return (key, image.withRenderingMode(.alwaysOriginal), alt)
    }
    guard row.kind == 2 else { continue }
    let style: ExactSceneImageStyle? = scene.row(node, .imagestyle)
    let look = style.map { style in withUnsafeBytes(of: style) { [UInt8]($0) } } ?? []
    return ("\(source) \(look) \(alt)", render ? host.styledButtonSymbol(source, style) : nil, alt)
  }
  return (nil, nil, "")
}
