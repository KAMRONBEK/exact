import AVFoundation

/// Each source interval starts at a known time on the single player clock.
private struct Cut {
  let range: CMTimeRange
  let at: CMTime
  var end: CMTime { at + range.duration }
}

private final class CutPlayer: AVQueuePlayer {
  static let key = unsafeBitCast(CutPlayer.self, to: UnsafeRawPointer.self)
  var cuts = [Cut]()
  var length = 0.0
  var preparation: Task<Void, Never>?
  var opening: UInt64?
  var boundary: Any?
  var next = 0
  weak var view: SceneVideoView?

  deinit {
    preparation?.cancel()
    if let boundary { removeTimeObserver(boundary) }
  }

  @MainActor func cross(_ seconds: Double) {
    while next + 1 < cuts.count, cuts[next].end.seconds <= seconds {
      let end = cuts[next].range.end.seconds
      next += 1
      if let view, view.player === self { VideoReports.of(view)?.cutEnded(end) }
    }
  }
}

@MainActor func takeCuts(_ view: SceneVideoView, _ raw: String, _ flags: UInt32) -> (String, Bool) {
  let old = objc_getAssociatedObject(view, CutPlayer.key) as? String
  let delimiter = flags & (1 << 13) != 0 ? raw.firstIndex(of: "\0") : nil
  let list = delimiter.map { String(raw[raw.index(after: $0)...]) }
  if old != list {
    objc_setAssociatedObject(view, CutPlayer.key, list, .OBJC_ASSOCIATION_COPY_NONATOMIC)
  }
  return (delimiter.map { String(raw[..<$0]) } ?? raw, old != list)
}

@MainActor func forgetCuts(_ view: SceneVideoView) {
  objc_setAssociatedObject(view, CutPlayer.key, nil, .OBJC_ASSOCIATION_COPY_NONATOMIC)
}

func cancelCuts(_ queue: AVQueuePlayer?) {
  (queue as? CutPlayer)?.preparation?.cancel()
}

func continuesCuts(_ old: AVPlayer?, _ new: AVPlayer?) -> Bool {
  old is CutPlayer && new is CutPlayer
}

/// Before insertion a pending seek is in file seconds. Once it belongs to an
/// item, it and the live playhead are on the old composition's clock.
@MainActor func cutPosition(_ view: SceneVideoView) -> (time: CMTime, notify: Bool)? {
  guard let player = view.player as? CutPlayer else { return nil }
  let pending = view.resumeAt
  let notify = pending != nil && view.pendingSeek?.notify == true
  if let pending, view.pendingSeek?.item == nil { return (pending, notify) }
  guard let last = player.cuts.last else { return nil }
  let time = pending ?? player.currentTime()
  guard time.isNumeric else { return nil }
  guard !cutCapped(player), let cut = player.cuts.first(where: { time < $0.end }) else {
    return (last.range.end, notify)
  }
  return (cut.range.start + max(.zero, time - cut.at), notify)
}

