import UIKit

#if AUTHORED_INERT
  extension SessionView {
    func inertGateProjection(_ scene: Snapshot, _ roots: [UInt32]?) -> (
      [UInt32], (UInt32) -> Bool, (UInt32) -> Bool
    ) {
      guard let roots, !roots.isEmpty else { return ([], scene.inert, scene.inert) }
      var pending = roots.reversed().map { ($0, Optional<Bool>.none) }
      var order: [UInt32] = []
      var resolved: [UInt32: Bool] = [:]
      #if DEVELOPMENT
        let observation = argument("--observe-status")
        var reads = 0
        var ancestorQueries = 0
        func countRead() { reads += 1 }
      #else
        func countRead() {}
      #endif
      func readAncestors(_ id: UInt32) -> Bool {
        #if DEVELOPMENT
          ancestorQueries += 1
        #endif
        return scene.inert(id)
      }
      #if NAVIGATION
        let entries = Set(scene.entries.map(\.node))
      #endif
      while let (id, parentInert) = pending.popLast() {
        guard resolved[id] == nil else { continue }
        countRead()
        guard let node = scene.node(id) else { continue }
        // The scene knows whether a separate presentation inherits from this parent.
        #if ALERTS
          let inherited = parentInert == true && dialogues.row(id) != nil ? nil : parentInert
        #else
          let inherited = parentInert
        #endif
        let inert: Bool
        if inherited == nil {
          inert = readAncestors(id)
        } else if inherited == true || node.flags & SceneFlag.authoredInert != 0 {
          inert = true
        } else {
          #if NAVIGATION
            // UIKit admits push entries only. Entry roots can add scene-owned coverage.
            countRead()
            let covered: ExactSceneCovered? = scene.row(id, .covered)
            inert = covered?.whole == 1 || (entries.contains(id) && readAncestors(id))
          #else
            inert = false
          #endif
        }
        resolved[id] = inert
        order.append(id)
        countRead()
        pending.append(contentsOf: scene.children(id).reversed().map { ($0, inert) })
      }
      #if DEVELOPMENT
        if let observation {
          NSLog("Exact status %@ gate-reads %ld %ld", observation, reads, ancestorQueries)
        }
      #endif
      let effective = { (id: UInt32) in resolved[id] ?? scene.inert(id) }
      return (order, effective, effective)
    }
  }
