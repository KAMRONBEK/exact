import AppKit
import ExactAppModules
import ExactModules

final class LessonModule: ExactModule, ExactDocumentWriter {
  private var text = ""
  private var document: NSDocument?

  func open(context: CallContext, args: LocalLesson_OpenArgs) async throws -> String {
    let waiting = FileManager.default.homeDirectoryForCurrentUser.appending(path: "waiting")
    while FileManager.default.fileExists(atPath: waiting.path) {
      try await Task.sleep(for: .milliseconds(5))
    }
    let path = ProcessInfo.processInfo.environment[document == nil ? "LESSON" : "LESSON_NEXT"]
    let saved = path.map(URL.init(fileURLWithPath:))
    let next = try saved.map {
      try String(contentsOf: $0.appending(path: "text.txt"), encoding: .utf8)
    }
    document = try self.context.openDocument(self, at: saved)
    text = next ?? text
    return text
  }

  func edit(context: CallContext, args: LocalLesson_EditArgs) async throws -> String {
    text = args.text
    document?.updateChangeCount(.changeDone)
    return text
  }

  func snapshot() throws -> String { text }

  nonisolated func write(_ text: String, to package: ExactDocumentPackage) async throws {
    if text.contains("!") { throw CocoaError(.fileWriteUnknown) }
    // The check holds each save open until it removes the file named after the text.
    let hold = FileManager.default.homeDirectoryForCurrentUser.appending(path: "hold")
    if FileManager.default.fileExists(atPath: hold.path) {
      let writing = hold.appending(path: text)
      try Data().write(to: writing)
      while FileManager.default.fileExists(atPath: writing.path) {
        try await Task.sleep(for: .milliseconds(5))
      }
    }
    if package.saved?.lastPathComponent == "Links.lesson" { try keepLinks(package) }
    try text.write(to: package.url.appending(path: "text.txt"), atomically: false, encoding: .utf8)
    if try !package.keep("media/audio.m4a") {
      let media = package.url.appending(path: "media")
      try FileManager.default.createDirectory(at: media, withIntermediateDirectories: false)
      try Data(repeating: 7, count: 1 << 20).write(to: media.appending(path: "audio.m4a"))
    }
  }
}

/// The saved package holds links to a file inside it and to files outside it.
private func keepLinks(_ package: ExactDocumentPackage) throws {
  func check(_ holds: Bool, _ path: String) throws {
    if !holds { throw CocoaError(.fileWriteUnknown, userInfo: [NSLocalizedDescriptionKey: path]) }
  }
  let refused = [
    "", "/", "/etc/hosts", "..", "../One.lesson/text.txt", "media/../text.txt", "./text.txt",
    "media//audio.m4a", "media/", "media", "out.txt", "out/text.txt",
  ]
  for path in refused { try check((try? package.keep(path)) == nil, "kept \(path)") }
  try check(try !package.keep("media/missing.m4a"), "found a missing file")
  let written = try FileManager.default.contentsOfDirectory(atPath: package.url.path)
  try check(written.isEmpty, "wrote \(written)")
  try check(try package.keep("in.txt"), "lost in.txt")
}
