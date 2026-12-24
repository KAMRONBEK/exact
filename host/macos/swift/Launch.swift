// App-owned work starts on the main actor before any window or store opens.
@MainActor protocol ExactLaunchPart {
  static func launch() throws -> () -> Void
}

protocol ExactLaunchDefaults: ExactLaunchPart {
  static func registrationDefaults() -> [String: Any]
}

protocol ExactQuitDelay: ExactLaunchPart {
  static func quitDelay() -> TimeInterval
}

struct MacLaunchParts {
  @MainActor static func registerDefaults() {
    for case let part as ExactLaunchDefaults.Type in macLaunchParts {
      UserDefaults.standard.register(defaults: part.registrationDefaults())
    }
  }

  @MainActor var quitDelay: TimeInterval {
    guard !cleanup.isEmpty else { return 0 }
    var longest: TimeInterval = 0
    for case let part as ExactQuitDelay.Type in macLaunchParts {
      let delay = part.quitDelay()
      if delay.isFinite { longest = max(longest, delay) }
    }
    return min(1, longest)
  }

  private var cleanup: [() -> Void] = []

  @MainActor mutating func start() -> Bool {
    for part in macLaunchParts {
      do {
        cleanup.append(try part.launch())
      } catch {
        stop()
        fputs("exact-macos: could not start \(part): \(error)\n", stderr)
        return false
      }
    }
    return true
  }

  @MainActor mutating func stop() {
    while let close = cleanup.popLast() { close() }
  }
}
