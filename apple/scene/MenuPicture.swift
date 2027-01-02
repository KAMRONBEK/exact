import Foundation
import ImageIO

let menuPicturesLinked = true

@inline(__always) private func releaseIcon(_: some AnyObject, _: String) throws -> Data? { nil }

/// Menus ask for their rows synchronously. Keep only small thumbnails, shared by repeated
/// rows and by subsequent openings on the same host.
private final class MenuPictures: NSCache<NSString, CGImage> {}

func menuPicture(_ owner: AnyObject, _ name: String, pixels: CGFloat) -> CGImage? {
  guard name.hasPrefix("assets/"), !name.contains("%"), !name.contains("\\"),
    !name.split(separator: "/", omittingEmptySubsequences: false).contains(where: {
      $0.isEmpty || $0 == "." || $0 == ".."
    })
  else { return nil }
  let key = unsafeBitCast(MenuPictures.self, to: UnsafeRawPointer.self)
  let cache: MenuPictures
  if let stored = objc_getAssociatedObject(owner, key) as? MenuPictures {
    cache = stored
  } else {
    cache = MenuPictures()
    cache.countLimit = 64
    objc_setAssociatedObject(owner, key, cache, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  let id = "\(pixels):\(name)" as NSString
  if let image = cache.object(forKey: id) { return image }
  func source() throws -> CGImageSource? {
    if let bytes = try releaseIcon(owner, name) { return ImagePixels.source(bytes) }
    if name.suffix(4).lowercased() == ".svg" {
      for suffix in [".3x.png", ".png"] {
        if let file = Bundle.main.url(
          forResource: "ExactImages/\(name)\(suffix)", withExtension: nil)
        {
          return CGImageSourceCreateWithURL(file as CFURL, nil)
        }
      }
    }
    guard let file = Bundle.main.url(forResource: name, withExtension: nil) else { return nil }
    return CGImageSourceCreateWithURL(file as CFURL, nil)
  }
  guard
    let image = try? ImagePixels.decode(
      source(), pixels: CGSize(width: pixels, height: pixels), fit: 2
    ).0
  else { return nil }
  cache.setObject(image, forKey: id)
  return image
}
