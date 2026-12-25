import CoreMIDI
import ExactAppModules
import ExactModules
import Foundation

final class MidiModule: ExactModule {
  private let inbox = MidiInbox()
  private var client = MIDIClientRef()
  private var port = MIDIPortRef()
  private var sources: [(id: Int32, name: String, endpoint: MIDIEndpointRef)] = []
  private var connected: [Int32: MIDIEndpointRef] = [:]

  func openMidi(context: CallContext, args: LocalMidi_OpenMidiArgs) async throws -> String {
    if client != 0 { return "granted" }
    // Core MIDI calls both blocks on threads of its own.
    let changed: MIDINotifyBlock = { @Sendable [weak self] _ in
      Task { @MainActor in self?.refresh() }
    }
    let heard: MIDIReceiveBlock = { @Sendable [inbox] list, source in
      inbox.receive(list, from: Int32(truncatingIfNeeded: Int(bitPattern: source)))
    }
    guard MIDIClientCreateWithBlock("Notes" as CFString, &client, changed) == noErr,
      MIDIInputPortCreateWithProtocol(client, "Notes" as CFString, ._1_0, &port, heard) == noErr
    else {
      close()
      return "unavailable"
    }
    refresh()
    return "granted"
  }

  func connectInput(context: CallContext, args: LocalMidi_ConnectInputArgs) async throws -> Bool {
    guard let source = sources.first(where: { String($0.id) == args.id }) else { return false }
    if connected[source.id] != nil { return true }
    inbox.open(source.id)
    let tag = UnsafeMutableRawPointer(bitPattern: Int(source.id))
    guard MIDIPortConnectSource(port, source.endpoint, tag) == noErr else {
      inbox.close(source.id)
      return false
    }
    connected[source.id] = source.endpoint
    return true
  }

  func disconnectInput(context: CallContext, args: LocalMidi_DisconnectInputArgs) async throws {
    if let id = Int32(args.id) { disconnect(id) }
  }

  func readMidi(context: CallContext, args: LocalMidi_ReadMidiArgs) async throws -> MidiRead {
    let (notes, missed) = inbox.take()
    let inputs = sources.map {
      MidiInput(id: String($0.id), name: $0.name, connected: connected[$0.id] != nil)
    }
    return MidiRead(inputs: inputs, notes: notes, missed: missed)
  }

  func closeMidi(context: CallContext, args: LocalMidi_CloseMidiArgs) async throws { close() }

  override func destroy() { close() }

  private func close() {
    // Disposing of the client also disposes of its port and connections.
    if client != 0 { MIDIClientDispose(client) }
    client = 0
    port = 0
    sources = []
    connected = [:]
    inbox.reset()
  }

  private func refresh() {
    guard client != 0 else { return }
    sources = (0..<MIDIGetNumberOfSources()).compactMap { index in
      let endpoint = MIDIGetSource(index)
      var id: Int32 = 0
      guard MIDIObjectGetIntegerProperty(endpoint, kMIDIPropertyUniqueID, &id) == noErr
      else { return nil }
      let names = [kMIDIPropertyDisplayName, kMIDIPropertyName].lazy.compactMap { key in
        var name: Unmanaged<CFString>?
        return MIDIObjectGetStringProperty(endpoint, key, &name) == noErr
          ? name?.takeRetainedValue() as String? : nil
      }
      return (id, names.first ?? "", endpoint)
    }
    for (id, endpoint) in connected
    where !sources.contains(where: { $0.id == id && $0.endpoint == endpoint }) {
      disconnect(id)
    }
  }

  private func disconnect(_ id: Int32) {
    guard let endpoint = connected.removeValue(forKey: id) else { return }
    MIDIPortDisconnectSource(port, endpoint)
    inbox.close(id)
  }
}

/// The notes the app has yet to read. The input thread writes here, the main actor reads.
private final class MidiInbox: @unchecked Sendable {
  private struct Key: Hashable { let channel: UInt8, note: UInt8 }
  private struct Source { let inbox: MidiInbox, id: Int32 }
  private let lock = NSLock()
  private var notes: [MidiNote] = []
  private var missed: Int64 = 0
  private var held: [Int32: Set<Key>] = [:]
  private let ticksPerMs: Double = {
    var base = mach_timebase_info()
    mach_timebase_info(&base)
    return 1e6 * Double(base.denom) / Double(base.numer)
  }()

  func open(_ id: Int32) { lock.withLock { held[id] = [] } }

  func close(_ id: Int32) {
    lock.withLock {
      let now = mach_absolute_time()
      for key in held.removeValue(forKey: id) ?? [] { add(id, key, 0, down: false, now) }
    }
  }

  func reset() {
    lock.withLock {
      held = [:]
      notes = []
      missed = 0
    }
  }

  func take() -> ([MidiNote], Int64) {
    lock.withLock {
      defer {
        notes = []
        missed = 0
      }
      return (notes, missed)
    }
  }

  func receive(_ list: UnsafePointer<MIDIEventList>, from id: Int32) {
    lock.withLock {
      // A message can still arrive after its input was closed.
      guard held[id] != nil else { return }
      var source = Source(inbox: self, id: id)
      withUnsafeMutablePointer(to: &source) {
        MIDIEventListForEachEvent(
          list,
          { context, time, message in
            guard let source = context?.assumingMemoryBound(to: Source.self).pointee else { return }
            // A source may leave the time out, which means now.
            source.inbox.hear(source.id, message, time == 0 ? mach_absolute_time() : time)
          }, $0)
      }
    }
  }

  private func hear(_ id: Int32, _ message: MIDIUniversalMessage, _ time: UInt64) {
    let voice = message.channelVoice1
    guard message.type == .channelVoice1, voice.status == .noteOn || voice.status == .noteOff
    else { return }
    let key = Key(channel: voice.channel, note: voice.note.number)
    let down = voice.status == .noteOn && voice.note.velocity > 0
    if down { held[id]?.insert(key) } else { held[id]?.remove(key) }
    add(id, key, voice.note.velocity, down: down, time)
  }

  private func add(_ id: Int32, _ key: Key, _ velocity: UInt8, down: Bool, _ time: UInt64) {
    guard notes.count < 512 else {
      missed += 1
      return
    }
    notes.append(
      MidiNote(
        input: String(id), channel: Int64(key.channel) + 1, note: Int64(key.note),
        velocity: Int64(velocity), down: down, clockMs: Double(time) / ticksPerMs))
  }
}
