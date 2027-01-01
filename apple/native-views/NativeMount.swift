import Foundation

#if os(macOS)
  import AppKit
#else
  import UIKit
#endif

extension ExactNativeAction {
  fileprivate var scene: SceneNativeEvent {
    switch self {
    case .activate: return .activate
    case .controlchange: return .controlchange
    case .hoverenter: return .hoverenter
    case .hoverleave: return .hoverleave
    case .focus: return .focus
    case .blur: return .blur
    case .key: return .key
    case .submit: return .submit
    case .load: return .load
    case .message: return .message
    @unknown default: return .message
    }
  }
}

struct NativeViewRefusal: Error, CustomStringConvertible {
  let description: String
}

#if DEVELOPMENT
  // Error descriptions and decoding debug messages can contain prop values.
  private func nativeViewCause(_ error: Error) -> String {
    let kind: String
    let path: [CodingKey]
    switch error {
    case DecodingError.keyNotFound(let key, let context):
      kind = "keyNotFound"
      path = context.codingPath + [key]
    case DecodingError.typeMismatch(_, let context):
      kind = "typeMismatch"
      path = context.codingPath
    case DecodingError.valueNotFound(_, let context):
      kind = "valueNotFound"
      path = context.codingPath
    case DecodingError.dataCorrupted(let context):
      kind = "dataCorrupted"
      path = context.codingPath
    default:
      return String(describing: type(of: error))
    }
    var location = ""
    for key in path {
      // An integer can be a dictionary key. Only name static CodingKeys cases.
      if key.intValue == nil, String(describing: type(of: key)) == "CodingKeys",
        !(key is CustomReflectable), case let field = Mirror(reflecting: key),
        field.displayStyle == .enum, field.children.isEmpty
      {
        if !location.isEmpty { location += "." }
        location += key.stringValue
      } else {
        location += "[]"
      }
    }
    return "DecodingError.\(kind)" + (location.isEmpty ? "" : " at \(location)")
  }
#endif

// A mount can queue a delivery which in turn queues another native input.
// Keep the first turn outstanding until its successor has been scheduled.
@MainActor
func queueNativeViewTurn(
  _ host: @autoclosure () -> AppModuleHost?, _ work: @escaping @MainActor @Sendable () -> Void
) {
  #if os(macOS)
    let owner = host()
    owner?.queuedViewTurns += 1
    DispatchQueue.main.async {
      defer { owner?.queuedViewTurns -= 1 }
      work()
    }
  #else
    DispatchQueue.main.async(execute: work)
  #endif
}

#if os(iOS)
  // Links.swift supplies the NativeMount overload for providers that can embed a controller.
  @inline(__always) private func embedsControllers(_: Any.Type) -> Bool { false }
#endif

@inline(__always) private func retireBarSpace(_: some ExactNativeView) {}

@MainActor
final class NativeMount {
  private enum Content {
    case view(ExactNativeView)
    #if os(iOS)
      case controller(UIViewController)
    #endif

    @MainActor init?(_ instance: ExactNativeInstance) {
      #if os(iOS)
        if embedsControllers(NativeMount.self), let controller = instance.viewController {
          self = .controller(controller)
          return
        }
        guard let view = instance.view else { return nil }
      #else
        let view = instance.view
      #endif
      self = .view(view)
    }
  }

  @MainActor private struct Attachment {
    weak var parent: ExactNativeView?
    let content: Content
    let instance: ExactNativeInstance?

    var child: ExactNativeView? {
      switch content {
      case .view(let view): return view
      #if os(iOS)
        case .controller(let controller): return controller.viewIfLoaded
      #endif
      }
    }

    private func removeMountedView() {
      if let parent, let child, child.superview === parent { child.removeFromSuperview() }
    }

    func detach() {
      #if os(iOS)
        if embedsControllers(NativeMount.self), case .controller(let controller) = content,
          controller.parent != nil
        {
          controller.willMove(toParent: nil)
          removeMountedView()
          controller.removeFromParent()
          return
        }
      #endif
      removeMountedView()
    }
  }

  var child: ExactNativeView? { attachment?.child }

