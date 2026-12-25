import AVFoundation
import AppKit
import ExactAppModules
import Network
import VideoToolbox
import os

@MainActor
private func until(_ condition: () -> Bool, line: UInt = #line) {
  let end = Date(timeIntervalSinceNow: 10)
  while !condition() {
    precondition(Date() < end, "Timed out at line \(line)")
    _ = RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.05))
  }
}

@MainActor
private final class PlaybackWindow: NSWindow {
  // Other windows and a locked display must not decide when this stream runs.
  var visibleToViewer = true {
    didSet {
      NotificationCenter.default.post(
        name: NSWindow.didChangeOcclusionStateNotification, object: self)
    }
  }
  override var occlusionState: NSWindow.OcclusionState { visibleToViewer ? .visible : [] }
}

@MainActor
private final class Server {
  let listener: NWListener
  var clients: [NWConnection] = []
  private var started = 0
  var url: String { "http://127.0.0.1:\(listener.port!.rawValue)/frames" }

  init() throws {
    let tcp = NWParameters.tcp
    tcp.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
    listener = try NWListener(using: tcp)
    listener.newConnectionHandler = { [weak self] connection in
      connection.start(queue: .main)
      connection.receive(minimumIncompleteLength: "GET /frames ".utf8.count, maximumLength: 8192) {
        data, _, _, _ in
        guard let data, data.starts(with: "GET /frames ".utf8) else { return }
        MainActor.assumeIsolated { self?.clients.append(connection) }
      }
    }
    listener.start(queue: .main)
    until { (self.listener.port?.rawValue ?? 0) > 0 }
  }

  func begin(type: String, status: String = "200 OK", line: UInt = #line) {
    started += 1
    until({ clients.count >= started }, line: line)
    precondition(clients.count == started)
    send(Data("HTTP/1.1 \(status)\r\nContent-Type: \(type)\r\nConnection: close\r\n\r\n".utf8))
  }

  func send(_ data: Data) {
    clients.last!.send(content: data, completion: .idempotent)
  }

  func expectDisconnect(line: UInt = #line) {
    var ended = false
    clients.last!.receiveMessage { _, _, final, error in
      MainActor.assumeIsolated { ended = final || error != nil }
    }
    until({ ended }, line: line)
  }

  func stop() {
    listener.cancel()
    for client in clients { client.cancel() }
  }
}

