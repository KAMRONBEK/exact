import Darwin
import Foundation

final class Transaction: URLSessionTaskTransactionMetrics, @unchecked Sendable {
  let began: Date?
  let sent: URLRequest
  init(_ began: Bool, _ method: String) {
    self.began = began ? Date() : nil
    var sent = URLRequest(url: URL(string: "http://localhost/")!)
    sent.httpMethod = method
    self.sent = sent
    super.init()
  }
  override var requestStartDate: Date? { began }
  override var request: URLRequest { sent }
}
final class Metrics: URLSessionTaskMetrics, @unchecked Sendable {
  let transactions: [URLSessionTaskTransactionMetrics]
  let redirects: Int
  init(_ started: [Bool], redirects: Int = 0, method: String = "POST") {
    transactions = started.map { Transaction($0, method) }
    self.redirects = redirects
    super.init()
  }
  override var transactionMetrics: [URLSessionTaskTransactionMetrics] { transactions }
  override var redirectCount: Int { redirects }
}
final class RedirectProof: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
  let done = DispatchSemaphore(value: 0)
  var proof = RequestProof()
  var unsent = false
  var errorCode: URLError.Code?
  func urlSession(
    _ session: URLSession, task: URLSessionTask, didFinishCollecting metrics: URLSessionTaskMetrics
  ) {
    proof.collect(metrics)
  }
  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    unsent = proof.isUnsent(error)
    errorCode = (error as? URLError)?.code
    done.signal()
  }
}

