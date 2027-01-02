import UIKit

@MainActor func observeLocalScenes(_ startup: OriginStartup, _ event: String) {
  guard event == "mounted", CommandLine.arguments.contains("--local-scenes"),
    let first = startup as? LocalScene, first.identity == 1,
    first.window?.windowScene?.delegate === first
  else { return }
  Task { @MainActor in
    let check = LocalNotes()
    do {
      check.write(try await check.run(first))
    } catch {
      check.write((error as? LocalNotes.Failure)?.reason ?? String(describing: error))
    }
  }
}

@MainActor struct LocalNotes {
  struct Failure: Error { let reason: String }

  func write(_ result: String) {
    let file = URL.documentsDirectory.appendingPathComponent("scenes.json")
    try! JSONEncoder().encode(["result": result]).write(to: file, options: .atomic)
  }

  func wait(_ reason: String, _ ready: () -> Bool) async throws {
    let deadline = ContinuousClock.now + .seconds(15)
    while !ready() {
      guard ContinuousClock.now < deadline else { throw Failure(reason: reason) }
      try await Task.sleep(for: .milliseconds(50))
    }
  }

  func ids(_ scene: LocalScene) -> [String] {
    scene.mounted?.testIdentifiers.names.values.map(\.value) ?? []
  }

  func press(_ scene: LocalScene, _ name: String) throws {
    guard let page = scene.mounted, let snapshot = page.snapshot,
      let id = page.testIdentifiers.names.first(where: { $0.value.value == name })?.key,
      let node = snapshot.node(id)
    else { throw Failure(reason: "Missing \(name) in \(ids(scene))") }
    page.dispatchPress(id, generation: node.generation, snapshot: snapshot)
  }

  func tap(_ scene: LocalScene, _ name: String) async throws {
    try press(scene, name)
    await withCheckedContinuation { continuation in
      DispatchQueue.main.async { continuation.resume() }
    }
    try await wait("present " + name) { scene.mounted?.acknowledgement == nil }
  }
}
