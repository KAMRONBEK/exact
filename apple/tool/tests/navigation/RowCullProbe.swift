import UIKit

private final class HitWitness: SceneControl {
  var visits = 0
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    visits += 1
    return super.point(inside: point, with: event)
  }
}

private final class Picture: UIView {
  var duringDraw: (() -> Void)?
  var drawn = false
  override func drawHierarchy(in rect: CGRect, afterScreenUpdates: Bool) -> Bool {
    drawn = true
    duringDraw?()
    return true
  }
}

@main
@MainActor
struct RowCullProbe {
  static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    print("sizes", class_getInstanceSize(SceneBox.self), class_getInstanceSize(SceneControl.self))
    #if VISUAL_STYLE
      visualStyle()
    #endif
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let scroll = SceneScroll(frame: CGRect(x: 0, y: 0, width: 390, height: 800))
    scroll.host = host
    host.addSubview(scroll)
    // A list: one section taller than the band, holding 80 rows of 44 pt and a paint layer.
    let section = SceneBox(frame: CGRect(x: 0, y: 0, width: 390, height: 80 * 44))
    scroll.addSubview(section)
    var rows: [UIView] = []
    for i in 0..<80 {
      let frame = CGRect(x: 0, y: CGFloat(i) * 44, width: 390, height: 44)
      let row: UIView = i == 40 ? SceneControl(frame: frame) : SceneBox(frame: frame)
      section.addSubview(row)
      rows.append(row)
    }
    let paint = CALayer()
    paint.frame = CGRect(x: 0, y: 60 * 44, width: 390, height: 1)
    section.layer.addSublayer(paint)
    let label = UILabel(frame: CGRect(x: 0, y: 70 * 44, width: 390, height: 20))
    section.addSubview(label)
    scroll.contentSize = section.bounds.size
    rows[50].isHidden = true
    let fade = CABasicAnimation(keyPath: "opacity")
    fade.duration = 100
    rows[75].layer.add(fade, forKey: "fade")
    func layout(_ y: CGFloat) {
      scroll.contentOffset.y = y
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
    }

    // The band is the port and 200 pt each way: rows 0 to 22 at the top.
    layout(0)
    check(!section.layer.isHidden, "the section taller than the band was hidden")
    check(rows[60].layer.isHidden, "a far row stayed in the render tree")
    check(!rows[22].layer.isHidden && rows[23].layer.isHidden, "the band missed 200 pt")
    check(rows[40].layer.isHidden, "a far control stayed in the render tree")
    check(!rows[60].isHidden && !rows[40].isHidden, "a culled row left accessibility")
    check(paint.isHidden, "a far paint layer stayed in the render tree")
    check(!label.layer.isHidden, "the cull hid a view it does not own")
    check(!rows[75].layer.isHidden, "an animating row was hidden")
    check(rows[50].isHidden, "a row the scene hid read as shown")
    let hit = CGPoint(x: 10, y: 60 * 44 + 10)
    check(section.hitTest(hit, with: nil) !== rows[60], "hit testing walked into a culled row")

    let descendant = HitWitness(frame: rows[60].bounds)
    rows[60].addSubview(descendant)
    _ = section.hitTest(CGPoint(x: 10, y: 10), with: nil)
    check(descendant.visits == 0, "mayHit visited a culled descendant")
    descendant.removeFromSuperview()

    scroll.contentSize.width += 26
    layout(0)
    check(rows[60].layer.isHidden, "26 pt of sideways overflow disabled culling")
    scroll.contentSize.width = 390 + 80 * 44 - 800
    layout(0)
    layout(0)
    check(!rows[60].layer.isHidden && !paint.isHidden, "a two-axis list stayed culled")
    scroll.contentInset.top = 20
    layout(0)
    check(paint.isHidden, "vertical insets did not count toward travel")
    scroll.contentInset.left = 20
    layout(0)
    check(!paint.isHidden, "horizontal insets did not count toward travel")
    scroll.contentInset = .zero
    scroll.contentSize.width = 390
    layout(0)

    // A write from the scene wins over the cull until the next layout.
    rows[61].isHidden = true
    check(rows[61].isHidden && rows[61].layer.isHidden, "the scene's hide was lost")
    rows[62].isHidden = false
    check(!rows[62].layer.isHidden, "the scene's show was lost")

    layout(2400)
    check(!rows[60].layer.isHidden && !rows[60].isHidden, "a row in the port stayed culled")
    check(section.hitTest(hit, with: nil) === rows[60], "a shown row missed its hit")
    check(rows[61].isHidden && rows[61].layer.isHidden, "the cull showed a row the scene hid")
    check(rows[50].isHidden && rows[50].layer.isHidden, "the cull showed a row the scene hid")
    check(!paint.isHidden, "a near paint layer stayed hidden")
    check(rows[0].layer.isHidden && !rows[0].isHidden, "the top rows stayed in the render tree")