#endif
#if ACCESSIBILITY
  extension SceneRole {
    fileprivate var hidesChildren: Bool { control || self == .image }
  }

  extension SessionView {
    func authored(_ id: UInt32) -> ExactSceneAuthored? { snapshot?.row(id, .authored) }
    func accessState(_ id: UInt32) -> UInt32 { authored(id)?.state ?? 0 }
    private func hidesAccess(_ state: UInt32) -> Bool {
      state & (SceneState.hidden | SceneState.displayNone) != 0
    }
    private func accessHidden(_ id: UInt32) -> Bool { hidesAccess(accessState(id)) }
    private func accessExposed(_ id: UInt32, in scene: Snapshot) -> Bool {
      scene.node(id) != nil && !scene.inert(id) && !accessHidden(id)
    }
    private func statusExposed(_ id: UInt32, _ role: SceneRole, in scene: Snapshot) -> Bool {
      guard role == .status, let view = views[id], chromeOwnsReadoutView(self, id, view),
        let inert = chromeReadoutInert(self, id, scene)
      else { return accessExposed(id, in: scene) }
      return !inert && !accessHidden(id)
    }
    func accessPathHidden(_ id: UInt32, in scene: Snapshot, covered: Set<UInt32>?) -> Bool {
      var at = Int64(id)
      var covered = covered
      while let node = UInt32(exactly: at) {
        if accessHidden(node) || covered?.contains(node) == true { return true }
        // UIKit presents a dialog or banner outside its sidebar or arranged pane.
        // Authored hiding and a covered search result still apply above it.
        if covered != nil && nativeDialogOwnsAccessibility(node) {
          covered = coveredSearchRoots(self)
        }
        at = scene.parent(node)
      }
      return false
    }
    func accessReachable(
      _ id: UInt32, in scene: Snapshot, covered: Set<UInt32>?, within root: UInt32? = nil
    ) -> Bool {
      var at = Int64(id)
      while let node = UInt32(exactly: at) {
        guard covered?.contains(node) != true, accessExposed(node, in: scene),
          node == id || !scene.role(node).hidesChildren
        else { return false }
        // A presented sheet publishes its own children, even when its presenter is inert.
        if node == root { return !accessPathHidden(node, in: scene, covered: covered) }
        if nativeDialogOwnsAccessibility(node) { return false }
        at = scene.parent(node)
      }
      return true
    }
    private func clearContainerElements(_ object: NSObject) {
      // This scroller gives its list on request, so nothing in it is stale.
      if #available(iOS 17.0, *), object is UIScrollView { return }
      guard containerAccess.remove(ObjectIdentifier(object)) != nil else { return }
      object.accessibilityElements = nil
      setAutomationElements(object, nil)
    }
    private func retireAccessObject(_ id: UInt32) {
      if let element = accessObjects.removeValue(forKey: id)?.1 { clearContainerElements(element) }
    }
    func retireAccess(_ id: UInt32) {
      retireAccessObject(id)
      presentedStates.removeValue(forKey: id)
      liveRegionCadence.removeValue(forKey: id)
    }
    func resetRecycledPresentation(_ id: UInt32, _ view: UIView) {
      syncSeparatorHook(self, view, id, true)
      syncExpanded(view, 0)
      clearSectionAccessory(view)
      view.accessibilityValue = nil
      containerAccess.remove(ObjectIdentifier(view))
      view.accessibilityContainerType = .none
      view.accessibilityViewIsModal = false
    }
    func accessValue(_ id: UInt32) -> Float { Float(authored(id)?.value ?? 0) / 1_000_000 }
    func progressType(_ n: ExactSceneNode) -> UIView.Type? {
      guard n.kind == SceneKind.progress.rawValue else { return nil }
      return accessState(n.node) & SceneState.valued != 0
        ? UIProgressView.self : UIActivityIndicatorView.self
    }
    func recreatesOnState(_ id: UInt32) -> Bool { false }
    func presentAccess(_ view: UIView, _ id: UInt32, inert: @autoclosure () -> Bool? = nil) {
      guard let snapshot = snapshot, let n = snapshot.node(id) else { return }
      let role = snapshot.role(id)
      let state = accessState(id)
      let previous = presentedStates.updateValue(state, forKey: id) ?? 0
      var traits = role.access?.traits ?? role.traits(for: n.kind)
      traits.formUnion(stateTraits(state))
      if n.flags & SceneFlag.disabled != 0 || scanDisabled(self, id, view) {
        traits.insert(.notEnabled)
      }
      if role == .option,
        n.kind == SceneKind.button.rawValue || n.kind == SceneKind.pressable.rawValue
      {
        traits.insert(.button)
      }
      let passive = passiveGroup(id, in: snapshot, covered: coveredControllerRoots(self))
      if passive { traits.insert(.staticText) }
      lazy var name = snapshot.name(id)
      let rtl = n.flags & SceneFlag.layoutRtl != 0
      if let bar = view as? UIProgressView {
        bar.setProgress(accessValue(id), animated: false)
        // UIKit fills a bar along the app's language and ignores its semanticContentAttribute.
        let app = UIApplication.shared.userInterfaceLayoutDirection == .rightToLeft
        bar.layer.sublayerTransform =
          rtl == app ? CATransform3DIdentity : CATransform3DMakeScale(-1, 1, 1)
      } else if let spinner = view as? UIActivityIndicatorView {
        // UIKit's own name, "In progress", where the author gave none; no trait.
        traits = []
        spinner.accessibilityLabel = name.isEmpty ? nil : name
        if let ink: ExactSceneTextColour = snapshot.row(id, .textcolour) {
          spinner.color = labelInk(ink)
        }
        if !spinner.isAnimating { spinner.startAnimating() }
      } else if role == .separator {
        view.isAccessibilityElement = state & SceneState.valued != 0 || !name.isEmpty
        view.accessibilityValue = rangeValue(id, role, state)
      } else if previous & SceneState.valued != 0 {
        view.accessibilityValue = nil
      }
      if n.kind == SceneKind.button.rawValue, let button = view as? UIButton {
        let selected = traits.contains(.selected)
        if button.isSelected != selected { button.isSelected = selected }
      }
      setSceneTraits(self, view, traits)
      syncExpanded(view, state)
      restoreCombobox(self, view, id)
      // Under a language read from the right, UIKit mirrors a control and a symbol that have no
      // direction.
      let mirrors = view is UIImageView || view is UIControl && !(view is UITextField)
      view.semanticContentAttribute =
        rtl ? .forceRightToLeft : mirrors ? .forceLeftToRight : .unspecified
      syncSectionAccessory(view, snapshot, id, state)
      #if STATUS_ANNOUNCEMENTS
        if role == .status || role == .alert, view.accessibilityLabel?.isEmpty ?? true {
          view.accessibilityLabel = snapshot.text(id)
        }
      #endif
      if let access = role.access, !access.element {
        retireAccessObject(id)
      }
      if passive { view.isAccessibilityElement = true }
      if let access = role.access, !access.element, !passive {
        let silent = access.container == .none && access.traits.isEmpty && !access.modal
        let active = !silent && !(access.named && name.isEmpty)
        view.isAccessibilityElement = false
        view.accessibilityContainerType = active ? access.container : .none
        view.accessibilityViewIsModal = active && access.modal
        if !active {
          clearContainerElements(view)
        } else {
          containerAccess.insert(ObjectIdentifier(view))
        }
      } else if containerAccess.contains(ObjectIdentifier(view)) {
        view.accessibilityContainerType = .none
        view.accessibilityViewIsModal = false
        clearContainerElements(view)
      }
      #if !ACCESSIBILITY_HIDDEN
        view.accessibilityElementsHidden =
          (inert() ?? chromeReadoutInert(self, id, snapshot) ?? snapshot.inert(id))
          || hidesAccess(state)
      #endif
      if role == .separator || role == .spinbutton || previous & SceneState.valued != 0 {
        syncSeparatorHook(self, view, id, false)
      }
    }
    /// The compiler hides the texts it joins into a group's name. A named group with nothing else
    /// to read is one item, because VoiceOver does not stop at an empty container.
    private func passiveGroup(
      _ id: UInt32, in scene: Snapshot, covered roots: @autoclosure () -> Set<UInt32>?
    ) -> Bool {
      func named(_ id: UInt32, _ role: SceneRole) -> Bool {
        role.access?.named == true && !scene.name(id).isEmpty
      }
      let role = scene.role(id)
      guard named(id, role), role.access?.element == false else { return false }
      let covered = roots()
      var pending = scene.children(id)
      while let child = pending.popLast() {
        guard covered?.contains(child) != true, accessExposed(child, in: scene),
          !nativeDialogOwnsAccessibility(child)
        else {
          continue
        }
        if let view = views[child],
          isNativeViewHook(self, view) || isSystemPicker(self, view) || isSpokenSurface(self, view)
            || isSpokenGrip(self, view)
        {
          return false
        }
        let role = scene.role(child)
        let silentDivider =
          role == .separator && accessState(child) & SceneState.valued == 0
          && scene.name(child).isEmpty
        guard
          silentDivider || spokenByParagraph(self, child, false)
            || role == .none || role == .list || role == .listitem
            || role.access?.element == false && !named(child, role)
        else { return false }
        pending.append(contentsOf: scene.children(child))
      }
      return true
    }
    private func rangeValue(_ id: UInt32, _ role: SceneRole, _ state: UInt32) -> String? {
      guard role.access?.percent == true, state & SceneState.valued != 0 else { return nil }
      return NumberFormatter.localizedString(
        from: NSNumber(value: accessValue(id)), number: .percent)
    }
    func accessibleTree(_ root: UInt32?, forAutomation: Bool = false, inside: Bool = false) -> [Any]
    {
      guard let snapshot = snapshot else { return [] }
      defer {
        refreshPageTurn(self)
        refreshAccessActions(self)
        if !forAutomation { refreshListActions(self, nil) }
        refreshAccessDetails(self)
        refreshSpokenText(self, nil)
        // The lists above are filtered by the nearest box. UIKit's hit test needs the listing view.
        for case (_, let element as ListedElement) in accessObjects.values {
          element.accessibilityContainer = element.list
        }
      }
      let covered = coveredControllerRoots(self)
      if let root, accessPathHidden(root, in: snapshot, covered: covered) { return [] }
      var banner: UInt32?
      var modal: Any?
      func modalScoped(_ elements: [Any]) -> [Any] {
        guard
          let top = elements.last(where: { ($0 as? NSObject)?.accessibilityViewIsModal == true })
        else { return elements }
        return [top]
      }
      // UIKit mounts a banner over the page or sheet. An inline modal in that
      // page must list its own banners and leave those of its siblings behind.
      func banners(in modal: UInt32?) -> [Any] {
        guard banner == nil else { return [] }
        return openBanners(over: root).flatMap { id -> [Any] in
          if let modal,
            !sequence(first: id, next: { UInt32(exactly: snapshot.parent($0)) })
              .contains(modal)
          {
            return []
          }
          if accessPathHidden(id, in: snapshot, covered: covered) { return [] }
          banner = id
          defer { banner = nil }
          return accessContent([id])
        }
      }
      func accessContent(_ ids: [UInt32]) -> [Any] {
        ids.flatMap { id -> [Any] in
          guard covered?.contains(id) != true, accessExposed(id, in: snapshot) else { return [] }
          if !forAutomation, let actions = swipeAccessibility(self, id, accessContent) {
            return actions
          }
          let role = snapshot.role(id)
          let children = { accessContent(snapshot.children(id)) }
          // UIKit owns the presented subtree. A sheet asks for its own contents.
          if id != banner, nativeDialogOwnsAccessibility(id) { return id == root ? children() : [] }
          // Read a live banner by its children, or by its own label when it has none.
          if id == banner, role == .alert || role == .status, snapshot.text(id).isEmpty {
            let items = children()
            let named = items.isEmpty && !snapshot.name(id).isEmpty
            if let view = views[id], view.isAccessibilityElement != named {
              view.isAccessibilityElement = named
              if named { presentAccess(view, id) } else { view.accessibilityTraits = [] }
            }
            if !named {
              return identifiedContainer(id, forAutomation: forAutomation) { items } ?? items
            }
          }
          if spokenByParagraph(self, id, forAutomation) { return children() }
          if role == .separator && accessState(id) & SceneState.valued == 0
            && snapshot.name(id).isEmpty
          {
            return children()
          }
          if !forAutomation, let port = scroller(id), role.access?.element != true,
            !passiveGroup(id, in: snapshot, covered: covered)
          {
            listScroller(port, id)
            if port.accessibilityViewIsModal { modal = port }
            return children().isEmpty ? [] : [port]
          }
          if let view = views[id], role == .none || role.access?.element == false,
            isNativeViewHook(self, view)
          {
            // UIKit traverses the provider's own controls. Each slot supplies
            // just its Contract subtree, even inside a named group.
            let slotted = visitNativeSlots(view) { child, slot in
              setContainerElements(slot, accessContent([child]), forAutomation: forAutomation)
            }
            if slotted {
              view.isAccessibilityElement = false
              if view.accessibilityViewIsModal { modal = view }
              return [view]
            }
            if role == .none { return [view] }
          }
          if role == .none {
            if let view = views[id],
              isSystemPicker(self, view) || isSpokenSurface(self, view) || isSpokenGrip(self, view)
            {
              return [view]
            }
            return identifiedContainer(id, forAutomation: forAutomation, children: children)
              ?? children()
          }
          let passive = passiveGroup(id, in: snapshot, covered: covered)
          // A child can appear or leave without an update of the group's own view.
          if role.access?.element == false, let view = views[id],
            view.isAccessibilityElement != passive
          {
            presentAccess(view, id)
          }
          if let access = role.access, !access.element, !passive {
            let name = snapshot.name(id)
            let silent = access.container == .none && access.traits.isEmpty && !access.modal
            if silent || (access.named && name.isEmpty) {
              return identifiedContainer(id, forAutomation: forAutomation, children: children)
                ?? children()
            }
            func listedChildren(_ container: NSObject) -> [Any] {
              let elements = modalScoped(children())
              return container.accessibilityViewIsModal ? elements + banners(in: id) : elements
            }
            if let view = views[id] {
              if view.accessibilityViewIsModal { modal = view }
              let kids = listedChildren(view)
              containerAccess.insert(ObjectIdentifier(view))
              setContainerElements(view, kids, forAutomation: forAutomation)
              return [view]
            }
            guard let container = accessObject(id) else { return children() }
            container.isAccessibilityElement = false
            container.accessibilityLabel = name
            container.accessibilityTraits = access.traits
            container.accessibilityValue = nil
            container.accessibilityContainerType = access.container
            container.accessibilityViewIsModal = access.modal
            if container.accessibilityViewIsModal { modal = container }
            let kids = listedChildren(container)
            containerAccess.insert(ObjectIdentifier(container))
            setContainerElements(
              container, kids, forAutomation: forAutomation, modal: modal as? NSObject)
            return [container]
          }
          if !forAutomation, role.access == nil, isStructure(id) { return children() }
          let element: NSObject
          if let view = views[id] {
            if let actions = inlineSearchActions(self, view) { return actions }
            element = view
          } else {
            guard let synthesized = accessObject(id) else { return [] }
            let state = accessState(id)
            synthesized.isAccessibilityElement = true
            synthesized.accessibilityLabel = snapshot.name(id)
            #if STATUS_ANNOUNCEMENTS
              if (role == .status || role == .alert) && synthesized.accessibilityLabel == "" {
                synthesized.accessibilityLabel = snapshot.text(id)
              }
            #endif
            synthesized.accessibilityTraits =
              (role.access?.traits ?? role.traits(for: snapshot.node(id)?.kind)).union(
                stateTraits(state))
            syncExpanded(synthesized, state)
            if passive { synthesized.accessibilityTraits.insert(.staticText) }
            synthesized.accessibilityValue =
              rangeValue(id, role, state) ?? authoredValue(self, id)
            synthesized.accessibilityContainerType = .none
            synthesized.accessibilityViewIsModal = false
            clearContainerElements(synthesized)
            element = synthesized
          }
          if passive { return [element] }
          if forAutomation && role.hidesChildren {
            setAutomationElements(
              element, role.control ? children() : [], modal: modal as? NSObject)
          }
          if let boxes = taskElements(self, id) {
            return [element] + boxes + (atomElements(self, id) ?? [])
          }
          if let pills = atomElements(self, id) {
            return [element] + (role.hidesChildren ? [] : children()) + pills
          }
          // UIKit tests earlier entries first, and a viewless row covers its controls.
          if forAutomation, views[id] == nil, !role.hidesChildren { return children() + [element] }
          return [element] + (role.hidesChildren ? [] : children())
        }
      }
      if inside, let root {
        let content = accessContent(snapshot.children(root))
        return modal.map { [$0] } ?? content
      }
      let content = accessContent(
        root.map { [$0] } ?? snapshot.all.filter { snapshot.parent($0) < 0 })
      if let modal = modal { return [modal] }
      return content
        // A nonmodal banner follows the contents of its presenter.
        + banners(in: nil)
    }
    private func openBanners(over root: UInt32?) -> [UInt32] {
      #if ALERTS
        return dialogues.banners(over: root)
      #else
        return []
      #endif
    }
    private func nativeDialogOwnsAccessibility(_ id: UInt32) -> Bool {
      #if ALERTS
        return dialogues.row(id)?.commanded == 1
      #else
        return false
      #endif
    }
    private func applyViewlessHint<T>(_ node: T, _ scene: Snapshot) {}
    /// Keep the object that speaks for a viewless node across changes to its state.
    func accessObject(_ id: UInt32) -> UIAccessibilityElement? {
      guard let snapshot = snapshot, let n = snapshot.node(id), let (parent, frame) = placement(id)
      else { return nil }
      let safeFrame =
        frame.origin.x.isFinite && frame.origin.y.isFinite && frame.size.width.isFinite
          && frame.size.height.isFinite ? frame : .zero
      let held = accessObjects[id].flatMap {
        if $0.0 == n.generation { return $0.1 }
        clearContainerElements($0.1)
        return nil
      }
      let element = held ?? ListedElement(accessibilityContainer: parent)
      accessObjects[id] = (n.generation, element)
      if held == nil {
        applyViewlessHint(n, snapshot)
        listElementCreated(self, snapshot, id)
      }
      // UIKit gives a hit test's point in the coordinates of the view that lists the element.
      let list = sequence(first: parent, next: \.superview).first {
        $0 === self || $0.isAccessibilityElement || $0.accessibilityContainerType != .none
          || $0.next is UIViewController
          || $0 is UIScrollView && containerAccess.contains(ObjectIdentifier($0))
      }
      (element as? ListedElement)?.list = list ?? parent
      element.accessibilityContainer = parent
      element.accessibilityFrameInContainerSpace = parent.convert(safeFrame, to: list ?? parent)
      element.accessibilityIdentifier = testIdentifier(id) ?? String(id)
      return element
    }
    func inlineModal(in scene: Snapshot, covered: Set<UInt32>?, within root: UInt32? = nil)
      -> UInt32?
    {
      guard scene.hasModal else { return nil }
      let nodes = root.map { scene.subtree([$0]) } ?? scene.order
      return nodes.last {
        $0 != root && scene.role($0).access?.modal == true
          && accessReachable($0, in: scene, covered: covered, within: root)
      }
    }
    func announceModal() {
      guard let snapshot = snapshot, openModal != nil || snapshot.hasModal else { return }
      let open = inlineModal(in: snapshot, covered: coveredControllerRoots(self))
      guard open != openModal else { return }
      openModal = open
      let argument = open.flatMap { id in
        accessibleTree(nil).first { object in
          guard let element = object as? NSObject else { return false }
          return element === views[id] || element === accessObjects[id]?.1
        }
      }
      UIAccessibility.post(notification: .screenChanged, argument: argument)
      #if DEVELOPMENT
        announcements.append([
          "notification": "screenChanged",
          "label": (argument as? NSObject)?.accessibilityLabel ?? "",
        ])
      #endif
    }
    #if STATUS_ANNOUNCEMENTS
      private func groupsLiveText(_ id: UInt32, _ role: SceneRole, in scene: Snapshot) -> Bool {
        role == .alert
          || (role == .status
            && (scene.node(id)?.kind != SceneKind.text.rawValue || !scene.children(id).isEmpty))
      }
      // A live panel can group a title and a description. Announce them together
      // without reading controls, hidden content or a nested live region twice.
      private func groupedText(_ id: UInt32, in scene: Snapshot, covered: Set<UInt32>?) -> String {
        var pending: [(UInt32, UInt32?)] = [(id, nil)]
        var lastParagraph: UInt32?
        var result = ""
        while let (child, paragraph) = pending.popLast() {
          let role = scene.role(child)
          if child != id {
            guard !role.hidesChildren, role != .alert, role != .status,
              covered?.contains(child) != true, accessExposed(child, in: scene),
              accessState(child) & SceneState.liveOff == 0
            else { continue }
          }
          let text = scene.text(child)
          if !text.isEmpty {
            if !result.isEmpty && (paragraph == nil || paragraph != lastParagraph) {
              result.append(" ")
            }
            result.append(text)
            lastParagraph = paragraph
          } else {
            let inline = scene.node(child)?.kind == SceneKind.text.rawValue
            let owner = inline ? (paragraph ?? child) : nil
            for run in scene.children(child).reversed() {
              pending.append((run, owner))
            }
          }
        }
        return result.isEmpty ? scene.name(id) : result
      }

      /// What a live region says now, or nil while people cannot reach it.
      private func liveText(_ id: UInt32, in scene: Snapshot, covered: Set<UInt32>?)
        -> (generation: UInt32, text: String)?
      {
        guard let node = scene.node(id), covered?.contains(id) != true else { return nil }
        let role = scene.role(id)
        guard role == .status || role == .alert, statusExposed(id, role, in: scene),
          accessState(id) & SceneState.liveOff == 0
        else { return nil }
        var at = Int64(id)
        var ancestors = covered
        while at >= 0 {
          let ancestor = UInt32(at)
          if ancestor != id {
            guard ancestors?.contains(ancestor) != true else { return nil }
            guard !accessHidden(ancestor), !scene.role(ancestor).hidesChildren else { return nil }
          }
          #if ALERTS
            if nativeDialogOwnsAccessibility(ancestor) {
              guard dialogues.exposesLiveText(ancestor) else { return nil }
              if ancestors != nil { ancestors = coveredSearchRoots(self) }
            }
          #endif
          at = scene.parent(ancestor)
        }
        return (
          node.generation,
          groupsLiveText(id, role, in: scene)
            ? groupedText(id, in: scene, covered: covered) : scene.text(id)
        )
      }
      /// Debounces rapid streaming live-region announcements so 60 tokens/s updates
      /// announce on sentence boundaries, completion, or >= 350ms settle intervals.
      func shouldAnnounceLiveText(
        _ id: UInt32, _ text: String, settled: Bool, now: TimeInterval, forceDuplicate: Bool = false
      ) -> Bool {
        guard !text.isEmpty else {
          // The same message is news again after a blank.
          liveRegionCadence[id]?.1 = ""
          return false
        }
        let previous = liveRegionCadence[id]
        if !forceDuplicate && previous?.1 == text { return false }
        let last = text.unicodeScalars.last
        let boundary = last == "\n" || last?.properties.isSentenceTerminal == true
        let elapsed = previous.map { now - $0.0 } ?? 1.0
        guard settled || boundary || elapsed >= 0.35 else {
          holdLiveText(id, for: 0.35 - elapsed)
          return false
        }
        liveRegionCadence[id] = (now, text)
        return true
      }
      /// Announces the newest text when the interval ends, so the last of several quick
      /// updates is heard. One wait serves every update that arrives during it.
      private func holdLiveText(_ id: UInt32, for wait: TimeInterval) {
        guard liveRegionHeld.insert(id).inserted else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in
          guard let self, self.liveRegionHeld.remove(id) != nil, let scene = self.snapshot,
            let (_, text) = self.liveText(id, in: scene, covered: coveredControllerRoots(self))
          else { return }
          let urgent = self.liveTextInterrupts(id, in: scene)
          if self.shouldAnnounceLiveText(id, text, settled: urgent, now: CACurrentMediaTime()) {
            self.postLiveText(text, urgent: urgent)
          }
        }
      }
      /// A banner appears after the revision that wrote its texts, which could not announce them.
      fileprivate func announceOpened(_ root: UInt32) {
        guard let scene = snapshot else { return }
        let covered = coveredControllerRoots(self)
        let now = CACurrentMediaTime()
        let opened = scene.subtree([root]).compactMap { id -> (UInt32, String, Bool)? in
          guard let (_, text) = liveText(id, in: scene, covered: covered),
            shouldAnnounceLiveText(id, text, settled: true, now: now, forceDuplicate: true)
          else { return nil }
          return (id, text, liveTextInterrupts(id, in: scene))
        }
        postInSceneOrder(opened, in: scene)
      }
      private func liveTextInterrupts(_ id: UInt32, in scene: Snapshot) -> Bool {
        let state = accessState(id)
        return state & SceneState.liveAssertive != 0
          || (scene.role(id) == .alert && state & SceneState.livePolite == 0)
      }
      private func postLiveText(_ text: String, urgent: Bool) {
        #if DEVELOPMENT || STATUS_OBSERVATION
          let observation = argument("--observe-status")
        #endif
        let attributes: [NSAttributedString.Key: Any] =
          if #available(iOS 17, *) {
            [
              .accessibilitySpeechAnnouncementPriority: urgent
                ? UIAccessibilityPriority.high : UIAccessibilityPriority.low
            ]
          } else {
            [.accessibilitySpeechQueueAnnouncement: !urgent]
          }
        #if !STATUS_POST_OMITTED
          #if STATUS_OBSERVATION
            let value = observeStatusArgument(observation, text, attributes)
          #else
            let value = NSAttributedString(string: text, attributes: attributes)
          #endif
          UIAccessibility.post(notification: .announcement, argument: value)
          #if DEVELOPMENT && !STATUS_OBSERVATION
            if let observation { NSLog("Exact status %@ post %@", observation, text) }
          #endif
        #endif
      }

      func statusProjection(
        _ scene: Snapshot, _ revision: Revision, moved: [UInt32], entries: [UInt32], inert: [UInt32]
      ) -> ([UInt32]) -> Void {
        func isLive(_ role: SceneRole?) -> Bool {
          role == .alert || role == .status
        }
        // A child leaving a live role rejoins its parent's message. Compare that
        // message on both sides of the change, even if the child was empty.
        var leaving = Set<UInt32>()
        let inputs =
          revision.nodes.map(\.node) + revision.roles.map(\.node) + revision.texts.map(\.node)
          + revision.labels.compactMap { isLive(scene.role($0.node)) ? $0.node : nil }
          + revision.removals.compactMap { row -> UInt32? in
            guard let id = UInt32(exactly: row.key) else { return nil }
            switch row.table {
            case SceneTable.node.rawValue, SceneTable.text.rawValue: return id
            case SceneTable.label.rawValue: return isLive(scene.role(id)) ? id : nil
            case SceneTable.authored.rawValue where isLive(scene.role(id)):
              leaving.insert(id)
              return id
            default: return nil
            }
          }
        let gates = revision.roles.filter { row in
          let old = scene.role(row.node)
          let next = SceneRole(rawValue: row.role)
          if isLive(old) && !isLive(next) { leaving.insert(row.node) }
          return hidesAccess(row.state) != accessHidden(row.node)
            || next?.hidesChildren != old.hidesChildren
        }.map(\.node)
        let removedGates = revision.removals.compactMap { row -> UInt32? in
          guard let id = UInt32(exactly: row.key) else { return nil }
          return row.table == SceneTable.authored.rawValue
            && (accessHidden(id) || scene.role(id).hidesChildren) ? id : nil
        }
        #if NAV_CHROME
          let coverage =
            revision.covered.map(\.node)
            + revision.removals.compactMap { row -> UInt32? in
              guard let id = UInt32(exactly: row.key) else { return nil }
              if row.table == SceneTable.covered.rawValue { return id }
              guard chromeReadoutsEnabled(self), row.table == SceneTable.chromeitem.rawValue,
                let old: ExactSceneChromeItem = scene.row(id, .chromeitem),
                (old.flags & chromeReadoutFlag) != 0
              else { return nil }
              return id
            }
            + (chromeReadoutsEnabled(self)
              ? revision.chrome_items.compactMap {
                ($0.flags & chromeReadoutFlag) != 0 ? $0.node : nil
              } : [])
        #else
          let coverage: [UInt32] = []
        #endif
        let roots = moved + entries + gates + removedGates + coverage
        func candidates(_ affected: [UInt32]) -> [UInt32] {
          var seen = Set<UInt32>()
          let changed = (inputs + affected).filter { seen.insert($0).inserted }
          // A text-only patch need not repeat the containing live region.
          var parents = Set<UInt32>()
          var groups: [UInt32] = []
          for id in changed where scene.node(id) != nil {
            if isLive(scene.role(id)) && !leaving.contains(id) { continue }
            var parent = scene.parent(id)
            while let ancestor = UInt32(exactly: parent), parents.insert(ancestor).inserted {
              let role = scene.role(ancestor)
              if role == .alert || role == .status {
                if seen.insert(ancestor).inserted { groups.append(ancestor) }
                break
              }
              if role.hidesChildren { break }
              parent = scene.parent(ancestor)
            }
          }
          return changed + groups
        }
        let before = scene.subtree(roots)
        #if AUTHORED_INERT
          let beforeInert = !inert.isEmpty ? scene.subtree(inert) : []
          let previous = candidates(beforeInert.isEmpty ? before : before + beforeInert)
        #else
          let previous = candidates(before)
        #endif
        let previousCover = previous.isEmpty ? nil : coveredControllerRoots(self)
        let prior = Dictionary(
          uniqueKeysWithValues: previous.compactMap { id in
            liveText(id, in: scene, covered: previousCover).map { (id, $0) }
          })
        let priorGroups = previous.filter {
          scene.node($0) != nil && groupsLiveText($0, scene.role($0), in: scene)
        }
        return { inertNodes in
          let after = scene.subtree(roots)
          #if AUTHORED_INERT
            let scope = !inertNodes.isEmpty ? after + inertNodes : after
          #else
            let scope = after
          #endif
          let visits = candidates(scope + priorGroups)
          #if DEVELOPMENT || STATUS_OBSERVATION
            let observation = argument("--observe-status")
          #endif
          #if STATUS_OBSERVATION
            if let observation { self.observeStatusProjection(observation) }
          #endif
          #if DEVELOPMENT
            if let observation {
              #if AUTHORED_INERT
                NSLog(
                  "Exact status %@ work %ld %ld %ld %ld %ld", observation, inputs.count,
                  before.count + beforeInert.count, previous.count, scope.count, visits.count)
                NSLog(
                  "Exact status %@ inert %ld", observation, beforeInert.count + inertNodes.count)
              #else
                NSLog(
                  "Exact status %@ work %ld %ld %ld %ld %ld", observation, inputs.count,
                  before.count, previous.count, after.count, visits.count)
              #endif
            }
          #endif
          // What changed is read against the scene held before; what is announced goes
          // in the applied scene's order, whichever row named it. An id says which node
          // and never which is announced first.
          let now = CACurrentMediaTime()
          let currentCover = visits.isEmpty ? nil : coveredControllerRoots(self)
          let changed = visits.compactMap { id -> (UInt32, String, Bool)? in
            guard let (generation, text) = self.liveText(id, in: scene, covered: currentCover),
              prior[id]?.0 != generation || prior[id]?.1 != text
            else { return nil }
            let revealed = prior[id] == nil || prior[id]?.0 != generation
            let urgent = self.liveTextInterrupts(id, in: scene)
            return self.shouldAnnounceLiveText(
              id, text, settled: revealed || urgent, now: now, forceDuplicate: revealed)
              ? (id, text, urgent) : nil
          }
          self.postInSceneOrder(changed, in: scene)
        }
      }
      private func postInSceneOrder(_ changes: [(UInt32, String, Bool)], in scene: Snapshot) {
        let placed = changes.map {
          (changes.count < 2 ? 0 : scene.place($0.0) ?? Int.max, $0.1, $0.2)
        }
        for (_, text, urgent) in placed.sorted(by: { $0.0 < $1.0 }) {
          postLiveText(text, urgent: urgent)
        }
      }
    #endif
    #if ACCESSIBILITY_HIDDEN
      func hiddenProjection(_ scene: Snapshot, _ revision: Revision) -> (
        (UInt32, ((UInt32) -> Bool)?) -> Void, () -> Void
      ) {
        var pending = Set<UInt32>()
        if revision.header.whole == 0 {
          for row in revision.roles where hidesAccess(row.state) != accessHidden(row.node) {
            pending.insert(row.node)
          }
          for row in revision.removals where row.table == SceneTable.authored.rawValue {
            if let id = UInt32(exactly: row.key), accessHidden(id) { pending.insert(id) }
          }
        }
        var resolved: [Int64: Bool] = [-1: false]
        var projected = Set<UInt32>()
        func concealed(_ id: Int64) -> Bool {
          if let known = resolved[id] { return known }
          worked("hidden-read", UInt32(id))
          let hidden = accessHidden(UInt32(id)) || concealed(scene.parent(id))
          resolved[id] = hidden
          return hidden
        }
        func project(_ id: UInt32, _ inert: ((UInt32) -> Bool)? = nil) {
          guard projected.insert(id).inserted, let view = views[id] else { return }
          let hidden =
            (inert?(id) ?? chromeReadoutInert(self, id, scene) ?? scene.inert(id))
            || concealed(Int64(id))
          if view.accessibilityElementsHidden != hidden {
            view.accessibilityElementsHidden = hidden
          }
        }
        return (
          { id, inert in
            project(id, inert)
            // A mounted box can carry children that keep their frames. Leave those
            // children pending until their own mount or the walk after mounting.
            if !pending.isEmpty, pending.remove(id) != nil {
              pending.formUnion(scene.children(id))
            }
          },
          {
            guard !pending.isEmpty else { return }
            for id in scene.subtree(Array(pending)) {
              self.worked("hidden-visit", id)
              project(id)
            }
            pending.removeAll()
          }
        )
      }
    #endif
    func clearAccessibilityState() {
      stopAccessFocus(self)
      stopPageTurn(self)
      stopComboboxes(self)
      accessObjects.removeAll()
      presentedStates.removeAll()
      liveRegionCadence.removeAll()
      #if STATUS_ANNOUNCEMENTS
        liveRegionHeld.removeAll()
      #endif
      containerAccess.removeAll()
      openModal = nil
    }
  }
  private func stopAccessFocus(_: some UIView) {}
  private func stopPageTurn(_: some UIView) {}
  private func stopComboboxes(_: some UIView) {}
  private func restoreCombobox(_: some UIView, _: UIView, _: UInt32) {}
  func disposeAccess(_ view: SessionView) { view.clearAccessibilityState() }
  #if STATUS_ANNOUNCEMENTS
    @MainActor func announceBanner(_ view: SessionView, _ id: UInt32) { view.announceOpened(id) }
  #endif
