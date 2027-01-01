import UIKit

@MainActor func readLaunchAudit(_ view: SessionView) {
  let observer = KeptAudit(view)
  let key = unsafeBitCast(KeptAudit.self, to: UnsafeRawPointer.self)
  objc_setAssociatedObject(view, key, observer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  observer.sample()
}

@MainActor private final class KeptAudit {
  weak var view: SessionView?
  var pressed = false
  var previous = ""
  var attributes = Data()
  /// The folder is prepared: it is out of backups, and its attributes no longer change.
  var inspected = false
  let fill = DispatchSource.makeSignalSource(signal: SIGUSR1, queue: .global())
  init(_ view: SessionView) {
    self.view = view
    signal(SIGUSR1, SIG_IGN)
    // Takes memory until the system ends the app, and notes what was left. The compiler would
    // drop a plain `memset`.
    fill.setEventHandler {
      let file = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("kept-memory")
      let size = 64 << 20
      while let block = malloc(size) {
        memset_s(block, size, 1, size)
        try! "\(os_proc_available_memory())".write(to: file, atomically: true, encoding: .utf8)
      }
    }
    fill.activate()
  }

  func sample() {
    guard let view else { return }
    let texts = view.views.values.compactMap { ($0 as? UILabel)?.text }
    let text = texts.joined(separator: "\n")
    if !inspected {
      let support = FileManager.default.urls(
        for: .applicationSupportDirectory, in: .userDomainMask)[0]
      if let folders = FileManager.default.enumerator(
        at: support, includingPropertiesForKeys: [.isExcludedFromBackupKey]),
        let folder = folders.allObjects.compactMap({ $0 as? URL }).first(where: {
          $0.lastPathComponent == "operations"
        }),
        let attrs = try? FileManager.default.attributesOfItem(atPath: folder.path),
        let excluded = try? folder.resourceValues(forKeys: [.isExcludedFromBackupKey])
          .isExcludedFromBackup
      {
        let record: [String: Any] = [
          "path": folder.path, "excluded": excluded,
          "protection": attrs[.protectionKey] as? String ?? "",
          "mode": attrs[.posixPermissions] ?? 0,
        ]
        let file = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
          .appendingPathComponent("kept-folder")
        let data = try! JSONSerialization.data(withJSONObject: record, options: .sortedKeys)
        inspected = excluded && data == attributes
        attributes = data
        try! data.write(to: file, options: .atomic)
      }
    }
    if text != previous {
      previous = text
      let file = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("kept-status-\(ProcessInfo.processInfo.processIdentifier)")
      try! text.write(to: file, atomically: true, encoding: .utf8)
    }
    if !pressed, CommandLine.arguments.contains("--kept-press"),
      let button = view.views.values.compactMap({ $0 as? UIButton }).first
    {
      if CommandLine.arguments.contains("--kept-unwritable") {
        guard inspected else { return schedule() }
        let support = FileManager.default.urls(
          for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let folders = FileManager.default.enumerator(at: support, includingPropertiesForKeys: nil)!
        let folder = folders.allObjects.compactMap { $0 as? URL }.first {
          $0.lastPathComponent == "operations"
        }!
        guard FileManager.default.fileExists(atPath: folder.appendingPathComponent("lock").path)
        else { return schedule() }
        try! FileManager.default.setAttributes(
          [.posixPermissions: 0o500], ofItemAtPath: folder.path)
      }
      pressed = true
      button.sendActions(for: .touchUpInside)
    }
    schedule()
  }
  func schedule() {
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in self?.sample() }
  }
}
