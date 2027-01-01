import ObjectiveC
import UIKit

@inline(__always) private func searchTokensBound<T>(_: T) -> Bool { false }
@inline(__always) private func searchQueryRange<T>(_: T, _ range: NSRange) -> NSRange { range }

// A sidebar clear can produce a cancel callback before the empty edit.
// Let UIKit decide the clear and forward every other field delegate call.
final class SearchClear: NSObject, UISearchTextFieldDelegate {
  weak var original: UITextFieldDelegate?
  var pending = false

  @MainActor func textFieldShouldClear(_ field: UITextField) -> Bool {
    pending = false
    guard let host = searchFieldOwner(field), host.textInputPermitsEdit(field),
      original?.textFieldShouldClear?(field) != false, field.delegate === self,
      searchFieldOwner(field) === host
    else { return false }
    pending = field.hasText
    return true
  }

  override func responds(to selector: Selector!) -> Bool {
    super.responds(to: selector) || original?.responds(to: selector) == true
  }

  override func forwardingTarget(for selector: Selector!) -> Any? {
    original?.responds(to: selector) == true ? original : super.forwardingTarget(for: selector)
  }
}

@MainActor
final class SearchEvents: NSObject, UISearchBarDelegate, UISearchControllerDelegate {
  weak var host: SessionView?
  var id: UInt32 = 0
  var generation: UInt32 = 0

  var disabledObservation: NSKeyValueObservation?
  weak var editor: UISearchTextField?
  private weak var bar: UISearchBar?
  private var fittedLine: (font: UIFont, resize: NSKeyValueObservation)?

  var nativeTraits: (keyboard: UIKeyboardType, correction: UITextAutocorrectionType)?
  fileprivate var origin: SearchListOrigin?
  private var cancellation: UInt64 = 0
  private var cancelled = false
  fileprivate var opened = false
  private let clear = SearchClear()
  // Keep an unbound draft in case UIKit clears the field before a cancelled dismissal.
  private var draft: String?

  // Removing a mark can commit a draft without a search bar text change.
  private var composition: CFRunLoopObserver?

  private func setHeight(
    _ height: CGFloat, on field: UISearchTextField, from base: NSParagraphStyle
  ) {
    let style = base.mutableCopy() as! NSMutableParagraphStyle
    style.minimumLineHeight = height
    setFieldParagraph(field as UITextField, style)
  }

  func fitLine(resized: Bool = false) {
    guard let bar, let field = editor, field === bar.searchTextField,
      field.markedTextRange == nil, let font = field.font
    else { return }
    let empty = !field.hasText
    let ink = field.fieldInk(font, empty: empty)
    // UIKit keeps the hint's paragraph even when a query has cleared fittedLine.
    if empty && ink.height == 0 { fitHint(field, height: 0, shift: 0) }
    guard ink.height > 0 || fittedLine != nil else { return }
    let height = empty ? 0 : ink.height
    let base = field.defaultTextAttributes[.paragraphStyle] as? NSParagraphStyle ?? .default
    // UIKit rewrites token attachments as plain characters when the paragraph changes.
    // Position the query before putting the tokens and their selection back.
    let changed = height != base.minimumLineHeight
    let tokens = changed && searchTokensBound(field as UITextField) ? field.tokens : []
    let selection = tokens.isEmpty ? nil : field.selectedTextRange
    if !tokens.isEmpty { field.tokens = [] }
    defer {
      if !tokens.isEmpty {
        field.tokens = tokens
        field.selectedTextRange = selection
      }
    }
    if changed {
      setHeight(height, on: field, from: base)
    } else if !resized && height > 0 && fittedLine?.font == font
      && field.contentVerticalAlignment == .fill
    {
      return
    }
    guard ink.height > 0 else {
      fittedLine = nil
      field.contentVerticalAlignment = .center
      bar.searchTextPositionAdjustment.vertical = 0
      return
    }
    if fittedLine?.font != font {
      let resize = field.layer.observe(\.bounds, options: [.old, .new]) {
        [weak self] _, change in
        guard change.oldValue?.height != change.newValue?.height else { return }
        MainActor.assumeIsolated { self?.fitLine(resized: true) }
      }
      fittedLine = (font, resize)
    }

    // Fill gives the query the full editor to scroll in. The compact toolbar also clips
    // the hint. Align the empty caret lower so we can move the hint's drawing area up.
    let shift = ceil(ink.height - font.lineHeight)
    let compact = field.bounds.height < font.lineHeight + 2 * shift
    var delta: CGFloat = 0
    if field.contentVerticalAlignment != .center { field.contentVerticalAlignment = .center }
    if !empty || compact {
      let origin = field.caretRect(for: field.endOfDocument).minY
      field.contentVerticalAlignment = empty ? .bottom : .fill
      delta = origin - field.caretRect(for: field.endOfDocument).minY
    }
    let offset = delta - field.lineRise(height, font)
    if bar.searchTextPositionAdjustment.vertical != offset {
      bar.searchTextPositionAdjustment.vertical = offset
    }

    if empty {
      // UIKit centers the hint independently. Balance the space above and below its baseline.
      fitHint(field, height: font.lineHeight + 2 * (shift - delta), shift: shift)
    }
  }