    check(
      rows[0].hitTest(CGPoint(x: 10, y: 10), with: nil) == nil, "a culled row answered its own hit")

    // A moving section keeps its rows until it lands: they are placed where it will be.
    section.layer.add(fade, forKey: "move")
    layout(2400)
    check(!rows[0].layer.isHidden, "a moving section's rows were culled")
    section.layer.removeAnimation(forKey: "move")
    layout(2400)
    check(rows[0].layer.isHidden, "the rows stayed shown after the section landed")

    // A list out of the window shows its rows after an apply; so does a shared picture.
    cullAfterApply(SessionView())
    check(rows[0].layer.isHidden, "an unrelated apply showed the row")
    cullAfterApply(host)
    check(!rows[0].layer.isHidden, "a list that left the window kept its rows culled")
    layout(2400)
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    let second = SessionView(frame: host.bounds)
    window.addSubview(second)
    let picture = Picture(frame: rows[0].bounds)
    rows[0].addSubview(picture)
    for owner in [second, host] {
      let peer = SceneScroll(frame: scroll.frame)
      peer.host = owner
      owner.addSubview(peer)
      let box = SceneBox(frame: CGRect(x: 0, y: 2400, width: 300, height: 44))
      let first = SceneBox(frame: CGRect(x: 0, y: 0, width: 300, height: 44))
      peer.addSubview(first)
      peer.addSubview(box)
      peer.contentSize = scroll.contentSize
      peer.layoutIfNeeded()
      check(box.layer.isHidden, "peer row was never culled")
      peer.contentOffset.y = 2350
      picture.duringDraw = {
        layout(2400)
        check(!rows[0].layer.isHidden, "a shared picture lost its culled rows")
        peer.layoutIfNeeded()
      }
      _ = renderSharePicture(picture)
      check(picture.drawn, "the picture did not draw")
      check(
        first.layer.isHidden && !box.layer.isHidden
          && box.hitTest(CGPoint(x: 10, y: 10), with: nil) === box,
        owner === second ? "sharing paused another session" : "sharing paused a sibling list")
      picture.drawn = false
      picture.duringDraw = nil
      peer.removeFromSuperview()
      layout(2400)
      check(rows[0].layer.isHidden, "the rows stayed shown after the share")
    }

    // A culled row the scene moves into another list is shown there.
    let other = SceneScroll(frame: CGRect(x: 0, y: 0, width: 390, height: 800))
    other.host = host
    host.addSubview(other)
    let page = SceneBox(frame: CGRect(x: 0, y: 0, width: 390, height: 2000))
    other.addSubview(page)
    other.contentSize = page.bounds.size
    rows[1].frame.origin.y = 0
    page.addSubview(rows[1])
    other.setNeedsLayout()
    other.layoutIfNeeded()
    check(!rows[1].layer.isHidden, "a row moved into another list stayed culled")

    let moved = SceneBox(frame: CGRect(x: 0, y: 2400, width: 300, height: 44))
    let ink = CALayer()
    ink.frame = moved.frame
    weak var gone: SceneScroll?
    autoreleasepool {
      let source = SceneScroll(frame: scroll.frame)
      source.host = host
      source.contentSize = scroll.contentSize
      source.addSubview(moved)
      source.layer.addSublayer(ink)
      source.setNeedsLayout()
      source.layoutIfNeeded()
      check(moved.layer.isHidden && ink.isHidden, "the source never culled the pair")
      moved.frame.origin.y = 0
      ink.frame = moved.frame
      page.addSubview(moved)
      page.layer.addSublayer(ink)
      gone = source
    }
    check(gone == nil, "the cull retained the source list")
    other.setNeedsLayout()
    other.layoutIfNeeded()
    check(!moved.layer.isHidden && !ink.isHidden, "a moved paint layer stayed culled")

    // A list that fits its port culls nothing.
    scroll.contentSize = CGSize(width: 390, height: 700)
    layout(0)
    check(!rows[60].layer.isHidden && !rows[0].layer.isHidden, "a list that fits stayed culled")
    print("ROW_CULL_PASSED")
    exit(0)
  }
}

