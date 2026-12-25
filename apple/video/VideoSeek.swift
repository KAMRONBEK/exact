import UIKit

extension SessionView {
  /// The node of the video, then the second as two halves.
  func seekVideo(_ batch: ArraySlice<(UInt32, UInt32)>) {
    let words = batch.map(\.1)
    guard words.count == 3, let view = views[words[0]] as? SceneVideoView else { return }
    view.seek(to: Double(bitPattern: UInt64(words[1]) | UInt64(words[2]) << 32))
  }
}
