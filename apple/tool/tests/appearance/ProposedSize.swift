#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

let exactModule: ExactModule.Type = FieldModule.self

final class FieldModule: ExactModule {
  var made = false
  override class var views: [String: ExactNativeFactory] {
    [
      "wrapping-field": ExactNativeFactory(
        for: FieldModule.self, measureAtWidth: Field.fit
      ) { module, props, events in
        precondition(!module.made)
        module.made = true
        let field = Field(events: events)
        field.context = module.context
        try field.setProps(props)
        return field
      }
    ]
  }
}

final class Field: ExactNativeInstance {
  #if canImport(UIKit)
    let editor = UITextView()
  #else
    let editor = NSTextView()
  #endif
  override var view: ExactNativeView { editor }
  private var props: [String: String] = [:]
  var context: ExactModuleContext!
  private var ticket: ExactTicket?
  private var step = 0
  private let steps = ["wide", "narrow", "large", "wider", "short", "visible"]

  static func fit(_ width: CGFloat, _ props: [String: String]) -> (CGFloat, CGFloat?)? {
    let points = CGFloat(Double(props["points"]!)!)
    #if canImport(UIKit)
      let label = UILabel()
      label.numberOfLines = 0
      label.text = props["note"]
      label.font = .systemFont(ofSize: points)
      let h = label.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
    #else
      let label = NSTextField(wrappingLabelWithString: props["note"]!)
      label.font = .systemFont(ofSize: points)
      label.preferredMaxLayoutWidth = width
      label.widthAnchor.constraint(equalToConstant: width).isActive = true
      let h = label.fittingSize.height
    #endif
    return (ceil(h), points)
  }

  override func setProps(_ props: [String: String]) throws {
    if ticket == nil {
      #if canImport(UIKit)
        editor.text = props["note"]
        editor.selectedRange = NSRange(location: 0, length: 0)
      #else
        editor.isVerticallyResizable = false
        editor.string = props["note"]!
        editor.setSelectedRange(NSRange(location: 0, length: 0))
      #endif
      poll()
    }
    editor.font = .systemFont(ofSize: CGFloat(Double(props["points"]!)!))
    self.props = props
  }

  private func poll() {
    ticket = context.after(10) { [weak self] in self?.check() }
  }

  private func check() {
    guard step < steps.count - 1 else { return }
    var parent = editor.superview
    while let next = parent, !(next is SessionView) { parent = next.superview }
    guard let host = parent as? SessionView, let scene = host.snapshot,
      host.views.keys.contains(where: { scene.text($0) == steps[step] }),
      let button = host.views.first(where: { scene.node($0.key)?.kind == SceneKind.button.rawValue }
      )?.value
    else { return poll() }
    let width: CGFloat = step == 1 || step == 2 ? 130 : 260
    let height = Self.fit(width, props)!.0
    let offset =
      button.convert(button.bounds, to: host).minY - editor.convert(editor.bounds, to: host).minY
    let state =
      "\(steps[step]) \(editor.bounds.size), expected \(width) x \(height), button at \(offset)"
    NSLog("%@", state)
    precondition(
      editor.bounds.size == CGSize(width: width, height: height) && offset >= height, state)
    if step == 0 {
      #if canImport(UIKit)
        editor.setMarkedText("かな", selectedRange: NSRange(location: 1, length: 0))
      #else
        editor.setMarkedText(
          "かな", selectedRange: NSRange(location: 1, length: 0),
          replacementRange: NSRange(location: NSNotFound, length: 0))
      #endif
    }
    #if canImport(UIKit)
      precondition(editor.markedTextRange != nil && editor.selectedRange.location == 1)
    #else
      precondition(editor.hasMarkedText() && editor.selectedRange().location == 1)
    #endif
    step += 1
    events.message(steps[step])
    if steps[step] != "visible" { poll() }
    #if canImport(UIKit)
      if steps[step] == "visible" {
        let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
        try! "visible".write(
          to: dir.appendingPathComponent("result"), atomically: true, encoding: .utf8)
      }
    #endif
  }
}
