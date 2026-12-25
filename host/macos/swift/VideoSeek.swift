import AppKit

/// Joins the three words of a `fastSeek`: the node of the video, then the second as two halves.
struct MacVideoSeek {
  private var target: UInt32 = 0
  private var low: UInt32 = 0

  @MainActor mutating func apply(_ host: SessionView, _ kind: UInt32, _ word: UInt32) {
    switch kind {
    case 80: target = word
    case 81: low = word
    default:
      let second = Double(bitPattern: UInt64(word) << 32 | UInt64(low))
      (host.views[target] as? SceneVideoView)?.seek(to: second)
    }
  }
}
