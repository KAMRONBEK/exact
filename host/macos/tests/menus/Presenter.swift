import AppKit

let exactModule: ExactModule.Type = MenuModule.self

final class MenuMarker: ExactNativeInstance {
  private let marker = NSView()
  override var view: ExactNativeView { marker }
}

final class MenuModule: ExactModule, ExactMenuPresenter {
  override class var views: [String: ExactNativeFactory] {
    [
      "sample-menu": ExactNativeFactory(for: MenuModule.self, firstFrame: true) { _, _, events in
        MenuMarker(events: events)
      }
    ]
  }

  var presentations = 0
  var finish: ((NSMenuItem?) -> Void)?
  var accept = true

  func presentMenu(
    _ menu: NSMenu, in view: NSView, at point: NSPoint, selected: NSMenuItem?,
    style: (NSMenuItem) -> (destructive: Bool, checkable: Bool),
    finish: @escaping (NSMenuItem?) -> Void
  ) -> Bool {
    presentations += 1
    if let selected {
      precondition(menu.items.map(\.title) == ["Folder", "Folder", "Closed"])
      precondition(menu.items.contains(selected) && style(selected).checkable)
      self.finish = finish
    } else {
      precondition(menu.items.map(\.title) == ["Archive"] && !style(menu.items[0]).checkable)
      finish(menu.items[0])
      finish(menu.items[0])
    }
    return accept
  }
}