#endif

@MainActor
func coveredControllerRoots(_ host: SessionView) -> Set<UInt32>? {
  var covered = coveredSearchRoots(host)
  if let hidden = hiddenSidebarRoots(host) { covered = covered?.union(hidden) ?? hidden }
  guard let panes = coveredArrangementRoots(host) else { return covered }
  return covered?.union(panes) ?? panes
}

private func coveredArrangementRoots(_: some UIView) -> Set<UInt32>? { nil }
@inline(__always) private func hiddenSidebarRoots(_: some UIView) -> Set<UInt32>? { nil }
@inline(__always) func coveredSearchRoots<T: UIView>(_: T) -> Set<UInt32>? { nil }
private func syncSeparatorHook(_: some UIView, _: UIView, _: UInt32, _: Bool) {}
private func syncExpanded(_: some NSObject, _: UInt32) {}
private func inlineSearchActions(_: some UIView, _: Any) -> [Any]? { nil }
private func clearSectionAccessory(_: some UIView) {}
private func syncSectionAccessory(_: some UIView, _: Snapshot, _: UInt32, _: UInt32) {}
private func isNativeViewHook(_: some UIView, _: UIView) -> Bool { false }
private func spokenByParagraph(_: some UIView, _: UInt32, _: Bool) -> Bool { false }
@inline(__always) private func atomElements(_: some UIView, _: UInt32) -> [Any]? { nil }

