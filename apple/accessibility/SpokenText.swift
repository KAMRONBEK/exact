import ObjectiveC
import UIKit

enum SpokenState {
  static let normal = SceneState.speakNormal
  static let spellOut = SceneState.spellOut
  static let literalPunctuation = SceneState.literalPunctuation
  static let hidden = SceneState.hidden
}

/// Puts the speech attributes of `speak-as` and of the languages on the labels that VoiceOver reads
/// (LLP 1172.015 E3).
@MainActor private final class SpokenText {
  static let key = unsafeBitCast(SpokenText.self, to: UnsafeRawPointer.self)
  private typealias Mark = (element: NSObject, label: NSAttributedString)
  private var elements: [UInt32: Mark] = [:]

  /// `renamed` holds the nodes whose names can have changed, or is nil for all.
  func apply(_ host: SessionView, _ scene: Snapshot, _ renamed: Set<UInt32>?) {
    var next: [UInt32: Mark] = [:]
    for id in scene.aroundSpokenText() {
      let found: NSObject? = host.views[id] ?? host.accessObjects[id]?.1
      // A label also drops the marks when the system's text size changes, with no revision.
      if let found, renamed?.contains(id) == false, let old = elements[id], old.element === found,
        found.accessibilityAttributedLabel == old.label
      {
        next[id] = old
        continue
      }
      guard let element = found, element.isAccessibilityElement else { continue }
      // Once we set a spoken name, UIKit stops deriving it from a plain label's text.
      let name: String?
      if let plain = element as? UILabel, !host.accessCustom.contains(id) {
        name = plain.text
      } else {
        name = element.accessibilityLabel
      }
      guard let name, let label = spokenLabel(scene, id, name) else { continue }
      next[id] = (element, label)
      if element.accessibilityAttributedLabel != label {
        element.accessibilityAttributedLabel = label
      }
    }
    let live = Set(next.values.map { ObjectIdentifier($0.element) })
    for (id, mark) in elements where !live.contains(ObjectIdentifier(mark.element)) {
      Self.clear(mark.element, automatic: !host.accessCustom.contains(id))
    }
    elements = next
  }

  /// Writing a name drops the attributes. So a recycled view that has its next name by now carries
  /// none, and keeps that name.
  private static func clear(_ element: NSObject, automatic: Bool) {
    guard let label = element.accessibilityAttributedLabel else { return }
    let all = NSRange(location: 0, length: label.length)
    label.enumerateAttributes(in: all) { attributes, _, stop in
      guard
        attributes[.accessibilitySpeechSpellOut] != nil
          || attributes[.accessibilitySpeechPunctuation] != nil
          || attributes[.accessibilitySpeechLanguage] != nil
      else { return }
      element.accessibilityLabel = automatic && element is UILabel ? nil : label.string
      stop.pointee = true
    }
  }
}

@MainActor func spokenLabel(_ scene: Snapshot, _ id: UInt32, _ name: String) -> NSAttributedString?
{
  scene.spoken(
    name, of: id, spell: .accessibilitySpeechSpellOut,
    punctuation: .accessibilitySpeechPunctuation, language: .accessibilitySpeechLanguage)
}

/// Runs after each scene that UIKit shows, and without a revision when VoiceOver has asked for the
/// tree, which makes the elements of text that has no view.
@MainActor func refreshSpokenText(_ host: SessionView, _ revision: Revision?) {
  guard let scene = host.snapshot else { return }
  let held = objc_getAssociatedObject(host, SpokenText.key) as? SpokenText
  let spoken = held ?? SpokenText()
  if held == nil {
    objc_setAssociatedObject(host, SpokenText.key, spoken, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  spoken.apply(host, scene, revision.flatMap { scene.renamed(by: $0) })
}
