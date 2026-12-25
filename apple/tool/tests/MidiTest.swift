import CoreMIDI
import Foundation

@MainActor class ExactModule {
  func destroy() {}
}
struct CallContext {}
struct LocalMidi_OpenMidiArgs {}
struct LocalMidi_ReadMidiArgs {}
struct LocalMidi_CloseMidiArgs {}
struct LocalMidi_ConnectInputArgs { let id: String }
struct LocalMidi_DisconnectInputArgs { let id: String }
struct MidiInput { let id: String, name: String, connected: Bool }
struct MidiNote: Equatable {
  let input: String, channel: Int64, note: Int64, velocity: Int64, down: Bool, clockMs: Double
}
struct MidiRead { let inputs: [MidiInput], notes: [MidiNote], missed: Int64 }

/// A virtual keyboard that the system lists beside real ones.
struct Keyboard {
  let name: String
  var endpoint = MIDIEndpointRef()

  init(_ client: MIDIClientRef, _ name: String) {
    self.name = "\(name) \(getpid())"
    precondition(
      MIDISourceCreateWithProtocol(client, self.name as CFString, ._1_0, &endpoint) == noErr)
  }

  func send(_ words: [UInt32], at time: UInt64) {
    var list = MIDIEventList()
    withUnsafeMutablePointer(to: &list) { list in
      let first = MIDIEventListInit(list, ._1_0)
      _ = MIDIEventListAdd(list, MemoryLayout<MIDIEventList>.size, first, time, words.count, words)
      precondition(MIDIReceivedEventList(endpoint, list) == noErr)
    }
  }
}

// The provider follows in the same file, so its private members are in reach.
extension MidiModule {
  var arrived: Int { inbox.arrived }
}
extension MidiInbox {
  var arrived: Int { lock.withLock { notes.count + Int(missed) } }
}

@MainActor struct Session {
  let module = MidiModule()
  let context = CallContext()

  func read() async throws -> MidiRead {
    try await module.readMidi(context: context, args: .init())
  }
  func connect(_ id: String) async throws -> Bool {
    try await module.connectInput(context: context, args: .init(id: id))
  }
  @discardableResult func until<T>(_ what: String, _ found: (MidiRead) -> T?) async throws -> T {
    let deadline = ContinuousClock.now + .seconds(20)
    while ContinuousClock.now < deadline {
      if let value = found(try await read()) { return value }
      try await Task.sleep(for: .milliseconds(2))
    }
    fatalError("Timed out: \(what)")
  }
  func input(_ keyboard: Keyboard) async throws -> String {
    try await until(keyboard.name) { $0.inputs.first { $0.name == keyboard.name }?.id }
  }
  func notes(_ count: Int) async throws -> (notes: [MidiNote], missed: Int64) {
    var notes: [MidiNote] = []
    var missed: Int64 = 0
    return try await until("\(count) notes") {
      notes += $0.notes
      missed += $0.missed
      return notes.count + Int(missed) >= count ? (notes, missed) : nil
    }
  }
}

