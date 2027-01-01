import UIKit

private final class RightArrow: UIKey {
  override var keyCode: UIKeyboardHIDUsage { .keyboardRightArrow }
  override var characters: String { UIKeyCommand.inputRightArrow }
  override var charactersIgnoringModifiers: String { characters }
  override var modifierFlags: UIKeyModifierFlags { [] }
}

private final class Letter: UIKey {
  var text = ""
  var code: UIKeyboardHIDUsage = .keyboardA
  override var keyCode: UIKeyboardHIDUsage { code }
  override var characters: String { text }
  override var charactersIgnoringModifiers: String { text }
  override var modifierFlags: UIKeyModifierFlags { [] }
}

private final class GridPress: UIPress {
  var letter: Letter?
  var origin: UIResponder?
  override var phase: UIPress.Phase { .began }
  override var key: UIKey? { letter ?? RightArrow() }
  override var responder: UIResponder? { origin }
}

extension AccessibilityChecks {
  func checkKeyboardFocus(_ host: SessionView, _ scene: Snapshot) {
    if step == 43 {
      guard let titles = MainActor.assumeIsolated({ OpenMenu.of(host)?.items.map(\.title) })
      else { return poll() }
      if titles != ["Add"] { failures.append("Expected the Add menu") }
      let window = host.controlWindow
      host.dispose()
      if window?.gestureRecognizers?.contains(where: { $0.name == "exact.focus" }) == true {
        failures.append("Kept the touch observer after disposal")
      }
      return finish()
    }
    guard let window = host.controlWindow, window.isKeyWindow else { return poll() }
    guard UIDevice.current.userInterfaceIdiom == .pad,
      let system = UIFocusSystem.focusSystem(for: window)
    else {
      failures.append("No iPad focus system")
      return finish()
    }
    func control(_ title: String) -> UIControl? {
      host.views.values.first { $0 is UIControl && $0.accessibilityLabel == title } as? UIControl
    }
    func focus(_ title: String) -> Bool {
      guard let item = control(title), let stop = scene.controlStop(UInt32(item.tag))
      else { return false }
      return host.focusControl(stop) && system.focusedItem === item
    }
    // Supply only the heading of a hardware Tab. UIKit moves focus and delivers the update.
    func tab(_ title: String) -> Bool {
      let getter = #selector(getter: UIFocusUpdateContext.focusHeading)
      guard let method = class_getInstanceMethod(UIFocusUpdateContext.self, getter) else {
        return false
      }
      let heading: @convention(block) (UIFocusUpdateContext) -> UInt = { _ in
        UIFocusHeading.next.rawValue
      }
      let replacement = imp_implementationWithBlock(heading)
      let original = method_setImplementation(method, replacement)
      defer {
        method_setImplementation(method, original)
        imp_removeBlock(replacement)
      }
      return focus(title)
    }
    func observer() -> UIGestureRecognizer? {
      window.gestureRecognizers?.first { $0.name == "exact.focus" }
    }
    func expect(_ title: String) {
      if readerBeforePress !== UIAccessibility.focusedElement(using: .notificationVoiceOver)
        as AnyObject?
      {
        failures.append("Keyboard focus moved the accessibility cursor at step \(step)")
      }
      let focused = system.focusedItem as? UIView
      let actual = focused?.accessibilityLabel ?? "none"
      records.append(["focused": actual, "expected": title])
      if focused == nil || focused !== control(title) {
        failures.append("Expected \(title), found \(actual)")
      }
    }
    func send(_ input: String, _ flags: UIKeyModifierFlags = []) {
      let commands = host.keyCommands ?? []
      guard let key = commands.first(where: { $0.input == input && $0.modifierFlags == flags }),
        let action = key.action
      else { return failures.append("No command for \(input)") }
      guard UIApplication.shared.sendAction(action, to: nil, from: key, for: nil) else {
        return failures.append("No responder for \(input)")
      }
    }
    func move(_ input: String, _ target: String, _ flags: UIKeyModifierFlags = []) {
      send(input, flags)
      expect(target)
    }
    func typeLetter(_ letter: String, _ target: String? = nil) {
      let input = GridPress()
      input.letter = Letter()
      input.letter?.text = letter
      input.origin = system.focusedItem as? UIResponder
      input.origin?.pressesBegan([input], with: nil)
      if let target { expect(target) }
    }
    func page(_ input: String, _ code: UIKeyboardHIDUsage) {
      guard let keys = window as? KeyWindow,
        let screen = window.rootViewController as? ScreenController
      else { return finish() }
      let press = GridPress()
      press.letter = Letter()
      press.letter?.text = input
      press.letter?.code = code
      press.origin = system.focusedItem as? UIResponder
      waitingFor = scene.header.revision
      keys.sendPresses([press], on: screen) { send(input) }
      step += 1
      poll()
    }
    func expectLeft(_ left: String, of right: String) {
      guard let a = control(left), let b = control(right),
        a.convert(a.bounds, to: window).midX < b.convert(b.bounds, to: window).midX
      else { return failures.append("Expected \(left) to be left of \(right)") }
    }
    func priority(_ chosen: String, _ other: String) {
      if control(chosen)?.focusGroupPriority != .prioritized
        || control(other)?.focusGroupPriority != .ignored
      {
        failures.append("Expected only \(chosen) to have Tab priority")
      }
    }
    func individualStop(_ title: String, beside other: String? = nil) -> Bool {
      guard let view = control(title), let group = view.focusGroupIdentifier,
        !group.hasPrefix("exact."), view.focusGroupPriority == .ignored
      else { return false }
      guard let other else { return true }
      return group != control(other)?.focusGroupIdentifier
    }
    func pixel(_ item: UIControl, _ x: CGFloat, _ y: CGFloat? = nil) -> [UInt8] {
      window.layoutIfNeeded()
      CATransaction.flush()
      let box = item.frame
      let context = CGContext(
        data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      context.translateBy(x: -floor(box.minX + x), y: -floor(box.minY + (y ?? box.height / 2)))
      item.superview?.layer.presentation()?.render(in: context)
      return Array(
        UnsafeBufferPointer(
          start: context.data!.assumingMemoryBound(to: UInt8.self), count: 3))
    }
    func line(_ item: UIControl, _ x: CGFloat, _ rgb: [UInt8]) {
      let edge = pixel(item, x)
      if edge != rgb || item.focusEffect != nil {
        failures.append(
          "\(item.accessibilityLabel ?? "?") expected outline \(rgb) at \(x), drew \(edge), effect \(String(describing: item.focusEffect))"
        )
      }
    }
    func paint(_ title: String, _ rgb: [UInt8], outline: Bool = false) {
      guard let item = control(title) else { return failures.append("Missing \(title)") }
      let fill = pixel(item, 14)
      if fill != rgb {
        failures.append("\(title) at step \(step) expected \(rgb), drew \(fill)")
      }
      if outline {
        let edge = item.frame.width * 0.1 - 2
        line(item, edge, [255, 0, 255])
        if pixel(item, edge, item.frame.height * 0.1 - 2) == [255, 0, 255] {
          failures.append("\(title) drew a square corner around a rounded card")
        }
      }
    }
    func press(_ title: String, key: String? = nil) {
      readerBeforePress =
        UIAccessibility.focusedElement(using: .notificationVoiceOver) as AnyObject?
      waitingFor = scene.header.revision
      step += 1
      if let key {
        send(key)
      } else {
        control(title)?.sendActions(for: .touchUpInside)
      }
      poll()
    }
    switch step {
    case 0:
      guard control("Underline") != nil else { return poll() }
      // Simulate keyboard focus already in use on a headless iPad without a preceding Tab.
      if #available(iOS 18, *) {
        let mode: @convention(block) (UIView) -> Int = { _ in
          UIFocusItemDeferralMode.never.rawValue
        }
        let implementation = imp_implementationWithBlock(mode)
        for case let view as UIControl in host.views.values {
          class_addMethod(
            type(of: view), NSSelectorFromString("focusItemDeferralMode"),
            implementation, "q@:")
        }
      }
      // The delegate may first report the end of an already active edit.
      if let field = control("Search") as? TextInputView {
        host.textInputFocus(field, focused: false)
        MainActor.assumeIsolated { settleFocusLoss(host) }
      }
      step = 1
      fallthrough
    case 1:
      window.layoutIfNeeded()
      guard focus("Underline") else { return poll() }
      press("Underline")
    case 2:
      if control("Underline") != nil { failures.append("Underline is still present") }
      expect("Code")
      press("Code")
    case 3:
      expect("Italic")
      press("Italic")
    case 4, 5, 6:
      expect(["Check", "Sound", "Help"][step - 4])
      let entry = ["Inert", "Transparent", "Blocked"][step - 4]
      if (control(entry)?.focusGroupPriority ?? .ignored) == .ignored {
        failures.append("Expected Tab to enter at \(entry)")
      }
      press("Next")
    case 7:
      expect("Next")
      if host.controlCommands != nil || !individualStop("Next") {
        failures.append("The toolbar with a key action lost its own Tab order")
      }
      let toolbar = scene.all.first { scene.role($0) == .toolbar && scene.name($0) == "Actions" }
      let actions = toolbar.flatMap { host.accessibleTree($0).first as? NSObject }
      if actions?.accessibilityLabel != "Actions"
        || actions?.accessibilityContainerType != .semanticGroup
        || actions?.isAccessibilityElement != false
        || actions?.accessibilityElements?.compactMap({ ($0 as? NSObject)?.accessibilityLabel })
          != ["Lose", "Skip", "Remain"]
      {
        failures.append("Expected a named toolbar containing three separate buttons")
      }
      guard let first = control("First"), let group = first.focusGroupIdentifier,
        control("Second")?.focusGroupIdentifier == group,
        control("Third")?.focusGroupIdentifier == group,
        control("Top")?.focusGroupIdentifier != group,
        focus("First")
      else {
        failures.append("Expected one Tab group for History")
        return finish()
      }
      if first.focusGroupPriority.rawValue <= UIFocusGroupPriority.ignored.rawValue
        || first.focusGroupPriority.rawValue >= UIFocusGroupPriority.previouslyFocused.rawValue
      {
        failures.append("Expected Tab to skip hidden and noninteractive controls")
      }
      expectLeft("Second", of: "First")
      move(UIKeyCommand.inputLeftArrow, "Second")
      move(UIKeyCommand.inputRightArrow, "First")
      move(UIKeyCommand.inputRightArrow, "Third")
      move(UIKeyCommand.inputUpArrow, "Third")
      guard focus("Top") else {
        failures.append("Could not focus Top")
        return finish()
      }
      move(UIKeyCommand.inputUpArrow, "Bottom")
      move(UIKeyCommand.inputDownArrow, "Top")
      move(UIKeyCommand.inputDownArrow, "Middle")
      move(UIKeyCommand.inputLeftArrow, "Middle")
      guard focus("Lose") else {
        failures.append("Could not focus Lose")
        return finish()
      }
      move(UIKeyCommand.inputEnd, "Remain")
      move(UIKeyCommand.inputHome, "Lose")
      press("Lose", key: " ")
    case 8:
      let visits = scene.all.map { scene.text($0) }.first { $0.hasPrefix("Visits") }
      if visits
        != "Visits -edit>? outside +a<before -a>b* +b<a* -b>a* +a<b* -a>c* +c<a* -c>d inside"
      {
        failures.append("Unexpected pane focus events: \(visits ?? "none")")
      }
      expect("Remain")
      if !individualStop("Remain", beside: "Skip")
        || Set(host.controlCommands?.compactMap(\.input) ?? []) != [" ", "\r"]
      {
        failures.append("Kept the Tab stop after the toolbar became a group")
      }
      guard let field = control("Search") as? TextInputView,
        let box = host.views.values.compactMap({ $0 as? KeyBox }).first(where: {
          $0.canBecomeFirstResponder
        }),
        focus("First")
      else {
        failures.append("Missing field, key box or first button")
        return finish()
      }
      // Deliver the editing callbacks on either side of the keyboard move.
      host.textInputFocus(field, focused: true)
      if !focus("Second") { failures.append("Could not focus Second") }
      host.textInputFocus(field, focused: false)
      host.textInputFocus(field, focused: true)
      host.textInputFocus(field, focused: false)
      if !focus("First") { failures.append("Could not return to First") }
      // Explicit blur must not start a visit on the button UIKit still remembers.
      host.textInputFocus(field, focused: true)
      host.textInputFocus(field, focused: false)
      host.applyFocusCommand(3, 0)
      if !focus("Second") { failures.append("Could not return to Second") }
      if !box.becomeFirstResponder() { failures.append("The key box refused focus") }
      if !box.resignFirstResponder() { failures.append("The key box refused to resign") }
      MainActor.assumeIsolated { settleFocusLoss(host) }
      waitingFor = scene.header.revision
      step += 1
      poll()
    case 9:
      let visits = scene.all.map { scene.text($0) }.first { $0.hasPrefix("Visits") }
      let expected =
        "-a>edit +edit<a -edit>b inside +b<edit -b>edit +edit<b -edit>a inside +a<edit"
        + " -a>edit +edit<a -edit>? outside +b<? -b>pad inside"
      if visits?.hasSuffix(expected) != true {
        failures.append("Unexpected mixed focus events: \(visits ?? "none")")
      }
      priority("1", "3")
      guard focus("1"), let keys = window as? KeyWindow,
        let screen = window.rootViewController as? ScreenController,
        let right = host.keyCommands?.first(where: { $0.input == UIKeyCommand.inputRightArrow }),
        let action = right.action
      else {
        failures.append("No grid command or key window")
        return finish()
      }
      let arrow = GridPress()
      arrow.origin = control("1")
      waitingFor = scene.header.revision
      step += 1
      keys.sendPresses([arrow], on: screen) {
        if !UIApplication.shared.sendAction(action, to: nil, from: right, for: nil) {
          failures.append("No responder for Right")
        }
      }
      expect("3")
      poll()
    case 10:
      let heard = scene.all.map { scene.text($0) }.first { $0.hasPrefix("ArrowRight") }
      if heard != "ArrowRightday-3" {
        failures.append("Expected one Right on day 3, heard \(heard ?? "nothing")")
      }
      priority("3", "1")
      paint("3", [0, 255, 0], outline: true)
      guard let card = control("3"),
        let hover = card.gestureRecognizers?.first(where: { $0 is SceneHover }) as? SceneHover,
        let observer = observer()
      else {
        failures.append("Missing hover or touch observer")
        return finish()
      }
      hover.entered = host.deliverHover(card, entered: true)
      paint("3", [0, 255, 0], outline: true)
      observer.touchesBegan([UITouch()], with: UIEvent())
      paint("3", [0, 0, 255])
      hover.entered = false
      host.deliverHover(card, entered: false)
      paint("3", [255, 0, 0])
      guard focus("Open") else {
        failures.append("Could not focus Open")
        return finish()
      }
      expectLeft("Cut", of: "Open")
      move(UIKeyCommand.inputLeftArrow, "Cut")
      move(UIKeyCommand.inputRightArrow, "Open")
      expectLeft("4", of: "5")
      guard focus("1") else {
        failures.append("Could not focus the first grid cell")
        return finish()
      }
      let group = control("1")?.focusGroupIdentifier
      if group == nil || control("6")?.focusGroupIdentifier != group
        || control("Bold")?.focusGroupIdentifier == group
      {
        failures.append("The grid does not have its own Tab stop")
      }
      move(UIKeyCommand.inputRightArrow, "3")
      move(UIKeyCommand.inputRightArrow, "3")
      move(UIKeyCommand.inputDownArrow, "6")
      paint("3", [255, 0, 0])
      paint("6", [0, 255, 0], outline: true)
      move(UIKeyCommand.inputLeftArrow, "5")
      move(UIKeyCommand.inputHome, "4")
      move(UIKeyCommand.inputEnd, "6")
      move(UIKeyCommand.inputUpArrow, "3")
      move(UIKeyCommand.inputHome, "1", .control)
      move(UIKeyCommand.inputEnd, "6", .control)
      move(UIKeyCommand.inputUpArrow, "3")
      press("3", key: "\r")
    case 11:
      expect("6")
      expectLeft("5", of: "4")
      expectLeft("6", of: "5")
      move(UIKeyCommand.inputHome, "4")
      move(UIKeyCommand.inputLeftArrow, "5")
      move(UIKeyCommand.inputRightArrow, "4")
      move(UIKeyCommand.inputEnd, "6")
      if !focus("Today") || host.controlCommands != nil || !individualStop("Today") {
        failures.append("The app's grid lost its own keys or Tab order")
      }
      // The simulator has no camera. Model an available scanner and count its button events.
      for name in ["Scan word", "Scan note"] {
        guard let button = control(name), button.allControlEvents.contains(.touchUpInside) else {
          failures.append("Missing \(name) action")
          continue
        }
        button.isEnabled = true
        button.isUserInteractionEnabled = true
        guard focus(name) else {
          failures.append("Could not focus \(name)")
          continue
        }
        var presses = 0
        button.addAction(UIAction { _ in presses += 1 }, for: .touchUpInside)
        for key in [" ", "\r"] {
          let before = presses
          send(key)
          if presses != before + 1 {
            failures.append(
              "\(name) received \(presses - before) presses for \(key.debugDescription)")
          }
        }
      }
      for name in ["Visit", "Action"] where !focus(name) {
        failures.append("Could not focus \(name)")
      }
      guard let tile = control("Tile") else {
        failures.append("Missing Tile")
        return finish()
      }
      for (name, x) in [("Relative", -6), ("Local", -6), ("Thin", -1)] {
        guard let item = control(name), tab(name) else {
          failures.append("Missing \(name)")
          continue
        }
        line(item, CGFloat(x), [255, 0, 255])
      }
      if let role = control("Role"), tab("Role") {
        let id = UInt32(role.tag)
        let ink = ([id] + scene.children(id)).compactMap {
          scene.row($0, .textcolour) as ExactSceneTextColour?
        }.first
        if let ink, let feedback = focusFeedback(scene, id) {
          if ink.light != feedback.outline_light || ink.dark != feedback.outline_dark {
            failures.append("Role outline differs from the text colour")
          }
        } else {
          failures.append("Missing role or text")
        }
      } else {
        failures.append("Missing role")
      }
      tile.tintColor = .magenta
      if !tab("Tile") { failures.append("Could not focus Tile") }
      line(tile, -6, [255, 0, 255])
      if pixel(tile, -6, -6) == [255, 0, 255] { failures.append("Square corner on Tile") }
      if let hover = tile.gestureRecognizers?.first(where: { $0 is SceneHover }) as? SceneHover {
        hover.entered = host.deliverHover(tile, entered: true)
        paint("Tile", [0, 0, 255])
        line(tile, -6, [255, 0, 255])
        hover.entered = false
        host.deliverHover(tile, entered: false)
      } else {
        failures.append("No hover on Tile")
      }
      if pixel(tile, -2) == [255, 0, 255] { failures.append("No outline offset") }
      tile.tintColor = .cyan
      line(tile, -6, [0, 255, 255])
      NotificationCenter.default.post(name: UIWindow.didResignKeyNotification, object: window)
      if observer() != nil || pixel(tile, -6) == [0, 255, 255] {
        failures.append("Focus style outlived the key window")
      }
      guard focus("Ungroup") else {
        failures.append("Could not focus Ungroup")
        return finish()
      }
      fallthrough
    case 12...16:
      let name = ["Lock", "Fade", "Block", "Hide", "Disable", "Ungroup"][step - 11]
      if step > 11 {
        expect(name)
        paint(name, [255, 0, 0])
        if observer() != nil {
          failures.append("Kept the touch observer after recovery to \(name)")
        }
      }
      if name == "Ungroup" {
        if !focus("Tile") || !tab(name) { failures.append("Could not Tab to Ungroup") }
        let item = control(name)
        CATransaction.flush()
        if item?.layer.presentation()?.opacity != 0.5 || item?.focusEffect != nil {
          failures.append("Tab should dim Ungroup and outline none should remove the ring")
        }
      } else {
        guard
          let home = host.controlCommands?.first(where: {
            $0.input == UIKeyCommand.inputHome && $0.modifierFlags.isEmpty
          })
        else {
          failures.append("No Home command at step \(step)")
          return finish()
        }
        host.moveGrid(home)
        paint(name, [0, 255, 0])
        if control(name)?.focusEffect == nil { failures.append("Missing system ring on \(name)") }
      }
      press(name)
    case 17:
      if !individualStop("Ungroup", beside: "Disable") {
        failures.append("Kept the Tab group after the grid became a group")
      }
      press("Sheet")
    case 18:
      guard !host.dialogues.moving, focus("Cancel"), tab("Remove"), let remove = control("Remove")
      else { return poll() }
      if focus("Bold") { failures.append("Focus left the sheet") }
      guard
        let sheet = sequence(first: remove as UIView, next: \.superview).first(where: {
          $0 is SceneContent
        })
      else {
        failures.append("No sheet")
        return finish()
      }
      for owner in [window as UIView, sheet] {
        for mode in [UIUserInterfaceStyle.light, .dark] {
          owner.overrideUserInterfaceStyle = mode
          window.layoutIfNeeded()
          paint("Remove", mode == .light ? [0, 255, 0] : [0, 0, 255])
          line(remove, -2, mode == .light ? [255, 0, 255] : [255, 255, 0])
        }
        owner.overrideUserInterfaceStyle = .unspecified
      }
      if !focus("Letter") { failures.append("Missing sheet option") }
      typeLetter("l", "Legal")
      paint("Legal", [0, 255, 0])
      if !focus("Remove") { failures.append("Could not return to Remove") }
      press("Remove")
    case 19:
      let visits = scene.all.map { scene.text($0) }.first { $0.hasPrefix("Visits") }
      if visits?.contains("-cancel>remove*") != true {
        failures.append("Unexpected sheet focus events: \(visits ?? "none")")
      }
      expect("Done")
      if observer() != nil { failures.append("Kept the touch observer after removal") }
      guard focus("Cancel"), tab("Done"), let done = control("Done") else {
        failures.append("Could not focus Done")
        return finish()
      }
      line(done, -2, [0, 255, 255])
      press("Done")
    case 20:
      guard !host.dialogues.moving, focus("Action"), tab("Tile") else { return poll() }
      press("Show deck")
    case 21:
      guard let card = control("Card"), focus("Start"), tab("Card") else { return poll() }
      expect("Card")
      if card.focusGroupIdentifier == nil || card.focusGroupPriority == .ignored {
        failures.append("Card has no toolbar priority")
      }
      removedControl = card
      press("Card", key: " ")
    case 22:
      if observer() != nil { failures.append("Kept the observer after removing Card") }
      if removedControl?.layer.animationKeys()?.contains(where: { $0.hasPrefix("exact.hover.") })
        == true
      {
        failures.append("Kept focus paint on the pooled card")
      }
      press("Start")
    case 23:
      for name in ["Apply", "Visible", "Enabled"] {
        if (control(name)?.focusGroupPriority ?? .ignored) == .ignored {
          failures.append("Missing Tab priority after revealing \(name)")
        }
      }
      guard focus("Apply") else {
        failures.append("Could not focus Apply")
        return finish()
      }
      typeLetter("m", "Apply")
      send(" ")
      paint("Apply", [0, 255, 0])
      control("Apply")?.removeTarget(nil, action: nil, for: .allEvents)
      if host.controlCommands?.contains(where: { $0.input == " " || $0.input == "\r" }) == true {
        failures.append("A button without a target took the activation keys")
      }
      move(UIKeyCommand.inputRightArrow, "Mark")
      press("Mark", key: " ")
    case 24...27:
      let status = "Mark \(step == 24) Mute \(step == 26)"
      if !scene.all.contains(where: { scene.text($0) == status }) {
        failures.append("Expected \(status) at step \(step)")
      }
      switch step {
      case 24: return press("Mark", key: "\r")
      case 25:
        move(UIKeyCommand.inputRightArrow, "Mute")
        return press("Mute", key: " ")
      case 26: return press("Mute", key: "\r")
      default: break
      }
      guard let plain = control("Plain"), let finishButton = control("Finish") else {
        return poll()
      }
      if plain !== removedControl || plain.focusEffect == nil {
        failures.append("Expected the recycled card with the system ring")
      }
      if !individualStop("Plain", beside: "Finish") {
        failures.append("The recycled card needs its own Tab stop")
      }
      paint("Plain", [255, 0, 0])
      if !focus("Start") || !tab("Finish") { failures.append("Could not focus Finish") }
      expect("Finish")
      paint("Finish", [0, 255, 0])
      line(finishButton, -2, [255, 0, 255])
      guard focus("Tea"), let group = control("Tea")?.focusGroupIdentifier,
        control("Coffee")?.focusGroupIdentifier == group,
        control("Folder")?.focusGroupIdentifier != group
      else {
        failures.append("No listbox focus group")
        return finish()
      }
      priority("Coffee", "Tea")
      priority("Peer", "Nested")
      if #available(iOS 26, *) {
        for input in [" ", "\r"] {
          if host.controlCommands?.first(where: { $0.input == input })?.repeatBehavior
            != .nonRepeatable
          {
            failures.append("Choice command can repeat for \(input.debugDescription)")
          }
        }
      }
      move(UIKeyCommand.inputDownArrow, "Coffee")
      move(UIKeyCommand.inputEnd, "Cola")
      move(UIKeyCommand.inputHome, "Tea")
      for (letter, target) in [("c", "Coffee"), ("o", "Coffee"), ("l", "Cola")] {
        typeLetter(letter, target)
      }
      priority("Coffee", "Tea")
      waitingFor = scene.header.revision
      step += 1
      move(" ", "Cola")
      poll()
    case 28:
      priority("Cola", "Coffee")
      move(UIKeyCommand.inputHome, "Tea")
      waitingFor = scene.header.revision
      step += 1
      move("\r", "Tea")
      poll()
    case 29:
      priority("Tea", "Cola")
      guard focus("Folder") else {
        failures.append("No tree focus")
        return finish()
      }
      waitingFor = scene.header.revision
      step += 1
      move(UIKeyCommand.inputLeftArrow, "Folder")
      poll()
    case 30:
      move(UIKeyCommand.inputLeftArrow, "Notes")
      move(UIKeyCommand.inputRightArrow, "Folder")
      waitingFor = scene.header.revision
      step += 1
      move(UIKeyCommand.inputRightArrow, "Folder")
      poll()
    case 31:
      if !host.views.values.contains(where: {
        $0 is UITextField && $0.accessibilityLabel == "Fruit, suggestions, 1 result"
      }) {
        failures.append("Missing combobox result count")
      }
      for name in ["Apple", "Child", "Other"] {
        if !focus(name) || !individualStop(name) || host.controlCommands != nil {
          failures.append("Grouped \(name)")
        }
      }
      if !focus("Stale") || !individualStop("Stale") {
        failures.append("Could not focus the controlled item")
        return finish()
      }
      press("Stale")
    case 32:
      expect("Ready")
      if !focus("East") { failures.append("Could not focus East") }
      move(UIKeyCommand.inputLeftArrow, "Middle")
      move(UIKeyCommand.inputRightArrow, "East")
      press("East")
    case 33:
      expect("West")
      guard focus("Item 0"), control("Zoom") == nil else {
        failures.append("Missing first row or mounted the whole tree")
        return finish()
      }
      page(UIKeyCommand.inputPageDown, .keyboardPageDown)
    case 34:
      guard let down = scene.all.map({ scene.text($0) }).first(where: { $0.hasPrefix("PageDown") })
      else { return poll() }
      expect("Item 2")
      if down != "PageDownfile-2" { failures.append("Page Down heard \(down)") }
      page(UIKeyCommand.inputPageUp, .keyboardPageUp)
    case 35:
      guard let up = scene.all.map({ scene.text($0) }).first(where: { $0.hasPrefix("PageUp") })
      else { return poll() }
      expect("Item 0")
      if up != "PageUpfile-0" { failures.append("Page Up heard \(up)") }
      send(UIKeyCommand.inputEnd)
      step += 1
      poll()
    case 36:
      guard control("Item 998") != nil else { return poll() }
      expect("Item 998")
      paint("Item 998", [0, 255, 0])
      send(UIKeyCommand.inputUpArrow)
      step += 1
      poll()
    case 37:
      guard control("Zebra") != nil else { return poll() }
      expect("Zebra")
      send(UIKeyCommand.inputDownArrow)
      step += 1
      poll()
    case 38:
      guard control("Item 998") != nil else { return poll() }
      expect("Item 998")
      send(UIKeyCommand.inputHome)
      step += 1
      poll()
    case 39:
      guard control("Item 0") != nil else { return poll() }
      expect("Item 0")
      typeLetter("z")
      step += 1
      poll()
    case 40:
      guard control("Zoom") != nil else { return poll() }
      expect("Zoom")
      paint("Zoom", [0, 255, 0])
      typeLetter("e")
      step += 1
      poll()
    case 41:
      guard system.focusedItem === control("Zebra") else { return poll() }
      expect("Zebra")
      if scene.all.contains(where: { scene.text($0) == "File 402" }) {
        failures.append("Focus selected Zebra")
      }
      press("Zebra", key: " ")
    default:
      guard scene.all.contains(where: { scene.text($0) == "File 402" }) else { return poll() }
      if control("Child")?.focusGroupIdentifier?.hasPrefix("exact.") != true
        || !individualStop("Tea")
      {
        failures.append("Groups did not follow aria-controls")
      }
      if !focus("Folder") { failures.append("Could not return to Folder") }
      if control("Notes") != nil { failures.append("The branch stayed open") }
      move(UIKeyCommand.inputDownArrow, "Readme")
      paint("Readme", [0, 255, 0])
      if observer() == nil { failures.append("No active look at disposal") }
      guard focus("More") else {
        failures.append("Could not focus More")
        return finish()
      }
      step += 1
      send("\r")
      poll()
    }
  }
}
