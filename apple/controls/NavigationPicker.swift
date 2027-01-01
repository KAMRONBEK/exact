import UIKit

/// The options of a `select` as a page above the route that holds it.
/// The router has no entry for this page, so its stack is compared without it.
final class NavigationPicker: UITableViewController {
  private let owner: ExactContentOwnerId
  private weak var select: SceneSelect?
  fileprivate private(set) weak var page: UIViewController?
  fileprivate var hidesPageBar: Bool
  private var options: [SelectOption] = []
  /// The options under each heading, and those that stand without one.
  private var sections: [(heading: String?, rows: Range<Int>)] = []
  private var chosen: Int?
  private var placed = false
  private var decided = false

  fileprivate init(
    _ select: SceneSelect, _ node: ExactSceneNode, _ page: UIViewController, hidesPageBar: Bool
  ) {
    owner = ExactContentOwnerId(node: node.node, generation: node.generation)
    (self.select, self.page, self.hidesPageBar) = (select, page, hidesPageBar)
    super.init(style: .insetGrouped)
    navigationItem.largeTitleDisplayMode = .never
    tableView.register(UITableViewCell.self, forCellReuseIdentifier: "option")
    tableView.semanticContentAttribute = select.semanticContentAttribute
  }

  required init?(coder: NSCoder) { nil }

  /// The session, while the control that opened the list can still change.
  private var host: SessionView? {
    guard let host = select?.host, host.views[owner.node] === select,
      let snapshot = host.snapshot, let node = snapshot.node(owner.node),
      node.generation == owner.generation,
      node.flags & SceneFlag.disabled == 0
    else { return nil }
    // A tab or a sheet in front covers the control, and its list waits with it.
    if snapshot.inert(owner.node), !exact_snapshot_navigation_covered(snapshot.raw, owner.node) {
      return nil
    }
    return host
  }

  fileprivate func show(_ next: [SelectOption], _ index: Int?) {
    guard let host else { return retire() }
    title = host.snapshot?.name(owner.node)
    var parts: [(heading: String?, rows: Range<Int>)] = []
    for (row, option) in next.enumerated() {
      if row > 0, next[row - 1].group == option.group {
        parts[parts.count - 1].rows = parts[parts.count - 1].rows.lowerBound..<row + 1
      } else {
        parts.append((option.group.flatMap { host.snapshot?.name($0) }, row..<row + 1))
      }
    }
    let sameRows = parts.count == sections.count && zip(parts, sections).allSatisfy { $0 == $1 }
    let same = sameRows && index == chosen && zip(next, options).allSatisfy { $0 == $1 }
    (options, chosen, sections) = (next, index, parts)
    guard !same, isViewLoaded else { return }
    if sameRows {
      tableView.reconfigureRows(at: next.indices.compactMap(path))
    } else {
      tableView.reloadData()
    }
  }

  private func path(_ index: Int) -> IndexPath? {
    sections.firstIndex { $0.rows.contains(index) }.map {
      IndexPath(row: index - sections[$0].rows.lowerBound, section: $0)
    }
  }

  private func index(_ path: IndexPath) -> Int { sections[path.section].rows.lowerBound + path.row }

  /// Closes the list once the revision or the transition has ended, if a choice was made or
  /// its control can no longer change.
  fileprivate func retire() {
    DispatchQueue.main.async { [weak self] in
      if let self, decided || host == nil { close() }
    }
  }

  private func close() {
    guard let nav = navigationController, nav.topViewController === self else { return }
    if let change = nav.transitionCoordinator {
      change.animate(alongsideTransition: nil) { [weak self] _ in self?.retire() }
      return
    }
    let animated = shouldAnimateTransition(true, in: nav.view)
    withAnimationsEnabled(animated) { _ = nav.popViewController(animated: animated) }
    // `leaveChoices` puts the bar back only in a transition.
    if !animated, hidesPageBar { nav.setNavigationBarHidden(true, animated: false) }
  }

  override func viewIsAppearing(_ animated: Bool) {
    super.viewIsAppearing(animated)
    guard !placed, let path = chosen.flatMap(path) else { return }
    placed = true
    tableView.layoutIfNeeded()
    if tableView.indexPathsForVisibleRows?.contains(path) != true {
      tableView.scrollToRow(at: path, at: .middle, animated: false)
    }
  }

  // A gesture can bring the list back while it closes, and a covered control can change.
  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    retire()
  }

  override func viewDidDisappear(_ animated: Bool) {
    super.viewDidDisappear(animated)
    if isMovingFromParent, let select, select.window != nil {
      UIAccessibility.post(notification: .layoutChanged, argument: select)
    }
  }

  override func numberOfSections(in _: UITableView) -> Int { sections.count }

  override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
    sections[section].rows.count
  }

  override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
    sections[section].heading
  }

  override func tableView(_ table: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
    let cell = table.dequeueReusableCell(withIdentifier: "option", for: path)
    let (row, option) = (index(path), options[index(path)])
    var content = cell.defaultContentConfiguration()
    content.text = option.label
    content.secondaryText = option.line
    content.secondaryTextProperties.color = .secondaryLabel
    if option.disabled {
      content.textProperties.color = .tertiaryLabel
      content.secondaryTextProperties.color = .tertiaryLabel
    }
    cell.contentConfiguration = content
    cell.accessoryType = row == chosen ? .checkmark : .none
    cell.isAccessibilityElement = true
    cell.accessibilityLabel = [option.name ?? option.label, option.line].compactMap { $0 }
      .joined(separator: ", ")
    var traits: UIAccessibilityTraits = row == chosen ? [.button, .selected] : .button
    if option.disabled { traits.insert(.notEnabled) }
    cell.accessibilityTraits = traits
    return cell
  }

  override func tableView(_: UITableView, shouldHighlightRowAt path: IndexPath) -> Bool {
    !options[index(path)].disabled
  }

  override func tableView(_ table: UITableView, didSelectRowAt path: IndexPath) {
    table.deselectRow(at: path, animated: true)
    // The page can still be moving, and it closes only when the movement ends.
    let option = options[index(path)]
    guard !decided, navigationController?.topViewController === self, !option.disabled else {
      return
    }
    decided = true
    if index(path) != chosen { host?.deliverSelectValue(owner.node, option.value) }
    close()
  }
}

