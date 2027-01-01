import ExactApp

final class Readout {
  func greeting() async throws -> String { "Pulse" }
}

let exactApp = exactExport(Readout.self, "greeting")