@MainActor func startCuts(_ view: SceneVideoView, _ url: URL) -> AVQueuePlayer? {
  guard let list = objc_getAssociatedObject(view, CutPlayer.key) as? String else { return nil }
  let player = CutPlayer()
  player.view = view
  player.preparation = Task { [weak player, weak view] in
    defer { player?.preparation = nil }
    guard !Task.isCancelled else { return }
    do {
      guard url.isFileURL else { throw CocoaError(.fileReadUnsupportedScheme) }
      let asset = AVURLAsset(url: url, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
      let duration = try await asset.load(.duration)
      let composition = AVMutableComposition()
      var cuts = [Cut]()
      for pair in list.split(separator: ",", omittingEmptySubsequences: false) {
        let fields = pair.split(separator: ":", omittingEmptySubsequences: false)
        guard fields.count == 2, let a = Double(fields[0]), let b = Double(fields[1]),
          a >= 0, b > a, b <= duration.seconds, b.isFinite
        else { throw CocoaError(.fileReadCorruptFile) }
        let start = CMTime(seconds: a, preferredTimescale: 90_000)
        let end = CMTime(seconds: b, preferredTimescale: 90_000)
        guard start >= (cuts.last?.range.end ?? .zero), end > start else {
          throw CocoaError(.fileReadCorruptFile)
        }
        let cut = Cut(range: CMTimeRange(start: start, end: end), at: cuts.last?.end ?? .zero)
        guard !Task.isCancelled else { return }
        try await composition.insertTimeRange(cut.range, of: asset, at: cut.at)
        cuts.append(cut)
      }
      guard !Task.isCancelled, let view, let player, view.player === player else { return }
      player.cuts = cuts
      player.length = duration.seconds
      let item = AVPlayerItem(asset: composition)
      // Seek before insertion. The queue can show a frame before the ready callback,
      // and even the first cut can start between key frames.
      let goal = cutGoal(player, view.resumeAt ?? .zero)
      if let pending = view.pendingSeek {
        player.opening = view.seekID
        view.pendingSeek = (goal, item, pending.notify)
      }
      item.seek(to: goal, toleranceBefore: .zero, toleranceAfter: .zero) { _ in }
      view.finishVideoStart(player, item)
      guard cuts.count > 1 else { return }
      player.boundary = player.addBoundaryTimeObserver(
        forTimes: cuts.dropFirst().map { NSValue(time: $0.at) }, queue: .main
      ) { [weak player] in
        MainActor.assumeIsolated {
          if let player, player.view?.resumeAt == nil { player.cross(player.currentTime().seconds) }
        }
      }
    } catch {
      guard !Task.isCancelled, let view, let player, view.player === player else { return }
      VideoReports.of(view)?.fail()
    }
  }
  return player
}

// A seek before insertion completes while the item is still loading. Report it
// with the ready item, unless another request has taken its place.
@MainActor func cutReady(_ queue: AVPlayer?) {
  guard let player = queue as? CutPlayer, let opening = player.opening else { return }
  player.opening = nil
  guard let view = player.view, view.seekID == opening, let pending = view.pendingSeek,
    pending.item === player.currentItem
  else { return }
  view.pendingSeek = nil
  VideoReports.of(view)?.moves(arrived: true, seeked: pending.notify)
}

@MainActor func cutGoal(
  _ queue: AVQueuePlayer?, _ time: CMTime, moving: Bool = true
) -> CMTime {
  guard let player = queue as? CutPlayer, let last = player.cuts.last else { return time }
  let index = player.cuts.firstIndex { time < $0.range.end } ?? player.cuts.count
  if moving { player.next = index }
  guard index < player.cuts.count else {
    // Seeking exactly to the end can show the first excluded frame. Keep the
    // clock one tick inside the cut while reporting the end to the app.
    return moving ? last.end - CMTime(value: 1, timescale: 90_000) : last.end
  }
  let cut = player.cuts[index]
  return cut.at + max(.zero, time - cut.range.start)
}

@MainActor func cutCapped(_ queue: AVQueuePlayer) -> Bool {
  guard let player = queue as? CutPlayer else { return false }
  return player.next == player.cuts.count
}

@MainActor func cutTime(_ queue: AVPlayer?, _ seconds: Double) -> Double {
  guard let player = queue as? CutPlayer, let last = player.cuts.last else { return seconds }
  player.cross(seconds)
  guard player.next < player.cuts.count else {
    return last.range.end.seconds
  }
  let cut = player.cuts[player.next]
  return min(cut.range.end.seconds, cut.range.start.seconds + max(0, seconds - cut.at.seconds))
}

@MainActor func cutDuration(_ queue: AVPlayer?, _ seconds: Double) -> Double {
  (queue as? CutPlayer)?.length ?? seconds
}

@MainActor func finishCuts(_ queue: AVPlayer?) {
  (queue as? CutPlayer)?.cross(.infinity)
}
