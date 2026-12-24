import CoreText
import UIKit

struct ExactSceneMetrics {
  var width: Float = 0
  var height: Float = 0
  var baseline: Float = 0
}
struct ExactSceneResolvedStyle {
  var size: Float = 17
  var weight: UInt32 = 400
  var slant: UInt32 = 0
  var stretch: Float = 100
  var optical: UInt32 = 0
  var family: UInt32 = 0
  var line_height_set: UInt32 = 0
  var line_height: Float = 0
  var spacing: Float = 0
  var numeric: UInt32 = 0
  var ligatures: UInt32 = 0
  var bold: UInt32 = 0
  var variations_offset: UInt32 = 0
  var variations_count: UInt32 = 0
  var features_offset: UInt32 = 0
  var features_count: UInt32 = 0
}
struct ExactSceneMeasureRun {
  var style = ExactSceneResolvedStyle()
  var text_offset: UInt32 = 0
  var text_count: UInt32 = 0
}
struct ExactSceneMeasureParagraph {
  var strut = ExactSceneResolvedStyle()
  var markup: UInt32 = 0
  var direction: UInt32 = 0
  var alignment: UInt32 = 0
  var clamp: UInt32 = 0
  var overflow: UInt32 = 0
  var wrap: UInt32 = 0
  var whitespace: UInt32 = 0
  var wrap_style: UInt32 = 0
  var indent: Float = 0
  var hyphens: UInt32 = 0
  var trim: UInt32 = 0
  var edge: UInt32 = 0
}
enum SceneKernelDirection: UInt32 {
  case ltr = 0
  case rtl = 1
}
enum SceneKernelFontStyle: UInt32 {
  case normal = 0
  case italic = 1
}
enum SceneTable { case textstyle }
struct ExactSceneTextStyle {
  var weight: UInt32 = 0
  var alignment: UInt32 = 0
}
final class Snapshot {
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? { nil }
  func text(_ id: UInt32) -> String { "" }
}
final class SessionView: UIView {
  var snapshot: Snapshot? = Snapshot()
  func platformFont(_ id: UInt32) -> UIFont { .systemFont(ofSize: 17) }
}
func textAlignment(_ raw: UInt32) -> NSTextAlignment { .natural }
func clampBaseline(_ baseline: CGFloat, height: Float) -> Float { Float(baseline) }
func measureSingleLineCoreText(_ raw: UnsafeBufferPointer<UInt8>, _ font: UIFont, _ width: Float)
  -> ExactSceneMetrics?
{ nil }
@main struct LabelMain {
  static func main() {
    let bytes = Array("One two three four".utf8)
    var run = ExactSceneMeasureRun()
    run.text_count = UInt32(bytes.count)
    func width(_ text: String) -> Float {
      Float(
        ceil((text as NSString).size(withAttributes: [.font: UIFont.systemFont(ofSize: 17)]).width))
    }
    // -0 asks for the narrowest width. A definite zero is unbounded, on any thread.
    func answers() -> [Float] {
      [Float(-0.0), 0].map { offer in
        var (p, out) = (ExactSceneMeasureParagraph(), ExactSceneMetrics())
        measureStyledText(&run, 1, &p, bytes, bytes.count, offer, &out)
        return out.width
      }
    }
    let main = answers()
    var off: [Float] = []
    let thread = Thread { off = answers() }
    thread.start()
    while !thread.isFinished { usleep(1000) }
    let expected = [width("three"), width("One two three four")]
    print(
      "LABEL_WIDTHS", main == expected && off == expected ? "PASSED" : "\(main) \(off) \(expected)")
  }
}
