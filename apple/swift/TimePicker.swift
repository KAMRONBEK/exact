import UIKit

final class SceneTimePicker: ScenePickerButton, UIPopoverPresentationControllerDelegate {
  private weak var sheet: UINavigationController?
  private var target: NativeTarget?
  private var value: PickerValue?

  func apply(_ view: SessionView, _ id: UInt32) {
    guard let snapshot = view.snapshot else { return }
    if host == nil {
      configuration = .gray()
      addTarget(self, action: #selector(openTime), for: .primaryActionTriggered)
    }
    let time = PickerValue(
      isTime: true, text: snapshot.text(id), bounds: snapshot.row(id, .formcontrol))
    if let target, !stillOwns(target, in: view, at: id) || time != value { close() }
    host = view
    value = time
    configuration?.title = time.timeTitle
    configuration?.image = time.valid ? nil : UIImage(systemName: "clock")
    accessibilityLabel = snapshot.name(id)
    accessibilityValue = configuration?.title
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil { close() }
  }

  override var isEnabled: Bool {
    didSet { if !isEnabled { close() } }
  }

  @objc private func openTime() {
    guard sheet == nil, let value, !value.emptyRange, let (owner, input) = presentation()
    else { return }
    let wheel = UIDatePicker()
    wheel.datePickerMode = .time
    wheel.preferredDatePickerStyle = .wheels
    wheel.calendar = value.calendar
    wheel.timeZone = value.calendar.timeZone
    wheel.minimumDate = value.lower
    wheel.maximumDate = value.upper
    wheel.setDate(value.chosen, animated: false)
    wheel.backgroundColor = .systemBackground
    let page = UIViewController()
    page.view = wheel
    page.title = accessibilityLabel
    page.edgesForExtendedLayout = []
    page.navigationItem.leftBarButtonItem = UIBarButtonItem(
      barButtonSystemItem: .cancel, target: self, action: #selector(finish))
    page.navigationItem.rightBarButtonItem = UIBarButtonItem(
      barButtonSystemItem: .done, target: self, action: #selector(finish))
    let panel = UINavigationController(rootViewController: page)
    panel.modalPresentationStyle = .popover
    panel.preferredContentSize = wheel.intrinsicContentSize
    panel.popoverPresentationController?.adaptiveSheetPresentationController.detents = [.medium()]
    panel.presentationController?.delegate = self
    present(panel, from: owner)
    guard panel.presentingViewController != nil else { return }
    sheet = panel
    target = input
  }

  @objc private func finish(_ sender: UIBarButtonItem) {
    guard let sheet, sheet.presentingViewController != nil, !sheet.isBeingDismissed,
      let page = sheet.topViewController, let wheel = page.view as? UIDatePicker, var input = target
    else { return }
    if sender === page.navigationItem.leftBarButtonItem { return close() }
    guard sender === page.navigationItem.rightBarButtonItem else { return }
    close()
    guard let snapshot = host?.snapshot, let text = PickerValue.display(wheel.date, isTime: true)
    else { return }
    // Keep the opening session and mount across unrelated redraws.
    input.target.revision = snapshot.header.revision
    deliver(input, text)
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    if presentationController.presentedViewController === sheet { close() }
  }

  private func close() {
    let panel = sheet
    sheet = nil
    target = nil
    if panel?.presentingViewController != nil { panel?.dismiss(animated: true) }
  }
}
