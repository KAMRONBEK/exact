import SwiftUI

@main struct WidgetBackgroundPicture {
  @MainActor static func main() {
    var paint = ExactScenePaint()
    paint.background_light = 0x00ff_00ff
    paint.background_dark = 0x00ff_0080
    paint.top_left_x = 20
    paint.top_left_y = 20
    // The CSS line at 45 degrees extends beyond the short sides of this 160 by 80 box.
    var row = ExactSceneLinearGradient()
    row.start_x = 0.125
    row.start_y = 1.25
    row.end_x = 0.875
    row.end_y = -0.25
    row.light.count = 2
    row.light.stops.0 = ExactSceneGradientStop(at: 0, rgba: 0xff00_0080)
    row.light.stops.1 = ExactSceneGradientStop(at: 1, rgba: 0x0000_ff80)
    func box(root: Bool, gradient: Bool) -> WidgetItem {
      WidgetItem(
        id: 0, frame: CGRect(x: 0, y: 0, width: 160, height: 80), root: root, paint: paint,
        gradient: gradient ? WidgetGradient(row) : nil, paragraph: nil, picture: nil, progress: nil,
        target: WidgetTarget(nil), name: "", heading: false, hidden: false)
    }
    let solid = [box(root: true, gradient: false)]
    precondition(widgetSurface(solid, .dark) == nil)
    precondition(widgetSurface([box(root: true, gradient: true)], .light) == nil)
    let scene = HStack(spacing: 0) {
      widgetBackground([box(root: true, gradient: true)], .light).frame(width: 160, height: 80)
      widgetBackground(solid, .light).frame(width: 160, height: 80)
      WidgetItemView(item: box(root: false, gradient: true), date: .distantPast, container: true)
      Color.clear.frame(width: 120, height: 40).padding(20)
        .background { widgetSurface(solid, .light) }
        .background(Color.gray)
    }.environment(\.colorScheme, .light)
    let image = NSBitmapImageRep(cgImage: ImageRenderer(content: scene).cgImage!)
    func pixel(_ x: Int, _ y: Int) -> NSColor {
      image.colorAt(x: x, y: y)!.usingColorSpace(.sRGB)!
    }
    let middle = pixel(80, 40)
    precondition(middle.greenComponent > 0.4 && middle.alphaComponent == 1)
    precondition(pixel(20, 40).redComponent > pixel(140, 40).redComponent + 0.15)
    precondition(abs(pixel(60, 20).redComponent - pixel(100, 60).redComponent) < 0.02)
    let gradient = pixel(1, 1)
    let plain = pixel(161, 1)
    precondition(
      gradient.alphaComponent == 1 && plain.alphaComponent == 1,
      "WidgetKit masks the container. Corner alpha with gradient \(gradient.alphaComponent), plain \(plain.alphaComponent)"
    )
    precondition(plain.greenComponent > 0.9 && gradient.redComponent > plain.redComponent + 0.2)
    precondition(pixel(481, 1).greenComponent > 0.9 && pixel(560, 40).greenComponent > 0.9)
    precondition(pixel(321, 1).alphaComponent == 0 && pixel(400, 40).alphaComponent == 1)
  }
}
