import UIKit

extension SessionView {
  func reportAudio(_ view: SceneAudioView, _ id: UInt32) {
    view.audio.report = { [weak self, weak view] event, seconds, source in
      guard let self, let view, self.views[id] === view,
        let target = self.snapshot?.nativeTarget(id)
      else { return }
      self.nativeInput(target, event, request: seconds.bitPattern, value: source)
    }
  }

  /// The node of the audio, then the second as two halves.
  func seekAudio(_ batch: ArraySlice<(UInt32, UInt32)>) {
    let words = batch.map(\.1)
    guard words.count == 3, let view = views[words[0]] as? SceneAudioView else { return }
    view.audio.seek(to: Double(bitPattern: UInt64(words[1]) | UInt64(words[2]) << 32))
  }
}
