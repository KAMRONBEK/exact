#if os(iOS) || os(tvOS)
import UIKit

/// UIKit animates a paragraph's box as it does a label's frame. During a
/// resize the lines show their new layout, clipped to the travelling box,
/// and the same words wrapped anew fade in on the resize's own timing
/// (LLP 1008 §3, "A paragraph UIKit resizes").
final class TextBoxLayer: BoxPartLayer {
    /// The layer that clips the paragraph's ink and cast together.
    var lines: CALayer?
    /// The layer in `lines` that holds the ink and cast, where a fade runs.
    var inks: CALayer?
    /// The stop delegate of each mirrored resize, keyed by UIKit's animation key.
    private var resizes: [String: ResizeEnd] = [:]
    private var placedBox = CGRect.zero, shownInk = CGRect.null, paintedSize = CGSize.zero
    private var resizeStart: (box: CGRect, ink: CGRect)?

    func placeLines(around ink: CGRect, paintedFor size: CGSize) {
        (placedBox, shownInk, paintedSize) = (bounds, ink, size)
        layoutClip()
    }

    /// New pixels in the box, in the transaction that shows them. The same
    /// words (whatever their lines, fit or style) while UIKit resizes the box
    /// fade in over the pixels shown before; other words, or no resize, show
    /// at once and end any fade. A fade under way goes on: a transition fades
    /// out the pixels it began from and shows the newest.
    func showNewPixels(sameWords: Bool) {
        guard let inks else { return }
        guard sameWords, let (resize, begin) = followedResize() else { return inks.removeAnimation(forKey: kCATransition) }
        guard inks.animation(forKey: kCATransition) == nil else { return }
        // A transition dissolves one picture into the other, where two layers
        // fading would dim the words both share to three quarters halfway
        let fade = CATransition()
        fade.type = .fade
        fade.duration = resize.duration
        fade.timingFunction = (resize as? CASpringAnimation).map(Self.curve) ?? resize.timingFunction
        // On the resize's clock while it runs forward, so pixels painted late
        // join the fade where the box is. Held or reversed by a gesture, the
        // box gives no fraction to join, and the fade runs from now.
        if resize.speed > 0 {
            fade.beginTime = begin
            fade.speed = resize.speed
            fade.timeOffset = resize.timeOffset
            // The pixels shown before stay through a delay
            fade.fillMode = .backwards
        }
        inks.add(fade, forKey: kCATransition)
    }

    /// The resize a fade follows (one UIKit holds paused, else the one that
    /// ends last) and when it begins on this layer's clock: 0 for one that
    /// begins as Core Animation commits it. UIKit adds a resize with a begin
    /// time counted from its commit in the display's time (0, a delay, or a
    /// retime's start in the past), and the commit makes it the layer's own.
    private func followedResize() -> (CAAnimation, begin: CFTimeInterval)? {
        let now = CACurrentMediaTime()
        var last: (resize: CAAnimation, begin: CFTimeInterval, end: CFTimeInterval)?
        for (key, ending) in resizes {
            guard let resize = animation(forKey: key) else { continue }
            let committed = resize.beginTime != ending.added
            let begin = committed || resize.beginTime == 0 ? resize.beginTime : convertTime(now + resize.beginTime, from: nil)
            if resize.speed == 0 { return (resize, begin) }
            let speed = CFTimeInterval(resize.speed), start = begin == 0 ? convertTime(now, from: nil) : begin
            let end = start + (speed > 0 ? resize.duration - resize.timeOffset : resize.timeOffset) / abs(speed)
            if last.map({ $0.end < end }) ?? true { last = (resize, begin, end) }
        }
        return last.map { ($0.resize, $0.begin) }
    }

