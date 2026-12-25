import UIKit

/// The key holds the symbol's name and the bytes of its style. Equal keys draw equal images.
@MainActor
func menuSymbol(_ host: SessionView, _ scene: Snapshot, _ id: UInt32, render: Bool)
  -> (key: String?, image: UIImage?)
{
  var ids = [id] + scene.children(id)
  guard let (node, source, style) = host.buttonSymbolEntry(scene, &ids),
    ((scene.row(node, .authored) as ExactSceneAuthored?)?.state ?? 0) & SceneState.displayNone == 0
  else { return (nil, nil) }
  let look = style.map { style in withUnsafeBytes(of: style) { [UInt8]($0) } } ?? []
  return ("\(source) \(look)", render ? host.styledButtonSymbol(source, style) : nil)
}
