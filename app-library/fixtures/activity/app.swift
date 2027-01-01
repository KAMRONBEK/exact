import ExactApp

final class Scoreboard {
  func refreshScore() -> Bool { true }

  func answer(_ id: String, _ name: String, _ value: String) -> Bool {
    !id.isEmpty && name == "add" && value == "3"
  }
}

let exactApp = exactExport(Scoreboard.self, "refreshScore", "answer")
