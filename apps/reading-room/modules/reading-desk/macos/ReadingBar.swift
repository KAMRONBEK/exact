import AppKit
import WebKit

final class ReadingBar: NSView {
  enum Action {
    case new, close
    case select(Int)
    case navigate(String)
    case zoom(Double)
    case find(String)
  }
  static let limit = 4
  var send: ((Action) -> Void)?
  private let tabs = NSSegmentedControl()
  private let address = NSTextField(labelWithString: "")
  private let search = NSSearchField()
  private let add = NSButton()
  private let close = NSButton()
  private let back = NSButton()
  private let forward = NSButton()
  private let reload = NSButton()
  private var loading = false

  override init(frame: NSRect) {
    super.init(frame: frame)
    tabs.target = self
    tabs.action = #selector(selectTab)
    tabs.trackingMode = .selectOne
    tabs.segmentDistribution = .fillEqually
    address.lineBreakMode = .byTruncatingMiddle
    address.font = .systemFont(ofSize: 12)
    address.textColor = .secondaryLabelColor
    search.placeholderString = "Find"
    search.target = self
    search.action = #selector(findText)
    search.sendsWholeSearchString = true
    for view in [tabs, address, search] as [NSView] { addSubview(view) }
    for (button, symbol, name) in [
      (add, "plus", "New tab"), (close, "xmark", "Close tab"),
      (back, "chevron.left", "Back"), (forward, "chevron.right", "Forward"),
      (reload, "arrow.clockwise", "Reload"),
    ] {
      button.bezelStyle = .toolbar
      button.imagePosition = .imageOnly
      button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: name)
      button.toolTip = name
      button.target = self
      button.action = #selector(press)
      addSubview(button)
    }
  }

  required init?(coder: NSCoder) { nil }

  override func layout() {
    super.layout()
    let width = bounds.width
    tabs.frame = NSRect(x: 6, y: 37, width: max(0, width - 74), height: 28)
    add.frame = NSRect(x: width - 64, y: 37, width: 28, height: 28)
    close.frame = NSRect(x: width - 34, y: 37, width: 28, height: 28)
    for (i, item) in [back, forward, reload].enumerated() {
      item.frame = NSRect(x: 4 + i * 29, y: 5, width: 28, height: 28)
    }
    search.frame = NSRect(x: width - 116, y: 8, width: 108, height: 22)
    address.frame = NSRect(x: 96, y: 10, width: max(0, width - 220), height: 18)
  }

  func updateTitle(_ page: WKWebView, at index: Int) {
    let title = page.title ?? ""
    let fallback = page.isLoading ? "Loading…" : (page.url?.host ?? "Article")
    tabs.setLabel(title.isEmpty ? fallback : title, forSegment: index)
  }

  func update(pages: [WKWebView], selected: Int) -> String {
    let page = pages[selected]
    tabs.segmentCount = pages.count
    for (i, item) in pages.enumerated() { updateTitle(item, at: i) }
    tabs.selectedSegment = selected
    add.isEnabled = pages.count < Self.limit
    close.isEnabled = pages.count > 1
    address.stringValue = page.url?.absoluteString ?? ""
    address.toolTip = address.stringValue
    back.isEnabled = page.canGoBack
    forward.isEnabled = page.canGoForward
    loading = page.isLoading
    reload.toolTip = loading ? "Stop" : "Reload"
    reload.image = NSImage(
      systemSymbolName: loading ? "xmark" : "arrow.clockwise",
      accessibilityDescription: reload.toolTip)
    return tabs.label(forSegment: selected) ?? "Article"
  }

  @objc private func selectTab() { send?(.select(tabs.selectedSegment)) }
  @objc private func findText() { send?(.find(search.stringValue)) }

  @objc private func press(_ sender: NSButton) {
    switch sender {
    case add: send?(.new)
    case close: send?(.close)
    case back: send?(.navigate("back"))
    case forward: send?(.navigate("forward"))
    default: send?(.navigate(loading ? "stop" : "reload"))
    }
  }

  func shortcut(_ key: String) -> Bool {
    switch key {
    case "r": send?(.navigate("reload"))
    case "[": send?(.navigate("back"))
    case "]": send?(.navigate("forward"))
    case "t": send?(.new)
    case "w" where close.isEnabled: send?(.close)
    case "f": search.selectText(nil)
    case "=": send?(.zoom(0.25))
    case "-": send?(.zoom(-0.25))
    case "0": send?(.zoom(0))
    default:
      guard let i = Int(key), (1...tabs.segmentCount).contains(i) else { return false }
      send?(.select(i - 1))
    }
    return true
  }
}