private func picture(_ width: Int, _ height: Int) -> CGImage {
  let context = CGContext(
    data: nil, width: width, height: height, bitsPerComponent: 8,
    bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
    bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
  for (index, color) in [0x19344a, 0x257978, 0x68c1ae, 0xfdd471, 0xef735a].enumerated() {
    context.setFillColor(
      red: CGFloat(color >> 16) / 255, green: CGFloat((color >> 8) & 255) / 255,
      blue: CGFloat(color & 255) / 255, alpha: 1)
    context.fill(CGRect(x: width * index / 5, y: 0, width: width, height: height))
  }
  return context.makeImage()!
}

private func jpeg(_ width: Int, _ height: Int) -> Data {
  let bitmap = NSBitmapImageRep(cgImage: picture(width, height))
  return bitmap.representation(using: .jpeg, properties: [:])!
}

private func multipart(_ data: Data) -> Data {
  return Data("--frame\r\nContent-Type: image/jpeg\r\nContent-Length: \(data.count)\r\n\r\n".utf8)
    + data + Data("\r\n".utf8)
}

private func record(_ tag: UInt8, _ data: Data) -> Data {
  withUnsafeBytes(of: UInt32(data.count + 1).bigEndian) { Data($0) } + Data([tag]) + data
}

private func pixelBuffer(_ width: Int, _ height: Int) -> CVPixelBuffer {
  var buffer: CVPixelBuffer?
  precondition(
    CVPixelBufferCreate(
      nil, width, height, kCVPixelFormatType_32BGRA,
      nil, &buffer) == kCVReturnSuccess)
  CIContext().render(CIImage(cgImage: picture(width, height)), to: buffer!)
  return buffer!
}

private func avcc(_ width: Int, _ height: Int) -> Data {
  var encoder: VTCompressionSession?
  precondition(
    VTCompressionSessionCreate(
      allocator: nil, width: Int32(width), height: Int32(height),
      codecType: kCMVideoCodecType_H264, encoderSpecification: nil, imageBufferAttributes: nil,
      compressedDataAllocator: nil, outputCallback: nil, refcon: nil,
      compressionSessionOut: &encoder) == noErr)
  let session = encoder!
  defer { VTCompressionSessionInvalidate(session) }
  let buffer = pixelBuffer(width, height)
  let output = OSAllocatedUnfairLock(initialState: Data())
  precondition(
    VTSessionSetProperty(
      session, key: kVTCompressionPropertyKey_AllowFrameReordering, value: kCFBooleanFalse) == noErr
  )
  for index: Int64 in 0...1 {
    precondition(
      VTCompressionSessionEncodeFrame(
        session, imageBuffer: buffer, presentationTimeStamp: CMTime(value: index, timescale: 30),
        duration: .invalid, frameProperties: nil, infoFlagsOut: nil
      ) { status, _, sample in
        precondition(status == noErr)
        let block = sample!.dataBuffer!
        var bytes = Data(count: block.dataLength)
        try! bytes.withUnsafeMutableBytes { try block.copyDataBytes(to: $0) }
        let packet: Data
        if sample!.sampleAttachments[0][.notSync] as? Bool == true {
          packet = record(3, bytes)
        } else {
          let extensions =
            CMFormatDescriptionGetExtensions(sample!.formatDescription!)! as NSDictionary
          let atoms =
            extensions[kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms]
            as! NSDictionary
          packet = record(1, atoms["avcC"] as! Data) + record(2, bytes)
        }
        output.withLock { $0 += packet }
      } == noErr)
  }
  precondition(
    VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid) == noErr)
  return output.withLock { $0 }
}

@main
@MainActor
struct Playback {
  private static func expectMalformed(_ check: () throws -> Void, line: UInt = #line) throws {
    do {
      try check()
      preconditionFailure("Accepted malformed input at line \(line)")
    } catch VideoFailure.malformed {}
  }

  static func checkFraming() throws {
    precondition(VideoSource("http://[::1]:8090/frames", format: "mjpeg") != nil)
    precondition(VideoSource("http://[::2]/frames", format: "mjpeg") == nil)
    precondition(VideoSource("HTTP://127.0.0.1/frames", format: "avcc") != nil)
    precondition(VideoSource("HTTPS://example.org/frames", format: "mjpeg") != nil)
    precondition(VideoSource("http://example.org", format: "avcc") == nil)
    precondition(VideoSource("https://example.org", format: "unknown") == nil)
    for invalid in [
      Data([0, 0, 0, 0]), Data([0xff, 0xff, 0xff, 0xff]), Data([0, 128, 0, 1]),
      record(1, Data(count: 65536)), record(3, Data([1])),
    ] {
      var reader = FrameReader(jpeg: false)
      try expectMalformed {
        try reader.append(invalid) { _ in preconditionFailure("accepted invalid unit") }
      }
    }
  }

  private static func checkDimensions() throws {
    // Change only the JPEG frame header so the test need not allocate a large image.
    var image = jpeg(32, 32)
    let start = image.range(of: Data([0xff, 0xc0]))!.upperBound + 3
    for (width, height) in [(8193, 16), (4097, 4096)] {
      let dimensions = [height >> 8, height & 255, width >> 8, width & 255]
      image.replaceSubrange(start..<(start + 4), with: dimensions.map(UInt8.init))
      let unit = AccessUnit(bytes: image, configuration: nil, key: true, sequence: 1)
      try expectMalformed { try FrameDecoder().decode(unit) { _ in preconditionFailure() } }
    }
    // Baseline H.264 parameter sets for 8208 × 16 and 4112 × 4096.
    for config in [
      Data([
        1, 66, 0, 62, 255, 225, 0, 9, 103, 66, 0, 62, 244, 0, 64, 60, 128, 1, 0, 4, 104, 206, 60,
        128,
      ]),
      Data([
        1, 66, 0, 62, 255, 225, 0, 10, 103, 66, 0, 62, 244, 0, 128, 128, 64, 50, 1, 0, 4, 104, 206,
        60, 128,
      ]),
    ] {
      let unit = AccessUnit(bytes: Data(), configuration: config, key: true, sequence: 1)
      try expectMalformed { try FrameDecoder().decode(unit) { _ in preconditionFailure() } }
    }
  }

