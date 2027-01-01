/// Supply samples at the gesture input boundary and let the UIKit presenter own the layers.
pub(crate) fn swift() -> String {
    let input = r#"@MainActor @inline(__always)
private func cancelFoldAnimations<T: UIView>(_: T, _: CALayer, verticalOnly: Bool) {}
@MainActor @inline(__always)
private func syncFoldGestureDrag<T: AnyObject>(_: T, _: AnyObject, height: CGFloat) {}
@MainActor @inline(__always)
private func cancelFoldGestureHeight<T: AnyObject>(_: T, _: UIView, _: CALayer?) {}
@MainActor @inline(__always)
private func clearFoldGestureDrag<T: AnyObject>(_: T, _: AnyObject) {}

extension SessionView {
    func reorderPaintLayer(_ id: UInt32) -> CALayer? { layers[id] }
}

final class GestureShadow: CALayer {
    var draws = 0
    override func display() { draws += 1 }
}

// Gesture clock
@MainActor final class GestureInput {
    weak var sessionView: SessionView?
    let shadow = GestureShadow()
    var raw: GestureInput? { self }
    var bridges: [UInt64: GestureProbe] = [:]
    private var displayLink: CADisplayLink?
    private let center = NotificationCenter()
    var reduced = false
    var still: Bool?
    func exact_gesture_set_still(_ raw: GestureInput, _ value: Bool) { raw.still = value }
    init() {
        // Gesture preference
    func tickReorder(_ time: Double) -> Bool { false }
    func flushPinches() {}
    // Gesture display
    // Gesture observe
    func exact_gesture_observe_style(_ raw: GestureInput, _ id: UInt64, _: UInt32, _: Double,
                                     _: Double, _: Double) -> Bool {
        raw.bridges[id]!.active = true
        return true
    }
    func finishGestureStyle(_: SessionView?, _: GestureInput, _: UInt64, _: UInt32) -> Bool { false }
    /// The second spring takes the first one over and comes to rest in a sample of its touch.
    func checkResults(in host: SessionView, _ done: @escaping () -> Void) {
        host.views[3] = UIView(frame: host.bounds)
        let card = GestureProbe(host, 3)
        card.hostSession = self
        bridges[3] = card
        sessionView = host
        var answers: [Bool] = []
        for x: Float in [80, 0] {
            beginMotionResults(host)
            observe(3, mask: 1, values: [(x, 0)], at: CACurrentMediaTime())
            MotionResults.of(host).follow(3) { _, finished in
                answers.append(finished)
                return true
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
            precondition(answers == [false] && self.displayLink != nil)
            card.active = false
            card.feed(1)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) {
                precondition(answers == [false, true] && self.displayLink == nil)
                self.bridges.removeAll()
                host.views[3] = nil
                done()
            }
        }
    }
    // Gesture transaction
    // Reorder overlay
    func checkLift(in host: SessionView, _ check: (Bool, String) -> Void) {
        let rect = host.bounds
        host.backgroundColor = .blue
        host.snapshot?.parents = [3: 2, 2: 1]
        let row = UIView(frame: rect)
        let outer = UIView(frame: rect)
        host.views = [1: outer, 3: row]
        let list = CALayer()
        list.frame = rect
        host.layers[2] = list

        func pixel() -> [UInt8] {
            let lift = reorderImage(3, rect.size, in: host)
            var rgba = [UInt8](repeating: 0, count: 4)
            rgba.withUnsafeMutableBytes { bytes in
                let ctx = CGContext(data: bytes.baseAddress, width: 1, height: 1, bitsPerComponent: 8,
                    bytesPerRow: 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
                ctx.translateBy(x: -4, y: -4)
                lift?.render(in: ctx)
            }
            return rgba
        }
        check(pixel() == [0, 0, 255, 255], "a clear row did not lift on the page color")
        outer.backgroundColor = .green
        list.backgroundColor = UIColor.red.withAlphaComponent(0.5).cgColor
        check(pixel() == [0, 255, 0, 255], "a translucent list hid the opaque ancestor")
        list.backgroundColor = UIColor.red.cgColor
        check(pixel() == [255, 0, 0, 255], "the lift missed the nearest paint layer")
        row.backgroundColor = .black
        check(pixel() == [0, 0, 0, 255], "the lift covered the row's own background")

        let card = GestureProbe(host, 3)
        card.hostSession = self
        bridges[3] = card
        defer {
            setDisplayLink(false)
            bridges.removeAll()
        }
        check(still == false, "gesture session missed the initial preference")
        card.active = true
        card.values = [40, 0, 1, 0, 1, -1]
        card.feed(1)
        check(row.transform.tx == 40 && displayLink != nil, "the held card stopped tracking")
        card.feed(2)
        check(displayLink != nil, "a running return lost its display link")
        reduced = true
        card.active = false
        card.values[0] = 0
        center.post(name: UIAccessibility.reduceMotionStatusDidChangeNotification, object: nil)
        check(still == true && row.transform.tx == 0 && displayLink == nil,
              "a live preference change left the card moving")
        for phase: UInt32 in [2, 3] {
            card.active = true
            card.values[0] = 40
            card.feed(1)
            card.active = false
            let x: Double = phase == 2 ? 110 : 0
            card.values[0] = x
            card.feed(phase)
            check(row.transform.tx == x && displayLink == nil, "the release kept a stale pose or display link")
        }
    }

    func releaseOuter(_ holder: AnyObject) {}
    func releaseTouches(ownedBy: GestureProbe, cancelAt: Double) {}
    func unregister(_ bridge: GestureProbe, replacing: Bool) {}
}

@MainActor final class GestureProbe {
    var hostSession = GestureInput()
    func feed(_ phase: UInt32) {
        let latestTime = CACurrentMediaTime()
        // Gesture feed
    }
    var omitShadow = false
    let nodeId: UInt64
    let targetDepth: UInt32 = 0
    weak var view: UIView?
    var visual: UIView? { view }
    weak var paintLayer: CALayer?
    var handoffScroll: UIScrollView?
    var dragOriginCenter: CGPoint?
    var lastTime = 0.0, currentTy = 0.0
    init(_ host: SessionView, _ id: UInt32) {
        nodeId = UInt64(id)
        view = host.views[id]
        paintLayer = host.reorderPaintLayer(id)
        hostSession.sessionView = host
    }

    var active = false
    var values: [Double] = [0, 0, 2, -45, 0.5, -1]
    func exact_gesture_sample_transform(_ host: GestureInput, _ id: UInt64, _ now: Double,
                                        _ sample: inout [Double]) -> Bool {
        sample = values
        return active
    }
    func syncGestureShadow(_ host: GestureInput, _ id: UInt64, _ pose: CATransform3D) {
        host.shadow.setNeedsDisplay()
        guard id == nodeId, !omitShadow else { return }
        host.shadow.transform = pose
    }
    // Gesture presenter
}
"#;
    let bridge = include_str!("../../../swift/GestureBridge.swift");
    let section =
        |start: &str, end: &str| &bridge[bridge.find(start).unwrap()..bridge.find(end).unwrap()];
    let transaction = section("  fileprivate func noAnim(", "  func resetRecycledRow(");
    let reorder = include_str!("../../../motion/ReorderGesture.swift");
    let overlay = &reorder[reorder.find("  func reorderImage(").unwrap()..];
    let overlay = overlay.split_once("\n}").unwrap().0;
    let presenter = section("  private func setVisual(", "  func forEachBridge(");
    let preference = section(
        "    raw = exact_gesture_session_create()",
        "  static func installed",
    )
    .split_once('\n')
    .unwrap()
    .1
    .replace("NotificationCenter.default", "center")
    .replace("UIAccessibility.isReduceMotionEnabled", "reduced");
    let feed = section(
        "    if state != .possible && state != .failed {",
        "      hostSession.drainHaptics()",
    )
    .split_once('\n')
    .unwrap()
    .1
    .replace(
        "UIAccessibility.isReduceMotionEnabled",
        "hostSession.reduced",
    );
    input
        .replace("// Gesture preference", &preference)
        .replace("// Gesture feed", &feed)
        .replace(
            "// Gesture clock",
            &section(
                "@MainActor\nprivate final class GestureDisplayLinkProxy",
                "/// Session-scoped native gesture host",
            )
            .replace("GestureSessionHost", "GestureInput"),
        )
        .replace(
            "// Gesture display",
            section("  func setDisplayLink(", "  func playHaptic("),
        )
        .replace(
            "// Gesture observe",
            section("  func observe(", "  func scheduleDeadline("),
        )
        .replace("// Gesture transaction", transaction)
        .replace("// Reorder overlay", overlay)
        .replace("// Gesture presenter", presenter)
}