  private func fitHint(_ field: UISearchTextField, height: CGFloat, shift: CGFloat) {
    guard let hint = field.attributedPlaceholder, hint.length > 0 else { return }
    if height == 0,
      let style = hint.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle,
      style.minimumLineHeight == 0,
      (hint.attribute(.baselineOffset, at: 0, effectiveRange: nil) as? CGFloat ?? 0) == 0
    {
      return
    }
    let line = NSMutableParagraphStyle()
    line.minimumLineHeight = height
    line.alignment = field.textAlignment
    line.lineBreakMode = .byTruncatingTail
    let next = NSMutableAttributedString(attributedString: hint)
    next.addAttributes(
      [.paragraphStyle: line, .baselineOffset: shift],
      range: NSRange(location: 0, length: hint.length))
    if next != hint { field.attributedPlaceholder = next }
  }

  private func observeCommit(_ bar: UISearchBar) {
    guard composition == nil, bar.searchTextField.markedTextRange != nil else { return }
    composition = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0
    ) { [weak self, weak bar] observer, _ in
      if let self, let bar, let host = self.current(bar) {
        let field = bar.searchTextField
        guard field.markedTextRange == nil else { return }
        host.settleFieldLength(field)
        self.fitLine()
        if host.fieldValues[self.id] == nil && !self.cancelled { self.draft = field.text }
        host.textInputDidChangeSelection(field)
      }
      CFRunLoopObserverInvalidate(observer)
      self?.composition = nil
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), composition, .commonModes)
  }

  deinit { composition.map(CFRunLoopObserverInvalidate) }

  static let key = unsafeBitCast(SearchEvents.self, to: UnsafeRawPointer.self)

  func unbindEditor() {
    if let editor, let host {
      retireSearchTokens(editor)
      retireSuggestions(host, editor)
      host.forgetMarkedRange(editor)
    }
    if fittedLine != nil {
      fittedLine = nil
      bar?.searchTextPositionAdjustment.vertical = 0
      // UIKit can return this editor when search moves back from the toolbar.
      editor?.contentVerticalAlignment = .center
      if let editor, editor.markedTextRange == nil,
        let base = editor.defaultTextAttributes[.paragraphStyle] as? NSParagraphStyle,
        base.minimumLineHeight != 0
      {
        setHeight(0, on: editor, from: base)
      }
    }
    bar = nil
    disabledObservation = nil
    if let editor, editor.delegate === clear { editor.delegate = clear.original }
    clear.pending = false
    clear.original = nil
  }

  func bind(
    _ next: UISearchTextField, _ host: SessionView, _ scene: Snapshot, in bar: UISearchBar? = nil
  ) {
    let delegate = next.delegate === clear ? clear.original : next.delegate
    unbindEditor()
    self.bar = bar
    clear.original = delegate
    next.delegate = clear
    editor = next
    nativeTraits = (next.keyboardType, next.autocorrectionType)
    host.views[id] = next
    next.tag = Int(id)
    watchSuggestions(host, next)
    next.accessibilityIdentifier = host.testIdentifier(id)
    next.accessibilityLabel = scene.name(id)
    objc_setAssociatedObject(next, Self.key, self, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  func current(_ bar: UISearchBar) -> SessionView? {
    guard let host, let scene = host.snapshot, let node = scene.node(id),
      node.generation == generation, let editor, host.views[id] === editor,
      let _: ExactSceneChromeItem = scene.row(id, .chromeitem)
    else { return nil }
    // UIKit can replace its editor when search expands out of the toolbar.
    let next = bar.searchTextField
    if editor !== next {
      if editor.markedTextRange == nil, next.markedTextRange == nil, next.text?.isEmpty != false {
        next.text = editor.text
      }
      bind(next, host, scene, in: bar)
      syncSearchControls(host, bar, scene)
      applySearchGate(next, scene, node)
      host.fieldFace(id)
      hatchFace(host, id, replacing: editor)
    }
    return host
  }

  func searchBarShouldBeginEditing(_ bar: UISearchBar) -> Bool {
    guard let host = current(bar), host.textInputPermitsEdit(bar.searchTextField) else {
      return false
    }
    let begin =
      (host as UITextFieldDelegate).textFieldShouldBeginEditing?(bar.searchTextField) ?? true
    origin = begin ? headerSearchOrigin(host, id) : nil
    return begin
  }

  func searchBarTextDidBeginEditing(_ bar: UISearchBar) {
    clear.pending = false
    cancelled = false
    cancellation &+= 1
    current(bar)?.textInputDidBegin(bar.searchTextField)
  }

  func searchBarTextDidEndEditing(_ bar: UISearchBar) {
    origin = nil
    current(bar)?.textInputDidEnd(bar.searchTextField)
  }

  func searchBar(_ bar: UISearchBar, shouldChangeTextIn range: NSRange, replacementText: String)
    -> Bool
  {
    guard let host = current(bar) else { return false }
    let field = bar.searchTextField
    let query = searchQueryRange(field, range)
    return host.textInputPermitsEdit(field, replacing: (query, replacementText))
  }

  func searchBar(_ bar: UISearchBar, textDidChange _: String) {
    origin = nil
    guard !cancelled, let host = current(bar) else { return }
    clear.pending = false
    fitLine()
    host.edit(bar.searchTextField)
    if host.fieldValues[id] == nil, bar.searchTextField.markedTextRange == nil { draft = bar.text }
    observeCommit(bar)
    revealSearchResults(host, bar)
  }

  func searchBarCancelButtonClicked(_ bar: UISearchBar) {
    guard current(bar) != nil else { return }
    cancelled = !clear.pending
    clear.pending = false
  }

  func willPresentSearchController(_ controller: UISearchController) {
    if #available(iOS 16.0, *), controller.scopeBarActivation == .manual {
      controller.scopeBarActivation = .onTextEntry
    }
  }

  func didPresentSearchController(_ controller: UISearchController) {
    guard let host = current(controller.searchBar) else { return }
    layoutSearchPanes(host)
    report(true, host)
  }

  fileprivate func report(_ open: Bool, _ host: SessionView) {
    guard opened != open, let target = host.snapshot?.nativeTarget(id) else { return }
    opened = open
    host.nativeInput(target, .toggle, value: open ? "closed,open" : "open,closed")
  }

  /// UIKit does not dismiss a controller that another one replaces.
  fileprivate func replaces(_ previous: SearchEvents?, in controller: UISearchController) {
    guard let previous, previous.opened, previous.generation == generation else { return }
    opened = true
    DispatchQueue.main.async { [weak self, weak controller] in
      guard let self, let controller, !controller.isActive,
        let host = self.current(controller.searchBar)
      else { return }
      self.report(false, host)
    }
  }

  /// Ends the search as Cancel does.
  func close(_ controller: UISearchController) {
    guard current(controller.searchBar) != nil, controller.isActive else { return }
    clear.pending = false
    cancelled = true
    controller.isActive = false
  }

  func didDismissSearchController(_ controller: UISearchController) {
    let bar = controller.searchBar
    // UIKit would show the scopes of a closed search when its query changes.
    if #available(iOS 16.0, *), controller.scopeBarActivation == .onTextEntry {
      controller.scopeBarActivation = .manual
      bar.showsScopeBar = false
    }
    guard let host = current(bar) else { return }
    defer {
      DispatchQueue.main.async { [weak self, weak host] in
        guard let self, let host,
          let row: ExactSceneChromeItem = host.snapshot?.row(self.id, .chromeitem),
          let visit = host.entryByNode[row.route]?.visit,
          let controller = host.controllers[visit]
        else { return }
        placeSearch(controller, row)
      }
    }
    clear.pending = false
    layoutSearchPanes(host)
    if let value = host.fieldValues[id] ?? draft, bar.searchTextField.markedTextRange == nil {
      bar.text = value
      fitLine()
    }
    guard cancelled else { return report(false, host) }
    cancelled = false
    guard host.textInputPermitsEdit(bar.searchTextField),
      let target = host.snapshot?.nativeTarget(id)
    else { return report(false, host) }
    cancellation &+= 1
    let request = cancellation
    guard host.nativeInput(target, .requestclose, request: request) else {
      return report(false, host)
    }
    DispatchQueue.main.async { [weak self, weak bar] in
      guard let self, self.cancellation == request, let bar, let host = self.current(bar)
      else { return }
      // The handler of the report can disable the field, which would keep its query.
      defer { self.report(false, host) }
      guard let session = host.session else { return }
      var answer = ExactSceneNativeDecision()
      guard exact_session_native_decision(session, &answer), answer.request == request,
        answer.node == self.id, answer.generation == self.generation
      else { return }
      if answer.allowed != 0, host.textInputPermitsEdit(bar.searchTextField) {
        self.draft = nil
        bar.text = ""
        self.fitLine()
        host.edit(bar.searchTextField)
      }
    }
  }

  func searchBarSearchButtonClicked(_ bar: UISearchBar) {
    guard let host = current(bar) else { return }
    observeCommit(bar)
    _ = (host as UITextFieldDelegate).textFieldShouldReturn?(bar.searchTextField)
  }
}

