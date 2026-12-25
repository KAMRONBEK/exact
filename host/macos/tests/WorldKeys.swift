import AppKit

func key(_ type: NSEvent.EventType, _ code: UInt16, _ flags: UInt = 0, _ chars: String = "")
  -> NSEvent
{
  NSEvent.keyEvent(
    with: type, location: .zero, modifierFlags: NSEvent.ModifierFlags(rawValue: flags),
    timestamp: 0, windowNumber: 0, context: nil, characters: chars,
    charactersIgnoringModifiers: chars, isARepeat: false, keyCode: code)!
}

let shift = NSEvent.ModifierFlags.shift.rawValue
let command = NSEvent.ModifierFlags.command.rawValue
let option = NSEvent.ModifierFlags.option.rawValue
let control = NSEvent.ModifierFlags.control.rawValue
let caps = NSEvent.ModifierFlags.capsLock.rawValue
let cases: [(NSEvent, String?, Bool)] = [
  (key(.flagsChanged, 56, shift | 0x2), "ShiftLeft", true),
  (key(.flagsChanged, 60, shift | 0x2 | 0x4), "ShiftRight", true),
  (key(.flagsChanged, 56, shift | 0x4), "ShiftLeft", false),
  (key(.flagsChanged, 60, 0), "ShiftRight", false),
  (key(.flagsChanged, 54, command | 0x10), "MetaRight", true),
  (key(.flagsChanged, 55, command | 0x18), "MetaLeft", true),
  (key(.flagsChanged, 54, command | 0x8), "MetaRight", false),
  (key(.flagsChanged, 55, 0), "MetaLeft", false),
  (key(.flagsChanged, 58, option | 0x20), "AltLeft", true),
  (key(.flagsChanged, 61, option | 0x60), "AltRight", true),
  (key(.flagsChanged, 58, option | 0x40), "AltLeft", false),
  (key(.flagsChanged, 61, 0), "AltRight", false),
  (key(.flagsChanged, 62, control | 0x2000), "ControlRight", true),
  (key(.flagsChanged, 59, control | 0x2001), "ControlLeft", true),
  (key(.flagsChanged, 62, control | 0x1), "ControlRight", false),
  (key(.flagsChanged, 59, 0), "ControlLeft", false),
  (key(.flagsChanged, 57, caps), "CapsLock", true),
  (key(.flagsChanged, 57, 0), "CapsLock", false),
  (key(.flagsChanged, 63, 0), nil, false),
  (key(.flagsChanged, 0, caps), nil, false),
  (key(.flagsChanged, 83, 0), nil, false),
  (key(.keyDown, 83, 0, "1"), "Numpad1", true),
  (key(.keyUp, 83, 0, "1"), "Numpad1", false),
  (key(.keyDown, 69, 0, "+"), "NumpadAdd", true),
  (key(.keyDown, 10, 0, "§"), "IntlBackslash", true),
  (key(.keyDown, 107, 0, "\u{F711}"), "F14", true),
  (key(.keyDown, 18, 0, "1"), "Digit1", true),
  (key(.keyDown, 14, 0, "e"), "KeyE", true),
]

func check(_ lookup: (NSEvent, Bool) -> (String, Bool)?, failsAt expected: UInt16? = nil) {
  for (event, code, down) in cases {
    let got = lookup(event, event.type == .keyDown)
    guard got?.0 == code, code == nil || got?.1 == down else {
      if event.keyCode == expected { return }
      print("key \(event.keyCode): \(String(describing: got))")
      exit(1)
    }
  }
  precondition(expected == nil, "seed passed all key cases")
}

class RecordingWorld: NSView {
  override var acceptsFirstResponder: Bool { true }
  var handle: RecordingWorld? { self }
  var transitions: [Bool] = []

  // swift-format-ignore: AlwaysUseLowerCamelCase
  func exact_world_key(
    _ world: RecordingWorld, _ code: UnsafePointer<UInt8>?, _ count: Int, _ down: Bool,
    _ time: Double
  ) {
    let name = String(decoding: UnsafeBufferPointer(start: code, count: count), as: UTF8.self)
    precondition(name == "ShiftLeft")
    world.transitions.append(down)
  }
}

final class ExactWindow: NSWindow {
  weak var sessionView: SessionView?
  var passed = 0
  override func flagsChanged(with event: NSEvent) { passed += 1 }
}

final class SessionView: NSView {
  override var acceptsFirstResponder: Bool { true }
  var views: [Int: NSView] = [:]
  var dialogs = 0
  struct Routes { var front: NSWindow? }
  var routeSheets = Routes()
}

@MainActor func appOpenDialogsCount(_ host: SessionView) -> Int { host.dialogs }

MainActor.assumeIsolated {
  _ = NSApplication.shared
  let frame = NSRect(x: 0, y: 0, width: 200, height: 100)
  let window = ExactWindow(contentRect: frame, styleMask: .titled, backing: .buffered, defer: false)
  let host = SessionView(frame: frame)
  let world = MacWorldView(frame: frame)
  let input = NSTextField(frame: frame)
  window.sessionView = host
  window.contentView = host
  host.views[1] = world
  host.addSubview(world)
  host.addSubview(input)
  @MainActor func expectPassThrough(_ owner: String) {
    window.passed = 0
    window.sendEvent(key(.flagsChanged, 56, shift | 2))
    window.sendEvent(key(.flagsChanged, 56))
    guard world.transitions.isEmpty, window.passed == 2 else {
      print("\(owner) sent \(world.transitions) to the world and passed \(window.passed) events")
      exit(1)
    }
  }
  for origin in [world as NSView, host] {
    precondition(window.makeFirstResponder(origin))
    window.sendEvent(key(.flagsChanged, 56, shift | 2))
    precondition(window.makeFirstResponder(input) && window.firstResponder is NSTextView)
    window.sendEvent(key(.flagsChanged, 56))
    precondition(world.transitions == [true, false], "release after entering the field")
    world.transitions = []
    expectPassThrough("editor")
    precondition(window.makeFirstResponder(origin))
    host.dialogs = 1
    expectPassThrough("dialog")
    host.dialogs = 0
    host.routeSheets.front = NSWindow()
    expectPassThrough("route sheet")
    host.routeSheets.front = nil
  }
  let sheet = NSWindow()
  window.beginSheet(sheet)
  precondition(window.attachedSheet === sheet)
  expectPassThrough("attached sheet")
  window.endSheet(sheet)
}

check(MacWorldView.worldKey)
check(DigitRow.worldKey, failsAt: 83)
check(HeldSide.worldKey, failsAt: 56)
check(HeldCaps.worldKey, failsAt: 57)
