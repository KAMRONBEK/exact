import AppKit

struct MacComposition {
  var active: Bool { false }
  @inline(__always) func focus(_ field: any MacTextDraft, _ editor: NSTextView?) {}
  @inline(__always) func stop() {}
  @inline(__always) func take() -> (() -> Void)? { nil }
}
