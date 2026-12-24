import ExactAppModules
import Foundation
import Translation

final class ExactTranslationModule: ExactModule {}

struct LanguagePair: Sendable {
  let source: Locale.Language
  let target: Locale.Language

  init(_ source: String, _ target: String) {
    self.source = .init(identifier: source)
    self.target = .init(identifier: target)
  }

  func status() async -> String {
    // Only report a usable pair where an installed-only session exists.
    guard #available(iOS 26, macOS 26, *) else { return "unsupported" }
    switch await LanguageAvailability().status(from: source, to: target) {
    case .installed: return "installed"
    case .supported: return "supported"
    case .unsupported: return "unsupported"
    @unknown default: return "unsupported"
    }
  }
}