@main struct MidiTest {
  @MainActor static func main() async throws {
    var client = MIDIClientRef()
    let status = MIDIClientCreateWithBlock("Keyboards" as CFString, &client, nil)
    if status != noErr {
      // The MIDI server restarts when its last client has left. A process that starts then never
      // reaches it, but the next one does.
      let arguments = CommandLine.arguments
      precondition(arguments.count < 6, "no MIDI server: \(status)")
      sleep(1)
      var again = (arguments + ["again"]).map { strdup($0) } + [nil]
      execv(arguments[0], &again)
    }
    let piano = Keyboard(client, "Piano")
    let session = Session()
    let empty = try await session.read()
    precondition(empty.inputs.isEmpty && empty.notes.isEmpty)
    let access = try await session.module.openMidi(context: .init(), args: .init())
    precondition(access == "granted")
    let a = try await session.input(piano)
    // This one arrives after the app opened MIDI.
    let organ = Keyboard(client, "Organ")
    let b = try await session.input(organ)

    // Notes carry the time of the driver, on the clock of mach_absolute_time().
    let zero = mach_absolute_time()
    func tick(_ ms: Double) -> UInt64 { zero + Ticks.from(ms) }
    func ms(_ note: MidiNote) -> Double { note.clockMs - Ticks.ms(zero) }
    let joined = try await [session.connect(a), session.connect(b), session.connect(a)]
    precondition(joined == [true, true, true])
    let unknown = try await session.connect("0")
    precondition(!unknown)
    // Control change, a two-word system exclusive message whose data looks like a note, then notes.
    piano.send([0x20B0_407F, 0x3006_2090, 0x2090_3C40, 0x2095_3C40], at: tick(1000.25))
    organ.send([0x2090_3C00], at: tick(900))
    piano.send([0x2085_3C11], at: tick(1125.5))
    let heard = try await session.notes(3).notes
    let played = heard.filter { $0.input == a }
    precondition(played.map(\.channel) == [6, 6] && played.map(\.note) == [60, 60])
    precondition(played.map(\.velocity) == [64, 17] && played.map(\.down) == [true, false])
    let released = heard.first { $0.input == b }!
    precondition(!released.down && released.velocity == 0 && released.channel == 1)
    let errors = [ms(played[0]) - 1000.25, ms(played[1]) - 1125.5, ms(released) - 900]
    precondition(errors.allSatisfy { abs($0) < 0.0001 }, "\(errors)")

    // A second session has its own inputs and notes.
    let other = Session()
    _ = try await other.module.openMidi(context: .init(), args: .init())
    let same = try await other.input(organ)
    precondition(same == b)
    organ.send([0x2090_4040], at: 0)
    let struck = try await session.notes(1).notes[0]
    let nothing = try await other.read()
    precondition(nothing.notes.isEmpty && nothing.inputs.allSatisfy { !$0.connected })
    precondition(abs(struck.clockMs - Ticks.ms(mach_absolute_time())) < 20_000)

    // The app disconnects during a held note. Later messages are not heard.
    try await session.module.disconnectInput(context: .init(), args: .init(id: b))
    organ.send([0x2090_4140], at: 0)
    let ended = try await session.notes(1).notes
    precondition(ended.count == 1 && ended[0].note == 64 && !ended[0].down)
    precondition(ended[0].clockMs >= struck.clockMs)

    // An app that stops reading keeps the first 512 and learns how many it missed.
    for time in 1...300 { piano.send([0x2090_3E40, 0x2080_3E00], at: UInt64(time)) }
    for _ in 0..<1000 where session.module.arrived < 600 {
      try await Task.sleep(for: .milliseconds(5))
    }
    precondition(session.module.arrived == 600, "\(session.module.arrived) of 600 arrived")
    let flood = try await session.notes(600)
    precondition(flood.notes.count == 512 && flood.missed == 88)
    for (index, note) in flood.notes.enumerated() {
      let time = Ticks.ms(UInt64(index / 2 + 1))
      precondition(note.down == (index % 2 == 0) && abs(note.clockMs - time) < 0.000_001)
    }

    // A closed app hears nothing, forgets the unread notes and can start again.
    func arrive(_ count: Int) {
      for _ in 0..<2000 where session.module.arrived < count { usleep(5000) }
      precondition(session.module.arrived == count)
    }
    piano.send([0x2090_4640], at: 0)
    arrive(1)
    try await session.module.closeMidi(context: .init(), args: .init())
    let closed = try await session.read()
    precondition(closed.inputs.isEmpty && closed.notes.isEmpty)
    let refused = try await session.connect(a)
    precondition(!refused)
    piano.send([0x2090_4740], at: 0)
    _ = try await session.module.openMidi(context: .init(), args: .init())
    let reopened = try await session.input(piano)
    let back = try await session.connect(a)
    precondition(reopened == a && back)
    piano.send([0x2090_4840, 0x2090_4C40], at: 0)
    let fresh = try await session.notes(2).notes
    precondition(fresh.map(\.note) == [72, 76])

    // The end of a session closes MIDI too.
    let otherBack = try await other.connect(b)
    precondition(otherBack)
    other.module.destroy()
    organ.send([0x2090_4740], at: 0)
    let over = try await other.read()
    precondition(over.inputs.isEmpty && over.notes.isEmpty)

    // A keyboard without a name stays in the list.
    precondition(MIDIObjectRemoveProperty(organ.endpoint, kMIDIPropertyName) == noErr)
    try await session.until("a nameless input") { read in
      read.inputs.first { $0.id == b && $0.name.isEmpty }
    }

    // Both keyboards go away during held notes while the app is busy. One still plays in between.
    let rejoined = try await session.connect(b)
    precondition(rejoined)
    MIDIEndpointDispose(piano.endpoint)
    usleep(200_000)
    organ.send([0x2090_4940], at: 0)
    arrive(1)
    MIDIEndpointDispose(organ.endpoint)
    usleep(200_000)
    let last = try await session.notes(4).notes
    let gone = last.dropFirst()
    precondition(last.count == 4 && last[0].note == 73 && last[0].down)
    precondition(gone.contains { $0.input == a && $0.note == 72 && !$0.down })
    precondition(gone.contains { $0.input == a && $0.note == 76 && !$0.down })
    precondition(gone.contains { $0.input == b && $0.note == 73 && !$0.down })
    precondition(gone.allSatisfy { $0.clockMs >= last[0].clockMs })
    let left = try await session.read()
    precondition(!left.inputs.contains { [a, b].contains($0.id) })
    print("MidiTest passed")
  }
}

/// The device clock in milliseconds, computed apart from the provider.
enum Ticks {
  static let nanoseconds: Double = {
    var base = mach_timebase_info()
    mach_timebase_info(&base)
    return Double(base.numer) / Double(base.denom)
  }()
  static func from(_ ms: Double) -> UInt64 { UInt64(ms * 1e6 / nanoseconds) }
  static func ms(_ ticks: UInt64) -> Double { Double(ticks) * nanoseconds / 1e6 }
}
