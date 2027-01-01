import UIKit

class LineSearchField: UISearchTextField, FittedField {
  var line = FieldLine()

  override var intrinsicContentSize: CGSize { line.intrinsic(super.intrinsicContentSize) }

  override var font: UIFont? {
    willSet { if font != newValue { resetLine() } }
  }

  override func layoutSubviews() {
    fitLine()
    super.layoutSubviews()
  }

  override func textRect(forBounds bounds: CGRect) -> CGRect {
    super.textRect(forBounds: line.textBounds(bounds))
  }

  override func editingRect(forBounds bounds: CGRect) -> CGRect {
    super.editingRect(forBounds: line.editingBounds(bounds))
  }

  override func placeholderRect(forBounds bounds: CGRect) -> CGRect {
    line.placeholder(super.placeholderRect(forBounds: bounds))
  }
}

@MainActor func singleLineFieldType(_ view: SessionView, _ node: ExactSceneNode) -> UIView.Type {
  let id = node.node
  if let held = view.views[id] as? UITextField,
    nativeSearchField(held) || held.markedTextRange != nil
  {
    return type(of: held)
  }
  if node.flags & SceneFlag.fieldBare == 0,
    let r: ExactSceneFieldHints = view.snapshot?.row(id, .fieldhints), r.search != 0
  {
    return inlineSearchType(view, r) ?? SessionView.PlatformSearchField.self
  }
  return SessionView.PlatformTextField.self
}

private func inlineSearchType(_: some UIView, _: ExactSceneFieldHints) -> UIView.Type? { nil }

@inline(__always) func tracksFieldSwaps(_: SessionView) -> Bool { true }

// A hint can replace an editor without changing its frame or generation.
@MainActor func finishFieldSwap(
  _ view: SessionView, _ previous: UIView?, _ id: UInt32,
  _ gates: inout Set<UInt32>, _ geometry: inout [UInt32], _ replaced: inout [UInt32]
) {
  guard let old = previous as? UITextField, let field = view.views[id] as? UITextField else {
    return
  }
  gates.insert(id)
  geometry.append(id)
  replaced.append(id)
  if !old.isSecureTextEntry, let node = view.snapshot?.node(id),
    !view.textInputReadsValue(node.flags)
  {
    field.text = old.text
  }
}