  private static func checkLoss(_ pair: Data) throws {
    var reader = FrameReader(jpeg: false)
    var units: [AccessUnit] = []
    for byte in pair + pair + pair {
      try reader.append(Data([byte])) { units.append($0) }
    }
    precondition(units.map(\.key) == [true, false, true, false, true, false])
    let decoder = FrameDecoder()
    let corrupt = AccessUnit(
      bytes: Data([0]), configuration: units[0].configuration, key: true, sequence: 1)
    do {
      try decoder.decode(corrupt) { _ in preconditionFailure("Decoded a corrupt keyframe") }
      preconditionFailure("Accepted a corrupt keyframe")
    } catch VideoFailure.decode {}
    try decoder.decode(units[1]) { _ in preconditionFailure("Used a failed reference") }

    let decoded = OSAllocatedUnfairLock(initialState: [UInt64]())
    // Lose the second keyframe. Only its dependent frame must be skipped.
    for unit in units where unit.sequence != 3 {
      try decoder.decode(unit) { _ in decoded.withLock { $0.append(unit.sequence) } }
    }
    precondition(decoded.withLock { $0 } == [1, 2, 5, 6])
  }

  private static func checkFailures(_ server: Server) {
    for status in ["302 Found\r\nLocation: /frames", "404 Not Found", "200 OK"] {
      let stream = VideoStream(VideoSource(server.url, format: "mjpeg")!)
      server.begin(type: "application/octet-stream", status: status)
      if status == "200 OK" { server.send(Data([0xff, 0xd8, 0xff, 0xd9])) }
      // Send enough bytes for URLSession to deliver the body before EOF.
      server.send(Data(count: 4096))
      var done = false
      Task {
        await stream.decode.value
        done = true
      }
      until { done }
      // The producer must close the connection even if the view has not drained its frames.
      withExtendedLifetime(stream) { server.expectDisconnect() }
    }
  }

  private static func checkBusyLayer(_ screen: VideoSurface, _ server: Server, _ data: Data) throws
  {
    let layer = screen.layer!.sublayers!.first as! AVSampleBufferDisplayLayer
    let renderer = layer.sampleBufferRenderer
    // Keep the layer full across the network read, even as it moves samples into the decoder.
    layer.controlTimebase = try CMTimebase(sourceClock: CMClock.hostTimeClock)
    let pixels = pixelBuffer(32, 32)
    let format = try CMVideoFormatDescription(imageBuffer: pixels)
    for index: Int64 in 1...12 {
      let sample = try CMSampleBuffer(
        imageBuffer: pixels, formatDescription: format,
        sampleTiming: CMSampleTimingInfo(
          duration: .invalid, presentationTimeStamp: CMTime(value: index, timescale: 1),
          decodeTimeStamp: .invalid))
      renderer.enqueue(sample)
    }
    precondition(!renderer.isReadyForMoreMediaData)
    let deadline = screen.stallDeadline!
    server.send(data)
    until { screen.stallDeadline != deadline }
    precondition(screen.stallDeadline != nil, "A full layer triggered a network timeout")
    precondition(!renderer.isReadyForMoreMediaData)
    precondition(screen.videoSize == .zero)
    renderer.flush()
    layer.controlTimebase = nil
    until { renderer.isReadyForMoreMediaData }
  }

