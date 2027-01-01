import UIKit

@MainActor func attachRowRecycleChecks(_ host: SessionView) {
  guard host.accessibilityIdentifier == nil else { return }
  host.accessibilityIdentifier = "checking"
  Task { @MainActor in
    @MainActor func buttons() -> [String: UIControl] {
      var result: [String: UIControl] = [:]
      for case let button as UIControl in host.views.values {
        if let name = button.accessibilityLabel { result[name] = button }
      }
      return result
    }
    @MainActor func words() -> UIView? {
      host.views.values.first { ($0 as? UILabel)?.text == "Words" }
    }
    @MainActor func wait(_ name: String) async throws -> [String: UIControl] {
      let until = CACurrentMediaTime() + 20
      repeat {
        let current = buttons()
        if current[name] != nil { return current }
        try await Task.sleep(for: .milliseconds(50))
      } while CACurrentMediaTime() < until
      throw NSError(domain: "Missing \(name) among \(buttons().keys)", code: 1)
    }

    var report: [String: Any] = [:]
    do {
      let tabs = try await wait("One")
      let note = tabs["Note"]!
      let inList = words()!
      guard let wrapper = inList.superview,
        let image = host.views.values.first(where: {
          $0 is UIImageView && $0.accessibilityLabel == "Card"
        })
      else { throw NSError(domain: "Missing wrapper or image", code: 1) }
      let imageID = UInt32(image.tag)
      tabs["Hide"]!.sendActions(for: .touchUpInside)
      _ = try await wait("Hidden")
      report["unnamed"] = !image.isAccessibilityElement && host.views[imageID] === image
      report["focused"] = note.becomeFirstResponder()
      tabs["One"]!.sendActions(for: .touchUpInside)
      let plain = try await wait("Rice")
      report["fieldOut"] = plain["Note"]! === note && note.isFirstResponder
      let outOfList = words()!
      let card = host.views[imageID]
      report["newImage"] = card !== image && card?.accessibilityLabel == "Card"
      report["flattened"] = wrapper.window == nil && outOfList.window != nil
      var reused = host.views.values.contains(wrapper)
      while let box = host.takePooledView(type(of: wrapper)) {
        if box === wrapper { reused = true }
      }
      report["pooledWrapper"] = reused
      let mounted = plain["Fixed"]!.window != nil && outOfList.window != nil
      plain["Rice"]!.sendActions(for: .touchUpInside)
      let again = try await wait("Two")
      report["fieldIn"] = again["Note"]! === note && note.isFirstResponder
      report["textOut"] = inList === outOfList
      report["textIn"] = outOfList === words()!
      report["mounted"] =
        mounted && again["Fixed"]!.window != nil && words()!.window != nil
      report["retainedOut"] = tabs["Fixed"]! === plain["Fixed"]!
      report["retainedIn"] = plain["Fixed"]! === again["Fixed"]!
      let middle = Set([plain["Rice"]!, plain["Tea"]!])
      report["leaving"] = middle.intersection([tabs["One"]!, tabs["Two"]!]).count
      report["entering"] = middle.intersection([again["One"]!, again["Two"]!]).count

      guard let list = host.views.values.first(where: { $0 is UIScrollView }) as? UIScrollView
      else {
        throw NSError(domain: "Missing list", code: 1)
      }
      @MainActor func window(_ row: Int) async throws -> Set<UIControl> {
        list.setContentOffset(CGPoint(x: 0, y: row * 32), animated: false)
        let current = try await wait("Item \(row)")
        return Set(current.filter { $0.key.hasPrefix("Item ") }.values)
      }
      let first = try await window(1000)
      let second = try await window(2000)
      let inside = try await window(7000)
      let moreTabs = try await window(8000)
      let outside = try await window(3000)
      report["tabs"] = moreTabs.count
      report["reusedTabs"] = moreTabs.intersection(inside).count
      report["plain"] = second.count
      report["reused"] = second.intersection(first).count
      report["pairedIn"] = inside.intersection(second).count
      report["pairedOut"] = outside.intersection(moreTabs).count
    } catch {
      report["failure"] = String(describing: error)
    }
    let directory = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
    try JSONSerialization.data(withJSONObject: report).write(
      to: directory.appendingPathComponent("recycle.json"), options: .atomic)
  }
}
