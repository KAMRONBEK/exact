import CryptoKit
import Network
import UIKit

// Only the hosts of `exact dev ios --phone` have this client. A connection can carry one save and
// its reply.
struct Pairing: Decodable {
  let host: String
  let port: UInt16
  let identity: [UInt8]
  let key: [UInt8]

  /// What the launcher put into the bundle before it signed the app.
  static func bundled() -> Pairing? {
    guard let file = Bundle.main.url(forResource: "ExactPhone", withExtension: "json"),
      let pairing = try? JSONDecoder().decode(Pairing.self, from: Data(contentsOf: file)),
      pairing.port > 0, pairing.key.count == 32, pairing.identity.count == 16
    else { return nil }
    return pairing
  }

  func exchange(_ connection: NWConnection, save: SaveReply) async throws {
    typealias MAC = HMAC<SHA256>
    let secret = SymmetricKey(data: key)
    let random = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
    let hello = Data(identity) + random
    try await connection.write(hello)
    let challenge = try await connection.read(64)
    func message(_ role: String) -> Data { Data(role.utf8) + hello + challenge.prefix(32) }
    func derive(_ role: String) -> Data {
      Data(MAC.authenticationCode(for: message(role), using: secret))
    }
    guard
      MAC.isValidAuthenticationCode(
        challenge.suffix(32), authenticating: message("mac"), using: secret)
    else { throw CocoaError(.fileReadCorruptFile) }
    try await connection.write(derive("phone"))

    let length = try await connection.read(4).integer
    guard (28...((1 << 24) + 28)).contains(length) else { throw CocoaError(.fileReadTooLarge) }
    let box = try await AES.GCM.SealedBox(combined: connection.read(length))
    let edit = try AES.GCM.open(box, using: SymmetricKey(data: derive("save")))
    let reply = try await save(edit)
    let sealed = try AES.GCM.seal(reply, using: SymmetricKey(data: derive("reply"))).combined!
    var size = UInt32(sealed.count).bigEndian
    try await connection.write(withUnsafeBytes(of: &size) { Data($0) } + sealed)
  }
}

@MainActor
final class PhoneSaves {
  static let key = unsafeBitCast(PhoneSaves.self, to: UnsafeRawPointer.self)
  var task: Task<Void, Never>?

  init(_ pairing: Pairing, _ save: @escaping SaveReply) {
    task = Task {
      let tcp = NWProtocolTCP.Options()
      tcp.enableKeepalive = true
      tcp.keepaliveIdle = 10
      // An attempt and the pause after it end within the time that a save waits for the phone.
      tcp.connectionTimeout = 4
      while !Task.isCancelled {
        let connection = NWConnection(
          host: NWEndpoint.Host(pairing.host),
          port: NWEndpoint.Port(rawValue: pairing.port)!, using: NWParameters(tls: nil, tcp: tcp))
        // A refused connection can wait indefinitely for a network path change.
        connection.stateUpdateHandler = { [weak connection] state in
          if case .waiting = state { connection?.cancel() }
        }
        connection.start(queue: .global(qos: .userInitiated))
        do {
          try await withTaskCancellationHandler {
            try await pairing.exchange(connection, save: save)
          } onCancel: {
            connection.cancel()
          }
          connection.cancel()
        } catch {
          connection.cancel()
          try? await Task.sleep(nanoseconds: 1_000_000_000)
        }
      }
    }
  }
}

@MainActor func startLiveDevReloader(_ screen: ScreenController) {
  guard let pairing = Pairing.bundled(), let save = phoneSaves(screen) else { return }
  objc_setAssociatedObject(
    screen, PhoneSaves.key, PhoneSaves(pairing, save), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func stopLiveDevReloader(_ screen: ScreenController?) {
  guard let screen, let saves = objc_getAssociatedObject(screen, PhoneSaves.key) as? PhoneSaves
  else { return }
  saves.task?.cancel()
  objc_setAssociatedObject(screen, PhoneSaves.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}