private func isSystemPicker(_: some UIView, _: UIView) -> Bool { false }
private func isSpokenGrip(_: some UIView, _: UIView) -> Bool { false }
private func isSpokenSurface(_: some UIView, _: UIView) -> Bool { false }
@inline(__always) private func scanDisabled(_: some UIView, _: UInt32, _: UIView) -> Bool { false }
private func listElementCreated(_: some UIView, _: Snapshot, _: UInt32) {}
private func refreshListActions(_: some UIView, _: Revision?) {}
private func refreshAccessActions(_: some UIView) {}
private func refreshPageTurn(_: some UIView) {}
@MainActor private func authoredValue(_: some UIView, _: UInt32) -> String? { nil }
private func refreshAccessDetails(_: some UIView) {}
private func refreshSpokenText(_: some UIView, _: Revision?) {}

@MainActor @inline(__always)
private func setSceneTraits<T: UIView>(_: T, _ view: UIView, _ traits: UIAccessibilityTraits) {
  view.accessibilityTraits = traits
}

@MainActor private func chromeReadoutsEnabled(_: some UIView) -> Bool { false }
@MainActor private func chromeOwnsReadoutView(_: some UIView, _: UInt32, _: UIView) -> Bool {
  false
}
@MainActor private func chromeReadoutInert(_: some UIView, _: UInt32, _: Snapshot) -> Bool? { nil }

private func swipeAccessibility(_: some UIView, _: UInt32, _: ([UInt32]) -> [Any]) -> [Any]? { nil }

/// An element without a view. Its frame is in the coordinates of the view that lists it, or that
/// lists its group. UIKit adds the origin of the element's container instead.
private final class ListedElement: UIAccessibilityElement {
  weak var list: UIView?
  override var accessibilityFrame: CGRect {
    get {
      let frame = accessibilityFrameInContainerSpace
      return list.map { UIAccessibility.convertToScreenCoordinates(frame, in: $0) } ?? frame
    }
    set { super.accessibilityFrame = newValue }
  }
}

// The container can still be the nearest box while accessibleTree builds its lists.
@MainActor func dragContainer(_ element: UIAccessibilityElement, _ parent: UIView) -> UIView? {
  guard let item = element as? ListedElement else { return parent }
  return item.list
}

@inline(__always) private func taskElements(_: some UIView, _: UInt32) -> [Any]? { nil }

@inline(__always) private func visitNativeSlots<T>(
  _: T, _: (UInt32, UIView) -> Void
) -> Bool { false }
