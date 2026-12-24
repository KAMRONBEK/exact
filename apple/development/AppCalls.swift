import Darwin
import UIKit

final class AppCallListener {
  private let listener: HostListener
  private let calls: UnsafeMutableRawPointer
  private var droppedDelivery = false
  private var tapped = false
  private let notices = socket(AF_UNIX, SOCK_DGRAM, 0)
  private var noticed: CFRunLoopObserver?
  private var noticeDue = false, retrying = false

  init(_ host: SessionView, _ path: String) throws {
    listener = try HostListener(host, path)
    calls = exact_app_calls_create()!
    guard notices >= 0 else { throw NSError(domain: "create notice socket", code: Int(errno)) }
    listener.accepting?.setEventHandler { [weak self] in self?.acceptConnection() }
    let beside = (path as NSString).deletingPathExtension + ".wake"
    var address = try listenerAddress(beside)
    // On live time a timer can release a call with no record to carry it. Look when the run
    // loop is about to wait, after the turn, and tell the session to take it.
    noticed = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0
    ) { [weak self] _, _ in
      guard let self, listener.host.wake.live, listener.client >= 0,
        let session = listener.host.session,
        exact_app_calls_released(calls, session) || noticeDue
      else { return }
      noticeDue = withListenerAddress(&address) {
        sendto(self.notices, "r", 1, MSG_DONTWAIT, $0, $1) != 1
      }
      // An idle run loop would not come back here to send it again.
      guard noticeDue, !retrying else { return }
      retrying = true
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak self] in
        self?.retrying = false
      }
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), noticed, .commonModes)
  }

  deinit {
    if let noticed { CFRunLoopRemoveObserver(CFRunLoopGetMain(), noticed, .commonModes) }
    Darwin.close(notices)
    exact_app_calls_free(calls)
  }

  private func acceptConnection() {
    guard listener.client < 0 else {
      listener.acceptConnection()
      return
    }
    listener.acceptConnection()
    let acceptedOn = listener.connection
    listener.reading?.setEventHandler { [weak self] in
      guard let self, listener.connection == acceptedOn else { return }
      self.receive()
    }
  }

  private func receive() {
    var bytes = [UInt8](repeating: 0, count: 65536)
    let count = Darwin.read(listener.client, &bytes, bytes.count)
    guard count > 0 else {
      listener.disconnect()
      return
    }
    listener.buffer.append(contentsOf: bytes.prefix(count))
    guard listener.buffer.count <= 2_097_152 else {
      listener.disconnect()
      return
    }
    guard let end = listener.buffer.firstIndex(of: 10) else { return }
    let record = Data(listener.buffer[..<end])
    listener.buffer.removeSubrange(...end)
    let receivedOn = listener.connection
    listener.settled { [self] in
      guard listener.connection == receivedOn else { return }
      if !exchangeAppCalls(record) { listener.act(record) }
    }
  }

  private func exchangeAppCalls(_ record: Data) -> Bool {
    guard let wire = (try? JSONSerialization.jsonObject(with: record)) as? [String: Any],
      wire["app_calls"] != nil
    else {
      return false
    }
    let seed = listener.seed
    let answer = record.withUnsafeBytes { bytes in
      stringBytes {
        exact_app_calls_exchange(
          calls, listener.host.session!, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count,
          seed == "abort-app-call", $0)
      }
    }
    guard var value = (try? JSONSerialization.jsonObject(with: Data(answer.utf8))) as? [String: Any]
    else {
      listener.send(["error": "the resident engine did not return an app-call record"])
      return true
    }
    let receivedOn = listener.connection
    listener.settled { [self] in
      guard listener.connection == receivedOn else { return }
      let revision = listener.host.snapshot?.header.revision ?? 0
      value["at"] = ["applied": revision, "presented": revision]
      let client = FileHandle(fileDescriptor: listener.client, closeOnDealloc: false)
      do {
        if seed == "truncate-app-call-answer" || seed == "drop-app-call-answer",
          !droppedDelivery,
          let delivery = (wire["app_calls"] as? [String: Any])?["deliver"],
          delivery is [String: Any],
          (value["appCalls"] as? [String: Any])?["verdict"] as? String == "Accepted"
        {
          droppedDelivery = true
          if seed == "truncate-app-call-answer" { try client.write(contentsOf: Data("{".utf8)) }
          listener.disconnect()
          return
        }
        var bytes = try JSONSerialization.data(withJSONObject: value)
        bytes.append(10)
        try client.write(contentsOf: bytes)
        if seed == "tap-app-call-from-uikit", wire["app_calls"] as? String == "inspect", !tapped {
          tapped = true
          DispatchQueue.main.async { [weak self] in self?.tapFixtureButton() }
        }
      } catch { NSLog("listener answer refused: %@", String(describing: error)) }
    }
    return true
  }

  private func tapFixtureButton() {
    let host = listener.host
    guard
      let button = host.views.first(where: { id, view in
        view is UIButton && host.snapshot?.name(id) == "Replace"
      })?.value as? UIControl, let window = button.window
    else {
      NSLog("app-call tap fixture has no mounted Replace button")
      return
    }
    do { try pointPress(button, in: window) } catch {
      NSLog("app-call tap fixture refused: %@", String(describing: error))
    }
  }
}

typealias ResidentListener = AppCallListener
