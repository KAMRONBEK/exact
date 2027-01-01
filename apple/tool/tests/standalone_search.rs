#![cfg(target_os = "macos")]

//! Compare standalone search editors with UIKit, including custom insets in both directions.
//! Mutations omit the search hint, field padding or local draft.

use exact_apple_tool::{root, simulator::Simulator};
use std::fs;
use std::path::Path;
use std::process::Command;

fn sim_sdk() -> String {
    let out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --sdk iphonesimulator --show-sdk-path");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

fn compile_swift(header: &Path, files: &[&Path], defines: &[&str], out_bin: &Path) {
    let sdk = sim_sdk();
    let triple = sim_target();
    let mut args = vec![
        "swiftc".to_owned(),
        "-parse-as-library".to_owned(),
        "-sdk".to_owned(),
        sdk,
        "-target".to_owned(),
        triple,
        "-swift-version".to_owned(),
        "5".to_owned(),
        "-import-objc-header".to_owned(),
        header.to_str().unwrap().to_owned(),
    ];
    for def in defines {
        args.push("-D".to_owned());
        args.push((*def).to_owned());
    }
    for file in files {
        args.push(file.to_str().unwrap().to_owned());
    }
    args.push("-o".to_owned());
    args.push(out_bin.to_str().unwrap().to_owned());
    let out = Command::new("xcrun")
        .args(&args)
        .output()
        .expect("run swiftc");
    assert!(
        out.status.success(),
        "swiftc failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

const HARNESS_SWIFT: &str = r#"
import Foundation
import ObjectiveC
import UIKit

enum KeyboardHost {
  @MainActor static func firstResponder(in window: UIWindow) -> UIView? {
    func focused(_ view: UIView) -> UIView? {
      view.isFirstResponder ? view : view.subviews.lazy.compactMap(focused).first
    }
    return focused(window)
  }
  @MainActor static func owns(_ view: UIView, in host: SessionView) -> Bool {
    view.isDescendant(of: host)
  }
}
struct HeldKeyFocus { let id: UInt32? }
let sendsKeyTarget = false
let sendsKeyCaps = false
extension ExactSceneTarget { var target: Self { self } }
final class SearchKey: UIKey {
  override var keyCode: UIKeyboardHIDUsage { .keyboardA }
  override var characters: String { "a" }
  override var charactersIgnoringModifiers: String { "a" }
  override var modifierFlags: UIKeyModifierFlags { [] }
}
final class ScreenController: UIViewController {
  var sessions: [SessionView] = []
  var soleSession: SessionView? { sessions.first }
}
final class SearchWindow: UIWindow {
  override var isKeyWindow: Bool { true }
}
extension SessionView {
  static func releaseKeysWhenInactive(_ window: KeyWindow) -> NSObjectProtocol? { nil }
  func releaseKey(_ node: UInt32, _ generation: UInt32, _ record: String) {}
  func focusIsFree(in window: UIWindow) -> Bool { KeyboardHost.firstResponder(in: window) == nil }
  func dispatchPress(_ id: UInt32, generation: UInt32, snapshot: Snapshot) {}
}
enum Placement { case keyboard }
struct FieldSuggestion: Equatable {
  var token: (owner: UInt32, generation: UInt32, key: [UInt8])? { nil }
  let label, subtitle, value: String
}
func suggestion(_ scene: Snapshot, _ id: UInt32) -> String { scene.list }
extension Snapshot {
  func parent(_ id: UInt32) -> Int64 { -1 }
  func displayNone(_ id: UInt32) -> Bool { false }
  func node(_ id: Int) -> ExactSceneNode? { nodes[UInt32(id)] }
  func selectionActions(after id: UInt32, in placement: Placement) -> [(ExactSceneNode, Bool)] { [] }
  func selectionEditor(before id: UInt32) -> UInt32? { nil }
  func runs(_ node: ExactSceneNode) -> Bool { true }
  func name(_ id: UInt32) -> String { "" }
  func choices(for id: UInt32, draft: String, tokensBound: Bool) -> [FieldSuggestion] {
    [FieldSuggestion(label: list, subtitle: "", value: list)]
  }
}
extension NSTextLayoutManager {
  func frame(of range: NSRange, _ font: (Int) -> PlatformFont?) -> CGRect? { nil }
}

final class ShownAuthority {
  let raw = OpaquePointer(bitPattern: 0x100)!
}
struct ShownTarget {
  var target: ExactSceneTarget
  let authority = ShownAuthority()
}
struct FieldCapture {
  var isSecure: Bool { false }
  static func editing(_ field: UITextField, allowed: Bool, marked: Bool) -> Self { Self() }
  func extending(_ field: UITextField) -> Self { self }
}
struct FieldComposition {
  var candidate: String?
  var atAssignment: String?
  var settlementText: String? { atAssignment ?? candidate }
}
func fieldComposition(_ text: String, _ capture: FieldCapture) -> FieldComposition {
  FieldComposition(candidate: text)
}
func exact_session_field_edit_queued(
  _ session: UnsafeMutableRawPointer, _ id: UInt32, _ generation: UInt32
) -> Bool { false }

func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let ptr = read(&count), count > 0 else { return "" }
  return String(decoding: UnsafeBufferPointer(start: ptr, count: count), as: UTF8.self)
}

func exact_snapshot_side_text(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ key: UInt64,
  _ count: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  guard let raw, table == SceneTable.fieldhints.rawValue else {
    count.pointee = 0
    return nil
  }
  let snap = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  guard let entry = snap.placeholderBuffers[UInt32(key)] else {
    count.pointee = 0
    return nil
  }
  count.pointee = entry.1
  return UnsafePointer(entry.0)
}

private final class NativeSearchMarker {
  static let key = unsafeBitCast(NativeSearchMarker.self, to: UnsafeRawPointer.self)
}

@MainActor func markNativeSearchField(_ field: UISearchTextField) {
  objc_setAssociatedObject(
    field, NativeSearchMarker.key, NativeSearchMarker(), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
}

@MainActor func nativeSearchField(_ view: UIView?) -> Bool {
  guard let field = view as? UISearchTextField else { return false }
  return objc_getAssociatedObject(field, NativeSearchMarker.key) != nil
}

@MainActor func searchFieldOwner(_ field: UITextField) -> SessionView? { nil }
@MainActor func searchKeyboardDefaults(
    _ field: UITextField, _ keyboard: inout UIKeyboardType, _ correction: inout UITextAutocorrectionType
) {}

@MainActor func postFieldText(
  _ session: UnsafeMutableRawPointer, _ target: UnsafePointer<ExactSceneTarget>,
  _ identity: OpaquePointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ capture: FieldCapture, _ queued: UnsafeMutablePointer<Bool>
) -> Bool {
  let text =
    bytes.map { String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self) }
    ?? ""
  let host = Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue()
  host.postedTexts.append((target.pointee.node, text))
  queued.pointee = true
  return true
}

final class Snapshot {
  var raw: UnsafeMutableRawPointer { Unmanaged.passUnretained(self).toOpaque() }
  var header = ExactSceneHeader()
  var nodes: [UInt32: ExactSceneNode] = [:]
  var texts: [UInt32: String] = [:]
  var fonts: [UInt32: Float] = [:]
  var colours: [UInt32: ExactSceneTextColour] = [:]
  var insets: [UInt32: ExactSceneFieldInsets] = [:]
  var hints: [UInt32: ExactSceneFieldHints] = [:]
  var placeholderBuffers: [UInt32: (UnsafeMutablePointer<UInt8>, Int)] = [:]
  let hasModal = false
  var list = ""
  var inertIds = Set<UInt32>()

  init() {
    header.revision = 1
    header.generation = 1
  }

  deinit {
    for (_, (ptr, _)) in placeholderBuffers { ptr.deallocate() }
  }

  func setPlaceholder(_ id: UInt32, _ value: String) {
    if let old = placeholderBuffers.removeValue(forKey: id) { old.0.deallocate() }
    let bytes = Array(value.utf8)
    let buf = UnsafeMutablePointer<UInt8>.allocate(capacity: max(1, bytes.count))
    bytes.withUnsafeBufferPointer {
      if let base = $0.baseAddress { buf.initialize(from: base, count: bytes.count) }
    }
    placeholderBuffers[id] = (buf, bytes.count)
  }

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func text(_ id: UInt32) -> String { texts[id] ?? "" }
  func font(_ id: UInt32) -> Float? { fonts[id] }
  func inert(_ id: UInt32) -> Bool { inertIds.contains(id) }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    !inert(id) && node(id)?.generation == generation
  }
  func shown(_ target: ExactSceneTarget) -> ShownTarget? { ShownTarget(target: target) }
  func nativeTarget(_ id: UInt32) -> ExactSceneTarget? {
    node(id).map { ExactSceneTarget(revision: 1, node: id, generation: $0.generation) }
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .fieldhints: return hints[id] as? T
    case .textcolour: return colours[id] as? T
    case .fieldinsets: return insets[id] as? T
    default: return nil
    }
  }
}