  #if os(iOS)
    func requestPlacement() {
      if embedsControllers(NativeMount.self), let attachment, case .controller = attachment.content
      {
        attachment.parent?.setNeedsLayout()
      }
    }

    // A covered page can lose its window without losing ownership of the mount.
    @discardableResult
    func contain(in owner: @autoclosure () -> UIViewController?) -> Bool {
      guard embedsControllers(NativeMount.self), let attachment,
        case .controller(let controller) = attachment.content,
        let container = attachment.parent, let owner = owner(), controller.parent !== owner
      else { return false }
      if controller.parent != nil { attachment.detach() }
      owner.addChild(controller)
      install(controller.view, in: container)
      // UIKit repeats didMove during viewDidAppear if we send it during layout.
      let finish: @MainActor @Sendable () -> Void = { [weak controller, weak owner] in
        guard let controller, let owner, controller.parent === owner else { return }
        controller.didMove(toParent: owner)
      }
      if let transition = owner.transitionCoordinator {
        transition.animate(alongsideTransition: nil) { _ in finish() }
      } else {
        DispatchQueue.main.async(execute: finish)
      }
      return true
    }
  #endif

  private var attachment: Attachment?
  private(set) var events: ExactNativeEvents?
  var instance: ExactNativeInstance? { attachment?.instance }
  private weak var host: AppModuleHost?
  private var identifier: String?
  private var node: UInt32 = 0
  private var generation: UInt32 = 0
  private(set) var tag = ""
  private var propsJSON = ""
  private var unbind: (() -> Void)?
  private(set) var nonce: UInt64 = 0
  private var pendingEvents: [() -> Void]?
  #if DEVELOPMENT
    private var reportedFailure = false
  #endif
  #if !os(macOS)
    private weak var container: UIView?
    private var savedMask: UIView.AutoresizingMask?
    private var requestedMask: UIView.AutoresizingMask = []
    private var accessoryAdopted = false

    private func applyEffectiveMask(_ parent: UIView) {
      let effective: UIView.AutoresizingMask =
        accessoryAdopted ? [.flexibleWidth, .flexibleHeight] : requestedMask
      if !effective.isEmpty {
        if savedMask == nil { savedMask = parent.autoresizingMask }
        parent.autoresizingMask = effective
        container = parent
      } else if let prior = savedMask, container === parent {
        parent.autoresizingMask = prior
        savedMask = nil
        container = nil
      }
    }

    func setAccessoryAdopted(_ adopted: Bool, on parent: UIView) {
      accessoryAdopted = adopted
      applyEffectiveMask(parent)
    }

    private func syncContainerMask(_ parent: UIView, _ mask: UIView.AutoresizingMask) {
      if let previous = container, previous !== parent, let prior = savedMask {
        previous.autoresizingMask = prior
        savedMask = nil
        container = nil
      }
      requestedMask = mask
      applyEffectiveMask(parent)
    }
  #endif

  // Widget construction and setProps can synchronously emit events. Only an
  // acknowledged mount may release those events, outside the apply stack.
  private func stage(_ host: AppModuleHost) {
    guard pendingEvents == nil else { return }
    pendingEvents = []
    let generation = nonce
    host.awaitingViews.append { [weak self] accepted in
      guard let self, self.nonce == generation else { return }
      guard accepted else {
        self.teardown()
        return
      }
      let events = self.pendingEvents ?? []
      self.pendingEvents = nil
      if !events.isEmpty {
        queueNativeViewTurn(self.host) { [weak self] in
          for send in events {
            guard self?.nonce == generation else { return }
            send()
          }
        }
      }
    }
  }

