import UIKit

// Points taken from Chrome's rendering of each box (CSS Backgrounds 3 §7.1.1).
func covers(_ path: CGPath, _ x: CGFloat, _ y: CGFloat) -> Bool {
  path.contains(CGPoint(x: x, y: y))
}
func check(_ ok: Bool, _ message: String) {
  if !ok {
    print(message)
    exit(1)
  }
}

@main struct BoxShadowGeometry {
  static func main() {
    let size = CGSize(width: 120, height: 80)
    // `border-radius: 16px 16px 0 0` with a 20px spread keeps square bottom corners.
    let top = BoxShadowHost.path(size, [(16, 16), (16, 16), (0, 0), (0, 0)], 20)
    check(covers(top, -18, 98) && covers(top, 138, 98), "square corner rounded")
    check(!covers(top, -18, -18), "round corner square")
    // A 4px radius under a 20px spread grows to 13.76px.
    let small = BoxShadowHost.path(size, Array(repeating: (4, 4), count: 4), 20)
    check(covers(small, -14, -14), "small radius grew by the whole spread")
    check(!covers(small, -18, -18), "small radius did not grow")
    check(abs(BoxShadowHost.spread(4, 20) - 13.76) < 0.001, "taper")
    check(BoxShadowHost.spread(0, 20) == 0 && BoxShadowHost.spread(30, 12) == 42, "spread")
    check(BoxShadowHost.spread(10, -5) == 5 && BoxShadowHost.spread(3, -5) == 0, "negative")
    check(BoxShadowHost.path(size, [(0, 0), (0, 0), (0, 0), (0, 0)], -60).isEmpty, "empty")
    // A 6px inset in a 112x62 padding box with 16px radii leaves a 10px-radius hole.
    let padding = CGSize(width: 112, height: 62)
    let hole = BoxShadowHost.path(padding, Array(repeating: (16, 16), count: 4), 6, inset: true)
    check(covers(hole, 9, 30) && !covers(hole, 5, 30), "hole edge")
    check(covers(hole, 11, 11) && !covers(hole, 7, 7), "hole corner")
    check(
      BoxShadowHost.path(padding, [(0, 0), (0, 0), (0, 0), (0, 0)], 40, inset: true).isEmpty, "full"
    )
    // A 100×60 box with a 10px border and 30px corners has a 20px padding radius.
    let box = CGRect(x: 0, y: 0, width: 100, height: 60)
    let pill = BoxShadowHost.path(
      box.insetBy(dx: 10, dy: 10).size, Array(repeating: (20, 20), count: 4), 6, inset: true)
    check(covers(pill, 11, 11) && !covers(pill, 9, 9), "14px hole radius")
    // With only a 40px top border, fit the bottom radii to 20px before growing them by 10px.
    let shallow = BoxShadowHost.path(
      CGSize(width: 100, height: 20), [(30, 0), (30, 0), (30, 30), (30, 30)], -10, inset: true)
    check(covers(shallow, 0, 20) && !covers(shallow, -2, 22), "fit before spread")
    print("box-shadow-geometry-ok")
  }
}