@main struct FailedWrite {
  static func main() {
    var failures = [String]()
    func expect(_ condition: Bool, _ label: String) {
      if !condition {
        failures.append(label)
        print("FAIL \(label)")
      }
    }
    let safe: [URLError.Code] = [
      .cannotFindHost, .dnsLookupFailed, .cannotConnectToHost,
      .secureConnectionFailed, .serverCertificateHasBadDate, .serverCertificateUntrusted,
      .serverCertificateHasUnknownRoot, .serverCertificateNotYetValid,
      .clientCertificateRejected, .clientCertificateRequired,
      .notConnectedToInternet, .dataNotAllowed, .internationalRoamingOff,
    ]
    let unsafe: [URLError.Code] = [
      .timedOut, .networkConnectionLost,
      .callIsActive, .cancelled, .badServerResponse,
      .cannotLoadFromNetwork, .resourceUnavailable, .unknown, .badURL, .unsupportedURL,
    ]
    for code in safe + unsafe {
      let error = URLError(code)
      var proof = RequestProof()
      expect(!proof.isUnsent(error), "missing metrics \(code.rawValue)")
      proof.collect(Metrics([false]))
      expect(proof.isUnsent(error) == safe.contains(code), "code \(code.rawValue)")
      proof.collect(Metrics([true, false]))
      expect(!proof.isUnsent(error), "earlier attempt \(code.rawValue)")
      var get = RequestProof()
      get.collect(Metrics([false], method: "GET"))
      expect(!get.isUnsent(error), "GET \(code.rawValue)")
      var redirect = RequestProof()
      redirect.collect(Metrics([false], redirects: 1))
      expect(!redirect.isUnsent(error), "redirect count \(code.rawValue)")
    }
    var proof = RequestProof()
    proof.collect(Metrics([false]))
    expect(!proof.isUnsent(NSError(domain: NSPOSIXErrorDomain, code: -1004)), "foreign domain")
    expect(!proof.isUnsent(nil), "no error")

    let factories: [(String, () -> WriteClient)] = [
      ("Contract", { CarrierClient() }), ("Account", { AccountClient() }),
      ("Account actor", { AccountClient(streaming: true) }),
      ("app.ts", { HopClient() }), ("compiled", { LibraryClient() }),
      ("app.ts file", { HopClient(file: true) }),
      ("compiled file", { LibraryClient(kind: 3) }),
      ("compiled stream", { LibraryClient(kind: 2) }),
    ]
    let faults = Set(CommandLine.arguments.dropFirst())
    for (name, make) in factories {
      for method in ["POST", "PUT", "DELETE"] {
        for body in [Data(), Data("payload".utf8)] {
          for mode in ["close", "reset", "gone"] {
            let reset = mode == "reset"
            // Nothing promises that the write reuses the connection of the first request.
            let reuses = !name.hasPrefix("app.ts") && name != "Account actor"
            var client: WriteClient! = nil
            var server: LocalServer! = nil
            var outcome = Outcome()
            for _ in 0..<5 {
              client?.close()
              server?.close()
              client = make()
              server = LocalServer { peer, request in
                if request.path == "/warm" {
                  LocalServer.reply(peer)
                  return true
                }
                if reset { LocalServer.reset(peer) }
                if mode == "gone" { server.stopListening() }
                return false
              }
              let warm = client.send(server.origin + "/warm", "GET", Data())
              expect(warm.status == 200, "\(name) warm")
              outcome = client.send(server.origin + "/drop", method, body)
              if !reuses || Set(server.requests.map(\.connection)).count == 1 { break }
            }
            if name.hasPrefix("compiled") && faults.contains("success") { outcome = Outcome() }
            if name.hasPrefix("compiled") && faults.contains("compiled-unsent") {
              outcome = Outcome(failure: 10, failed: true)
            }
            if faults.contains("repeat") && method == "PUT" && body.isEmpty {
              _ = client.send(server.origin + "/drop", method, body)
            }
            client.close()
            server.close()
            let writes = server.requests.filter { $0.path == "/drop" }
            let label =
              "\(name) \(method) \(body.count) reset=\(reset)"
              + (mode == "gone" ? " listener=gone" : "")
            expect(writes.count == 1, "\(label) repeats=\(writes.count)")
            expect(writes.first?.body == body && writes.first?.method == method, "\(label) request")
            expect(outcome.status == 0, "\(label) failed answer")
            expect(outcome.failed, "\(label) terminal failure")
            if name.hasPrefix("compiled") {
              expect([0, 2].contains(outcome.failure), "\(label) unknown")
            }
            if name == "Contract" { expect(outcome.failure == 0, "\(label) unknown") }
            if name.hasPrefix("Account") { expect(outcome.failure == 1, "\(label) unknown") }
            if reuses {
              expect(
                server.requests.first?.connection == writes.first?.connection,
                "\(label) reused connection")
            }
            print("\(label) hits=\(writes.count)")
          }
        }
      }
    }
    let closed = LocalServer { _, _ in false }
    let closedOrigin = closed.origin
    closed.close()
    for (name, make) in factories.filter({ !$0.0.hasPrefix("app.ts") }) {
      let client = make()
      let unsent = name == "Contract" ? 4 : name.hasPrefix("Account") ? 5 : 10
      let read = client.send(closedOrigin, "GET", Data())
      expect(read.failed && read.failure != unsent, "\(name) GET is never proved unsent")
      if name == "compiled" { expect(read.failure == 2, "compiled read reason") }
      for url in [closedOrigin, "http://nothing.invalid/"] {
        let result = client.send(url, "POST", Data("payload".utf8))
        expect(result.failure == unsent, "\(name) unsent \(url) got=\(result.failure)")
      }
      let plain = LocalServer(onAccept: { peer in
        var hello = [UInt8](repeating: 0, count: 16_384)
        precondition(Darwin.read(peer, &hello, hello.count) > 0)
        LocalServer.reply(peer)
        return false
      }) { _, _ in false }
      let tls = client.send("https://127.0.0.1:\(plain.port)/", "POST", Data("payload".utf8))
      expect(tls.failure == unsent, "\(name) TLS before request got=\(tls.failure)")
      plain.close()
      let redirect = LocalServer { peer, _ in
        LocalServer.reply(peer, status: 307, headers: "Location: \(closedOrigin)/\r\n")
        return false
      }
      let result = client.send(redirect.origin, "POST", Data())
      expect(
        name == "Contract" ? result.failure == 1 : result.status == 307,
        "\(name) redirect admission")
      client.close()
      redirect.close()
    }
    let redirect = LocalServer { peer, _ in
      LocalServer.reply(peer, status: 307, headers: "Location: \(closedOrigin)/\r\n")
      return false
    }
    let delegate = RedirectProof()
    let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
    var request = URLRequest(url: URL(string: redirect.origin)!)
    request.httpMethod = "POST"
    session.dataTask(with: request).resume()
    precondition(delegate.done.wait(timeout: .now() + 15) == .success)
    expect(!delegate.unsent, "followed redirect is unknown")
    session.invalidateAndCancel()
    redirect.close()
    let silent = LocalServer { _, _ in true }
    let timeout = RedirectProof()
    let timedSession = URLSession(configuration: .ephemeral, delegate: timeout, delegateQueue: nil)
    var timedRequest = URLRequest(url: URL(string: silent.origin)!)
    timedRequest.httpMethod = "POST"
    timedRequest.timeoutInterval = 0.25
    timedSession.dataTask(with: timedRequest).resume()
    precondition(timeout.done.wait(timeout: .now() + 15) == .success)
    expect(timeout.errorCode == .timedOut && !timeout.unsent, "timeout stays uncertain")
    timedSession.invalidateAndCancel()
    silent.close()
    print(failures.isEmpty ? "failed writes proved" : "\(failures.count) failures")
    exit(failures.isEmpty ? 0 : 1)
  }
}