/// The route page that a control is on, unless a dialog or a popover holds it.
@MainActor private func stackPage(_ host: SessionView, _ select: SceneSelect) -> UIViewController? {
  guard let page = host.hostViewController(for: select), page.navigationController != nil,
    host.controllers.values.contains(where: { $0 === page })
  else { return nil }
  return page
}

extension SceneSelect {
  // The navigation stack is known only once the page holds the button.
  override func didMoveToWindow() {
    super.didMoveToWindow()
    let id = UInt32(tag)
    guard window != nil, let host, host.views[id] === self else { return }
    let pushing = actions(forTarget: self, forControlEvent: .primaryActionTriggered) != nil
    if pushesChoices(host, self, id) != pushing { host.syncSelectFace(id) }
  }

  // An inert ancestor blocks interaction while the button keeps its enabled appearance.
  override var isUserInteractionEnabled: Bool {
    get { super.isUserInteractionEnabled }
    set {
      super.isUserInteractionEnabled = newValue
      if !newValue { retireChoices(self) }
    }
  }

  override func didMoveToSuperview() {
    super.didMoveToSuperview()
    if superview == nil { retireChoices(self) }
  }

  @objc fileprivate func pushChoices() {
    let id = UInt32(tag)
    guard let host, let node = host.snapshot?.node(id), pushesChoices(host, self, id),
      let page = stackPage(host, self), let nav = page.navigationController,
      host.settledTop(nav) === page
    else { return }
    let hidden = nav.isNavigationBarHidden
    let picker = NavigationPicker(self, node, page, hidesPageBar: hidden)
    choices = picker
    host.syncSelectFace(id)
    let animated = shouldAnimateTransition(true, in: nav.view)
    withAnimationsEnabled(animated) {
      nav.pushViewController(picker, animated: animated)
      if hidden { nav.setNavigationBarHidden(false, animated: animated) }
    }
  }
}

@MainActor func pushesChoices(_ host: SessionView, _ select: SceneSelect, _ id: UInt32) -> Bool {
  let form: ExactSceneFormControl? = host.snapshot?.row(id, .formcontrol)
  return form.map { $0.flags & (1 << 9) != 0 } == true && stackPage(host, select) != nil
}

@MainActor func showChoices(
  _ select: SceneSelect, _ face: inout UIButton.Configuration, _ options: [SelectOption],
  _ chosen: Int?
) {
  face.image = UIImage(systemName: "chevron.forward")
  face.preferredSymbolConfigurationForImage = .init(textStyle: .footnote).applying(
    UIImage.SymbolConfiguration(weight: .semibold))
  face.imagePlacement = .trailing
  face.imagePadding = 8
  face.imageColorTransformer = .init { _ in .tertiaryLabel }
  // The value stands at the end of its row, like that of a link.
  if select.contentHorizontalAlignment == .leading { select.contentHorizontalAlignment = .trailing }
  select.addTarget(select, action: #selector(SceneSelect.pushChoices), for: .primaryActionTriggered)
  (select.choices as? NavigationPicker)?.show(options, chosen)
}

@MainActor func retireChoices(_ select: SceneSelect) {
  (select.choices as? NavigationPicker)?.retire()
}

@MainActor func routePage(_ page: UIViewController?) -> UIViewController? {
  (page as? NavigationPicker).map(\.page) ?? page
}

@MainActor func withChoices(_ stack: [UIViewController], on nav: UINavigationController?)
  -> [UIViewController]
{
  guard let picker = nav?.topViewController as? NavigationPicker, picker.page === stack.last else {
    return stack
  }
  return stack + [picker]
}

@MainActor func hidesBar(_ nav: UINavigationController, _ hidden: Bool) -> Bool {
  guard let picker = nav.topViewController as? NavigationPicker else { return hidden }
  picker.hidesPageBar = hidden
  return false
}

/// Puts back the bar of the page below, and the list's own when the swipe is cancelled.
@MainActor func leaveChoices(_ nav: UINavigationController, _ page: UIViewController) {
  guard let change = nav.transitionCoordinator,
    let picker = change.viewController(forKey: .from) as? NavigationPicker
  else { return }
  if page === picker.page, picker.hidesPageBar {
    nav.setNavigationBarHidden(true, animated: change.isAnimated)
  }
  change.animate(alongsideTransition: nil) { [weak nav, weak picker] context in
    // The context is valid only during this callback.
    guard context.isCancelled else { return }
    // UIKit finishes restoring its bar after the completion callbacks return.
    DispatchQueue.main.async {
      guard let nav, let picker, nav.topViewController === picker else { return }
      nav.setNavigationBarHidden(false, animated: false)
      nav.setToolbarHidden(true, animated: false)
    }
  }
}
