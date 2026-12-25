import Foundation
import ImageIO

struct MacImageOriginal {
  private var readFile: (() -> Data?)?

  mutating func source(_ files: ExactAppFiles, _ name: String) throws -> CGImageSource? {
    // Check the open descriptor before and after each read. Retain only the
    // identity from the first read, so a thumbnail need not keep the file bytes.
    var first: stat?
    func read() throws -> Data {
      try files.imageBytes(name) { file, size in
        var now = stat()
        guard fstat(file.fileDescriptor, &now) == 0 else { throw CocoaError(.fileReadUnknown) }
        guard now.st_size == size else { throw CocoaError(.fileReadCorruptFile) }
        guard let old = first else {
          first = now
          return
        }
        guard old.st_dev == now.st_dev, old.st_ino == now.st_ino, old.st_size == now.st_size,
          old.st_ctimespec.tv_sec == now.st_ctimespec.tv_sec,
          old.st_ctimespec.tv_nsec == now.st_ctimespec.tv_nsec,
          old.st_mtimespec.tv_sec == now.st_mtimespec.tv_sec,
          old.st_mtimespec.tv_nsec == now.st_mtimespec.tv_nsec
        else { throw CocoaError(.fileReadCorruptFile) }
      }
    }
    let bytes = try read()
    readFile = { try? read() }
    return ImagePixels.source(bytes)
  }

  func read(_ name: String) -> Data? {
    if let readFile { return readFile() }
    var data: Data?
    _ = try? imageDataURL(name, limit: ImagePixels.encodedLimit) { data = $0 }
    return data
  }
}

extension SceneImageView: ExactImageSource {}
