import AppKit

@MainActor func laySymbols(_ view: SceneTextView) {
  // Only the outer paragraph has lines. The view of an element inside it has no size.
  guard let label = view.label, label.runs.joined != nil, let parent = view.superview,
    !(parent is SceneTextView), !isMacGlyphTextView(parent)
  else { return }
  laySymbols(view, view.readerText(label)) { key, id, _ in
    view.inlineHits.layout(view, key).compactMap { $0.1 == id ? $0.0 : nil }
  }
}