  // Hold the consumer until the producer has finished. Only the final picture may survive.
  private static func checkBackpressure(_ server: Server, _ landscape: Data, _ portrait: Data) {
    let stream = VideoStream(VideoSource(server.url, format: "avcc")!)
    server.begin(type: "application/octet-stream")
    for _ in 0..<12 { server.send(landscape) }
    server.clients.last!.send(
      content: portrait, contentContext: .finalMessage, isComplete: true, completion: .idempotent)
    var received: [CGSize] = []
    var finished = false
    Task {
      await stream.decode.value
      for await frame in stream.frames { received.append(frame.size) }
      finished = true
    }
    until { finished }
    precondition(received == [CGSize(width: 192, height: 320)])
  }

  private static func mouse(
    _ screen: NSView, _ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat
  ) -> NSEvent {
    NSEvent.mouseEvent(
      with: type, location: screen.convert(CGPoint(x: x, y: y), to: nil),
      modifierFlags: [], timestamp: 1, windowNumber: screen.window!.windowNumber, context: nil,
      eventNumber: 1, clickCount: 1, pressure: 1)!
  }

  private static func key(_ window: NSWindow, _ type: NSEvent.EventType) -> NSEvent {
    NSEvent.keyEvent(
      with: type, location: .zero, modifierFlags: .shift, timestamp: 1,
      windowNumber: window.windowNumber, context: nil, characters: "A",
      charactersIgnoringModifiers: "a", isARepeat: false, keyCode: 0)!
  }

  private final class Behind: NSResponder {
    var seen: [String] = []
    override func mouseDown(with event: NSEvent) { seen.append("down") }
    override func mouseDragged(with event: NSEvent) { seen.append("drag") }
    override func mouseUp(with event: NSEvent) { seen.append("up") }
  }

