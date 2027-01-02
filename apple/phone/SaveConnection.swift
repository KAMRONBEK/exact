import Network
import UIKit

/// Answers one save with the record that the launcher waits for.
typealias SaveReply = @MainActor (Data) async throws -> Data

extension Data {
  var integer: Int { reduce(0) { ($0 << 8) | Int($1) } }

  /// The parts of a save. A big-endian 32-bit length precedes each.
  func saveParts(_ count: Int) throws -> [Data] {
    var rest = self
    let parts = try (0..<count).map { _ in
      let length = rest.prefix(4).integer
      guard rest.count >= length + 4 else { throw CocoaError(.fileReadCorruptFile) }
      defer { rest = rest.dropFirst(length + 4) }
      return Data(rest.dropFirst(4).prefix(length))
    }
    guard rest.isEmpty, !parts[0].isEmpty else { throw CocoaError(.fileReadCorruptFile) }
    return parts
  }
}

func saveReply(_ refusal: String?) throws -> Data {
  try JSONSerialization.data(
    withJSONObject: ["applied": refusal == nil, "reason": refusal ?? ""] as [String: Any])
}

func readPhoneBytes(_ count: Int, receive: (Int) async throws -> Data) async throws -> Data {
  var bytes = Data(capacity: count)
  while bytes.count < count {
    let part = try await receive(min(count - bytes.count, 64 * 1024))
    guard !part.isEmpty else { throw NWError.posix(.ECONNRESET) }
    bytes.append(part)
  }
  return bytes
}

extension NWConnection {
  func read(_ count: Int) async throws -> Data {
    try await readPhoneBytes(count) { limit in
      try await withCheckedThrowingContinuation { continuation in
        receive(minimumIncompleteLength: 1, maximumLength: limit) { data, _, _, error in
          if let data, error == nil {
            continuation.resume(returning: data)
          } else {
            continuation.resume(throwing: error ?? NWError.posix(.ECONNRESET))
          }
        }
      }
    }
  }

  func write(_ data: Data) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      send(
        content: data,
        completion: .contentProcessed { error in
          if let error { continuation.resume(throwing: error) } else { continuation.resume() }
        })
    }
  }
}

/// Wait until the scene shows its last frame and no dialog moves. A scene that closes ends the wait.
@MainActor func settled(
  waiting: (SessionView) -> Bool = { _ in false }, _ scene: () -> SessionView?
) async -> SessionView? {
  while !Task.isCancelled, let host = scene() {
    host.layoutIfNeeded()
    host.take()
    #if ALERTS
      let moving = host.dialogues.moving
    #else
      let moving = false
    #endif
    if !moving, host.presentationIsSettled, host.failure != nil || !waiting(host) { return host }
    try? await Task.sleep(nanoseconds: 10_000_000)
  }
  return nil
}
