/// A pressable row or a label in an app with a switch and without appearance styles. UIKit offers
/// a view no tap outside its parent, so the parent also answers for the area around the switch.
class SwitchHolder: SceneControlBase {
  override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
    super.point(inside: point, with: event)
      || subviews.contains {
        ($0 is SceneSwitch || $0 is SwitchHolder)
          && $0.point(inside: convert(point, to: $0), with: event)
      }
  }
}
