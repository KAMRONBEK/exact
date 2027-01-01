#if canImport(UIKit)
  import UIKit

  @available(iOS 17, *)
  private struct Calls: UITraitDefinition {
    @MainActor final class Counter { var count = 0 }
    static let defaultValue: Counter? = nil
  }
#else
  import AppKit
#endif

let exactModule: ExactModule.Type = FieldModule.self

final class FieldModule: ExactModule {
  var made = false
  override class var views: [String: ExactNativeFactory] {
    [
      "wrapping-field": ExactNativeFactory(
        for: FieldModule.self,
        measureAtWidth: { width, props, context in
          #if canImport(UIKit)
            precondition(context === UITraitCollection.current)
          #else
            precondition(context === NSAppearance.currentDrawing())
          #endif
          return Field.fit(width, props, context)
        }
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

  static func fit(
    _ width: CGFloat, _ props: [String: String], _ context: ExactNativeFactory.MeasurementContext
  ) -> (CGFloat, CGFloat?)? {
    var points = CGFloat(Double(props["points"]!)!)
    #if canImport(UIKit)
      if #available(iOS 17, *) { context[Calls.self]?.count += 1 }
      points = UIFontMetrics.default.scaledValue(
        for: points, compatibleWith: context)
      let label = UILabel()
      label.numberOfLines = 0
      label.text = props["note"]
      label.font = .systemFont(ofSize: points)
      let h = label.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
    #else
      if context.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua {
        points += 8
      }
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
    var height: CGFloat = 0
    #if canImport(UIKit)
      editor.traitCollection.performAsCurrent {
        height = Self.fit(width, props, ExactNativeFactory.measurementContext)!.0
      }
    #else
      editor.effectiveAppearance.performAsCurrentDrawingAppearance {
        height = Self.fit(width, props, ExactNativeFactory.measurementContext)!.0
      }
    #endif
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
    if step == 0 {
      #if canImport(UIKit)
        if #available(iOS 17, *) { checkOverrides(host) }
      #else
        let dark = editor.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        host.appearance = NSAppearance(named: dark ? .aqua : .darkAqua)
        host.layoutSubtreeIfNeeded()
        var expected: CGFloat = 0
        editor.effectiveAppearance.performAsCurrentDrawingAppearance {
          expected = Self.fit(width, props, ExactNativeFactory.measurementContext)!.0
        }
        let next =
          button.convert(button.bounds, to: host).minY
          - editor.convert(editor.bounds, to: host).minY
        NSLog(
          "appearance %g -> %g, expected %g, button %g", height, editor.bounds.height, expected,
          next)
        precondition(expected != height && editor.bounds.height == expected && next >= expected)
        precondition(editor.hasMarkedText() && editor.selectedRange().location == 1)
      #endif
    }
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

  #if canImport(UIKit)
    @available(iOS 17, *)
    private func checkOverrides(_ host: SessionView) {
      let root = host.window!.rootViewController!
      let child = UIViewController()
      let calls = Calls.Counter()
      child.traitOverrides[Calls.self] = calls
      child.traitOverrides.preferredContentSizeCategory = .accessibilityMedium
      root.addChild(child)
      child.view.frame = host.frame
      root.view.addSubview(child.view)
      child.didMove(toParent: root)
      child.view.layoutIfNeeded()
      let other = SessionView(frame: host.bounds, identity: 42)
      precondition(other.snapshot?.header.revision == 0)
      child.view.addSubview(other)
      child.view.layoutIfNeeded()
      defer {
        child.willMove(toParent: nil)
        child.view.removeFromSuperview()
        child.removeFromParent()
        if other.session != nil { other.dispose() }
      }
      let (id, box) = other.views.first { $0.value is SceneNativeViewContainer }!
      let field = (box as! SceneNativeViewContainer).instance as! Field
      field.ticket?.stop()
      let button = other.views.first {
        other.snapshot?.node($0.key)?.kind == SceneKind.button.rawValue
      }!.value
      let original = editor.bounds.height
      func verify() {
        let label = UILabel()
        child.view.addSubview(label)
        defer { label.removeFromSuperview() }
        label.numberOfLines = 0
        label.text = props["note"]
        label.font = .systemFont(
          ofSize: UIFontMetrics.default.scaledValue(
            for: 14, compatibleWith: label.traitCollection))
        let height = ceil(
          label.sizeThatFits(CGSize(width: 260, height: CGFloat.greatestFiniteMagnitude)).height)
        let offset =
          button.convert(button.bounds, to: other).minY
          - field.editor.convert(field.editor.bounds, to: other).minY
        NSLog(
          "destination %g, field %g, button %g, sibling %g", height, field.editor.bounds.height,
          offset, original)
        precondition(field.editor.bounds.height == height && offset >= height && height != original)
        precondition(editor.bounds.height == original && editor.markedTextRange != nil)
      }
      verify()
      child.view.layoutIfNeeded()
      func settle() {
        let deadline = Date().addingTimeInterval(3)
        while other.acknowledgement != nil {
          precondition(Date() < deadline, "Revision did not settle")
          RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
      }
      settle()
      let measured = calls.count
      NSLog("initial measurements %d", measured)
      precondition(measured == 1)
      if #available(iOS 18, *) {
        child.traitOverrides.legibilityWeight = .bold
        child.view.layoutIfNeeded()
        NSLog("legibility measurements %d", calls.count)
        precondition(calls.count == measured)
      }
      field.editor.setMarkedText("かな", selectedRange: NSRange(location: 1, length: 0))
      child.traitOverrides.preferredContentSizeCategory = .accessibilityExtraLarge
      child.view.layoutIfNeeded()
      NSLog("measurements %d -> %d", measured, calls.count)
      verify()
      precondition(calls.count > measured)
      precondition(field.editor.markedTextRange != nil && field.editor.selectedRange.location == 1)
      if #available(iOS 18, *) {
        precondition(!other.subviews.contains { $0 is NativeTraitReader })
        let reader = other.subviews.flatMap { $0.subviews }.first { $0 is NativeTraitReader }!
        let container = reader.superview!
        precondition(container.isHidden && !container.isUserInteractionEnabled)
        settle()
        let target = other.snapshot!.nativeTarget(id)!
        precondition(other.postNativeInput(target, .message, value: "removed"))
        other.runPosted(shown: true, immediately: true)
        precondition(!field.editor.isDescendant(of: other))
        precondition(reader.superview == nil)
        other.dispose()
        precondition(container.superview == nil)
      }
    }
  #endif
}