  func configure(
    owner: AnyObject, parent: ExactNativeView, node: UInt32, generation: UInt32,
    payload: String, accepted: Bool = false, deferMount: (() -> Void)? = nil,
    shown: @escaping () -> Bool = { true },
    measure: @escaping (CGSize, CGFloat?) -> Void = { _, _ in },
    deliver: @escaping (SceneNativeEvent, String) -> Void
  ) throws {
    let sep = payload.utf8.firstIndex(of: 0)
    let name = sep.map { payload[..<$0] } ?? payload[...]
    guard !name.isEmpty else {
      teardown()
      return
    }
    let jsonSlice = sep.map { payload[payload.utf8.index(after: $0)...] } ?? "{}"
    let host = AppModuleHost.owned(by: owner)
    let unchanged =
      self.host === host && self.node == node && self.generation == generation && tag == name
    if unchanged && instance != nil && jsonSlice.utf8.elementsEqual(propsJSON.utf8) { return }
    let json = String(jsonSlice)
    var props = Self.decodeProps(json)
    let identifier = props.removeValue(forKey: "@exact:id")
    if let instance, unchanged, self.identifier == identifier {
      if !accepted { stage(host) }
      do {
        // Applying a scene turns animations off, but a mounted view can start its own.
        CATransaction.begin()
        defer { CATransaction.commit() }
        #if os(macOS)
          // An animation group around the apply would animate every change of the update.
          let animates = !NSAnimationContext.current.allowsImplicitAnimation
        #else
          let animates = host.animatesUpdates
          let enabled = UIView.areAnimationsEnabled
          if animates { UIView.setAnimationsEnabled(true) }
          defer { UIView.setAnimationsEnabled(enabled) }
        #endif
        // UIKit starts no animation while layer actions are off, as they are beside a canvas.
        if animates { CATransaction.setDisableActions(false) }
        resetSlotGrowth(instance)
        try instance.setProps(props)
        #if !os(macOS)
          syncContainerMask(parent, instance.containerAutoresizingMask)
        #endif
        propsJSON = json
        return
      } catch {
        #if DEVELOPMENT
          let detail = ": \(nativeViewCause(error))"
          reportedFailure = true
        #else
          let detail = ""
        #endif
        #if os(macOS)
          teardown()
          throw NativeViewRefusal(description: "Cannot update \(name)\(detail)")
        #else
          // UIKit acknowledges this scene. Recreate the control with its new props.
          NSLog("Exact is recreating %@ after setProps failed%@", String(name), detail)
        #endif
      }
    }
    teardown()
    guard let (type, declared) = exactAppModule(String(name)),
      let factory = type.views[declared]
    else {
      throw NativeViewRefusal(description: "Register \(name) in ExactModule.views")
    }
    if !factory.firstFrame, let deferMount {
      deferMount()
      return
    }
    guard let module = host.module(type) else { return }
    if !accepted { stage(host) }
    let mine = nonce
    let events = ExactNativeEvents(
      emit: { [weak self] kind, value in
        guard let self, self.nonce == mine else { return }
        if self.pendingEvents == nil {
          deliver(kind.scene, value)
        } else {
          self.pendingEvents?.append { deliver(kind.scene, value) }
        }
      },
      onIntrinsicSize: { [weak self] size, firstBaseline in
        guard let self, self.nonce == mine else { return }
        measure(size, firstBaseline)
      })
    events.startFrames(on: module.context, while: shown)
    self.events = events
    #if DEVELOPMENT
      let result = Result { try factory.create(module: module, props: props, events: events) }
      if case .failure(let error) = result, !reportedFailure {
        // Registration qualifies local tags. Their generated factories call setProps here.
        let stage = name == declared ? "creation" : "initial update"
        NSLog("Exact %@ %@ failed with %@", String(name), stage, nativeViewCause(error))
      }
      let created = try? result.get()
      reportedFailure = created == nil
    #else
      let created = try? factory.create(module: module, props: props, events: events)
    #endif
    guard let created else {
      teardown()
      presentFailure(parent)
      return
    }
    guard mine == nonce else {
      created.destroy()
      return
    }
    guard let content = Content(created) else {
      teardown()
      created.destroy()
      throw NativeViewRefusal(
        description: "\(name) must supply viewController or view by the end of the first update")
    }
    #if !os(macOS)
      syncContainerMask(parent, created.containerAutoresizingMask)
    #endif
    if case .view(let view) = content { install(view, in: parent) }
    self.host = host
    self.identifier = identifier
    self.node = node
    self.generation = generation
    tag = String(name)
    propsJSON = json
    attachment = Attachment(parent: parent, content: content, instance: created)
    #if os(iOS)
      requestPlacement()
    #endif
    if let identifier { unbind = host.bind(created, tag: tag, id: identifier) }
  }