  static func checkInput(
    _ screen: VideoSurface, _ player: ExactNativeInstance,
    _ props: [String: String], _ events: () -> [VideoInput]
  ) throws {
    let window = screen.window!
    func mouse(_ type: NSEvent.EventType, _ x: CGFloat, _ y: CGFloat) -> NSEvent {
      Self.mouse(screen, type, x, y)
    }
    func key(_ type: NSEvent.EventType) -> NSEvent { Self.key(window, type) }
    precondition(!screen.acceptsFirstResponder)
    let behind = Behind()
    let next = screen.nextResponder
    screen.nextResponder = behind
    screen.mouseDown(with: mouse(.leftMouseDown, 120, 80))
    screen.mouseDragged(with: mouse(.leftMouseDragged, 240, 240))
    screen.mouseUp(with: mouse(.leftMouseUp, 240, 240))
    precondition(behind.seen == ["down", "drag", "up"] && events().isEmpty)
    precondition(
      LoopbackRelay(source: "https://example.org/frames", token: UUID().uuidString, failure: {})
        == nil)
    precondition(
      LoopbackRelay(source: "http://127.0.0.1:8090/frames", token: nil, failure: {}) == nil)
    var active = props
    active["interactive"] = "true"
    try player.setProps(active)
    for scale: CGFloat in [1, 2] {
      screen.layer!.contentsScale = scale
      screen.mouseDown(with: mouse(.leftMouseDown, 120, 80))
      precondition(window.firstResponder === screen)
      let down = events().last!
      precondition(down.kind == "pointerdown" && down.x == 0.25 && down.y == 0.25)
      screen.mouseDragged(with: mouse(.leftMouseDragged, 240, 240))
      precondition(events().last!.kind == "pointermove" && events().last!.y == 0.75)
      screen.mouseUp(with: mouse(.leftMouseUp, 520, -20))
      precondition(
        events().last!.kind == "pointerup" && events().last!.x == 1 && events().last!.y == 0)
    }
    let wheel = CGEvent(
      scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2,
      wheel1: -12, wheel2: 4, wheel3: 0)!
    wheel.location = CGPoint(x: 120, y: NSScreen.screens[0].frame.height - 240)
    screen.scrollWheel(with: NSEvent(cgEvent: wheel)!)
    precondition(events().last!.kind == "scroll" && events().last!.dy < 0 && events().last!.dx > 0)
    screen.keyDown(with: key(.keyDown))
    precondition(
      events().last!.kind == "keydown" && events().last!.text == "A"
        && events().last!.modifiers == 1)
    screen.keyUp(with: key(.keyUp))
    precondition(events().last!.kind == "keyup")
    for (degrees, x, y) in [(90, 0.25, 0.75), (180, 0.75, 0.75), (270, 0.75, 0.25)] {
      active["rotation"] = String(degrees)
      try player.setProps(active)
      let swap = degrees != 180
      let expected = swap ? CGFloat(240 - 320.0 / 6.0) : 120
      let count = events().count
      if swap {
        screen.mouseDown(with: mouse(.leftMouseDown, 10, 80))
        screen.mouseUp(with: mouse(.leftMouseUp, 10, 80))
        precondition(events().count == count && behind.seen.suffix(2) == ["down", "up"])
      }
      screen.mouseDown(with: mouse(.leftMouseDown, expected, 80))
      let down = events().last!
      precondition(down.kind == "pointerdown" && abs(down.x - x) < 0.001 && abs(down.y - y) < 0.001)
      screen.mouseUp(with: mouse(.leftMouseUp, expected, 80))
    }
    screen.mouseDown(with: mouse(.leftMouseDown, 240, 160))
    screen.keyDown(with: key(.keyDown))
    window.makeFirstResponder(nil)
    precondition(events().suffix(3).map(\.kind) == ["pointercancel", "keyup", "blur"])
    screen.nextResponder = next

    screen.mouseDown(with: mouse(.leftMouseDown, 240, 160))
    screen.keyDown(with: key(.keyDown))
    let command = NSEvent.keyEvent(
      with: .flagsChanged, location: .zero, modifierFlags: .command, timestamp: 1,
      windowNumber: window.windowNumber, context: nil, characters: "",
      charactersIgnoringModifiers: "", isARepeat: false, keyCode: 55)!
    screen.flagsChanged(with: command)
    precondition(events().last!.kind == "keyup")
    // A press after a lost release starts a new drag.
    screen.mouseDown(with: mouse(.leftMouseDown, 240, 160))
    precondition(events().suffix(2).map(\.kind) == ["pointercancel", "pointerdown"])
    screen.mouseUp(with: mouse(.leftMouseUp, 240, 160))
    try player.setProps(props)
    precondition(!screen.acceptsFirstResponder)
  }