#if SCROLL && VIEWPORT
  @MainActor
  func takeSearchOrigin(_ host: SessionView, _ id: UInt32, _ scroll: UIScrollView) -> CGFloat? {
    guard let route = host.scrollInsets.routes[id] ?? nil, let entry = host.entryByNode[route],
      let search = host.controllers[entry.visit]?.navigationItem.searchController as? HeaderSearch,
      let origin = search.events.origin, origin.scroll === scroll
    else { return nil }
    search.events.origin = nil
    return origin.size == scroll.contentSize ? origin.y : nil
  }

  @MainActor
  private func headerSearchOrigin(_ host: SessionView, _ id: UInt32) -> SearchListOrigin? {
    guard let item: ExactSceneChromeItem = host.snapshot?.row(id, .chromeitem),
      let port = host.chrome(item.route)?.scroll, port != 0,
      let scroll = host.views[port] as? UIScrollView
    else { return nil }
    return SearchListOrigin(scroll)
  }
#else
  private typealias SearchListOrigin = Never
  @inline(__always) private func headerSearchOrigin(
    _ host: SessionView, _ id: UInt32
  ) -> SearchListOrigin? { nil }
#endif

/// Holds the place of the search bar among a page's toolbar items, where UIKit draws it there: on an
/// iPhone with iOS 26 or later, outside a tab's stack. Elsewhere the navigation bar shows the search.
@MainActor
func searchToolbarItem(_ item: UINavigationItem) -> UIBarButtonItem? {
  if #available(iOS 26.0, *), UIDevice.current.userInterfaceIdiom == .phone,
    item.searchBarPlacementAllowsToolbarIntegration
  {
    return item.searchBarPlacementBarButtonItem
  }
  return nil
}

