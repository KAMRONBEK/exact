import AppKit

struct ExactSceneTarget {
  let revision: UInt64
  let node: UInt32
  let generation: UInt32
}
struct SceneNode { let generation: UInt32 = 1 }
struct Authority { var raw = 0 }
final class Snapshot {
  let authority: Authority? = Authority()
  func node(_ id: UInt32) -> SceneNode? { SceneNode() }
}
let macFocusEvents = false
let macMouseActivation: UInt32? = nil

// The test answers for the worker, with the rules of `KeyCompletion`.
nonisolated(unsafe) var waiting: UInt64 = 0
nonisolated(unsafe) var ready: UInt64 = 0
nonisolated(unsafe) var posted: [(key: String, request: UInt64)] = []
func exact_worker_key_needs_wake(_: UnsafeMutableRawPointer, _ request: UInt64) -> Bool {
  if ready == request { return false }
  waiting = request
  return true
}
func exact_worker_shortcut(
  _: UnsafeMutableRawPointer, _: inout ExactSceneTarget, _: Int, _: UInt64
) -> Bool { true }
func postAppNativeEventWithRequest(
  _: UnsafeMutableRawPointer, _: ExactSceneTarget, _: UInt32, _ request: UInt64, _ value: String,
  _: Snapshot
) -> Bool {
  posted.append((value, request))
  return true
}
func macKeyboardPayload(_ event: NSEvent, composing: Bool) -> String { event.characters! }
@MainActor func macInputWindow(_ host: SessionView) -> NSWindow? { host.window }
@MainActor func macKeyRecipient(_ host: SessionView, _ input: NSWindow, _ event: NSEvent)
  -> NSWindow?
{
  input
}
@MainActor func routeAppEditorKey(_: SessionView, _: NSWindow, _: NSEvent) -> Bool { false }
@MainActor func replayMacEdit(_: SessionView, _: NSWindow, _: NSEvent) -> Bool { false }

final class SessionView {
  var window: NSWindow?
  let session: UnsafeMutableRawPointer? = UnsafeMutableRawPointer(bitPattern: 1)
  let snapshot: Snapshot? = Snapshot()
  let isWindowKey = true
  let retired = false
  let routeSheets: (front: NSWindow?, Void) = (nil, ())
  var editorData: (delivered: NSEvent?, Void) = (nil, ())
  var shortcutInput = AppShortcutInput()
  func activeFocusedMacNodeId() -> UInt32? { 1 }
  func performAccessiblePress(_: UInt32, shortcut: Bool, queuedGeneration: UInt32) -> Bool { true }
}
final class Editor: NSTextView {
  var typed = ""
  var marked = false
  override func hasMarkedText() -> Bool { marked }
  override func keyDown(with event: NSEvent) { typed += event.characters! }
}
final class KeyWindow: NSWindow {
  let host = SessionView()
  let editor = Editor(frame: .zero)
  override func sendEvent(_ event: NSEvent) {
    let target = ExactSceneTarget(revision: 1, node: 1, generation: 1)
    if host.editorData.delivered !== event {
      if host.shortcutInput.hold(event, host) { return }
      precondition(
        host.shortcutInput.postKey(
          host, host.session!, target, host.snapshot!, event, composing: editor.marked))
      host.editorData.delivered = event
      if event.characters == "↓", !editor.marked,
        host.shortcutInput.holdDefaultAction(host, event, editor, target)
      {
        return
      }
    }
    editor.keyDown(with: event)
  }
}

MainActor.assumeIsolated {
  let window = KeyWindow(
    contentRect: NSRect(x: 0, y: 0, width: 80, height: 40), styleMask: .borderless,
    backing: .buffered, defer: true)
  window.host.window = window
  window.contentView = window.editor
  precondition(window.makeFirstResponder(window.editor))

  func type(_ keys: String) {
    for key in keys.map(String.init) {
      window.sendEvent(
        NSEvent.keyEvent(
          with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
          windowNumber: 0, context: nil, characters: key, charactersIgnoringModifiers: key,
          isARepeat: false, keyCode: 0)!)
    }
  }
  @MainActor func answer(prevented: Bool = false) {
    let request = posted.last!.request
    guard waiting == request else {
      ready = request
      return
    }
    window.host.shortcutInput.finish(window.host, request, prevented: prevented)
  }
  func until(_ name: String, _ ready: () -> Bool) {
    let limit = Date().addingTimeInterval(20)
    while !ready() {
      if Date() > limit { fatalError("\(name): \(window.editor.typed)") }
      _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
    }
  }
  func expect(_ typed: String, _ name: String) { until(name) { window.editor.typed == typed } }

  type("↓a")
  precondition(window.editor.typed.isEmpty && posted.map(\.key) == ["↓"], "a key overtook Down")
  answer()
  expect("↓a", "allowed Down")
  answer()
  type("↓b")
  answer(prevented: true)
  expect("↓ab", "prevented Down")
  type("↓c")
  answer()
  // Down is now held itself, with C still behind it.
  until("replayed Down") { posted.last!.key == "↓" }
  answer()
  expect("↓ab↓c", "Down in a queue")
  answer()

  // Dead keys and input methods run ahead of the worker.
  window.editor.typed = ""
  type("k")
  window.editor.marked = true
  type("o")
  precondition(window.editor.typed == "ko", "composition waited")
  window.editor.marked = false
  type("c")
  precondition(window.editor.typed == "ko", "a key overtook the composition")
  answer()
  expect("koc", "after composition")
  answer()

  // A silent worker gets one second. Then every held key arrives in order.
  window.editor.typed = ""
  type("↓de")
  precondition(window.editor.typed.isEmpty, "a key overtook a silent worker")
  expect("↓de", "after the limit")
  type("f↓")
  precondition(window.editor.typed == "↓def↓", "waited for a late worker")
  // Its next answer brings the order and the veto back.
  answer()
  type("↓")
  precondition(window.editor.typed == "↓def↓", "Down ignored a worker that is back")
  expect("↓def↓↓", "the second limit")
  answer()
  type("↓g")
  answer(prevented: true)
  expect("↓def↓↓g", "a veto after the limit")
  answer()

  // The limit and the answer can meet in one turn of the main queue.
  window.editor.typed = ""
  type("↓")
  Thread.sleep(forTimeInterval: 1.2)
  answer()
  RunLoop.main.run(until: Date().addingTimeInterval(0.1))
  precondition(window.editor.typed == "↓", "Down at the limit")
  type("↓h")
  precondition(window.editor.typed == "↓", "the queue stayed open after an answer")
  answer(prevented: true)
  expect("↓h", "a veto after an answer at the limit")
  answer()

  // The limit also holds behind a key the editor already has.
  window.editor.typed = ""
  type("ij")
  precondition(window.editor.typed == "i", "a key overtook the one before it")
  expect("ij", "a plain key after the limit")
}
