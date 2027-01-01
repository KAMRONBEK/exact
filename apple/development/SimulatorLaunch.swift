import Foundation

// An external launch has no command line. Only resume the launcher of this
// installation, and only while its private directory still exists.
private enum SimulatorLaunch {
  static let endpoint: URL? = {
    let args = CommandLine.arguments
    let marker = FileManager.default.temporaryDirectory.appendingPathComponent("exact-launch")
    let bundle = Bundle.main.bundlePath
    if let index = args.firstIndex(where: { $0 == "--live-revision" || $0 == "--edit-socket" }),
      index + 1 < args.count
    {
      let path = args[index + 1]
      do {
        try JSONEncoder().encode([bundle, path]).write(to: marker, options: .atomic)
      } catch {
        NSLog("Exact cannot remember the development launch: %@", error.localizedDescription)
      }
      return URL(fileURLWithPath: path)
    }
    guard !args.contains("--url"), !args.contains("--host-socket"),
      let data = try? Data(contentsOf: marker),
      let saved = try? JSONDecoder().decode([String].self, from: data),
      saved.count == 2, saved[0] == bundle
    else { return nil }
    let path = URL(fileURLWithPath: saved[1])
    let dir = path.deletingLastPathComponent()
    guard dir.path.hasPrefix("/tmp/exact-edit-"), dir.deletingLastPathComponent().path == "/tmp",
      FileManager.default.fileExists(atPath: dir.path)
    else { return nil }
    return path
  }()
  static let address = endpoint?.deletingLastPathComponent().appendingPathComponent("url")
}

func simulatorArgument(_ name: String) -> String? {
  // Any absent argument remembers the launcher, also in a host without a WindowHost.
  let endpoint = SimulatorLaunch.endpoint
  switch name {
  case "--live-revision":
    guard let path = endpoint, path.lastPathComponent == "live.json" else {
      return nil
    }
    return path.path
  case "--url":
    guard let address = SimulatorLaunch.address else { return nil }
    return try? String(contentsOf: address, encoding: .utf8)
  default: return nil
  }
}

func saveSimulatorURL(_ url: String) {
  guard !url.isEmpty, let address = SimulatorLaunch.address else { return }
  do {
    try url.write(to: address, atomically: true, encoding: .utf8)
  } catch {
    NSLog("Exact cannot save the development URL: %@", error.localizedDescription)
  }
}