/// Gives a closed search the place its field asks for. UIKit would drop the text and the Cancel
/// button of an open one.
@MainActor
private func placeSearch(_ controller: UIViewController, _ row: ExactSceneChromeItem) {
  let item = controller.navigationItem
  let search = item.searchController as? HeaderSearch
  guard search?.isActive != true else { return }
  search?.applyBarVisibility(row.flags)
  guard #available(iOS 16.0, *) else { return }
  let placement: UINavigationItem.SearchBarPlacement
  if #available(iOS 26.0, *), row.flags & (1 << 28) != 0 {
    placement = .integratedButton
  } else {
    placement = row.flags & (1 << 16) != 0 ? .stacked : .automatic
  }
  guard item.preferredSearchBarPlacement != placement else { return }
  item.preferredSearchBarPlacement = placement
  // UIKit moves a search out of the toolbar, or back, only when this setting changes.
  if #available(iOS 26.0, *), let search, item.searchBarPlacementAllowsToolbarIntegration {
    item.searchBarPlacementAllowsToolbarIntegration = false
    item.searchBarPlacementAllowsToolbarIntegration = true
    DispatchQueue.main.async { [weak controller, weak search] in
      // The toolbar makes an editor of its own when it lays out the search.
      controller?.navigationController?.view.layoutIfNeeded()
      if let search { _ = search.events.current(search.searchBar) }
    }
  }
}

