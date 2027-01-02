import ExactApp
import ExactTypes

final class Score {
  func points(_ args: points__options, _ out: EveryStream<Double>) async throws {
    for n in 0..<Int(args.n) {
      guard out.trySend(2 * Double(n)) == .sent else { return }
    }
    try await out.send(2 * args.n)
  }
}

let exactApp = exactExport(Score.self, "points")