#if VISUAL_STYLE
  func nativeSearchField(_: UIView?) -> Bool { false }
  func applyTextAreaGate(_: SessionView, _: UIView, enabled: Bool, node: ExactSceneNode) {}
  extension Snapshot {
    func acceptsTarget(_: UInt32, generation: UInt32) -> Bool { true }
    func displayNone(_: UInt32) -> Bool { false }
  }
  extension SessionView {
    func isNonInteractiveTextView(_ view: UIView) -> Bool { view is UILabel }
  }
  private final class KeyWindow: UIWindow { override var isKeyWindow: Bool { true } }
  private final class Editor: UITextField {
    override var canBecomeFirstResponder: Bool { true }
    override func becomeFirstResponder() -> Bool { true }
  }

  extension RowCullProbe {
    static func visualStyle() {
      let window = KeyWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
      window.isHidden = false
      let host = SessionView(frame: window.bounds)
      window.addSubview(host)
      let scroll = SceneScroll(frame: host.bounds)
      scroll.host = host
      host.addSubview(scroll)
      scroll.contentSize = CGSize(width: 300, height: 2000)
      let frame = CGRect(x: 0, y: 1000, width: 300, height: 44)
      let row = SceneBox(frame: frame)
      row.host = host
      scroll.addSubview(row)
      let editor = Editor(frame: row.bounds)
      row.addSubview(editor)
      let scene = host.snapshot!
      for (id, view) in [(1, row), (2, editor)] as [(UInt32, UIView)] {
        host.views[id] = view
        view.tag = Int(id)
        scene.nodes[id] = ExactSceneNode(node: id, flags: 0, frame: view.frame)
      }
      scene.effects[1] = ExactSceneEffect(interactive: 0)
      host.applyNativeAppearance(1)
      scroll.layoutIfNeeded()
      check(row.layer.isHidden && !row.isUserInteractionEnabled, "missing pass-through cull")
      let point = CGPoint(x: 10, y: 10)
      check(row.hitTest(point, with: nil) == nil, "a culled pass-through row accepted hits")
      check(host.takeFocus(2, editor), "a culled pass-through row blocked focus")
      scroll.contentOffset.y = 900
      scroll.layoutIfNeeded()
      check(row.hitTest(point, with: nil) != nil, "a visible pass-through row blocked its editor")
      scroll.contentOffset.y = 0
      row.isHidden = true
      check(!host.takeFocus(2, editor), "a scene hide allowed focus")

      let sibling = SceneScroll(frame: scroll.bounds)
      sibling.host = host
      scroll.addSubview(sibling)
      sibling.contentSize = scroll.contentSize
      let peer = SceneBox(frame: frame)
      sibling.addSubview(peer)
      sibling.layoutIfNeeded()
      check(peer.layer.isHidden, "the sibling never culled its row")

      let paint = CALayer()
      paint.frame = frame
      paint.backgroundColor = UIColor.red.cgColor
      scroll.layer.addSublayer(paint)
      host.boxParent = scroll
      host.layers[3] = paint
      scene.nodes[3] = ExactSceneNode(node: 3, flags: 0, frame: frame)
      scene.listChildren[3] = [1]
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
      check(paint.isHidden, "the picture paint was not culled")
      guard let source = SharePictureSource(host, 3, window) else {
        check(false, "a viewless picture dropped culled paint")
        return
      }
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
      let image = source.render()
      let pixel = CGContext(
        data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
        space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      pixel.draw(image.cgImage!, in: CGRect(x: 0, y: 0, width: 1, height: 1))
      check(pixel.data!.load(as: UInt8.self) == 255, "a viewless picture drew blank paint")
      check(peer.layer.isHidden, "a viewless picture revealed a sibling list")
      scroll.layoutIfNeeded()
      check(row.isHidden && paint.isHidden, "sharing lost a hide or did not resume culling")
      host.poolRemovedLayer(paint)
      let reused = host.takePooledLayer()!
      check(reused === paint, "the paint did not return from the pool")
      reused.isHidden = true
      check(hiddenForPicture(reused), "a reused layer kept its cull record")
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
      check(reused.isHidden, "the old list revealed reused paint")

      let tall = CALayer()
      tall.frame = CGRect(x: 0, y: 0, width: 300, height: 1000)
      let edge = CALayer()
      edge.frame = CGRect(x: 0, y: 990, width: 300, height: 10)
      edge.backgroundColor = UIColor.red.cgColor
      tall.addSublayer(edge)
      scroll.layer.addSublayer(tall)
      host.layers[3] = tall
      scene.nodes[3] = ExactSceneNode(node: 3, flags: 0, frame: tall.frame)
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
      let bordered = SharePictureSource(host, 3, window)!.render()
      pixel.clear(CGRect(x: 0, y: 0, width: 1, height: 1))
      pixel.draw(bordered.cgImage!, in: tall.bounds)
      check(pixel.data!.load(as: UInt8.self) == 255, "a tall picture lost its bottom border")
      host.layers[3] = nil
      check(SharePictureSource(host, 3, window) == nil, "sharing included a scene hide")
      row.isHidden = false
      scroll.setNeedsLayout()
      scroll.layoutIfNeeded()
      check(
        row.layer.isHidden && SharePictureSource(host, 3, window) != nil,
        "a viewless picture dropped a culled child")
    }
  }
#endif