@MainActor
private final class HeaderSearch: UISearchController {
  let events = SearchEvents()

  func applyBarVisibility(_ flags: UInt32) {
    let hides = flags & (1 << 27) == 0
    if hidesNavigationBarDuringPresentation != hides {
      hidesNavigationBarDuringPresentation = hides
    }
  }
}

// A search bar can exchange its editor when the sidebar moves. Restore
// that editor's own traits when an authored override goes away.
@MainActor
func searchKeyboardDefaults(
  _ field: UITextField, _ keyboard: inout UIKeyboardType,
  _ correction: inout UITextAutocorrectionType
) {
  guard field is UISearchTextField,
    let owner = objc_getAssociatedObject(field, SearchEvents.key) as? SearchEvents,
    owner.editor === field, let native = owner.nativeTraits,
    let item: ExactSceneChromeItem = owner.host?.snapshot?.row(owner.id, .chromeitem)
  else { return }
  if item.flags & 8 == 0 { keyboard = native.keyboard }
  if item.flags & 16 == 0 && correction == .default { correction = native.correction }
}

// A search field placed outside the navigation bar needs its own accessibility entry.
@MainActor
func floatingSearchEditor(_ nav: UINavigationController) -> UIView? {
  guard let search = nav.topViewController?.navigationItem.searchController as? HeaderSearch,
    let editor = search.events.editor, let root = nav.viewIfLoaded,
    searchFieldOwner(editor) != nil
  else { return nil }
  for view in sequence(first: editor as UIView, next: \.superview) {
    guard view !== nav.navigationBar, !view.isHidden, !view.accessibilityElementsHidden,
      view.alpha > 0.01
    else { return nil }
    if view === root { return editor }
  }
  return nil
}

@MainActor
func nativeSearchField(_ view: UIView?) -> Bool {
  guard let field = view as? UISearchTextField else { return false }
  return objc_getAssociatedObject(field, SearchEvents.key) != nil
}

@MainActor
func searchFieldOwner(_ field: UITextField) -> SessionView? {
  guard field is UISearchTextField,
    let owner = objc_getAssociatedObject(field, SearchEvents.key) as? SearchEvents,
    owner.editor === field, let host = owner.host, host.views[owner.id] === field
  else { return nil }
  return host
}

@MainActor
func fitSearchLine(_ input: TextInputView) {
  guard let field = input as? UISearchTextField,
    let events = objc_getAssociatedObject(field, SearchEvents.key) as? SearchEvents,
    events.editor === field
  else { return }
  events.fitLine()
}

// Moving the navigation controller can end editing without closing search.
// Give UIKit the first chance to retain its responder and marked text.
@MainActor
func preserveSidebarEdit(_ primary: UINavigationController) {
  guard let search = primary.topViewController?.navigationItem.searchController as? HeaderSearch,
    search.isActive, let field = search.events.editor, field.isFirstResponder,
    let window = field.window, window.isKeyWindow,
    window.windowScene?.activationState != .background,
    let host = searchFieldOwner(field)
  else { return }
  let text = field.text
  // UIKit can replace the toolbar field. Positions belong to their original input.
  let selection = field.markedTextRange == nil ? field.textInputSelection : nil
  DispatchQueue.main.async {
    [weak primary, weak search, weak host, weak window, weak prior = field] in
    guard let window, window.isKeyWindow, !window.isHidden,
      window.windowScene?.activationState != .background,
      let search, search.isActive,
      primary?.topViewController?.navigationItem.searchController === search,
      let host, search.events.current(search.searchBar) === host, let field = search.events.editor,
      field.window === window, field.text == text, host.textInputPermitsEdit(field)
    else { return }
    // On expansion UIKit can focus a replacement with the caret at the end.
    // Leave a surviving field or a new selection alone.
    if field.isFirstResponder {
      guard field !== prior, let caret = field.selectedTextRange, caret.isEmpty,
        field.compare(caret.start, to: field.endOfDocument) == .orderedSame
      else { return }
    } else {
      guard KeyboardHost.firstResponder(in: window) == nil, field.becomeFirstResponder() else {
        return
      }
    }
    if let selection, field.markedTextRange == nil, field.text == text,
      let range = field.textInputRange(selection)
    {
      field.selectedTextRange = range
    }
  }
}

