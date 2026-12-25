import AppKit

let macKeyboardNavigation = false
extension NSWindow {
  func moveFocus(from view: NSView, backward: Bool, _ host: SessionView?) {}
}

struct ExactScenePaint {
  var background_light: UInt32 = 0
  var background_dark: UInt32 = 0
  var top: Float = 0
  var right: Float = 0
  var bottom: Float = 0
  var left: Float = 0
  var top_light: UInt32 = 0
  var right_light: UInt32 = 0
  var bottom_light: UInt32 = 0
  var left_light: UInt32 = 0
  var top_dark: UInt32 = 0
  var right_dark: UInt32 = 0
  var bottom_dark: UInt32 = 0
  var left_dark: UInt32 = 0
  var top_left_x: Float = 0
  var top_left_y: Float = 0
  var top_right_x: Float = 0
  var top_right_y: Float = 0
  var bottom_right_x: Float = 0
  var bottom_right_y: Float = 0
  var bottom_left_x: Float = 0
  var bottom_left_y: Float = 0
}