extension SessionView {
  func postNativeInput(
    _ target: ExactSceneTarget, _ kind: SceneNativeEvent, request: UInt64, value: String
  ) -> Bool {
    nativeInput(target, kind, request: request, value: value)
  }

  @discardableResult func nativeInput(
    _ target: ExactSceneTarget, _ kind: SceneNativeEvent, request: UInt64 = 0, value: String, reportError: Bool = true
  ) -> Bool {
    if kind == .key { keys.append(target.node) }
    if kind == .selectionchange { selections.append(value) }
    if kind == .compositionstart { events.append("start") }
    if kind == .compositionend { events.append("end \(request) \(value)") }
    if kind == .requestclose {
      events.append("cancel")
      cancels.append(target.node)
    }
    if kind == .compositionend { completions.append(value) }
    return true
  }
}

final class SessionView: UIView {
  let textAreaSelections = TextAreaSelections()
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  var postedTexts: [(UInt32, String)] = []
  var mountedRoots: [UInt32] = []
  var heldKeys: [UIKeyboardHIDUsage: HeldKey] = [:]
  var keys: [UInt32] = []
  var selections: [String] = []
  var layouts: [Bool] = []
  var events: [String] = []
  var cancels: [UInt32] = []
  var completions: [String] = []
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var adoptedPromptFields = Set<UInt32>()
  var fieldValues: [UInt32: String] = [:]
  enum FieldUpdate { case input, assignment, composition }
  var dirtyFields: [UInt32: (text: String?, source: FieldUpdate)] = [:]
  var changeDrafts: [UInt32: FieldChangeDraft] = [:]
  var composingFields: [UInt32: FieldComposition] = [:]
  var postedRuns = 0
  var acknowledgement: CFRunLoopObserver?

  func worked(_ kind: String, _ id: UInt32) {}
  func listensToFieldEdits() -> Bool { true }
  func refuse(_ msg: String) {}
  func rememberFloatingSearch(_ field: UITextField) {}
  func sessionError() -> String { "err" }
  func runPosted(shown: Bool = false) {}
  func platformFont(_ id: UInt32) -> UIFont {
    UIFont.systemFont(ofSize: CGFloat(snapshot?.font(id) ?? 17))
  }
  func packedControlColour(_ light: UInt32, _ dark: UInt32) -> UIColor {
    UIColor(
      red: CGFloat(light >> 24 & 255) / 255, green: CGFloat(light >> 16 & 255) / 255,
      blue: CGFloat(light >> 8 & 255) / 255, alpha: CGFloat(light & 255) / 255)
  }
  func deliverFieldInput(
    _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ delivered: String,
    _ capture: FieldCapture
  ) {
    guard let shown = snapshot?.shown(target) else { settleFields(); return }
    _ = deliverText(shown, delivered, capture: capture)
  }
  func compositionCapture(_ id: UInt32, extending capture: FieldCapture) -> FieldCapture { capture }
  func retainCompositionCapture(_ id: UInt32, _ capture: FieldCapture) {}
  func clearCompositionCapture(_ id: UInt32) {}
  func consumeQueuedFieldCapture(_ id: UInt32, _ capture: FieldCapture) {}
  func rememberFieldDelivery(_ id: UInt32, _ value: String) {}
  func settleFieldDelivery(_ id: UInt32, _ field: TextInputView) {}
  func holdUnpostedFieldCapture(_ id: UInt32, _ field: UITextField, _ composition: FieldComposition) {}
  func clearUnpostedFieldCapture(_ field: UITextField) {}
  func applyFieldSpacing(_ field: UITextField, _ id: UInt32) {}
}

#if UNPADDED
extension SessionView {
  typealias PlatformTextField = LimitedTextField
  @inline(__always) func applyFieldInsets(_ field: UITextField, _ id: UInt32) {}
  @inline(__always) func fieldContentInsets(_ id: UInt32) -> UIEdgeInsets { .zero }
}
#else
extension SessionView { typealias PlatformTextField = InsetTextField }
#endif

final class Keyboard: UITextInputMode {
  var language = "en-US"
  var sendsEdits = false
  var splitsKey = false
  override var primaryLanguage: String? { language }
}