/// Ends the open search of the field `id`. Returns whether `id` is a field.
@MainActor
func closeHeaderSearch(_ host: SessionView, _ id: UInt32) -> Bool {
  for controller in host.controllers.values {
    guard let search = controller.navigationItem.searchController as? HeaderSearch,
      search.events.id == id
    else { continue }
    search.events.close(search)
  }
  return host.snapshot?.node(id)?.kind == SceneKind.field.rawValue
}

// A sidebar update can enable the editor again after a tap or sheet dismissal.
@MainActor
private func preserveDisabledSearch(_ view: UIView, _ disabled: Bool) {
  guard let events = objc_getAssociatedObject(view, SearchEvents.key) as? SearchEvents,
    let field = events.editor, field === view
  else { return }
  if !disabled {
    events.disabledObservation = nil
  } else if events.disabledObservation == nil {
    events.disabledObservation = field.observe(\.isEnabled) { editor, _ in
      MainActor.assumeIsolated {
        if editor.isEnabled { editor.isEnabled = false }
      }
    }
  }
}

@MainActor
func applySearchGate(_ view: UIView, _ scene: Snapshot, _ node: ExactSceneNode) {
  let disabled = node.flags & SceneFlag.disabled != 0
  let exposed =
    disabled
    ? exact_snapshot_native_chrome_control_exposed(scene.raw, node.node)
    : scene.acceptsTarget(node.node, generation: node.generation)
  preserveDisabledSearch(view, disabled)
  (view as? UIControl)?.isEnabled = exposed && !disabled && node.flags & SceneFlag.editable != 0
  view.accessibilityElementsHidden = !exposed
}

