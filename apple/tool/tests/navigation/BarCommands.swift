import UIKit

// The bar probe runs without UIApplication. Supply the window and record UIKit invalidations.
struct ExactSceneAuthored { let state: UInt32 }
struct ExactSceneMenuCommand { let node: UInt32, flags: UInt32 }
let menuDisplayNone: UInt32 = 1024

struct Revision {
  var nodes = [UInt32]()
  var covered = [UInt32]()
  var menu_commands = [ExactSceneMenuCommand]()
  var shortcuts = [UInt32]()
  var removals = [ExactSceneRemoval]()
  var roles = [UInt32]()
  var texts = [UInt32]()
  var labels = [UInt32]()
  var entries = [UInt32]()
  var dialogs = [UInt32]()
}

@MainActor final class UIMenuSystem {
  static let main = UIMenuSystem()
  var rebuilds = 0
  var validations = 0
  func setNeedsRebuild() { rebuilds += 1 }
  func setNeedsRevalidate() { validations += 1 }
}

struct MenuDialogs {
  let presented: [UInt32]
  func row(_ id: UInt32) -> UInt32? { presented.first { $0 == id } }
  func presentedChain() -> [UInt32] { presented }
}

final class MenuWindow {
  var isKeyWindow = true
  var isHidden = false
  var windowScene: MenuWindow? { self }
  var session: MenuWindow { self }
  let persistentIdentifier = "main"
  var activationState = UIScene.ActivationState.foregroundActive
}

extension ScreenController {
  var shortcutWindow: MenuWindow? { soleSession?.menuWindow }
}

func exact_snapshot_native_chrome_control_exposed(_ raw: UnsafeMutableRawPointer?, _ id: UInt32)
  -> Bool
{
  id == 23
}

final class BarEditor: UITextField {
  var commit: (() -> Void)?
  override func unmarkText() {
    super.unmarkText()
    commit?()
  }
}

extension ChromeBarItemsMain {
  static func checkPlacedShortcut(
    _ screen: ScreenController, _ host: SessionView, _ scene: Snapshot
  ) {
    guard #available(iOS 26, *) else { return }
    let system = UIMenuSystem.main
    let row = ExactSceneMenuCommand(node: 23, flags: 0)
    scene.menu[23] = row
    defer { scene.menu[23] = nil }
    let item = UICommand(
      title: "", action: #selector(ScreenController.activateShortcut),
      propertyList: ["1": [23, 7] as [UInt32]])
    func stale(_ reason: String) {
      screen.validate(item)
      _ = screen.perform(item.action, with: item)
      check(item.attributes.contains(.hidden) && host.pressed.isEmpty, reason)
    }
    let window = MenuWindow()
    host.menuWindow = window
    defer { host.menuWindow = nil }
    window.isKeyWindow = false
    stale("inactive window kept a placed command")
    window.isKeyWindow = true
    host.dialogues = MenuDialogs(presented: [90])
    stale("dialog left its presenter active")
    host.dialogues = nil
    host.identity = 2
    stale("replacement session inherited a command")
    host.identity = 1
    scene.generations[23] = 8
    stale("replacement button inherited a command")
    scene.generations[23] = nil
    screen.validate(item)
    check(item.title == "Restore" && item.attributes.isEmpty, "missing placed bar command")
    host.editor.setMarkedText("draft", selectedRange: NSRange(location: 5, length: 0))
    check(host.editor.markedTextRange != nil, "missing placed composition")
    host.editor.commit = { scene.generations[23] = 8 }
    let before = system.validations
    _ = screen.perform(item.action, with: item)
    host.editor.commit = nil
    check(host.editor.markedTextRange == nil && system.validations > before, "unvalidated commit")
    check(host.pressed.isEmpty, "composition rebound a placed command")
    scene.generations[23] = nil
    _ = screen.perform(item.action, with: item)
    check(host.pressed.map { $0.0 } == [23], "placed bar command missed its target")
    host.pressed.removeAll()
    let discard = #selector(UIApplicationDelegate.application(_:didDiscardSceneSessions:))
    _ = AppDelegate().perform(discard, with: nil, with: NSSet())
    check(system.rebuilds == 1, "discarded session kept its menu")
    let key = UInt64(SceneTable.menucommand.rawValue) << 32 | 23
    scene.store.texts[key] = "4:file0:7:Restore"
    let bindings = MenuBindings()
    bindings.screen = screen
    objc_setAssociatedObject(host, MenuBindings.key, bindings, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let update = Revision(menu_commands: [row])
    updatePlacedCommands(host, update, false)
    check(system.rebuilds == 2, "first placement missed a rebuild")
    bindings.visible.insert(23)
    bindings.placements[23] = MenuPlacement(scene, 23)
    let previous = system.validations
    updatePlacedCommands(host, Revision(nodes: [21]), false)
    updatePlacedCommands(host, update, false)
    check(system.validations == previous + 2 && system.rebuilds == 2, "stable menu rebuilt")
    scene.store.texts[key] = "14:file separator0:7:Restore"
    updatePlacedCommands(host, update, false)
    check(system.rebuilds == 3, "separator change missed a rebuild")
    updatePlacedCommands(host, Revision(), true)
    check(system.rebuilds == 4, "child order missed a rebuild")
    scene.store.texts[key] = nil
    print("PLACED_COMMANDS_PASSED")
  }
}
