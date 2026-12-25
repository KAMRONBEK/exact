import Foundation
import Network

// Only the example's local source can opt in. The stream never supplies a destination.
@MainActor
final class LoopbackRelay {
  private let connection: NWConnection
  private var pending = 0
  private var failure: (() -> Void)?

  init?(source: String, token: String?, failure: @escaping () -> Void) {
    guard source == "http://127.0.0.1:8090/frames", let token,
      token.wholeMatch(of: /[a-zA-Z0-9_-]{32,128}/) != nil
    else { return nil }
    self.failure = failure
    let options = NWProtocolWebSocket.Options()
    options.setAdditionalHeaders([
      ("Origin", "http://127.0.0.1:8090"), ("Authorization", "Bearer " + token),
    ])
    let parameters = NWParameters.tcp
    parameters.requiredInterfaceType = .loopback
    parameters.defaultProtocolStack.applicationProtocols.insert(options, at: 0)
    connection = NWConnection(
      to: .url(URL(string: "ws://127.0.0.1:8091/input")!), using: parameters)
    connection.stateUpdateHandler = { [weak self] state in
      switch state {
      case .failed, .waiting: MainActor.assumeIsolated { self?.fail() }
      default: break
      }
    }
    connection.start(queue: .main)
  }

  func send(_ event: VideoInput) {
    guard pending < 32, let data = try? JSONEncoder().encode(event), data.count <= 4096 else {
      return fail()
    }
    pending += 1
    let text = NWProtocolWebSocket.Metadata(opcode: .text)
    let context = NWConnection.ContentContext(identifier: "input", metadata: [text])
    connection.send(
      content: data, contentContext: context, isComplete: true,
      completion: .contentProcessed { [weak self] error in
        MainActor.assumeIsolated {
          self?.pending -= 1
          if error != nil { self?.fail() }
        }
      })
  }

  private func fail() {
    let notify = failure
    failure = nil
    connection.cancel()
    notify?()
  }

  // Cancelling drops queued records, so the last releases go out first.
  func stop() {
    failure = nil
    guard connection.state == .ready else { return connection.cancel() }
    connection.send(
      content: nil, contentContext: .finalMessage, isComplete: true,
      completion: .contentProcessed { [connection] _ in connection.cancel() })
  }
}