  private func install(_ child: ExactNativeView, in parent: ExactNativeView) {
    child.frame = parent.bounds
    #if os(macOS)
      child.autoresizingMask = [.width, .height]
    #else
      child.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    #endif
    parent.addSubview(child)
  }

  private func presentFailure(_ parent: ExactNativeView) {
    #if os(macOS)
      let label = NSTextField(labelWithString: "Native view unavailable")
    #else
      let label = UILabel()
      label.text = "Native view unavailable"
    #endif
    install(label, in: parent)
    attachment = Attachment(parent: parent, content: .view(label), instance: nil)
  }

  func teardown(keepingDisplay: Bool = false) {
    nonce &+= 1
    events?.endFrames()
    events = nil
    pendingEvents = nil
    host = nil
    identifier = nil
    unbind?()
    unbind = nil
    #if !os(macOS)
      requestedMask = []
      if let parent = container { applyEffectiveMask(parent) }
    #endif
    guard let attachment else { return }
    self.attachment = nil
    if let parent = attachment.parent { retireBarSpace(parent) }
    #if !os(macOS)
      // A module can clear its view in destroy(). Leave UIKit the last presented frame.
      if keepingDisplay, let parent = attachment.parent, let child = attachment.child,
        child.superview === parent, !child.isHidden, child.alpha > 0, !child.bounds.isEmpty,
        let picture = child.snapshotView(afterScreenUpdates: false)
      {
        picture.frame = child.frame
        picture.layer.zPosition = child.layer.zPosition
        picture.isUserInteractionEnabled = false
        picture.accessibilityElementsHidden = true
        parent.insertSubview(picture, belowSubview: child)
      }
    #endif
    attachment.detach()
    attachment.instance?.destroy()
  }

  fileprivate static func decodeProps(_ json: String) -> [String: String] {
    guard !json.isEmpty,
      let data = json.data(using: .utf8),
      let raw = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else { return [:] }
    var out: [String: String] = [:]
    out.reserveCapacity(raw.count)
    for (k, v) in raw {
      if let s = v as? String {
        out[k] = s
      } else if let n = v as? NSNumber {
        if CFGetTypeID(n) == CFBooleanGetTypeID() {
          out[k] = n.boolValue ? "true" : "false"
        } else {
          out[k] = n.stringValue
        }
      } else if let bytes = try? JSONSerialization.data(
        withJSONObject: v, options: [.sortedKeys, .fragmentsAllowed])
      {
        out[k] = String(decoding: bytes, as: UTF8.self)
      }
    }
    return out
  }
}

@inline(__always) private func resetSlotGrowth<T>(_: T) {}

@MainActor
@_cdecl("exact_measure_native")
func exactMeasureNative(
  _ tag: UnsafePointer<UInt8>, _ tagCount: Int, _ props: UnsafePointer<UInt8>, _ count: Int,
  _ width: Float, _ baseline: UnsafeMutablePointer<Float>
) -> Float {
  let name = String(decoding: UnsafeBufferPointer(start: tag, count: tagCount), as: UTF8.self)
  guard let (type, declared) = exactAppModule(name),
    let fit = type.views[declared]?.measureAtWidth
  else { return 0 }
  let json = String(decoding: UnsafeBufferPointer(start: props, count: count), as: UTF8.self)
  var values = NativeMount.decodeProps(json)
  values.removeValue(forKey: "@exact:id")
  do {
    guard let size = try fit(CGFloat(width), values) else { return 0 }
    let height = Float(size.height)
    // Layout stores points in signed 32-bit units of 1/64. Check the value on the wire.
    let units = (Double(height) * 64).rounded()
    guard (1...Double(Int32.max)).contains(units),
      size.firstBaseline.map({ (0...size.height).contains($0) }) ?? true
    else {
      NSLog(
        "Exact ignored a measurement for %@. Supply a height from 1/128 to under 33554432 points and a first baseline within it.",
        name)
      return 0
    }
    if let first = size.firstBaseline { baseline.pointee = Float(first) }
    return height
  } catch {
    NSLog("Exact could not decode the props for measuring %@", name)
    return 0
  }
}
