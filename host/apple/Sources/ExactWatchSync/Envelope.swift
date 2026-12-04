// The retained WCSession dictionary contains plaintext state and only sealed secrets.
import CryptoKit
import Foundation
import CoreFoundation

struct WatchEnvelope: Codable {
    enum Format: Int {
        case one = 1, two = 2
    }
    static var format2Available: Bool {
        if #available(iOS 26, macOS 26, watchOS 26, tvOS 26, visionOS 26, *) { return true }
        return false
    }
    static let publicKey2Bytes = 1_216
    private static let info1 = Data("Exact watch sync v1".utf8)
    private static let info2 = Data("Exact watch sync v2".utf8)
    /// The largest application context this transport submits, in bytes, measured as the
    /// binary property list of the dictionary handed to WatchConnectivity.
    static let limit = 60_000
    let format: Int
    let recipient: String
    let sender: String
    let revision: UInt64
    let state: [String: String?]
    let names: [String]
    let encapsulated: Data
    let ciphertext: Data

    static func decode(_ data: Data) -> Self? {
        guard data.count <= limit else { return nil }
        return try? JSONDecoder().decode(Self.self, from: data)
    }

    private struct Header: Codable {
        let format: Int
        let recipient: String
        let sender: String
        let revision: UInt64
        let state: [String: String?]
        let names: [String]
    }
    /// Authenticated header and plaintext secrets JSON; keeps Foundation's slash escaping so format 1 is frozen.
    static func wireData<T: Encodable>(_ value: T) throws -> Data {
        let encoder = JSONEncoder(); encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(value)
    }
    /// Outer envelope JSON matching `WatchStore.submit`'s WatchConnectivity encoding.
    static func outerData<T: Encodable>(_ value: T) throws -> Data {
        let encoder = JSONEncoder(); encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return try encoder.encode(value)
    }
    func hasValidHeader(recipient expected: String? = nil) -> Bool {
        Format(rawValue: format) != nil
            && (expected == nil || self.recipient == expected)
            && revision > 0
            && names == names.sorted()
            && Set(names).count == names.count
            && state.keys.allSatisfy { $0.hasPrefix("exact.state.") }
    }
    private var header: Data {
        get throws { try Self.wireData(Header(format: format, recipient: recipient, sender: sender, revision: revision, state: state, names: names)) }
    }
    static func seal(snapshot: [String: Any], recipient: String, format: Format = .one, publicKey: Data) throws -> Self {
        guard let sender = snapshot["sender"] as? String,
              let number = snapshot["revision"] as? NSNumber,
              CFGetTypeID(number) != CFBooleanGetTypeID(),
              let revision = UInt64(number.stringValue), revision > 0,
              let values = snapshot["values"] as? [String: Any] else { throw Failure.invalid }
        var state: [String: String?] = [:], secrets: [String: String?] = [:]
        for (name, value) in values {
            guard value is String || value is NSNull else { throw Failure.invalid }
            if name.hasPrefix("exact.state.") { state[name] = .some(value as? String) }
            else { secrets[name] = .some(value as? String) }
        }
        let names = secrets.keys.sorted()
        let bare = Self(format: format.rawValue, recipient: recipient, sender: sender, revision: revision, state: state, names: names, encapsulated: Data(), ciphertext: Data())
        // One fresh HPKE context per complete snapshot: delivery may skip revisions.
        var hpke: HPKE.Sender
        switch format {
        case .one:
            let key = try Curve25519.KeyAgreement.PublicKey(rawRepresentation: publicKey)
            hpke = try HPKE.Sender(recipientKey: key, ciphersuite: .Curve25519_SHA256_ChachaPoly, info: info1)
        case .two:
            guard #available(iOS 26, macOS 26, watchOS 26, tvOS 26, visionOS 26, *) else { throw Failure.unavailable }
            let key = try XWingMLKEM768X25519.PublicKey(rawRepresentation: publicKey)
            hpke = try HPKE.Sender(recipientKey: key, ciphersuite: .XWingMLKEM768X25519_SHA256_AES_GCM_256, info: info2)
        }
        let sealed = try hpke.seal(wireData(secrets), authenticating: bare.header)
        return Self(format: format.rawValue, recipient: recipient, sender: sender, revision: revision, state: state, names: names, encapsulated: hpke.encapsulatedKey, ciphertext: sealed)
    }
    func decrypt(recipient: String, key: Curve25519.KeyAgreement.PrivateKey?, seed: Data?) throws -> Data {
        guard hasValidHeader(recipient: recipient), let version = Format(rawValue: format) else { throw Failure.invalid }
        var hpke: HPKE.Recipient
        switch version {
        case .one:
            guard let key else { throw Failure.invalid }
            hpke = try HPKE.Recipient(privateKey: key, ciphersuite: .Curve25519_SHA256_ChachaPoly, info: Self.info1, encapsulatedKey: encapsulated)
        case .two:
            guard let seed, #available(iOS 26, macOS 26, watchOS 26, tvOS 26, visionOS 26, *) else { throw Failure.invalid }
            let key = try XWingMLKEM768X25519.PrivateKey(seedRepresentation: seed, publicKey: nil)
            hpke = try HPKE.Recipient(privateKey: key, ciphersuite: .XWingMLKEM768X25519_SHA256_AES_GCM_256, info: Self.info2, encapsulatedKey: encapsulated)
        }
        return try hpke.open(ciphertext, authenticating: header)
    }
    func snapshot(_ clear: Data) throws -> [String: Any] {
        let secrets = try JSONDecoder().decode([String: String?].self, from: clear)
        guard secrets.keys.sorted() == names, names.allSatisfy({ !$0.hasPrefix("exact.") }) else { throw Failure.invalid }
        var values: [String: Any] = [:]
        for (name, value) in state.merging(secrets, uniquingKeysWith: { a, _ in a }) { values[name] = value as Any? ?? NSNull() }
        return ["sender": sender, "revision": revision, "values": values]
    }
    enum Failure: Error {
        case invalid, keychain
        /// The store refuses the request for good.
        case refused
        /// The sealed snapshot exceeds `limit`, the most WatchConnectivity is handed.
        case oversized
        /// The store could not finish now.
        case unavailable
        case floorUnavailable
        case noKey(floored: Bool)
    }
}
