import AppKit

@MainActor
final class MacTimePicker: NSButton, NSPopoverDelegate {
  private(set) var nodeId: UInt32 = 0
  private var generation: UInt32 = 0
  private weak var host: SessionView?
  private var value: PickerValue?
  private var edit: (panel: NSPopover, field: NSDatePicker, done: NSButton)?

  func resetForRecycle(newId: UInt32) {
    close()
    host = nil
    nodeId = newId
  }

  override func viewWillMove(toWindow newWindow: NSWindow?) {
    if newWindow !== window { close() }
    super.viewWillMove(toWindow: newWindow)
  }

  override func viewDidHide() {
    super.viewDidHide()
    close()
  }

  func configure(
    _ view: SessionView, _ id: UInt32, _ snapshot: Snapshot, _ disabled: Bool, _ label: String,
    _ testId: String?
  ) {
    guard let node = snapshot.node(id) else { return }
    let time = PickerValue(
      isTime: true, text: snapshot.text(id), bounds: snapshot.row(id, .formcontrol))
    if host !== view || id != nodeId || generation != node.generation || disabled || value != time {
      close()
    }
    if host == nil {
      target = self
      action = #selector(openTime)
      bezelStyle = .rounded
    }
    host = view
    nodeId = id
    generation = node.generation
    value = time
    isEnabled = !disabled && !time.emptyRange
    let caption = time.timeTitle
    title = caption ?? ""
    image = time.valid ? nil : NSImage(systemSymbolName: "clock", accessibilityDescription: nil)
    imagePosition = time.valid ? .noImage : .imageOnly
    setAccessibilityLabel(label)
    setAccessibilityIdentifier(testId ?? "")
    cell?.setAccessibilityLabel(label)
    cell?.setAccessibilityIdentifier(testId ?? "")
    cell?.setAccessibilityValue(caption)
  }

  private var activeHost: SessionView? {
    guard isEnabled, window != nil, !isHiddenOrHasHiddenAncestor, let host,
      host.views[nodeId] === self,
      let snapshot = host.snapshot, !snapshot.inert(nodeId),
      snapshot.acceptsTarget(nodeId, generation: generation)
    else { return nil }
    return host
  }

  @objc private func openTime() {
    guard edit == nil, activeHost != nil, let value else { return }
    let field = NSDatePicker()
    field.datePickerStyle = .textFieldAndStepper
    field.datePickerElements = .hourMinute
    field.calendar = value.calendar
    field.timeZone = value.calendar.timeZone
    field.minDate = value.lower
    field.maxDate = value.upper
    field.dateValue = value.chosen
    field.setAccessibilityLabel(accessibilityLabel())

    let panel = NSPopover()
    let cancel = NSButton(
      title: String(localized: "Cancel"), target: panel,
      action: #selector(NSPopover.performClose(_:)))
    cancel.keyEquivalent = "\u{1b}"
    let done = NSButton(title: String(localized: "Done"), target: self, action: #selector(accept))
    done.keyEquivalent = "\r"
    let content = NSStackView(views: [field, NSStackView(views: [cancel, done])])
    content.orientation = .vertical
    content.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
    content.setFrameSize(content.fittingSize)
    let page = NSViewController()
    page.view = content
    panel.contentViewController = page
    panel.behavior = .transient
    panel.delegate = self
    panel.show(relativeTo: bounds, of: self, preferredEdge: .maxY)
    if panel.isShown { edit = (panel, field, done) }
  }

  @objc private func accept(_ sender: NSButton) {
    guard let edit, sender === edit.done, edit.panel.isShown,
      let host = activeHost, let text = PickerValue.display(edit.field.dateValue, isTime: true)
    else { return }
    close()
    postMacControlValue(host: host, nodeId: nodeId, value: text)
  }

  private func close() {
    let panel = edit?.panel
    edit = nil
    panel?.close()
  }

  func popoverWillClose(_ notification: Notification) {
    if notification.object as? NSPopover === edit?.panel { edit = nil }
  }
}