@MainActor
@main
struct Runner {
  static func fail(_ msg: String) -> Never {
    fputs("FAIL: \(msg)\n", stderr)
    exit(1)
  }
  static func check(_ cond: Bool, _ msg: String) {
    if !cond { fail(msg) }
  }
  static func wait(_ done: () -> Bool) {
    let deadline = Date(timeIntervalSinceNow: 10)
    while !done() && deadline.timeIntervalSinceNow > 0 {
      RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.02))
    }
  }
  static func near(_ a: CGRect, _ b: CGRect) -> Bool {
    abs(a.minX - b.minX) < 0.01 && abs(a.minY - b.minY) < 0.01
      && abs(a.width - b.width) < 0.01 && abs(a.height - b.height) < 0.01
  }
  static func makeNode(_ id: UInt32, flags: UInt32) -> ExactSceneNode {
    var n = ExactSceneNode()
    n.node = id
    n.generation = 1
    n.kind = SceneKind.field.rawValue
    n.flags = flags
    return n
  }
  static func makeHints(
    _ id: UInt32, keyboard: UInt32, returnkey: UInt32, search: UInt32
  ) -> ExactSceneFieldHints {
    var h = ExactSceneFieldHints()
    h.node = id
    h.capitalization = 1
    h.keyboard = keyboard
    h.returnkey = returnkey
    h.search = search
    return h
  }

  // This program has no keyboard, so each check names the language of the one it stands for.
  static let keyboard = Keyboard()
  static func installKeyboard() {
    let mode: @convention(block) (UIResponder) -> UITextInputMode? = { _ in keyboard }
    class_replaceMethod(
      UITextField.self, #selector(getter: UIResponder.textInputMode),
      imp_implementationWithBlock(mode), "@@:")
    // UIKit sends a field's changes through UIApplication, which this program does not have.
    let send: @convention(block) (UITextField, Selector, NSObject?, UIEvent?) -> Void = {
      field, action, target, _ in
      guard keyboard.sendsEdits else { return }
      if keyboard.splitsKey {
        keyboard.splitsKey = false
        field.undoManager!.endUndoGrouping()
        field.undoManager!.beginUndoGrouping()
      }
      target?.perform(action, with: field)
    }
    class_replaceMethod(
      UITextField.self, #selector(UIControl.sendAction(_:to:for:)),
      imp_implementationWithBlock(send), "v@::@@")
  }

  // UIKit asks before it inserts, marks or pastes. The harness follows the order it uses.
  static func limits(_ window: UIWindow, _ field: UITextField) {
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    let snap = host.snapshot!
    let flags = SceneFlag.editable | SceneFlag.fieldPolicy | SceneFlag.fieldInput
    snap.nodes[1] = makeNode(1, flags: flags)
    snap.hints[1] = makeHints(1, keyboard: 0, returnkey: 0, search: 0)
    field.tag = 1
    host.views[1] = field
    host.addSubview(field)
    installEditor(host, field)
    func start(_ text: String, _ limit: Int, _ selection: NSRange? = nil) {
      snap.hints[1]!.max_length_plus_one = UInt32(limit + 1)
      host.forgetFieldLength(field)
      field.text = text
      field.selectedTextRange = field.textInputRange(
        selection ?? NSRange(location: text.utf16.count, length: 0))
      check(field.isFirstResponder || field.becomeFirstResponder(), "the field did not focus")
      field.undoManager?.removeAllActions()
      host.postedTexts.removeAll()
    }
    func report(_ change: () -> Void) {
      let (before, old) = (host.postedTexts.count, field.text)
      change()
      if before == host.postedTexts.count && old != field.text { host.edit(field) }
    }
    func type(_ text: String) {
      let range = field.textInputSelection!
      let marked = field.markedTextRange != nil
      report {
        if host.textField(field, shouldChangeCharactersIn: range, replacementString: text) {
          field.insertText(text)
        } else {
          check(!marked, "a composition must take every key")
        }
      }
    }
    func mark(_ text: String) {
      report {
        field.setMarkedText(text, selectedRange: NSRange(location: text.utf16.count, length: 0))
      }
    }
    func paste(_ text: String) -> NSRange {
      let end = host.textPasteConfigurationSupporting(
        field, performPasteOf: NSAttributedString(string: text), to: field.selectedTextRange!)
      if field.text != host.postedTexts.last?.1 { host.edit(field) }
      return NSRange(
        location: field.offset(from: field.beginningOfDocument, to: end.start),
        length: field.offset(from: end.start, to: end.end))
    }
    func posts(_ expected: [String], _ reason: String) {
      let posted = host.postedTexts.map { $0.1 }
      check(posted == expected && (expected.isEmpty || field.text == expected.last),
        "\(reason): \(posted), \(field.text ?? "")")
    }

    start("abcd", 4)
    type("x")
    posts([], "a key that does not fit must post nothing")
    check(field.undoManager?.canUndo == false, "a key that does not fit must leave no Undo step")
    start("a12z", 4, NSRange(location: 1, length: 2))
    type("x😀")
    posts(["axz"], "a replacement must keep the part that fits")
    start("abcd", 4, NSRange(location: 2, length: 1))
    type("😀")
    posts(["abd"], "a replacement must delete the selection even when no scalar fits")

    // Only a field that can refuse or shorten a paste takes it over from UIKit.
    start("abcd", 5, NSRange(location: 1, length: 2))
    host.fieldFace(1)
    check(field.pasteDelegate === host, "a limited field must insert its own paste")
    let pasted = paste("XYZW")
    posts(["aXYZd"], "a paste must keep the part that fits")
    check(pasted == NSRange(location: 1, length: 3), "report the pasted range")
    start("abcd", 4)
    check(paste("X").length == 0 && field.text == "abcd", "a full field must take no paste")
    // UIKit's own paste, then its Undo and Redo.
    func pasteAndUndo(
      _ limit: Int, _ pasted: String, _ reason: String, after change: () -> Void = {}
    ) {
      start("ab", limit)
      host.fieldFace(1)
      field.paste(itemProviders: [NSItemProvider(object: "XYZW" as NSString)])
      wait { field.text == pasted }
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
      check(field.text == pasted, "\(reason): pasted \(field.text ?? "")")
      change()
      field.undoManager?.undo()
      check(field.text == "ab", "\(reason): Undo left \(field.text ?? "")")
      field.undoManager?.redo()
      check(field.text == pasted, "\(reason): Redo left \(field.text ?? "")")
    }
    pasteAndUndo(4, "abXY", "undo a paste that was cut")
    pasteAndUndo(9, "abXYZW", "undo a paste that fits")
    pasteAndUndo(4, "abXY", "undo a paste that made its field read-only") {
      snap.nodes[1] = makeNode(1, flags: flags | SceneFlag.fieldReadonly)
      host.fieldFace(1)
    }
    snap.nodes[1] = makeNode(1, flags: flags)
    snap.hints[1]!.max_length_plus_one = 0
    host.fieldFace(1)
    check(field.pasteDelegate == nil, "a field that takes every edit must keep UIKit's paste")
    start("abcd", 9)
    snap.hints[1]!.max_length_plus_one = 0
    snap.nodes[1] = makeNode(1, flags: flags | SceneFlag.fieldReadonly)
    host.fieldFace(1)
    check(field.pasteDelegate === host && paste("X").length == 0 && field.text == "abcd",
      "a read-only field must take no paste")
    snap.nodes[1] = makeNode(1, flags: flags)

    // The first key of a composition arrives before any mark, also in a full field.
    keyboard.language = "zh-Hans"
    start("ab", 2)
    check(
      host.textField(
        field, shouldChangeCharactersIn: field.textInputSelection!, replacementString: "n"),
      "a full field must let a composition start")
    // A Korean keyboard would replace the character before a key that was cut.
    keyboard.language = "ko-KR"
    start("가나", 2)
    type("ㄷ")
    check(field.text == "가나", "a full field must cut a letter that does not compose")
    type("ㄹ")
    check(field.text == "가나", "a full field must keep its last syllable")
    // A vowel takes the final consonant out of the syllable before it.
    start("", 2)
    for key in ["가", "난"] { type(key) }
    check(
      host.textField(
        field, shouldChangeCharactersIn: field.textInputSelection!, replacementString: "ㅏ"),
      "a full field must let a syllable change")
    // The Undo step of a real key is closed before UIKit reports the change.
    let undo = field.undoManager!
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
    undo.groupsByEvent = false
    undo.beginUndoGrouping()
    keyboard.splitsKey = true
    field.replace(field.textInputRange(NSRange(location: 1, length: 1))!, withText: "나나")
    undo.endUndoGrouping()
    undo.groupsByEvent = true
    check(field.text == "가나" && host.postedTexts.last?.1 == "가나",
      "report the syllable that a cut key changed: \(host.postedTexts.map { $0.1 })")
    for (restore, text) in [(undo.undo, "가난"), (undo.redo, "가나")] {
      restore()
      // The second step follows on a later turn of the main queue.
      let settled = { field.text == text && host.postedTexts.last?.1 == text }
      wait(settled)
      check(settled(), "Undo and Redo must stop at a text that fits: \(field.text!), not \(text)")
    }
    keyboard.language = "en-US"

    for (original, candidate, limit, expected) in [
      ("ab", "nihao", 2, "ab"), ("ab", "😀", 2, "ab"), ("", "hello", 3, "hel"), ("a", "你好", 2, "a你"),
    ] {
      start(original, limit)
      mark(candidate)
      check(field.text == original + candidate && field.markedTextRange != nil,
        "keep the live mark")
      // Without its memory of the mark, the field cannot cut the text after the commit.
      host.forgetFieldLength(field)
      report { field.unmarkText() }
      check(field.text == expected && field.markedTextRange == nil && host.postedTexts.last?.1 == expected,
        "commit what fits of a composition: \(host.postedTexts.map { $0.1 }), \(field.text ?? "")")
      RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
      field.undoManager?.undo()
      check(field.text == original, "Undo must remove a composition: \(field.text ?? "")")
      field.undoManager?.redo()
      check(field.text == expected, "Redo must return a composition: \(field.text ?? "")")
    }
    start("", 3)
    mark("nihao")
    type("你好啊吗")
    check(field.text == "你好啊" && field.markedTextRange == nil && host.postedTexts.last?.1 == "你好啊",
      "limit the text that replaces a composition")

    start("", 3)
    mark("hello")
    host.writeTextInput(1, field, "wxyz", from: nil, source: .assignment)
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.1))
    check(field.text == "wxyz", "keep a longer assignment after a composition")

    snap.hints[1]!.editor_events = 2
    start("", 3)
    mark("hello")
    report { field.unmarkText() }
    host.textInputDidChangeSelection(field)
    wait { !host.completions.isEmpty }
    check(host.completions == ["helhel"], "report the limited composition as completed")
    snap.hints[1]!.editor_events = 0

    snap.nodes[1] = makeNode(1, flags: SceneFlag.editable | SceneFlag.fieldPolicy | SceneFlag.fieldChange)
    start("", 3)
    field.setMarkedText("hello", selectedRange: NSRange(location: 5, length: 0))
    field.unmarkText()
    let owner = snap.shown(ExactSceneTarget(revision: 1, node: 1, generation: 1))
    host.changeDrafts[1] = FieldChangeDraft(original: "", owner: owner, capture: FieldCapture())
    host.textInputDidEnd(field)
    posts(["hel"], "limit the composition before the change event")
    snap.nodes[1] = makeNode(1, flags: flags)

    // UIKit makes the editor of a header search itself. It has none of our overrides.
    let own = UISearchTextField(frame: field.frame)
    own.tag = 1
    host.addSubview(own)
    host.views[1] = own
    snap.hints[1]!.max_length_plus_one = 2
    own.tokens = [UISearchToken(icon: nil, text: "Study"), UISearchToken(icon: nil, text: "Study")]
    host.postedTexts.removeAll()
    own.setMarkedText("hello", selectedRange: NSRange(location: 5, length: 0))
    host.edit(own)
    own.unmarkText()
    host.textInputDidEnd(own)
    check(own.text == "h" && host.postedTexts.last?.1 == "h",
      "limit a composition in an editor of UIKit when editing ends: \(own.text ?? "")")
    for (key, range, expected) in [("", NSRange(4..<5), ""), (" ", NSRange(5..<5), "h")] {
      own.text = ""
      own.setMarkedText("hello", selectedRange: NSRange(location: 5, length: 0))
      host.edit(own)
      own.unmarkText()
      let accepted = host.textField(own, shouldChangeCharactersIn: range, replacementString: key)
      check(!accepted && own.text == expected,
        "limit a composition in an editor of UIKit before the next edit: \(own.text ?? "")")
    }
    own.text = ""
    own.setMarkedText("hello", selectedRange: NSRange(location: 5, length: 0))
    host.edit(own)
    own.unmarkText()
    _ = host.textPasteConfigurationSupporting(
      own, performPasteOf: NSAttributedString(string: "X"),
      to: own.textInputRange(NSRange(location: 4, length: 1))!)
    check(own.text == "h",
      "limit a composition in an editor of UIKit before a paste: \(own.text ?? "")")
    check(own.tokens.count == 2, "maxlength removed a search token")

    // The limit can fall below the length of the text after the mark.
    snap.hints[1]!.max_length_plus_one = 10
    own.text = "end"
    own.selectedTextRange = own.textInputRange(NSRange(0..<0))
    own.setMarkedText("hello", selectedRange: NSRange(5..<5))
    host.edit(own)
    snap.hints[1]!.max_length_plus_one = 2
    own.unmarkText()
    let corrected = host.settleFieldRange(own, NSRange(0..<9))
    check(own.text == "end" && corrected == NSRange(0..<3),
      "limit a stale range to the remaining text: \(own.text ?? "") \(String(describing: corrected))")

    if let search = field as? UISearchTextField {
      host.views[1] = search
      search.frame = host.bounds.insetBy(dx: 8, dy: 100)
      search.tokens = own.tokens
      start("海辺", 3)
      host.selectRange([(67, 1), (68, 1), (69, 1), (70, 0), (71, 1), (72, 2), (73, 0)], [])
      check(search.text(in: search.selectedTextRange!) == "辺", "range included a token")
      host.selectEditorText(1)
      check(search.selectedTextRange == search.textualRange, "select all included tokens")
      let caret = search.caretRect(for: search.textualRange.start)
      let box = host.rangeFrame(1, 1, NSRange(location: 0, length: 0))
      check(box?.minX == search.convert(caret, to: host).minX, "caret before search tokens")
      host.writeTextInput(1, search, "語", from: nil, source: .assignment)
      check(search.tokens.count == 2 && search.text == "語", "writing the query removed tokens")
      search.selectedTextRange = search.textRange(
        from: search.positionOfToken(at: 0), to: search.endOfDocument)
      let result = host.textPasteConfigurationSupporting(
        search, performPasteOf: NSAttributedString(string: "abcd"), to: search.selectedTextRange!)
      check(search.text == "abc" && result == search.textualRange && search.tokens.count == 2,
        "paste counted the token prefix")
      snap.hints[1]!.editor_events = 2
      host.completions.removeAll()
      start("海", 3)
      mark("かな")
      report { search.unmarkText() }
      host.textInputDidChangeSelection(search)
      wait { !host.completions.isEmpty }
      check(host.completions == ["かな海かな"], "composition counted the token prefix")
    }
    host.removeFromSuperview()
  }

  static func inlineCancel(_ window: UIWindow) {
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    let scroll = UIScrollView(frame: window.bounds)
    host.addSubview(scroll)
    let snap = host.snapshot!
    snap.nodes[1] = makeNode(1, flags: SceneFlag.editable | SceneFlag.fieldPolicy | SceneFlag.fieldInput)
    snap.hints[1] = makeHints(1, keyboard: 7, returnkey: 4, search: 1)
    snap.hints[1]!.editor_events = 256
    let type = selectedViewType(host, snap.nodes[1]!)!
    guard let field = type.init() as? InlineSearch else { fail("missing inline Cancel") }
    field.tag = 1
    host.views[1] = field
    installEditor(host, field)
    field.frame = CGRect(x: 0, y: 0, width: 360, height: 52)
    scroll.addSubview(field)
    check(field.textInputHost === host && field.delegate === host, "editor owner")
    let full = field.editingRect(forBounds: field.bounds)
    snap.list = "Kyoto"
    snap.hints[1]!.editor_events |= 3
    host.fieldFace(1)
    host.applyAutofocus([1], owner: host.session!)
    check(field.isFirstResponder, "inline autofocus")
    field.sendActions(for: .editingDidBegin)
    check(window.subviews.contains { $0 is FieldSuggestions }, "missing suggestions")
    check(field.actions(forTarget: host, forControlEvent: .editingDidBegin)?.contains(
      NSStringFromSelector(#selector(SessionView.beginKeyboardActions))) == true, "missing keyboard actions")
    snap.list = ""
    host.applyEditorCommand(3, 1)
    check(!field.isFirstResponder && field.cancelBar == nil, "blur command")
    host.applyEditorCommand(2, 1)
    check(field.isFirstResponder, "focus command")
    check(host.layouts == [true, false, true], "Cancel layout notifications")
    snap.nodes[1]!.flags |= SceneFlag.fieldKey
    KeyWindow().routeSearchKey(field)
    check(host.keys == [1], "missing keydown")
    check(host.replaceTextCommand([(61, 1), (64, 65), (65, 3)]) && field.text == "A", "replaceText")
    host.textFieldDidChangeSelection(field)
    wait { host.selections.contains { $0.hasPrefix("1 1 none change") } }
    check(host.selections.contains { $0.hasPrefix("1 1 none change") }, "selectionchange")
    field.tokens = [UISearchToken(icon: nil, text: "Study")]
    field.text = "abcd"
    snap.hints[1]!.max_length_plus_one = 5
    field.selectedTextRange = field.textInputRange(NSRange(1..<3))
    _ = host.textField(field, shouldChangeCharactersIn: NSRange(1..<3), replacementString: "XYZ")
    check(field.text == "aXYd" && field.tokens.count == 1, "token prefix shifted maxlength")
    field.tokens = []
    snap.hints[1]!.max_length_plus_one = 0
    field.layoutIfNeeded()
    guard let bar = field.cancelBar, let item = bar.items?.first else { fail("Cancel missing") }
    check(inlineSearchActions(host, field)?.last as? UIView === bar &&
      inlineSearchList(host, [field]).last as? UIView === bar, "Cancel missing from accessibility")
    check(bar.superview === field && field.bounds.contains(bar.frame), "Cancel outside the row")
    check(field.editingRect(forBounds: field.bounds).width < full.width &&
      field.clearButtonRect(forBounds: field.bounds).maxX <= bar.frame.minX, "Cancel overlaps clear")
    check(field.hitTest(bar.center, with: nil)?.isDescendant(of: bar) == true, "Cancel not tappable")
    field.semanticContentAttribute = .forceRightToLeft
    field.setNeedsLayout()
    field.layoutIfNeeded()
    check(bar.frame.minX == 0 && field.editingRect(forBounds: field.bounds).minX >= bar.frame.maxX,
      "RTL Cancel overlaps text")
    field.semanticContentAttribute = .forceLeftToRight
    field.alpha = 0.4
    field.layer.zPosition = 5
    check(bar.superview?.alpha == field.alpha && bar.superview?.layer.zPosition == 5, "paint order")
    func tap(_ item: UIBarButtonItem) { _ = (item.target as? NSObject)?.perform(item.action!, with: item) }
    snap.hints[1]!.editor_events |= 8
    field.text = "東"
    host.fieldValues[1] = "東"
    field.setMarkedText("きょ", selectedRange: NSRange(2..<2))
    check(field.markedTextRange != nil, "missing marked text")
    field.sendActions(for: .editingChanged)
    host.observeMarkedRange(field)
    host.postedTexts.removeAll()
    tap(item)
    field.sendActions(for: .editingChanged)
    tap(item)
    check(!field.isFirstResponder && bar.superview == nil && field.markedTextRange == nil && field.text == "東",
      "Cancel must discard the mark and dismiss")
    check(host.cancels == [1] && host.postedTexts.isEmpty, "late candidate or repeated Cancel")
    check(host.events == ["start", "end 0 東", "cancel"], "composition order \(host.events)")
    snap.hints[1]!.editor_events &= ~8
    check(field.becomeFirstResponder(), "refocus")
    check(host.textFieldShouldClear(field), "clear refused")
    field.text = ""
    field.sendActions(for: .editingChanged)
    check(field.isFirstResponder && host.postedTexts.map { $0.1 } == [""], "clear keeps focus")
    field.text = "東京"
    field.sendActions(for: .editingChanged)
    if host.textFieldShouldReturn(field) { field.sendActions(for: .editingDidEndOnExit) }
    check(!field.isFirstResponder && field.text == "東京" && host.cancels == [1],
      "Search must keep the query and dismiss")
    host.fieldValues[1] = nil
    check(field.becomeFirstResponder(), "unbound focus")
    field.selectedTextRange = field.textInputRange(NSRange(2..<2))
    field.setMarkedText("え", selectedRange: NSRange(1..<1))
    tap(field.cancelBar!.items!.first!)
    check(field.text == "東京" && host.cancels == [1, 1], "unbound draft erased")
    snap.nodes[1]!.flags |= SceneFlag.fieldReadonly
    check(field.becomeFirstResponder(), "read-only focus")
    let readonlyBar = field.cancelBar!
    host.fieldValues[1] = "stale"
    let german = UIBarButtonItem(title: "Abbrechen", style: .plain, target: nil, action: nil)
    let system = readonlyBar.items!
    readonlyBar.items = [german]
    field.setNeedsLayout()
    field.layoutIfNeeded()
    let titleWidth = ("Abbrechen" as NSString).size(withAttributes: [.font: UIFont.systemFont(ofSize: 17)]).width
    check(readonlyBar.bounds.width >= titleWidth + 24, "clipped Abbrechen")
    readonlyBar.items = system
    tap(system[0])
    check(!field.isFirstResponder && field.text == "東京" && host.cancels.count == 3, "read-only Cancel")
    host.fieldValues[1] = nil
    snap.nodes[1]!.flags &= ~SceneFlag.fieldReadonly
    for gate in [\InlineSearch.isEnabled, \.isUserInteractionEnabled, \.isHidden] {
      check(field.becomeFirstResponder(), "focus before gate")
      let old = field[keyPath: gate]
      field[keyPath: gate] = !old
      check(field.cancelBar == nil && !field.isFirstResponder, "inactive field shows Cancel")
      field[keyPath: gate] = old
    }
    check(field.becomeFirstResponder(), "focus before recycle")
    host.views[1] = nil
    host.resetRecycledInput(1, field)
    check(!field.isFirstResponder && field.cancelBar == nil && field.text == "", "recycled Cancel")
    host.views[1] = field
    check(field.becomeFirstResponder(), "focus before removal")
    snap.inertIds.insert(1)
    tap(field.cancelBar!.items!.first!)
    check(host.cancels.count == 3, "covered Cancel activated")
    snap.inertIds.remove(1)
    host.views.removeValue(forKey: 1)?.removeFromSuperview()
    check(field.cancelBar == nil && field.delegate == nil && field.superview == nil, "leaked editor")
    let replacement = InlineSearch()
    host.views[1] = replacement
    replacement.tag = 1
    installEditor(host, replacement)
    scroll.addSubview(replacement)
    check(replacement.becomeFirstResponder(), "focus before disposal")
    replacement.textInputRetireDelegate()
    host.retireField(1, replacement)
    host.views.values.forEach { $0.removeFromSuperview() }
    check(replacement.cancelBar == nil && replacement.delegate == nil && scroll.subviews.allSatisfy {
      !($0 is UISearchTextField || $0 is UIToolbar)
    }, "disposed editor")
    host.removeFromSuperview()
  }

  // Count only the red text, leaving UIKit's magnifier and clear button in place.
  static func tallMarks(_ window: UIWindow, _ field: UITextField, height: CGFloat) {
    func ink(_ view: UIView) -> Int {
      view.layoutIfNeeded()
      let format = UIGraphicsImageRendererFormat()
      (format.scale, format.preferredRange) = (UIScreen.main.scale, .standard)
      let capture = height < 136 ? view.bounds.insetBy(dx: 0, dy: -60) : view.bounds
      let renderer = UIGraphicsImageRenderer(bounds: capture, format: format)
      let image = renderer.image { view.layer.render(in: $0.cgContext) }.cgImage!
      let bytes = CFDataGetBytePtr(image.dataProvider!.data!)!
      var count = 0
      for y in 0..<image.height {
        let row = bytes + y * image.bytesPerRow
        for x in 0..<image.width where Int(row[x * 4 + 2]) - Int(row[x * 4 + 1]) >= 128 {
          count += 1
        }
      }
      return count
    }
    let scene = Snapshot()
    scene.hints[1] = makeHints(1, keyboard: 0, returnkey: 0, search: 0)
    scene.hints[1]!.coloured = 1
    scene.hints[1]!.editor_events = 55 << 9
    let frame = CGRect(x: 10, y: 100, width: 360, height: height)
    field.frame = frame
    field.overrideUserInterfaceStyle = .light
    field.font = .systemFont(ofSize: 40)
    field.textAlignment = .left
    field.textColor = .red
    field.tintColor = .clear
    #if !UNPADDED
      (field as? PaddedField)?.contentInsets = UIEdgeInsets(top: 3, left: 7, bottom: 1, right: 4)
    #endif
    window.addSubview(field)
    defer { field.removeFromSuperview() }
    let label = UILabel(frame: frame.insetBy(dx: 0, dy: -60))
    label.textColor = .red
    field.text = "H"
    field.clearButtonMode = .always
    field.layoutIfNeeded()
    let icon = field.leftView?.frame
    let clear = field.clearButtonRect(forBounds: field.bounds)
    if field is UISearchTextField { check(icon != nil && !clear.isEmpty, "missing accessories") }
    for text in ["بَّْٰٓ", "ปู่ฎุ๋", "Tiếng Việt"] {
      label.text = text
      label.font = field.font
      let whole = ink(label)
      field.text = text
      let idle = ink(field)
      check(whole > 0 && idle == whole, "input ink \(text) \(idle) of \(whole)")
      check(field.becomeFirstResponder(), "focus tall field")
      check(ink(field) == whole, "focused input ink \(text)")
      check(field.leftView?.frame == icon && field.clearButtonRect(forBounds: field.bounds) == clear,
        "tall text moved search accessories")
      field.text = ""
      field.layoutIfNeeded()
      field.textInputSetPlaceholder(text, colour: .red)
      applyHintSize(field, 1, scene)
      label.font = field.font!.withSize(55)
      let hint = ink(label)
      let empty = ink(field)
      check(hint > 0 && empty == hint, "hint ink \(text) \(empty) of \(hint)")
      let size = field.intrinsicContentSize.height
      let caret = field.caretRect(for: field.beginningOfDocument)
      field.insertText("H")
      field.layoutIfNeeded()
      check(field.frame == frame && field.intrinsicContentSize.height == size
        && field.caretRect(for: field.beginningOfDocument) == caret, "first character moved field")
      field.text = ""
      field.insertText(text)
      check(ink(field) == whole && field.frame == frame && field.intrinsicContentSize.height == size,
        "first edit moved the field or cut ink")
      field.text = ""
      check(ink(field) == hint && field.leftView?.frame == icon, "clearing lost hint or moved icon")
      field.resignFirstResponder()
      check(ink(field) == hint, "idle hint ink \(text)")
      print("\(type(of: field)) \(text) input \(whole), hint \(hint)")
    }
  }

  static func main() {
    installKeyboard()
    let window = SearchWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    window.isHidden = false
    keyboard.sendsEdits = true
    limits(window, SessionView.PlatformTextField())
    limits(window, SessionView.PlatformSearchField())
    keyboard.sendsEdits = false
    for rtl in [false, true] {
      exercise(rtl)
      print("\(rtl ? "RTL" : "LTR") edits, drafts and adopted editors passed")
    }
    keyboard.sendsEdits = true
    limits(window, InlineSearch())
    inlineCancel(window)
    keyboard.sendsEdits = false
    for height: CGFloat in [80, 136] {
      tallMarks(window, SessionView.PlatformSearchField(), height: height)
      tallMarks(window, SessionView.PlatformTextField(), height: height)
    }
    print("STANDALONE_SEARCH_SIM_PASSED")
  }

  static func exercise(_ rtl: Bool) {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let host = SessionView(frame: window.bounds)
    let direction: UISemanticContentAttribute = rtl ? .forceRightToLeft : .forceLeftToRight
    window.addSubview(host)
    let snap = host.snapshot!
    let baseFlags = SceneFlag.editable | SceneFlag.fieldPolicy | SceneFlag.fieldInput | SceneFlag.fieldComputed

    // Node 1: standalone input type="search" with enterkeyhint="done" (1) & inputmode="numeric" (2).
    snap.nodes[1] = makeNode(1, flags: baseFlags)
    snap.hints[1] = makeHints(1, keyboard: 2, returnkey: 1, search: 1)
    snap.setPlaceholder(1, "Search foods")
    snap.texts[1] = ""

    let t1 = selectedViewType(host, snap.nodes[1]!)
    check(
      t1 == SessionView.PlatformSearchField.self,
      "standalone search input must select PlatformSearchField even with done/numeric overrides")
    let searchField = (t1!.init() as! UITextField)
    searchField.frame = CGRect(x: 24, y: 60, width: 340, height: 44)
    searchField.semanticContentAttribute = direction
    searchField.tag = 1
    host.views[1] = searchField
    host.addSubview(searchField)
    installEditor(host, searchField)
    searchField.font = .systemFont(ofSize: 29)
    searchField.adjustsFontForContentSizeCategory = false
    host.fieldFace(1)
    check(
      searchField.font == host.platformFont(1) && searchField.adjustsFontForContentSizeCategory,
      "standalone search must follow the scene font even when header search is linked")
    searchField.layoutIfNeeded()

    check(
      searchField is UISearchTextField,
      "standalone search input must mount a UISearchTextField")
    check(
      searchField.leftView != nil,
      "standalone UISearchTextField must expose the leading magnifier leftView")
    check(
      searchField.clearButtonMode != .never,
      "standalone UISearchTextField must keep the clear button enabled")
    check(
      searchField.keyboardType == .numberPad && searchField.returnKeyType == .done,
      "inputmode/enterkeyhint overrides must apply to the mounted UISearchTextField")
    check(
      searchField.placeholder == "Search foods",
      "standalone UISearchTextField must apply its placeholder")

    check(searchField.effectiveUserInterfaceLayoutDirection == (rtl ? .rightToLeft : .leftToRight),
      "wrong search editor direction")
    #if !UNPADDED
    var edges = ExactSceneFieldInsets()
    edges.node = 1
    edges.top = 6
    edges.right = 12
    edges.bottom = 8
    edges.left = 16
    snap.insets[1] = edges
    host.fieldFace(1)
    searchField.layoutIfNeeded()

    let base = UISearchTextField(frame: searchField.frame)
    base.semanticContentAttribute = direction
    base.font = searchField.font
    base.placeholder = searchField.placeholder
    host.addSubview(base)
    base.layoutIfNeeded()
    let bounds = base.bounds
    func magnifier(_ field: UITextField) -> CGRect {
      rtl ? field.rightViewRect(forBounds: bounds) : field.leftViewRect(forBounds: bounds)
    }
    func leading(_ rect: CGRect) -> CGFloat { rtl ? rect.maxX : rect.minX }
    func trailing(_ rect: CGRect) -> CGFloat { rtl ? rect.minX : rect.maxX }
    let shift: CGFloat = rtl ? -12 : 16
    func checkShift(_ name: String, _ measure: (UITextField) -> CGRect) {
      let start = leading(measure(base))
      let end = leading(measure(searchField))
      print("\(rtl ? "RTL" : "LTR") \(name) \(start) -> \(end)")
      check(abs(end - start - shift) < 0.5, "InsetSearchTextField \(name) shift")
    }
    checkShift("magnifier rect", magnifier)
    checkShift("magnifier frame") { $0.leftView!.frame }
    checkShift("text") { $0.textRect(forBounds: bounds) }
    checkShift("editing") { $0.editingRect(forBounds: bounds) }
    checkShift("placeholder") { $0.placeholderRect(forBounds: bounds) }
    let before = trailing(base.clearButtonRect(forBounds: bounds))
    let after = trailing(searchField.clearButtonRect(forBounds: bounds))
    print("clear \(before) -> \(after)")
    check(abs(after - before - (rtl ? 16 : -12)) < 0.5, "clear button shift")
    func gap(_ field: UITextField) -> CGFloat {
      abs(leading(field.textRect(forBounds: bounds)) - trailing(magnifier(field)))
    }
    print("gap \(gap(base)) -> \(gap(searchField))")
    check(abs(gap(searchField) - gap(base)) < 0.5, "magnifier to text gap changed")

    snap.insets.removeValue(forKey: 1)
    host.fieldFace(1)
    searchField.layoutIfNeeded()
    check(near(searchField.textRect(forBounds: bounds), base.textRect(forBounds: bounds)),
      "clearing insets must restore the text rectangle")
    check(near(searchField.leftView!.frame, base.leftView!.frame),
      "clearing insets must restore the magnifier frame")
    base.removeFromSuperview()
    #endif

    // Controlled edits and clearing on the standalone UISearchTextField.
    check(
      searchField.delegate === host,
      "installField must wire SessionView as delegate on standalone UISearchTextField")
    check(
      searchField.actions(forTarget: host, forControlEvent: .editingChanged)?.contains("edit:")
        == true,
      "installField must register edit(_:) for .editingChanged on standalone UISearchTextField")
    host.postedTexts.removeAll()
    searchField.text = "apple"
    host.edit(searchField)
    check(
      host.postedTexts.last?.0 == 1 && host.postedTexts.last?.1 == "apple",
      "typing in standalone UISearchTextField must post controlled edit")
    snap.texts[1] = "apple"
    host.fieldFace(1)
    host.settleFields()
    check(searchField.text == "apple", "controlled echo must preserve typed text")

    check(
      host.textFieldShouldClear(searchField),
      "editable standalone UISearchTextField must permit clear button")
    searchField.text = ""
    host.edit(searchField)
    check(
      host.postedTexts.last?.0 == 1 && host.postedTexts.last?.1 == "",
      "clearing standalone UISearchTextField must post empty edit")
    snap.texts[1] = ""
    host.fieldFace(1)
    host.settleFields()
    check((searchField.text ?? "").isEmpty, "controlled clear echo must empty text")

    snap.nodes[1] = makeNode(1, flags: baseFlags | SceneFlag.fieldReadonly)
    check(
      !host.textFieldShouldClear(searchField),
      "readonly standalone UISearchTextField must refuse clear button")
    snap.nodes[1] = makeNode(1, flags: baseFlags | SceneFlag.disabled)
    check(!host.textFieldShouldClear(searchField), "a disabled field must refuse clear")
    snap.nodes[1] = makeNode(1, flags: baseFlags)
    snap.inertIds.insert(1)
    check(!host.textFieldShouldClear(searchField), "an inert field must refuse clear")
    snap.inertIds.remove(1)

    // Node 2: input type="text" with enterkeyhint="search" (4) & inputmode="search" (7).
    snap.nodes[2] = makeNode(2, flags: baseFlags)
    snap.hints[2] = makeHints(2, keyboard: 7, returnkey: 4, search: 0)
    let t2 = selectedViewType(host, snap.nodes[2]!)
    check(
      t2 == SessionView.PlatformTextField.self,
      "input type=text with search keyboard/return hints must stay PlatformTextField")
    let textField = (t2!.init() as! UITextField)
    textField.semanticContentAttribute = direction
    textField.tag = 2
    host.views[2] = textField
    host.addSubview(textField)
    installEditor(host, textField)
    host.fieldFace(2)
    check(
      !(textField is UISearchTextField),
      "input type=text with search traits must not mount UISearchTextField")
    check(
      textField.keyboardType == .webSearch && textField.returnKeyType == .search,
      "input type=text still receives webSearch keyboard and search return key")

    // Node 3: input type="search" with appearance="none" (SceneFlag.fieldBare).
    let bareFlags = baseFlags | SceneFlag.fieldBare
    snap.nodes[3] = makeNode(3, flags: bareFlags)
    snap.hints[3] = makeHints(3, keyboard: 7, returnkey: 4, search: 1)
    let t3 = selectedViewType(host, snap.nodes[3]!)
    check(
      t3 == SessionView.PlatformTextField.self,
      "appearance=none search input must stay PlatformTextField")

    func updateEditor(_ id: UInt32) -> UITextField {
      let old = host.views[id] as! UITextField
      let next = selectedViewType(host, snap.nodes[id]!)!
      if type(of: old) == next { return old }
      host.retireField(id, old)
      old.removeFromSuperview()
      let field = next.init() as! UITextField
      field.semanticContentAttribute = direction
      field.tag = Int(id)
      host.views[id] = field
      host.addSubview(field)
      installEditor(host, field)
      host.fieldFace(id)
      var gates = Set<UInt32>()
      var geometry: [UInt32] = []
      var replaced: [UInt32] = []
      finishFieldSwap(host, old, id, &gates, &geometry, &replaced)
      check(gates == [id] && geometry == [id] && replaced == [id],
        "a replaced editor must refresh its frame, placement and gates")
      return field
    }
    check(tracksFieldSwaps(host), "the applier must track editor replacements")
    snap.hints[2]!.search = 1
    snap.nodes[2]!.flags &= ~SceneFlag.fieldComputed
    textField.setMarkedText("draft", selectedRange: NSRange(location: 5, length: 0))
    check(textField.markedTextRange != nil && updateEditor(2) === textField,
      "a type change must leave active composition alone")
    textField.unmarkText()
    textField.text = "local edit"
    let swapped = updateEditor(2)
    check(swapped is UISearchTextField && swapped.text == "local edit",
      "a field without a value binding must keep its draft")
    snap.nodes[2]!.flags = baseFlags
    snap.texts[2] = "scene value"
    snap.hints[2]!.search = 0
    let bound = updateEditor(2)
    check(!(bound is UISearchTextField) && bound.text == "scene value",
      "a bound field must use the scene value")
    bound.isSecureTextEntry = true
    bound.text = "private"
    snap.nodes[2]!.flags &= ~SceneFlag.fieldComputed
    snap.hints[2]!.search = 1
    let secure = updateEditor(2)
    check(secure is UISearchTextField && secure.text?.isEmpty != false,
      "a secure draft must stay out of the search editor")

    // Node 4: navigation-bar-adopted UISearchController editor stays untouched.
    let sc = UISearchController(searchResultsController: nil)
    let navEditor = sc.searchBar.searchTextField
    markNativeSearchField(navEditor)
    snap.nodes[4] = makeNode(4, flags: baseFlags)
    snap.hints[4] = makeHints(4, keyboard: 7, returnkey: 4, search: 1)
    host.views[4] = navEditor
    let headerFont = UIFont.systemFont(ofSize: 23)
    navEditor.font = headerFont
    navEditor.adjustsFontForContentSizeCategory = false
    host.fieldFace(4)
    check(
      navEditor.font == headerFont && !navEditor.adjustsFontForContentSizeCategory,
      "the header editor must keep its own font and scaling")
    snap.hints[4]!.search = 0
    check(updateEditor(4) === navEditor, "the search controller must retain its editor")

    snap.nodes[5] = makeNode(5, flags: baseFlags)
    snap.hints[5] = makeHints(5, keyboard: 7, returnkey: 4, search: 1)
    host.adoptedPromptFields.insert(5)
    let alert = UIAlertController(title: nil, message: nil, preferredStyle: .alert)
    alert.addTextField()
    for prompt in [alert.textFields!.first!, UITextField()] {
      host.views[5] = prompt
      check(updateEditor(5) === prompt, "a prompt must retain its adopted editor")
    }
    _ = window
  }
}
"#;

#[test]
#[ignore = "runs its harness on a dedicated iOS simulator"]
fn standalone_search_field_mounts_uisearchtextfield_with_padding_and_controlled_edits() {
    let swift = root().join("apple/swift");
    let tmp = tempfile::tempdir().unwrap();
    let header = tmp.path().join("Scene.h");
    let scene = tmp.path().join("Scene.swift");
    let hooks = tmp.path().join("SearchHooks.swift");
    let harness = tmp.path().join("Harness.swift");
    fs::write(&header, exact_scene::NATIVE_C_HEADER).unwrap();
    fs::write(&scene, exact_scene::NATIVE_SWIFT).unwrap();
    fs::write(&harness, HARNESS_SWIFT).unwrap();
    let compile = |label: &str, padded: bool, mutation: Option<(&str, &str)>| {
        let mut defines = vec![
            "FIELD",
            "NATIVE_HINTS",
            "FIELD_POLICY",
            "FIELD_INPUT",
            "FIELD_CHANGE",
            "CAPTURED_SHOWN",
        ];
        let mut source = exact_apple_tool::build::standalone_search_hooks(padded);
        source.push_str(include_str!("../../controls/FieldLength.swift"));
        source.push_str(include_str!("../../controls/FieldLimit.swift"));
        source.push_str(include_str!("../../controls/FieldPaste.swift"));
        source.push_str(include_str!("../../controls/FieldCompletionReturn.swift"));
        source.push_str(include_str!("../../scene/ComposedDraft.swift"));
        source.push_str(include_str!("../../swift/CompositionStart.swift"));
        source.push_str(include_str!("../../swift/CompositionEnd.swift"));
        source.push_str(include_str!("../../search/SearchField.swift"));
        source.push_str(include_str!("../../controls/HintSize.swift"));
        source.push_str(&include_str!("../../search/InlineSearch.swift").replace(
            "UIAccessibility.post(notification: .layoutChanged, argument: nil)",
            "textInputHost?.layouts.append(cancelBar != nil)",
        ));
        let (offsets, _) = include_str!("../../search/SearchTokens.swift")
            .split_once("@MainActor func searchQueryRange")
            .unwrap();
        source.push_str(offsets);
        source.push_str(include_str!("../../keyboard/FieldKeys.swift"));
        source.push_str("\nextension KeyWindow { func routeSearchKey(_ field: UITextField) { route(SearchKey(), from: field, on: ScreenController()) } }\n");
        source.push_str(include_str!("../../swift/FieldFocus.swift"));
        source.push_str(include_str!("../../swift/TakeFocus.swift"));
        source.push_str(include_str!("../../swift/FieldAutofocus.swift"));
        source.push_str(include_str!("../../swift/TextAreaSelection.swift"));
        source.push_str(include_str!("../../selection/TextReplacement.swift"));
        source.push_str(include_str!("../../swift/ReplaceText.swift"));
        source.push_str(include_str!("../../search/FieldSuggestions.swift"));
        source.push_str(include_str!("../../keyboard/KeyboardActions.swift"));
        source.push_str(include_str!("../../swift/SelectEditorText.swift"));
        source.push_str(include_str!("../../swift/FieldRangeUIKit.swift"));
        source.push_str(include_str!("../../swift/RangeFrames.swift"));
        let field = tmp.path().join("Field.swift");
        let mut editor = include_str!("../../swift/Field.swift").to_owned();
        let font = root().join("apple/search/SearchFont.swift");
        let insets = swift.join("InsetTextField.swift");
        let mut files: Vec<&Path> = vec![&scene, &field, &font, &hooks, &harness];
        if padded {
            files.push(&insets);
            source.push_str(include_str!("../../search/InsetSearchTextField.swift"));
        } else {
            defines.push("UNPADDED");
        }
        if let Some((from, to)) = mutation {
            let file = if source.contains(from) {
                &mut source
            } else {
                &mut editor
            };
            assert_eq!(file.matches(from).count(), 1, "{label}");
            *file = file.replacen(from, to, 1);
        }
        fs::write(&field, editor).unwrap();
        fs::write(&hooks, source).unwrap();
        let bin = tmp.path().join(label);
        compile_swift(&header, &files, &defines, &bin);
        bin
    };
    let padded = compile("padded", true, None);
    let plain = compile("plain", false, None);
    let skip_restore = ("attributedPlaceholder != hint", "false");
    let seeds = [
        (
            compile("lost-hint", true, Some(skip_restore)),
            "clearing lost hint",
        ),
        (
            compile("unfitted", false, Some(("    fitLine()", ""))),
            "input ink",
        ),
        (
            compile("small-hint", true, Some(("hint != field.font", "false"))),
            "hint ink",
        ),
        (
            compile(
                "access",
                false,
                Some(("return [field, bar]", "return [field]")),
            ),
            "Cancel missing from accessibility",
        ),
        (
            compile(
                "recycle",
                false,
                Some((
                    "input as? InlineSearch, field.isFirstResponder",
                    "input as? InlineSearch, false",
                )),
            ),
            "recycled Cancel",
        ),
        (
            compile(
                "draft-cancel",
                false,
                Some(("replace(mark, withText: \"\")", "text = \"\"")),
            ),
            "unbound draft erased",
        ),
        (
            compile(
                "width",
                false,
                Some(("bounds.width - actionWidth", "bounds.width")),
            ),
            "Cancel overlaps clear",
        ),
        (
            compile(
                "late",
                false,
                Some(("if cancelled && action", "if false && action")),
            ),
            "late candidate or repeated Cancel",
        ),
        (
            compile(
                "mark",
                false,
                Some((
                    "    guard kept.utf16.count < text.utf16.count else { return }\n",
                    "    return;\n",
                )),
            ),
            "commit what fits of a composition",
        ),
        (
            compile(
                "settle",
                false,
                Some((
                    "guard case .inserting(_, _, nil)",
                    "guard false, case .inserting(_, _, nil)",
                )),
            ),
            "limit a composition in an editor of UIKit when editing ends",
        ),
        (
            compile(
                "next",
                false,
                Some((
                    "if let corrected = settleFieldRange(input, range)",
                    "if false, let corrected = settleFieldRange(input, range)",
                )),
            ),
            "limit a composition in an editor of UIKit before the next edit",
        ),
        (
            compile(
                "pasted",
                false,
                Some((
                    "let corrected = settleFieldRange(input, proposed)",
                    "let corrected: NSRange? = nil",
                )),
            ),
            "limit a composition in an editor of UIKit before a paste",
        ),
        (
            compile(
                "syllable",
                false,
                Some(("return left != before", "return !kept.isEmpty")),
            ),
            "report the syllable that a cut key changed",
        ),
        (
            compile(
                "steps",
                false,
                Some(("if back ? undo.canUndo : undo.canRedo {", "if false {")),
            ),
            "Undo and Redo must stop at a text that fits",
        ),
        (
            compile(
                "key",
                false,
                Some((
                    "text.utf16.count == 1, mayCompose(input, refused: refused)",
                    "true",
                )),
            ),
            "a key that does not fit must leave no Undo step",
        ),
        (
            compile(
                "paste",
                false,
                Some((
                    "fitting(value, $0.units -",
                    "fitting(value, 99 + $0.units -",
                )),
            ),
            "a paste must keep the part that fits",
        ),
        (
            compile("undo", false, Some((" || lengthLimit(input) != nil", ""))),
            "a limited field must insert its own paste",
        ),
        (
            compile(
                "restore",
                false,
                Some(("$0.isUndoing || $0.isRedoing", "$0.isRedoing")),
            ),
            "undo a paste that made its field read-only",
        ),
        (
            compile("readonly", false, Some(("!permitsEdit(flags) || ", ""))),
            "a read-only field must take no paste",
        ),
        (
            compile(
                "selection",
                false,
                Some(("!kept.isEmpty || range.length > 0", "!kept.isEmpty")),
            ),
            "a replacement must delete the selection",
        ),
        (
            compile(
                "commit",
                false,
                Some((
                    "guard kept.utf16.count < inserted.length, let target",
                    "guard false, let target",
                )),
            ),
            "a full field must cut a letter that does not compose",
        ),
        (
            compile("hint", true, Some(("r.search != 0", "false"))),
            "must select PlatformSearchField",
        ),
        (
            compile(
                "insets",
                true,
                Some(("guard !insetting, contentInsets != .zero", "guard false")),
            ),
            "InsetSearchTextField magnifier rect shift",
        ),
        (
            compile(
                "draft",
                false,
                Some(("field.text = old.text", "field.text = nil")),
            ),
            "must keep its draft",
        ),
    ];
    let mut sim = Simulator::named(&format!("standalone-search-{}", std::process::id())).unwrap();
    for bin in [padded, plain] {
        let res = sim.run_probe(&bin).unwrap();
        let stdout = String::from_utf8_lossy(&res.stdout);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            res.status.success() && stdout.contains("STANDALONE_SEARCH_SIM_PASSED"),
            "{bin:?} failed: {:?}\n{stdout}\n{stderr}",
            res.status
        );
        eprintln!("{bin:?}\n{stdout}");
    }
    for (bin, reason) in seeds {
        let res = sim.run_probe(&bin).unwrap();
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert!(
            !res.status.success() && stderr.contains(reason),
            "{bin:?}: {stderr}"
        );
        eprintln!("Rejected {bin:?} for {reason}");
    }
    sim.delete().unwrap();
}
