import UIKit

#if FIELD
  final class FieldWriteProbe {
    private static let key = unsafeBitCast(FieldWriteProbe.self, to: UnsafeRawPointer.self)
    private var observation: NSKeyValueObservation?
    var writes = 0
    lazy var change = UIAction { [weak self] _ in self?.writes += 1 }

    init(_ field: UITextField) {
      observation = field.observe(\.text) { [weak self] _, _ in self?.writes += 1 }
      // Live replacements send editingChanged without calling the text setter.
      field.addAction(change, for: .editingChanged)
      objc_setAssociatedObject(field, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }

    static func attached(to field: UITextField) -> FieldWriteProbe? {
      objc_getAssociatedObject(field, key) as? FieldWriteProbe
    }
  }
#endif

#if CLOCK
  func wakeFieldClock(_ host: SessionView, advance: Bool) throws {
    guard let session = host.session else {
      throw NSError(domain: "missing field session", code: 1)
    }
    #if CAPTURED_CLOCK
      // The engine limits a wake to the time sampled from its live clock.
      // Keep the original clock while the wake drains an earlier edit.
      if advance {
        guard exact_session_live_clock(session, { hostNow() + 60_000 }) else {
          throw NSError(domain: host.sessionError(), code: 1)
        }
        host.wake.rearm(host)
      }
      guard let arm = host.wake.arm else { throw NSError(domain: "field timer is idle", code: 1) }
      host.wake.fire(host, arm, now: arm.due)
    #else
      if !exact_session_wake(session, hostNow() + 60_000) { host.refuse(host.sessionError()) }
      host.take()
    #endif
  }
#endif

final class WalkKeyboard {
  private var observers = [NSObjectProtocol]()
  private(set) var shows = 0, hides = 0
  init() {
    let center = NotificationCenter.default
    observers = [
      center.addObserver(
        forName: UIResponder.keyboardDidShowNotification, object: nil, queue: .main
      ) { [weak self] _ in self?.shows += 1 },
      center.addObserver(
        forName: UIResponder.keyboardWillHideNotification, object: nil, queue: .main
      ) { [weak self] _ in self?.hides += 1 },
    ]
  }
  deinit { observers.forEach(NotificationCenter.default.removeObserver) }
}

#if FIELD
  extension FrameObserver {
    func editField(_ host: SessionView, named label: String = "Edit") -> UITextField? {
      host.views.values.first { $0.accessibilityLabel == label } as? UITextField
    }
    func observeEcho(
      _ h: SessionView, _ edit: UITextField, _ checkpoint: Int, refocus: String?
    ) throws {
      if let route = refocus {
        let left =
          route == "blur"
          ? edit.resignFirstResponder()
          : editField(h, named: route)?.becomeFirstResponder() == true
        guard left, !edit.isFirstResponder, edit.becomeFirstResponder() else {
          throw NSError(domain: "echo walk could not refocus the editor", code: 1)
        }
        edit.selectedTextRange = edit.textRange(
          from: edit.endOfDocument, to: edit.endOfDocument)
      }
      walk[checkpoint]["beforeEcho"] = edit.text
      walk[checkpoint]["postedBeforeEcho"] = h.postedRuns
      DispatchQueue.main.async {
        self.walk[checkpoint]["firstAnswerEditor"] = edit.text
        self.walk[checkpoint]["firstAnswerModel"] = h.views.values.compactMap {
          ($0 as? UILabel)?.text
        }
        .first { $0.hasPrefix("Model:") }
      }
    }

    func selection(_ field: UITextField) -> [Int] {
      guard let range = field.selectedTextRange else { return [] }
      return [
        field.offset(from: field.beginningOfDocument, to: range.start),
        field.offset(from: field.beginningOfDocument, to: range.end),
      ]
    }

    func completeField(_ field: UITextField, _ host: SessionView, seed: String?) {
      if seed == "omit" {
        field.removeTarget(host, action: nil, for: .editingDidEnd)
      }
      #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
        if seed == "capture" {
          let id = UInt32(clamping: field.tag)
          let hadCapture = host.changeDrafts[id]?.capture.isSecure == true
          walk[walk.count - 1]["completionCaptureSeed"] = hadCapture && !field.isSecureTextEntry
          host.changeDrafts[id]?.capture = FieldCapture()
        }
      #endif
      field.resignFirstResponder()
    }

    func walkFieldKeys(_ step: [String: String], _ h: SessionView) throws {
      if let name = step["keyboard-return"] { try walkFieldReturn(name, step, h) }
      guard let phase = step["keyboard-fit"], let window = h.window,
        let field = editField(h, named: "Secret")
      else { return }
      let layer = window.layer
      let index = walk.count - 1
      if phase == "read" {
        walk[index]["shownY"] = field.layer.presentation()?.frame.midY
        let end = layer.timeOffset + 1
        layer.speed = 1
        layer.timeOffset = 0
        layer.beginTime = 0
        layer.beginTime = layer.convertTime(CACurrentMediaTime(), from: nil) - end
        return
      }
      // Hold the layer clock halfway through a linear keyboard transition.
      let start = layer.convertTime(CACurrentMediaTime(), from: nil)
      layer.speed = 0
      layer.timeOffset = start
      let rect = window.bounds.divided(atDistance: 280, from: .maxYEdge).slice
      let name =
        phase == "show"
        ? UIResponder.keyboardWillChangeFrameNotification : UIResponder.keyboardWillHideNotification
      walk[index]["startY"] = field.frame.midY
      NotificationCenter.default.post(
        name: name, object: nil,
        userInfo: [
          UIResponder.keyboardFrameEndUserInfoKey: NSValue(
            cgRect: window.convert(rect, to: nil as UIWindow?)),
          UIResponder.keyboardAnimationDurationUserInfoKey: 1.0,
          UIResponder.keyboardAnimationCurveUserInfoKey: UIView.AnimationCurve.linear.rawValue,
        ])
      walk[index]["endY"] = field.frame.midY
      if step["snap-field"] != nil { field.layer.removeAllAnimations() }
      CATransaction.flush()
      layer.timeOffset = start + 0.5
    }

    func walkFieldReturn(_ name: String, _ step: [String: String], _ h: SessionView) throws {
      guard
        let field = h.views.values.compactMap({ $0 as? UITextField })
          .first(where: { $0.accessibilityLabel == name })
      else {
        throw NSError(domain: "Return needs a mounted editor named \(name)", code: 1)
      }
      let id = UInt32(clamping: field.tag)
      #if CAPTURED_SHOWN
        let current = step["older-return-generation"] == nil ? nil : h.snapshot
        defer { if let current { h.snapshot = current } }
        if let fixture = step["older-return-generation"] {
          guard let current, let node = current.node(id), node.generation > 0 else {
            throw NSError(domain: "the older Return needs a mounted field generation", code: 1)
          }
          let older = try olderFieldSnapshot(current, node, fixture)
          h.snapshot = older
          walk[walk.count - 1]["returnGeneration"] = older.node(id)?.generation
        }
      #endif
      #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
        if step["expire-field-draft"] != nil {
          guard let draft = h.changeDrafts[id], var owner = draft.owner,
            owner.target.generation == h.snapshot?.node(id)?.generation
          else { throw NSError(domain: "stale draft needs a current owner first", code: 1) }
          owner.target.generation &+= 1
          h.changeDrafts[id] = FieldChangeDraft(
            original: draft.original, owner: owner, capture: draft.capture)
          walk[walk.count - 1]["staleDraftGeneration"] = owner.target.generation
        }
      #endif
      let baseline = h.fieldValues[id]
      let omitSettlement = step["omit-return-settlement"] != nil
      if omitSettlement {
        guard let baseline, let value = field.text, value != baseline else {
          throw NSError(domain: "the Return seed needs an undispatched draft", code: 1)
        }
        h.fieldValues[id] = value
      }
      if let seed = step["unposted-capture-seed"] {
        guard h.unpostedFieldCapture(field, matching: field.text ?? "")?.isSecure == true else {
          throw NSError(domain: "the Return seed needs the held buffer", code: 1)
        }
        if seed == "drop" { h.clearUnpostedFieldCapture(field) }
      }
      let keepsUIKitReturn = field.delegate?.textFieldShouldReturn?(field) ?? true
      walk[walk.count - 1]["keepsUIKitReturn"] = keepsUIKitReturn
      if step["commit-default-return"] != nil, keepsUIKitReturn {
        guard field.markedTextRange != nil else {
          throw NSError(domain: "the keyboard needs a marked candidate to confirm", code: 1)
        }
        field.unmarkText()
        field.delegate?.textFieldDidChangeSelection?(field)
        walk[walk.count - 1]["committedBuffer"] = field.text
        field.sendActions(for: .editingChanged)
      }
      if step["repeat-return"] != nil { _ = field.delegate?.textFieldShouldReturn?(field) }
      if let name = step["return-other-field"] {
        guard
          let other = h.views.values.compactMap({ $0 as? UITextField }).first(where: {
            $0.accessibilityLabel == name
          }), let text = field.text, h.fieldValues[id] == text,
          h.acknowledgement == nil, h.postedRuns == 0, h.dirtyFields[id] == nil
        else { throw NSError(domain: "the two Returns need acknowledged edits", code: 1) }
        if step["hold-first-field"] == "yes" { h.dirtyFields[id] = (text, .input) }
        walk[walk.count - 1]["heldFirstFieldEdit"] = h.dirtyFields[id] != nil
        if let later = step["second-return-buffer"] {
          field.text = later
          field.sendActions(for: .editingChanged)
          _ = field.delegate?.textFieldShouldReturn?(field)
        }
        _ = other.delegate?.textFieldShouldReturn?(other)
      }
      #if CLOCK && CAPTURED_CLOCK
        if step["wake-after-return"] != nil {
          let checkpoint = walk.count - 1
          DispatchQueue.main.async {
            guard let arm = h.wake.arm else { return }
            self.walk[checkpoint]["wakeHadPostedCompletion"] = h.postedRuns == 1
            h.wake.fire(h, arm, now: hostNow() + 60_000)
            self.walk[checkpoint]["wakeAppliedChange"] = h.views.values.contains {
              ($0 as? UILabel)?.text == "Change: Typed (1)"
            }
          }
        }
      #endif
      if let value = step["inspect-unposted-capture"] {
        walk[walk.count - 1]["unpostedCapture"] =
          h.unpostedFieldCapture(field, matching: value) != nil
        walk[walk.count - 1]["returnRefusal"] = h.failure?.text
      }
      if omitSettlement { h.fieldValues[id] = baseline }
    }

    #if CAPTURED_SHOWN
      private func olderFieldSnapshot(
        _ current: Snapshot, _ node: ExactSceneNode, _ source: String
      ) throws -> Snapshot {
        guard
          var fixture = try JSONSerialization.jsonObject(with: Data(source.utf8))
            as? [String: Any]
        else { throw NSError(domain: "the older field revision must be an object", code: 1) }
        let header = current.header
        fixture["header"] = [
          "session": header.session, "revision": header.revision, "base": 0,
          "schema": header.schema, "generation": header.generation, "whole": 1,
          "tables": header.tables, "roots": 1,
        ]
        fixture["nodes"] = [
          [
            "node": node.node, "generation": node.generation - 1, "kind": node.kind,
            "flags": node.flags, "x": node.x, "y": node.y, "width": node.width,
            "height": node.height, "children_offset": 1, "children_count": 0,
          ]
        ]
        fixture["children"] = [node.node]
        let data = try JSONSerialization.data(withJSONObject: fixture)
        guard
          let raw = data.withUnsafeBytes({ bytes in
            exact_revision_fixture(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
          })
        else { throw NSError(domain: "the older field revision did not decode", code: 1) }
        let older = Snapshot()
        try older.apply(Revision(raw))
        older.authority = current.authority
        return older
      }
    #endif
  }
#endif

extension FrameObserver {
  @MainActor func sampleSheetMotion(
    _ layer: CALayer, _ window: UIWindow, _ host: SessionView,
    _ guide: CGRect, _ frame: CGRect, scroll: CGFloat?, trackPage: Bool
  ) {
    let checkpoint = walk.count - 1
    if let scroll {
      let peak = walk[checkpoint]["peakSheetScrollY"] as? CGFloat ?? 0
      walk[checkpoint]["peakSheetScrollY"] = max(peak, abs(scroll))
    }
    var sample = [rect(guide), rect(frame)]
    if trackPage, let screen = window.layer.presentation() {
      sample.append(rect(layer.convert(layer.bounds, to: screen)))
      sample.append(rect(host.bounds))
    }
    var samples = walk[checkpoint]["sheetFrames"] as? [[[Double]]] ?? []
    if sample != samples.last {
      samples.append(sample)
      walk[checkpoint]["sheetFrames"] = samples
    }
  }

  @MainActor func walkSheetAccess(_ host: SessionView, _ sheet: UIViewController?) -> [[String]] {
    func buttons(_ root: NSObject) -> [String] {
      if root.accessibilityElementsHidden { return [] }
      if root.isAccessibilityElement {
        guard root.accessibilityTraits.contains(.button), let label = root.accessibilityLabel else {
          return []
        }
        return [label]
      }
      return (root.accessibilityElements ?? []).compactMap { $0 as? NSObject }.flatMap(buttons)
    }
    let page = (sheet as? UINavigationController)?.topViewController?.viewIfLoaded
    return [buttons(host), page.map(buttons) ?? []]
  }

  @MainActor private func regionActivity(_ owner: UIView?) -> [String] {
    #if compiler(>=6.4)
      if #available(iOS 27.1, *), let owner {
        var readings: [String] = []
        for (kind, name) in [
          (UIView.ReservedRegion.Kind.division, "division"), (.occlusion, "occlusion"),
        ] {
          for region in owner.reservedRegions(kind: kind, options: .includeInactive) {
            readings.append(name + (region.isActive ? " active" : " inactive"))
          }
        }
        return readings.sorted()
      }
    #endif
    return ["Unavailable"]
  }

  @MainActor func readWalkFields(
    _ h: SessionView, _ window: UIWindow, _ steps: [[String: String]],
    into reading: inout [String: Any]
  ) throws {
    if steps.first?["check-controllers"] != nil,
      let page = h.navigation.values.first?.topViewController
    {
      let parents = Array(sequence(first: page, next: { $0.parent }))
      func controller(_ target: UIViewController?) -> [String: Any]? {
        guard let target, let index = parents.firstIndex(where: { $0 === target }),
          let edges = target.viewIfLoaded?.safeAreaInsets
        else { return nil }
        return [
          "entry": index + 1,
          "insets": [edges.top, edges.right, edges.bottom, edges.left],
        ]
      }
      reading["navigation"] = controller(page.navigationController)
      reading["tab"] = controller(page.tabBarController)
    }
    if steps.first?["check-sheet-access"] != nil {
      let sheet = window.rootViewController?.presentedViewController as? UINavigationController
      reading["pageRegions"] = regionActivity(
        h.navigation.values.first?.topViewController?.viewIfLoaded)
      reading["sheetRegions"] = regionActivity(sheet?.topViewController?.viewIfLoaded)
    }
    if let field = h.views.values.compactMap({ $0 as? UITextField }).first(where: {
      $0.window === window
    }) {
      let owner = h.navigation.first { field.isDescendant(of: $0.value.view) }
      let shows = walkKeyboard?.shows ?? 0
      let hides = walkKeyboard?.hides ?? 0
      reading["field"] = [
        "focused": field.isFirstResponder, "outlet": owner?.key ?? 0,
        "ownerBranch": owner?.value.view.superview.map { String(describing: type(of: $0)) } ?? "",
        "keyboard": shows > hides, "keyboardShows": shows, "keyboardHides": hides,
      ]
    }
    #if FIELD
      if let edit = editField(h) {
        reading["edit"] = [
          "text": edit.text ?? "", "marked": edit.markedTextRange != nil,
          "selection": selection(edit), "enabled": edit.isEnabled,
          "focused": edit.isFirstResponder, "secure": edit.isSecureTextEntry,
        ]
        if let probe = FieldWriteProbe.attached(to: edit) {
          reading["fieldWrites"] = probe.writes
          if walkNext > 0 && steps[walkNext - 1]["probe-field-writes"] != nil {
            reading["retainedFields"] = h.views.values.filter { $0 is UITextField }.count
          }
        }
        reading["editNode"] = edit.tag
        if let node = h.snapshot?.node(edit.tag) {
          reading["editGeneration"] = node.generation
          reading["editReadonly"] = node.flags & SceneFlag.fieldReadonly != 0
        }
        #if FIELD_CHANGE && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
          if walkNext > 0, steps[walkNext - 1]["refocus-before-ack"] != nil {
            reading["refocusedDraftRetained"] =
              h.changeDrafts[UInt32(clamping: edit.tag)]?.original == edit.text
          }
        #endif
        if walkNext > 0, steps[walkNext - 1]["reconcile-selection"] != nil {
          reading["compositionStillHeld"] = h.composingFields[UInt32(clamping: edit.tag)] != nil
        }
        reading["mirroredEdit"] = h.views.values.first(where: {
          $0.accessibilityLabel == "Mirror"
        })
        .flatMap { ($0 as? UITextField)?.text }
      }
    #endif

    #if DEVELOPMENT
      if walkNext > 0, steps[walkNext - 1]["field-turns"] != nil {
        reading["fieldTurns"] = try turns(h)
      }
      if walkNext > 0, let secret = steps[walkNext - 1]["edit-secure-field"] {
        let rows = try turns(h)
        let encoded = try JSONSerialization.data(withJSONObject: rows)
        let captured = String(decoding: encoded, as: UTF8.self)
        let octets = secret.utf8.map(String.init).joined(separator: ",")
        reading["secureCapture"] =
          !rows.isEmpty && !captured.contains(secret) && !captured.contains(octets)
      }
      if walk.count > 0, steps[walk.count - 1]["field-generation"] != nil {
        let previous = walk[walk.count - 1]["turnsBefore"] as! Int
        reading["editTurns"] = Array(try turns(h).dropFirst(previous))
      }
    #endif
  }
}