@MainActor
func prepareHeaderSearch(
  _ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ changed: Bool,
  _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32]
) {
  guard
    changed || revision.header.whole != 0 || !revision.chrome.isEmpty
      || replacedSearchRoot(host, scene) || searchControlUpdate(scene, touched, gates)
      || revision.removals.contains(where: { $0.table == SceneTable.chrome.rawValue })
  else { return }
  defer { bindSearchPanes(host, scene, &geometry) }
  for entry in scene.entries {
    guard let controller = host.controllers[entry.visit] else { continue }
    let item = controller.navigationItem
    let old = item.searchController as? HeaderSearch
    let chrome: ExactSceneChrome? = scene.row(entry.node, .chrome)
    var field: ExactSceneNode?
    var fieldFlags: UInt32 = 0
    if let chrome, chrome.bar != 2 {
      let bars = [chrome.header, bottomToolbar(entry.node, chrome, in: scene) ?? 0]
        .filter { $0 != 0 }
      for id in scene.subtree(bars) {
        guard let node = scene.node(id), node.kind == SceneKind.field.rawValue,
          let row: ExactSceneChromeItem = scene.row(id, .chromeitem),
          row.route == entry.node, row.flags & (1 << 18) == 0, bars.contains(row.header)
        else { continue }
        let hides = row.flags & (1 << 8) == 0
        if item.hidesSearchBarWhenScrolling != hides {
          item.hidesSearchBarWhenScrolling = hides
        }
        placeSearch(controller, row)
        field = node
        fieldFlags = row.flags
        break
      }
    }
    let previous = field.flatMap { host.views[$0.node] }.flatMap {
      objc_getAssociatedObject($0, SearchEvents.key) as? SearchEvents
    }
    if let old {
      let id = old.events.id
      if id == field?.node && old.events.generation == field?.generation,
        old.events.current(old.searchBar) != nil
      {
        // The header stays covered by native chrome while its route moves
        // behind a detail or becomes interactive again in a separate column.
        old.events.syncSearchControls(host, old.searchBar, scene)
        if changed { gates.insert(id) }
        continue
      }
      if field == nil, scene.node(id)?.generation == old.events.generation {
        // The engine takes events for this scene once it is applied.
        DispatchQueue.main.async { [weak host, events = old.events] in
          if let host { events.report(false, host) }
        }
      }
      old.events.unbindEditor()
      old.events.host = nil
      old.isActive = false
      item.searchController = nil
      if let editor = old.events.editor, host.views[id] === editor {
        host.remove(id)
        if scene.node(id) != nil {
          touched.insert(id)
          gates.insert(id)
          geometry.append(id)
        }
      }
    }
    guard let node = field else { continue }
    let id = node.node
    let search = HeaderSearch(searchResultsController: nil)
    search.obscuresBackgroundDuringPresentation = false
    search.applyBarVisibility(fieldFlags)
    search.events.host = host
    search.events.id = id
    search.events.generation = node.generation
    search.searchBar.delegate = search.events
    search.delegate = search.events
    controller.definesPresentationContext = true
    #if NATIVE_HINTS
      // A tab stack can receive its item before the tab bar attaches.
      // UIKit can then place search in a toolbar that never appears.
      if #available(iOS 26.0, *), entry.presented_stack != 0, entry.column == 0,
        entry.modal_group == 0
      {
        item.searchBarPlacementAllowsToolbarIntegration = false
      }
    #endif
    item.searchController = search
    let editor = search.searchBar.searchTextField
    if host.views[id] != nil { host.remove(id) }
    search.events.bind(editor, host, scene, in: search.searchBar)
    search.events.replaces(previous, in: search)
    search.events.syncSearchControls(host, search.searchBar, scene)
    // The initial toolbar placement can finish after this scene application.
    let route = entry.node
    DispatchQueue.main.async { [weak controller, weak search] in
      guard let search, let host = search.events.current(search.searchBar),
        let controller, let nav = controller.navigationController,
        nav.topViewController === controller, !nav.isNavigationBarHidden,
        controller.navigationItem.searchController === search, !search.isActive,
        let chrome: ExactSceneChrome = host.snapshot?.row(route, .chrome),
        chrome.title_mode == 1, chrome.scroll != 0,
        let scroll = host.views[chrome.scroll] as? UIScrollView,
        !scroll.isTracking, !scroll.isDecelerating,
        abs(scroll.contentOffset.y + scroll.adjustedContentInset.top) < 0.5
      else { return }
      // UIKit can retain the previous inline title until a pull crosses the
      // top edge. Recompute the resting offset after the bar expands.
      UIView.performWithoutAnimation {
        scroll.contentOffset.y = -scroll.adjustedContentInset.top - nav.navigationBar.frame.height
        nav.navigationBar.setNeedsLayout()
        nav.view.setNeedsLayout()
        nav.navigationBar.layoutIfNeeded()
        nav.view.layoutIfNeeded()
        scroll.contentOffset.y = -scroll.adjustedContentInset.top
      }
    }
    touched.insert(id)
    gates.insert(id)
  }
}

@inline(__always) private func hatchFace<T: UIView>(_: T, _: UInt32, replacing _: UIView? = nil) {}

@MainActor
func restoreSearchEditorAfterHatchEnd(
  _ host: SessionView, _ id: UInt32, _ editor: UISearchTextField
) {
  guard let scene = host.snapshot, let node = scene.node(id), host.views[id] === editor else {
    return
  }
  editor.accessibilityLabel = scene.name(id)
  editor.accessibilityIdentifier = host.testIdentifier(id)
  applySearchGate(editor, scene, node)
  #if ACCESSIBILITY
    if host.accessPathHidden(id, in: scene, covered: nil) {
      editor.accessibilityElementsHidden = true
    }
  #endif
  host.fieldFace(id)
}

@inline(__always) private func watchSuggestions<T>(_: T, _: UITextField) {}

@inline(__always) private func retireSearchTokens<T>(_: T) {}
@inline(__always) private func retireSuggestions<T>(_: T, _: UITextField) {}

@MainActor func completeSearchSuggestion(_ field: UITextField) -> Bool {
  guard let events = objc_getAssociatedObject(field, SearchEvents.key) as? SearchEvents,
    let bar = sequence(first: field as UIView, next: \.superview).first(where: { $0 is UISearchBar }
    ) as? UISearchBar
  else { return false }
  events.searchBar(bar, textDidChange: field.text ?? "")
  return true
}