    /// A spring's progress over its duration as the nearest cubic Bézier, the
    /// only curve a transition takes: x control points from a grid, y control
    /// points by least squares. Within 0.03 of a spring with no bounce and
    /// 0.05 of one bouncing by 0.2, whose overshoot the fade cannot show.
    static func curve(of spring: CASpringAnimation) -> CAMediaTimingFunction {
        let mass = Double(spring.mass), stiffness = Double(spring.stiffness), damping = Double(spring.damping)
        let velocity = Double(spring.initialVelocity), duration = spring.duration
        guard mass > 0, stiffness > 0, duration > 0 else { return CAMediaTimingFunction(name: .linear) }
        let natural = (stiffness / mass).squareRoot(), ratio = damping / (2 * (stiffness * mass).squareRoot())
        // The distance left to travel, from 1, setting out toward 0 at `velocity`
        func left(_ t: Double) -> Double {
            if abs(ratio - 1) < 1e-6 { return exp(-natural * t) * (1 + (natural - velocity) * t) }
            if ratio < 1 {
                let damped = natural * (1 - ratio * ratio).squareRoot()
                return exp(-ratio * natural * t) * (cos(damped * t) + (ratio * natural - velocity) / damped * sin(damped * t))
            }
            let root = (ratio * ratio - 1).squareRoot(), slow = -natural * (ratio - root), fast = -natural * (ratio + root)
            let share = (-velocity - slow) / (fast - slow)
            return (1 - share) * exp(slow * t) + share * exp(fast * t)
        }
        var samples: [(x: Double, y: Double)] = [], reached = 0.0
        for i in 0...24 {
            let x = Double(i) / 24
            reached = max(reached, min(1, 1 - left(x * duration)))
            samples.append((x, reached))
        }
        var best: (error: Double, points: [Float]) = (.infinity, [0, 0, 1, 1])
        for x1 in stride(from: 0.0, through: 0.7, by: 0.1) {
            for x2 in stride(from: 0.0, through: 0.7, by: 0.1) {
                // The curve's parameter at each sample's x, by bisection
                let ts = samples.map { sample -> Double in
                    var low = 0.0, high = 1.0
                    for _ in 0..<30 {
                        let t = (low + high) / 2, u = 1 - t
                        if 3 * u * u * t * x1 + 3 * u * t * t * x2 + t * t * t < sample.x { low = t } else { high = t }
                    }
                    return (low + high) / 2
                }
                var aa = 0.0, ab = 0.0, bb = 0.0, ar = 0.0, br = 0.0
                for (sample, t) in zip(samples, ts) {
                    let u = 1 - t, a = 3 * u * u * t, b = 3 * u * t * t, r = sample.y - t * t * t
                    aa += a * a; ab += a * b; bb += b * b; ar += a * r; br += b * r
                }
                let determinant = aa * bb - ab * ab
                guard abs(determinant) > 1e-12 else { continue }
                let y1 = (ar * bb - br * ab) / determinant, y2 = (br * aa - ar * ab) / determinant
                let error = zip(samples, ts).map { sample, t in
                    let u = 1 - t
                    return abs(3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t - sample.y)
                }.max() ?? .infinity
                if error < best.error { best = (error, [Float(x1), Float(y1), Float(x2), Float(y2)]) }
            }
        }
        return CAMediaTimingFunction(controlPoints: best.points[0], best.points[1], best.points[2], best.points[3])
    }

    /// The top and left stay fixed and enclose the shown ink. The right and
    /// bottom travel with the box, keeping the larger of the ink's overflow
    /// past its painted box and the overflow shared with the ink visible
    /// just before the latest size change, measured against the smallest
    /// box the resizes then on it could still show.
    private func layoutClip() {
        guard let lines else { return }
        let box = bounds
        let ink = shownInk.isNull ? box : shownInk
        var right = shownInk.isNull ? 0 : max(0, ink.maxX - paintedSize.width)
        var bottom = shownInk.isNull ? 0 : max(0, ink.maxY - paintedSize.height)
        if let start = resizeStart {
            let shared = start.ink.intersection(shownInk)
            if !shared.isEmpty {
                right = max(right, shared.maxX - start.box.maxX)
                bottom = max(bottom, shared.maxY - start.box.maxY)
            }
        }
        let x = min(box.minX, ink.minX), y = min(box.minY, ink.minY)
        let clip = CGRect(x: x, y: y, width: box.maxX + right - x, height: box.maxY + bottom - y)
        if lines.position != clip.origin { lines.position = clip.origin }
        if lines.bounds != clip { lines.bounds = clip }
    }

