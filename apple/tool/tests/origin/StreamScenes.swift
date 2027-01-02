import UIKit

extension LocalNotes {
  func run(_ first: LocalScene) async throws -> String {
    if CommandLine.arguments.contains("--compiled") {
      try await wait("latest caption and both counter values") {
        ids(first).contains("caption-general-done-12")
      }
      return "compiled"
    }
    func readers() -> Set<String> {
      let files = try! FileManager.default.contentsOfDirectory(atPath: URL.documentsDirectory.path)
      return Set(files.filter { $0.hasPrefix("reader-") }.map { String($0.dropFirst(7)) })
    }
    func live(_ scene: LocalScene) -> String? {
      ids(scene).first { $0.hasPrefix("live-live") }.map { String($0.dropFirst(9)) }
    }
    func started(_ scene: LocalScene, excluding old: Set<String>) async throws -> String {
      try await wait("two readers and a retired preview") {
        guard let id = live(scene), !old.contains(id),
          let preview = ids(scene).first(where: { $0.hasPrefix("first-") && $0.count > 6 })
        else { return false }
        let sample = String(preview.dropFirst(6))
        return readers().contains(id) && !readers().contains(sample)
      }
      return live(scene)!
    }
    let a = try await started(first, excluding: [])
    try press(first, "new")
    func other() -> LocalScene? {
      UIApplication.shared.connectedScenes.compactMap { $0.delegate as? LocalScene }
        .first { $0 !== first }
    }
    try await wait("second scene") { other() != nil }
    let second = other()!
    let b = try await started(second, excluding: [a])
    try await wait("both windows") { readers() == [a, b] && live(first) == a }
    try await tap(first, "leave")
    try await wait("only second reader") { readers() == [b] }
    try await tap(first, "back")
    let c = try await started(first, excluding: [a, b])
    try await tap(first, "reset")
    let d = try await started(first, excluding: [a, b, c])
    try await wait("fresh reader after reset") { readers() == [b, d] && live(second) == b }
    second.sceneDidDisconnect(second.window!.windowScene!)
    try await wait("first reader remains") { readers() == [d] && live(first) == d }
    first.sceneDidDisconnect(first.window!.windowScene!)
    try await wait("last reader closed") { readers().isEmpty }
    return "streams"
  }
}
