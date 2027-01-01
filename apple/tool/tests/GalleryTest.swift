import Foundation
import Photos
import Synchronization

@MainActor protocol ExactModule {}
struct CallContext {}
struct LocalGallery_SaveImageArgs { let path: String }

let root = URL(fileURLWithPath: "/var/tmp/\(UUID().uuidString)")
func NSHomeDirectory() -> String { root.path }

@MainActor final class PHPhotoLibrary {
  static let library = PHPhotoLibrary()
  var allowed = false
  var writes = [Data]()
  var fail = false
  var requests = 0

  static func shared() -> PHPhotoLibrary { library }
  static func authorizationStatus(for level: PHAccessLevel) -> PHAuthorizationStatus {
    precondition(level == .addOnly)
    return library.allowed ? .authorized : .denied
  }
  static func requestAuthorization(for level: PHAccessLevel) async -> PHAuthorizationStatus {
    library.requests += 1
    return authorizationStatus(for: level)
  }
  /// Photos runs the changes on a queue of its own.
  nonisolated func performChanges(_ changes: @escaping () -> Void) async throws {
    if await fail { throw CocoaError(.fileWriteUnknown) }
    nonisolated(unsafe) let changes = changes
    let added = await withCheckedContinuation { done in
      DispatchQueue(label: "photos").async {
        changes()
        done.resume(returning: PHAssetCreationRequest.added.withLock { $0 })
      }
    }
    await MainActor.run { writes = added }
  }
}

struct PHAssetCreationRequest {
  static let added = Mutex([Data]())
  static func forAsset() -> Self { Self() }
  func addResource(
    with type: PHAssetResourceType, data: Data, options: PHAssetResourceCreationOptions?
  ) {
    precondition(type == .photo)
    Self.added.withLock { $0.append(data) }
  }
}

@main enum GalleryTest {
  static func main() async throws {
    let files = FileManager.default
    let folder = root.appendingPathComponent("Library/Application Support/data")
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? files.removeItem(at: root) }
    let png = Data(
      base64Encoded:
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
    )!
    let original = folder.appendingPathComponent("edit.png")
    try png.write(to: original)
    try png.write(to: folder.deletingLastPathComponent().appendingPathComponent("outside"))
    try files.createSymbolicLink(
      at: folder.appendingPathComponent("link"), withDestinationURL: original)
    try Data([1]).write(to: folder.appendingPathComponent("bad"))
    var corrupt = png
    corrupt[37] ^= 255  // Damage the IDAT chunk name.
    try corrupt.write(to: folder.appendingPathComponent("corrupt"))
    let large = folder.appendingPathComponent("large")
    try png.write(to: large)
    let handle = try FileHandle(forWritingTo: large)
    try handle.truncate(atOffset: 32 * 1024 * 1024 + 1)
    try handle.close()
    let module = GalleryModule()
    let library = PHPhotoLibrary.library
    func check(_ path: String, _ expected: String) async throws {
      let actual = try await module.saveImage(
        context: CallContext(), args: .init(path: "app:/" + path))
      precondition(actual == expected, "\(path) returned \(actual), expected \(expected)")
    }
    try await check("data/edit.png", "refused")
    library.allowed = true
    for name in [
      "outside", "data/../data/edit.png", "data/link", "data/bad", "data/large", "data/corrupt",
    ] {
      try await check(name, "failed")
    }
    precondition(library.requests == 1 && library.writes.isEmpty)
    library.fail = true
    try await check("data/edit.png", "failed")
    precondition(library.writes.isEmpty)
    library.fail = false
    try await check("data/edit.png", "saved")
    let unchanged = try Data(contentsOf: original)
    precondition(unchanged == png && library.writes == [png])
  }
}