    override func add(_ anim: CAAnimation, forKey key: String?) {
        guard let key, let lines, let size = anim as? CAPropertyAnimation,
              size.keyPath == "bounds.size", size.isAdditive else {
            super.add(anim, forKey: key)
            if let key { removeResize(forKey: key) }
            return
        }
        if placedBox.size != bounds.size {
            if resizes.isEmpty {
                resizeStart = (placedBox, shownInk)
            } else if let shown = presentation()?.bounds, let clip = lines.presentation() {
                // A resize still narrowing the box can take it as far as the size it was last laid out at.
                let size = CGSize(width: min(shown.width, placedBox.width), height: min(shown.height, placedBox.height))
                resizeStart = (CGRect(origin: shown.origin, size: size), clip.masksToBounds ? shownInk.intersection(clip.frame) : shownInk)
            }
            // With no presentation copy, no frame has shown the earlier change: its start stands.
        }
        super.add(anim, forKey: key)
        mirrorResize(size, forKey: key, on: lines, added: size.beginTime)
        layoutClip()
        lines.masksToBounds = true
    }

    private func mirrorResize(_ size: CAPropertyAnimation, forKey key: String, on lines: CALayer, added: CFTimeInterval?) {
        // The same size delta applies to the clip, even if a worker changes
        // its outsets later. UIKit supplies new copies when it retimes the box.
        let copy = size.copy() as! CAPropertyAnimation
        let ending = ResizeEnd(box: self, key: key, added: added)
        resizes[key] = ending
        copy.delegate = ending
        lines.add(copy, forKey: key)
    }

    override func removeAnimation(forKey key: String) {
        super.removeAnimation(forKey: key)
        removeResize(forKey: key)
    }

    override func removeAllAnimations() {
        super.removeAllAnimations()
        resizes.removeAll()
        resizeStart = nil
        lines?.removeAllAnimations()
        lines?.masksToBounds = false
        inks?.removeAnimation(forKey: kCATransition)
    }

    func reset() {
        removeAllAnimations()
        placeLines(around: .null, paintedFor: .zero)
    }

    private func removeResize(forKey key: String) {
        guard resizes.removeValue(forKey: key) != nil else { return }
        lines?.removeAnimation(forKey: key)
        if resizes.isEmpty {
            resizeStart = nil
            lines?.masksToBounds = false
            inks?.removeAnimation(forKey: kCATransition)
        }
    }

    /// UIKit keeps ownership of its original animation's delegate.
    private final class ResizeEnd: NSObject, CAAnimationDelegate {
        weak var box: TextBoxLayer?
        let key: String
        /// The resize's begin time as UIKit added it, counted from its commit;
        /// nil for one mirrored again after its commit.
        let added: CFTimeInterval?

        init(box: TextBoxLayer, key: String, added: CFTimeInterval?) {
            self.box = box
            self.key = key
            self.added = added
        }

        func animationDidStop(_ anim: CAAnimation, finished: Bool) {
            // UIKit can replace a copy under the same key before it reports its stop.
            guard let box, box.resizes[key] === self else { return }
            guard let lines = box.lines, let size = box.animation(forKey: key) as? CAPropertyAnimation,
                  size.keyPath == "bounds.size", size.isAdditive else {
                box.removeResize(forKey: key)
                return
            }
            if finished, !anim.isRemovedOnCompletion, lines.animation(forKey: key)?.delegate === self { return }
            box.mirrorResize(size, forKey: key, on: lines, added: nil)
        }
    }
}

extension Spec {
    /// Whether `other` paints the same words, whatever their lines, fit or style.
    func sameWords(as other: Spec) -> Bool {
        runs.lazy.flatMap(\.text.utf16).elementsEqual(other.runs.lazy.flatMap(\.text.utf16))
    }
}
#endif
