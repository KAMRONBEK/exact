import ExactAppModules
import ExactModules
import Foundation
import ImageIO
import Photos
import UniformTypeIdentifiers

final class GalleryModule: ExactModule {
  func saveImage(context: CallContext, args: LocalGallery_SaveImageArgs) async throws -> String {
    let path = args.path
    let data = await Task.detached { () -> Data? in
      guard path.hasPrefix("app:/data/"), !path.utf8.contains(0),
        !path.utf8.contains(UInt8(ascii: "%")), !path.utf8.contains(UInt8(ascii: "\\")),
        path.utf8.split(separator: UInt8(ascii: "/"), omittingEmptySubsequences: false).allSatisfy({
          !$0.isEmpty && !$0.elementsEqual(".".utf8) && !$0.elementsEqual("..".utf8)
        })
      else { return nil }
      guard let base = realpath(NSHomeDirectory(), nil) else { return nil }
      let home = String(cString: base)
      free(base)
      let file = home + "/Library/Application Support/" + path.dropFirst("app:/".count)
      let fd = open(file, O_RDONLY | O_CLOEXEC | O_NONBLOCK | O_NOFOLLOW_ANY)
      guard fd >= 0 else { return nil }
      let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
      var info = stat()
      guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
        (1...32 * 1024 * 1024).contains(info.st_size),
        let data = try? handle.read(upToCount: Int(info.st_size)), data.count == info.st_size
      else { return nil }
      guard let source = CGImageSourceCreateWithData(data as CFData, nil),
        let type = CGImageSourceGetType(source),
        [UTType.jpeg.identifier, UTType.png.identifier].contains(type as String),
        CGImageSourceCreateThumbnailAtIndex(
          source, 0,
          [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceThumbnailMaxPixelSize: 1,
            kCGImageSourceShouldCacheImmediately: true,
          ] as CFDictionary) != nil,
        CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete
      else { return nil }
      return data
    }.value
    guard let data else { return "failed" }
    try Task.checkCancellation()
    guard await PHPhotoLibrary.requestAuthorization(for: .addOnly) == .authorized else {
      return "refused"
    }
    try Task.checkCancellation()
    do {
      // Photos runs this off the main actor.
      try await PHPhotoLibrary.shared().performChanges { @Sendable in
        PHAssetCreationRequest.forAsset().addResource(with: .photo, data: data, options: nil)
      }
      return "saved"
    } catch {
      return PHPhotoLibrary.authorizationStatus(for: .addOnly) == .authorized ? "failed" : "refused"
    }
  }
}
