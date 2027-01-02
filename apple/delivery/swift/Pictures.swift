// The view and its loader share the same delivery host association.
func deliveryOwner(_ owner: AnyObject) -> AnyObject {
  guard let view = owner as? SessionView else { return owner }
  return MainActor.assumeIsolated { view.imageLoader }
}

func releasePictureReader(_ loader: ImageLoader, _ source: String) -> (
  () throws -> (Data, CGFloat)?
)? {
  DeliveryHost.attached(to: loader)?.pictureReader(source)
}

func releaseIcon(_ owner: AnyObject, _ name: String) throws -> Data? {
  try DeliveryHost.attached(to: owner)?.pictureReader(name)?()?.0
}
