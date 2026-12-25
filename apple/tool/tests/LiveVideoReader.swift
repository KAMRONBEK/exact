import Foundation

@main
struct LiveVideoReader {
  static func main() throws {
    // A comment and a thumbnail precede two scans with stuffing, restart, fill and DNL. A Huffman
    // table and a restart interval stand between the scans, as in a progressive JPEG.
    let image = Data([
      0xff, 0xd8, 0xff, 0xfe, 0, 3, 42, 0xff, 0xe1, 0, 6, 0xff, 0xd8, 0xff, 0xd9,
      0xff, 0xda, 0, 2, 42, 0xff, 0, 0xff, 0xd0, 0xff, 0xff, 0xd7, 0xff, 0xdc, 0, 4, 0, 1,
      0xff, 0xc4, 0, 20, 0x10, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5,
      0xff, 0xdd, 0, 4, 0, 1, 0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 42, 0xff, 0xd9,
    ])
    let pair = image + image
    for split in 0...pair.count {
      var reader = FrameReader(jpeg: true)
      var images: [Data] = []
      try reader.append(pair.prefix(split)) { images.append($0.bytes) }
      try reader.append(pair.dropFirst(split)) { images.append($0.bytes) }
      precondition(images == [image, image], "Truncated JPEG at split \(split)")
    }

    let nextPart = Data("--frame\r\nContent-Type: image/jpeg\r\n\r\n".utf8) + image
    let oversized = Data([0xff, 0xd8]) + Data(count: (8 << 20) - 3) + Data([0xff, 0xd9])
    let cut = [0xc4, 0xda, 0xdb, 0xdc, 0xdd, 0xe1].map { (marker: UInt8) in
      image.dropLast(2) + Data([0xff, marker]) + nextPart
    }
    for invalid in [image.dropLast(2) + Data([0xff, 0xd8, 0xff, 0xe0]), oversized] + cut {
      var reader = FrameReader(jpeg: true)
      do {
        try reader.append(invalid) { _ in preconditionFailure("Emitted a malformed JPEG") }
        preconditionFailure("Accepted a malformed JPEG")
      } catch VideoFailure.malformed {}
    }
  }
}
