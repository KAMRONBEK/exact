func macTemplateIcon(_ name: String, _ points: CGFloat, tint: NSColor? = nil) -> NSImage? { nil }

extension MacImageLoader {
  @MainActor static func checkAppFiles() throws {
    let manager = FileManager.default
    let directory = ProcessInfo.processInfo.environment["EXACT_IMAGE_TEST_DIR"]
    let parent = directory.map { URL(fileURLWithPath: $0) } ?? manager.temporaryDirectory
    let base = parent.appendingPathComponent(UUID().uuidString)
    defer { try? manager.removeItem(at: base) }
    let loader = MacImageLoader()
    let id = "org.example.app"
    let support = base.appendingPathComponent("Library/Application Support/\(id)/data/d")
    let cache = base.appendingPathComponent("Library/Caches/\(id)/cache/d")
    let tmp = base.appendingPathComponent("tmp/\(id)/d")
    let outside = base.appendingPathComponent("outside")
    let png = try Data(contentsOf: URL(fileURLWithPath: "tests/mail/assets/sender.png"))
    for url in [support, cache, tmp, outside] {
      try manager.createDirectory(at: url, withIntermediateDirectories: true)
      try png.write(to: url.appendingPathComponent("a b.png"))
    }
    // Exercise a system alias even when the test directory has a canonical path.
    let alias = base.appendingPathComponent("alias")
    try manager.createSymbolicLink(
      at: alias, withDestinationURL: base.appendingPathComponent("tmp"))
    loader.appFiles = ExactAppFiles(home: base.path, mac: (id, alias.path))
    let pixels = CGSize(width: 10, height: 10)
    func load(_ name: String) -> Result<MacLoadedImage, Error> {
      var result: Result<MacLoadedImage, Error>?
      loader.loadBundledAsset(name, pixels: pixels, fit: 2) {
        result = $0
      }
      precondition(result != nil || loader.hasPendingLoads, "an app file read is not pending")
      let deadline = Date().addingTimeInterval(10)
      while result == nil && Date() < deadline {
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
      return result!
    }
    func refused(_ name: String, _ domain: String, _ code: Int) {
      guard case .failure(let error as NSError) = load(name), error.domain == domain,
        error.code == code
      else { preconditionFailure("\(name) was not refused with \(domain) \(code)") }
    }
    for invalid in ["", ".", "..", "a/b"] {
      let files = ExactAppFiles(home: base.path, mac: (invalid, alias.path))
      precondition(files.root("tmp") == nil, "invalid bundle identifier")
    }
    for root in ["data", "cache", "tmp"] {
      let name = "app:/\(root)/d/a b.png"
      guard case .success(let image) = load(name) else {
        preconditionFailure("could not load \(name)")
      }
      precondition(image.natural == CGSize(width: 40, height: 20) && !image.decodedOnMain)
      precondition(loader.appFiles.url(name)?.lastPathComponent == "a b.png")
      precondition(image.cgImage.width == 10 && image.cgImage.height == 5)
    }
    precondition(!loader.hasPendingLoads && loader.decoded.isEmpty && loader.session == nil)

    let name = "app:/data/d/a b.png"
    let path = support.appendingPathComponent("a b.png")
    try manager.createSymbolicLink(
      at: support.appendingPathComponent("inside.png"), withDestinationURL: path)
    refused("app:/data/d/inside.png", NSPOSIXErrorDomain, Int(ELOOP))
    refused("app:/data/d", NSCocoaErrorDomain, CocoaError.fileReadCorruptFile.rawValue)
    var shown: [CGSize?] = []
    let view = SceneImageView(nodeId: 4, frame: NSMakeRect(0, 0, 40, 20))
    view.configure(
      source: name, kind: 1, fit: 0, tint: nil, label: "", scale: 1, loader: loader
    ) { shown.append($0) }
    let exported: any ExactImageSource = view
    precondition(exported.originalImageData() == nil, "an image still loading has no bytes")
    let deadline = Date().addingTimeInterval(10)
    while shown.isEmpty && Date() < deadline {
      _ = RunLoop.main.run(mode: .default, before: deadline)
    }
    precondition(shown == [CGSize(width: 40, height: 20)] && view.currentImage != nil)
    precondition(exported.originalImageData() == png)
    try png.write(to: path, options: .atomic)
    precondition(exported.originalImageData() == nil, "export read a replacement file")
    view.resetForRecycle(newId: 5, bundledSource: name)
    precondition(view.currentImage == nil, "a recycled row kept a file the app can replace")
    precondition(exported.originalImageData() == nil)
    // Export the original JPEG even when the view holds only a thumbnail.
    let photo = NSBitmapImageRep(
      bitmapDataPlanes: nil, pixelsWide: 256, pixelsHigh: 128, bitsPerSample: 8,
      samplesPerPixel: 3, hasAlpha: false, isPlanar: false, colorSpaceName: .deviceRGB,
      bytesPerRow: 0, bitsPerPixel: 0)!
    memset(photo.bitmapData!, 128, photo.bytesPerRow * photo.pixelsHigh)
    let jpeg = photo.representation(using: .jpeg, properties: [:])!
    let jpg = support.appendingPathComponent("full.jpg")
    try jpeg.write(to: jpg)
    func show() {
      view.configure(
        source: "app:/data/d/full.jpg", kind: 1, fit: 2, tint: nil, label: "", scale: 1,
        loader: loader, onNatural: nil)
      let finish = Date().addingTimeInterval(10)
      while view.currentImage == nil && Date() < finish {
        _ = RunLoop.main.run(mode: .default, before: finish)
      }
      precondition(view.currentImage?.width == 64 && exported.originalImageData() == jpeg)
    }
    show()
    var checks = 0
    _ = try loader.appFiles.imageBytes("app:/data/d/full.jpg") { _, _ in checks += 1 }
    precondition(checks == 2, "a file can change while it is read")
    view.configure(
      source: name, kind: 1, fit: 2, tint: nil, label: "", scale: 1, loader: loader, onNatural: nil)
    precondition(exported.originalImageData() == nil, "export read the picture before this one")
    show()
    view.configure(
      source: "sf/star", kind: 2, fit: 2, tint: nil, label: "", scale: 1, loader: loader,
      onNatural: nil)
    precondition(view.currentImage != nil)
    precondition(exported.originalImageData() == nil, "a symbol exported the last file")
    let aside = support.appendingPathComponent("aside.jpg")
    show()
    try manager.moveItem(at: jpg, to: aside)
    precondition(exported.originalImageData() == nil, "export read a moved file")
    try manager.createSymbolicLink(at: jpg, withDestinationURL: aside)
    precondition(exported.originalImageData() == nil, "export read through a link")
    try manager.removeItem(at: jpg)
    try manager.moveItem(at: aside, to: jpg)
    view.resetForRecycle(newId: 6, bundledSource: name)
    show()
    let edit = try FileHandle(forWritingTo: jpg)
    try edit.write(contentsOf: Data([0]))
    try edit.close()
    precondition(exported.originalImageData() == nil, "export read an in-place edit")

    let wide = CGContext(
      data: nil, width: 30, height: 10, bitsPerComponent: 8, bytesPerRow: 0,
      space: CGColorSpaceCreateDeviceRGB(),
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!.makeImage()!
    let replacement = NSMutableData()
    let destination = CGImageDestinationCreateWithData(
      replacement, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(destination, wide, nil)
    precondition(CGImageDestinationFinalize(destination))
    // Finish the first read but keep its delivery queued until after the second request.
    var first: CGSize?
    loader.loadBundledAsset(name, pixels: pixels, fit: 2) { first = try! $0.get().natural }
    loader.diskQueue.sync {}
    try (replacement as Data).write(to: path, options: .atomic)
    let replaced = try load(name).get()
    precondition(first == CGSize(width: 40, height: 20))
    precondition(replaced.natural == CGSize(width: 30, height: 10), "a replaced file stayed cached")
    let large = try FileHandle(forWritingTo: path)
    try large.truncate(atOffset: 16 * 1024 * 1024 + 1)
    try large.close()
    refused(name, NSCocoaErrorDomain, CocoaError.fileReadCorruptFile.rawValue)
    precondition(loader.appFiles.url(name) != nil, "a player has the size limit of an image")
    try Data().write(to: path)
    refused(name, NSCocoaErrorDomain, CocoaError.fileReadCorruptFile.rawValue)
    try Data("invalid".utf8).write(to: path)
    refused(name, "image header cannot be decoded", 1)
    try manager.removeItem(at: path)
    refused(name, NSPOSIXErrorDomain, Int(ENOENT))

    let dir = "app:/data/d"
    for invalid in [
      "app:/", "app:/data", "app:/data/", "app://data/a", "app:/unknown/a", "app:/../outside/a",
      "app:/data/../../outside/a b.png", "app:/data/%2e%2e/a", "app:/data/d/..", "\(dir)/./a",
      "\(dir)//a", "\(dir)/a\\b", "\(dir)/a\0b", "\(dir)/%252e%252e%2fa", "\(dir)/%5ca",
    ] {
      refused(invalid, NSCocoaErrorDomain, CocoaError.fileReadInvalidFileName.rawValue)
      precondition(loader.appFiles.url(invalid) == nil, "a player can open \(invalid)")
    }
    try manager.createSymbolicLink(
      at: path, withDestinationURL: outside.appendingPathComponent("a b.png"))
    try manager.createSymbolicLink(
      at: support.appendingPathComponent("link"), withDestinationURL: outside)
    for escaped in [name, "\(dir)/link/a b.png"] {
      refused(escaped, NSCocoaErrorDomain, CocoaError.fileReadNoPermission.rawValue)
      precondition(loader.appFiles.url(escaped) == nil, "a player can open \(escaped)")
    }

    let container = ExactAppFiles(home: base.path, mac: nil)
    for (root, path) in [
      ("data", "/Library/Application Support/data/"), ("cache", "/Library/Caches/cache/"),
      ("tmp", "/tmp/"),
    ] {
      precondition(container.root(root)! == (base.path, path))
    }
  }
}
