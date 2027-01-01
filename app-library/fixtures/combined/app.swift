import ExactApp
import ExactPackages

final class Score {
  func badge(_ step: Double) async throws -> String {
    let info = try await ExactPackages.Device.getInfo()
    return "swift:\(info.os):\(Int(step))"
  }
}

func scale(_ value: Double) -> Double { value * 10 }

let exactApp = exactExport(Score.self, "badge", direct: "scale")
