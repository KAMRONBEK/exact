// The view and its loader share the same delivery host association.
func deliveryOwner(_ owner: AnyObject) -> AnyObject {
  guard let view = owner as? SessionView else { return owner }
  return MainActor.assumeIsolated { view.imageLoader }
}

func releasePictureReader(_ loader: ImageLoader, _ source: String) -> (
  () throws -> (Data, CGFloat)?
)? {
  let parts = source.split(separator: "/").filter { $0 != "." }
  guard parts.first == "assets", parts.count > 1, !parts.contains(".."),
    let host = DeliveryHost.attached(to: loader)
  else { return nil }
  let name = parts.joined(separator: "/")
  return {
    if name.suffix(4).lowercased() == ".svg" {
      for (suffix, scale) in [(".3x.png", 3), (".png", 1)] {
        if let bytes = try host.picture("ExactImages/\(name)\(suffix)") {
          return (bytes, CGFloat(scale))
        }
      }
    }
    return try host.picture(name).map { ($0, 1) }
  }
}
