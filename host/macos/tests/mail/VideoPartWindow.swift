import AVFoundation

extension ExactMacAppDelegate {
  /// Each frame of the video holds its own number as eight black or white fields.
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong session owner")
    }
    var frames: [Int] = []
    var output: (item: AVPlayerItem, frames: AVPlayerItemVideoOutput)?
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    var film = "clip"
    func player() -> AVPlayer? {
      (find(film).flatMap { host.views[$0] } as? SceneVideoView)?.player
    }
    func log() -> [String] {
      let text = find("log").flatMap { host.snapshot?.text($0) } ?? ""
      return text.split(separator: " ").map(String.init)
    }
    func look() {
      guard let item = player()?.currentItem else { return }
      if output?.item !== item {
        let format = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
        output = (item, AVPlayerItemVideoOutput(pixelBufferAttributes: format))
        item.add(output!.frames)
      }
      let time = output!.frames.itemTime(forHostTime: CACurrentMediaTime())
      guard output!.frames.hasNewPixelBuffer(forItemTime: time),
        let picture = output!.frames.copyPixelBuffer(forItemTime: time, itemTimeForDisplay: nil)
      else { return }
      CVPixelBufferLockBaseAddress(picture, .readOnly)
      defer { CVPixelBufferUnlockBaseAddress(picture, .readOnly) }
      let bytes = CVPixelBufferGetBaseAddress(picture)!.assumingMemoryBound(to: UInt8.self)
      let field = CVPixelBufferGetWidth(picture) / 8
      let row = CVPixelBufferGetHeight(picture) / 2 * CVPixelBufferGetBytesPerRow(picture)
      let number =
        (0..<8).reduce(0) { $0 * 2 + (bytes[row + ($1 * field + field / 2) * 4] > 127 ? 1 : 0) } - 1
      if number >= 0, frames.last != number { frames.append(number) }
    }
    func run(_ seconds: Double) {
      let end = Date().addingTimeInterval(seconds)
      while Date() < end {
        window.layoutIfNeeded()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.004))
        look()
      }
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(20)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label): \(log()) \(frames)") }
        run(0.004)
      }
    }
    func press(_ name: String) {
      until("the button \(name)") { find(name) != nil }
      guard host.performAccessiblePress(find(name)!) else { fatalError("press \(name) refused") }
    }
    /// The first part, at rest on its first frame, and then playing.
    func start() {
      press("first")
      until("an empty log") { log().isEmpty }
      run(0.5)
      frames = []
      press("play")
      until("the first part") { (frames.last ?? 0) > 5 && (frames.last ?? 0) < 25 }
    }
    /// The video stops after this many ends. It showed these frames alone and rests on the last.
    func expect(_ parts: [ClosedRange<Int>], _ events: [String], _ what: String) {
      let ends = events.filter { $0 == "ended" }.count
      until(what) { log().filter { $0 == "ended" }.count >= ends }
      run(0.4)
      let strays = frames.filter { frame in !parts.contains { $0.contains(frame) } }
      guard log() == events, strays.isEmpty, frames.last == parts.last!.upperBound,
        parts.allSatisfy({ part in frames.contains { part.contains($0) } }), player()?.rate == 0
      else { fatalError("\(what): \(log()) \(frames)") }
    }

    until("a player") { player()?.currentItem?.status == .readyToPlay }
    start()
    expect([0...29], ["play", "ended"], "one part")
    start()
    press("second")
    expect([0...59], ["play", "ended", "ended"], "two parts that touch")
    start()
    press("last")
    expect([0...29, 90...119], ["play", "ended", "ended"], "a part from elsewhere")
    start()
    press("middle")
    expect([0...29, 105...119], ["play", "ended"], "a time in the next part")
    guard !frames.contains(29) else { fatalError("the first part went on: \(frames)") }

    press("again")
    start()
    until("a third pass") { zip(frames, frames.dropFirst()).filter { $0 > $1 }.count > 1 }
    guard log() == ["play"], frames.max()! < 30 else { fatalError("a loop: \(log()) \(frames)") }
    press("second")
    until("the second part of a loop") { frames.contains { $0 > 40 } }
    press("again")
    expect([0...59], ["play", "ended", "ended"], "a loop that ends")
    let clip = host.views[find("clip")!] as! SceneVideoView
    let source = clip.source
    let part =
      source + "\0" + String(1.0.bitPattern, radix: 16) + "\0"
      + String(2.0.bitPattern, radix: 16)
    clip.configure(source: part, flags: 1024 | 16 | 4 | 1, fit: 0, label: "")
    clip.configure(source: part, flags: 1024 | 16 | 4, fit: 0, label: "")
    let rewind = clip.resumeAt?.seconds
    clip.resetForRecycle(newId: clip.nodeId)
    guard let rewind, (1..<1.01).contains(rewind), !playsPart(clip) else {
      fatalError("Replay sought to \(String(describing: rewind)), recycled part \(playsPart(clip))")
    }
    frames = []
    clip.configure(source: source, flags: 16 | 4 | 2, fit: 0, label: "", position: 3)
    until("the whole file looping") { frames.contains { $0 >= 95 } }
    let whole = player()?.currentItem
    clip.configure(source: part, flags: 1024 | 16 | 4 | 2, fit: 0, label: "")
    guard player()?.currentItem === whole, clip.resumeAt == nil, partTime(clip, 3) == 3 else {
      fatalError("cut off the whole file: \(frames)")
    }
    until("the part after the whole file") { (frames.last ?? 120) < 90 }
    frames = [frames.last!]
    until("the part repeating") { zip(frames, frames.dropFirst()).contains { $0 > $1 } }
    guard frames.allSatisfy({ (30...59).contains($0) }) else {
      fatalError("loop escaped the part: \(frames)")
    }
    film = "cuts"
    until("the initial preview") { player()?.currentItem?.duration.seconds == 1 }
    let initial = player()
    press("preview")
    until("a replacement preview") { player() !== initial && player()?.currentItem != nil }
    frames = []
    expect([0...14, 30...44, 90...119], ["play", "ended", "ended", "ended"], "cuts")
    let preview = host.views[find(film)!] as! SceneVideoView
    preview.stopPlayback()
    preview.configure(
      source: source + "\0" + "0:0.5,1:1.5,3:4", flags: 8192 | 16 | 4 | 1, fit: 0, label: "")
    precondition(preview.player != nil, "the same preview after stop")
    var failed = false
    var events: [SceneNativeEvent] = []
    VideoReports.attach(preview) { event, seconds, _ in
      switch event {
      case .mediaerror: failed = true
      case .timeupdate where seconds == 0: events.append(event)
      case .play, .seeked, .ended: events.append(event)
      default: break
      }
    }
    let list = source + "\0" + "1:2,3:3.5"
    func show(_ paused: Bool) {
      preview.configure(
        source: list, flags: 8192 | 16 | 4 | (paused ? 1 : 0), fit: 0, label: "", position: 1.5)
    }
    frames = []
    show(true)
    until("the opening position") { preview.resumeAt == nil && !frames.isEmpty }
    precondition(frames == [45], "opening frames \(frames)")
    preview.prepareForSnapshot()
    let image = NSBitmapImageRep(cgImage: preview.snapshotStillLayer.contents as! CGImage)
    let number = (0..<8).reduce(0) { value, field in
      let x = (2 * field + 1) * image.pixelsWide / 16
      let pixel = image.colorAt(x: x, y: image.pixelsHigh / 2)!
      return value * 2 + (pixel.redComponent > 0.5 ? 1 : 0)
    }
    precondition(number - 1 == 45, "snapshot frame \(number - 1)")
    preview.seek(to: 2.5)
    until("the first frame after the gap") { preview.resumeAt == nil && frames.last == 90 }
    preview.seek(to: 5)
    until("the last included frame") { preview.resumeAt == nil && frames.last == 104 }
    show(false)
    until("replay from the first cut") {
      events.contains(.play) && frames.last.map { (30...59).contains($0) } == true
    }

    // An unchanged currentTime sets the opening position only once.
    func edit(_ list: String, position: Float = 2.75, paused: Bool = false) {
      frames = []
      preview.configure(
        source: source + "\0" + list, flags: 8192 | 16 | 4 | (paused ? 1 : 0), fit: 0, label: "",
        position: position)
    }
    events = []
    edit("0:1,2:3.5,3.6:4")
    until("three seconds of the file") { (frames.last ?? 0) >= 90 && events.contains(.seeked) }
    events = []
    let here = frames.last!
    edit("0:0.5,2:3.5,3.6:4")
    until("play after trimming") { (frames.last ?? 0) >= here + 2 }
    precondition((here...here + 2).contains(frames[0]), "trim at \(here): \(frames)")
    edit("0:0.5,3.6:4")
    until("play after removing the current cut") { (frames.last ?? 0) >= 110 }
    precondition(frames[0] == 108, "removed cut: \(frames)")

    until("end after editing") { events.contains(.ended) }
    precondition(events == [.ended], "edited preview: \(events)")

    events = []
    edit("0:1,1.25:2", position: 1.5, paused: true)
    until("a new position with the edit") { events.contains(.seeked) && !frames.isEmpty }
    precondition(frames == [45] && events == [.seeked], "position: \(frames) \(events)")

    events = []
    edit("0:0.75,1.25:2", position: 0, paused: true)
    edit("0:0.5,1.25:2", position: 0, paused: true)
    until("the seek to zero across edits") { events.contains(.seeked) }
    precondition(events == [.timeupdate, .seeked], "seek to zero: \(events)")

    preview.configure(
      source: source + "\0" + "1:2,1.5:3", flags: 8192 | 16 | 4, fit: 0, label: "")
    until("an error for overlapping cuts") { failed }
    preview.resetForRecycle(newId: preview.nodeId)
    precondition(!takeCuts(preview, "", 0).1, "the recycled view kept its list")
    host.teardownForTermination()
    print("Checked that a video plays one part of its file and goes on with the next")
  }
}