  static func main() throws {
    _ = NSApplication.shared
    NSApp.finishLaunching()
    weak var screen: VideoSurface?
    try autoreleasepool {
      try checkFraming()
      try checkDimensions()
      let landscape = avcc(320, 192)
      let portrait = avcc(192, 320)
      try checkLoss(landscape)
      let server = try Server()
      defer { server.stop() }
      checkFailures(server)
      let window = PlaybackWindow(
        contentRect: NSRect(x: 50, y: 50, width: 480, height: 320),
        styleMask: [.borderless], backing: .buffered, defer: false)
      window.isReleasedWhenClosed = false
      defer { window.close() }
      var inputs: [VideoInput] = []
      var sizes: [CGSize] = []
      var stalls: [String] = []
      let events = ExactNativeEvents(
        emit: { _, text in
          let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
          let payload = (event["args"] as! [Any]).first!
          switch event["exact:event"] as! String {
          case "interaction":
            inputs.append(
              try! JSONDecoder().decode(
                VideoInput.self, from: JSONSerialization.data(withJSONObject: payload)))
          case "playing":
            let size = payload as! [String: Int]
            sizes.append(CGSize(width: size["width"]!, height: size["height"]!))
          case "stalled": stalls.append(payload as! String)
          default: preconditionFailure(text)
          }
        }, onIntrinsicSize: { _ in })
      let context = ExactModuleContext()
      let module = LiveVideoModule(context: context)
      var props = [
        "source": server.url, "format": "mjpeg", "paused": "false",
        "rotation": "0", "description": "Test pattern",
      ]
      var player: ExactNativeInstance? = try LiveVideoModule.views["live-video"]!.create(
        module: module, props: props, events: events)
      screen = player!.view as? VideoSurface
      precondition(screen!.accessibilityLabel() == "Test pattern")
      for (key, value) in [
        ("source", "http://example.org"), ("format", "other"), ("rotation", "45"),
      ] {
        var invalid = props
        invalid[key] = value
        try player!.setProps(invalid)
        precondition(stalls.count == 1 && !stalls[0].isEmpty)
        stalls.removeAll()
      }
      try player!.setProps(props)
      window.contentView = screen
      let mime = "multipart/x-mixed-replace; boundary=frame"
      server.begin(type: mime)
      let preview = jpeg(240, 160)
      let first = multipart(preview)
      try checkBusyLayer(screen!, server, first)
      server.send(first.prefix(49))
      server.send(first.dropFirst(49) + first)
      until { !sizes.isEmpty }
      precondition(sizes == [CGSize(width: 240, height: 160)])
      let layer = screen!.layer!.sublayers!.first as! AVSampleBufferDisplayLayer
      if #available(macOS 14.4, *) { until { layer.isReadyForDisplay } }
      try checkInput(screen!, player!, props) { inputs }
      props["rotation"] = "90"
      try player!.setProps(props)
      precondition(layer.bounds.size == CGSize(width: 320, height: 480))
      precondition(abs(layer.affineTransform().b - 1) < 0.001)
      let second = multipart(jpeg(160, 240))
      server.send(second + second)
      until { sizes.last == CGSize(width: 160, height: 240) }
      server.clients.last?.cancel()
      until { stalls.count == 1 }
      server.begin(type: mime)
      server.send(first + first)
      until { sizes.count == 3 }
      screen!.isHidden = true
      precondition(screen!.videoSize == .zero)
      server.expectDisconnect()
      screen!.isHidden = false
      server.begin(type: mime)
      server.send(first + first)
      until { sizes.count == 4 }
      window.visibleToViewer = false
      precondition(screen!.videoSize == .zero)
      server.expectDisconnect()
      props["format"] = "avcc"
      try player!.setProps(props)
      window.visibleToViewer = true
      server.begin(type: "application/octet-stream")
      server.send(landscape.prefix(2))
      server.send(landscape.dropFirst(2))
      until { sizes.last == CGSize(width: 320, height: 192) }
      server.send(record(4, preview))
      until { sizes.last == CGSize(width: 240, height: 160) }
      server.send(portrait)
      until { sizes.last == CGSize(width: 192, height: 320) }
      until { stalls.count == 2 }
      precondition(stalls.last == "No video for three seconds")
      props["paused"] = "true"
      try player!.setProps(props)
      props["paused"] = "false"
      try player!.setProps(props)
      server.begin(type: "application/octet-stream")
      server.clients.last!.send(
        content: nil, contentContext: .finalMessage, isComplete: true, completion: .idempotent)
      until { stalls.count == 3 }
      precondition(stalls.last == "Stream interrupted")
      server.begin(type: "application/octet-stream")
      server.send(landscape)
      until { sizes.last == CGSize(width: 320, height: 192) }
      props["paused"] = "true"
      try player!.setProps(props)
      precondition(screen!.videoSize == .zero)
      server.expectDisconnect()
      props["paused"] = "false"
      try player!.setProps(props)
      server.begin(type: "application/octet-stream")
      server.send(landscape)
      until { screen!.videoSize == CGSize(width: 320, height: 192) }
      props["interactive"] = "true"
      try player!.setProps(props)
      screen!.mouseDown(with: mouse(screen!, .leftMouseDown, 240, 160))
      screen!.keyDown(with: key(window, .keyDown))
      window.contentView = NSView()
      precondition(inputs.suffix(3).map(\.kind) == ["pointercancel", "keyup", "blur"])
      player?.destroy()
      server.expectDisconnect()
      checkBackpressure(server, landscape, portrait)
      player = nil
      window.contentView = nil
      context.close()
    }
    until { screen == nil }
  }
}
