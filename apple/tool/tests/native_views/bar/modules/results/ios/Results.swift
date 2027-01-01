import ExactAppModules
import UIKit

final class ResultsModule: ExactModule {
  /// Each mount shows the same tables, so a share that stays behind would add up.
  let tables = (0..<2).map { _ in Table() }
  var left = ""

  override class var views: [String: ExactNativeFactory] {
    [Results.tag: Results.factory { module, events in Results(module, events) }]
  }
}

final class Table: UITableView, UITableViewDataSource {
  init() {
    super.init(frame: .zero, style: .plain)
    dataSource = self
    rowHeight = 44
    register(UITableViewCell.self, forCellReuseIdentifier: "row")
  }

  required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

  func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { 40 }

  func tableView(_: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
    let cell = dequeueReusableCell(withIdentifier: "row", for: path)
    cell.textLabel?.text = "Row \(path.row)"
    return cell
  }

  var insets: String {
    "\(Int(contentInset.bottom))/\(Int(verticalScrollIndicatorInsets.bottom))"
  }

  var reading: String {
    let end = contentSize.height + adjustedContentInset.bottom - bounds.height
    let place = abs(contentOffset.y - end) < 1 ? "end" : contentOffset.y <= 0 ? "top" : "between"
    let safe = adjustedContentInset.bottom - contentInset.bottom == window!.safeAreaInsets.bottom
    return "\(insets) \(place)\(safe ? "" : " unsafe")"
  }
}

private final class Results: LocalResults_ResultsTable {
  private let module: ResultsModule
  private let page = UIView()
  private let holder = UIView()
  private let label = UILabel()
  private var shown: Table

  override var view: UIView { page }
  override var contentScrollView: UIScrollView? { shown }

  init(_ module: ResultsModule, _ events: ExactNativeEvents) {
    self.module = module
    shown = module.tables[0]
    super.init(events: events)
    let actions: [(String, () -> Void)] = [
      ("Read", { [unowned self] in label.text = "\(shown.reading) left \(module.left)" }),
      ("End", { [unowned self] in shown.scrollToRow(at: [0, 39], at: .bottom, animated: false) }),
      (
        "Own",
        { [unowned self] in
          shown.contentInset.bottom = 20
          shown.verticalScrollIndicatorInsets.bottom = 5
        }
      ),
      // The host hears nothing from the module here.
      ("Replace", { [unowned self] in show(shown === module.tables[0] ? 1 : 0) }),
    ]
    let buttons = actions.map { name, run in
      UIButton(configuration: .plain(), primaryAction: UIAction(title: name) { _ in run() })
    }
    let bar = UIStackView(arrangedSubviews: buttons)
    bar.distribution = .fillEqually
    for (view, y, height) in [(bar, 0, 44), (label, 44, 30)] as [(UIView, CGFloat, CGFloat)] {
      view.frame = CGRect(x: 0, y: y, width: 0, height: height)
      view.autoresizingMask = .flexibleWidth
      page.addSubview(view)
    }
    holder.frame = CGRect(x: 0, y: 74, width: 0, height: 0)
    page.addSubview(holder)
    holder.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    page.frame = CGRect(x: 0, y: 0, width: 0, height: 74)
    label.accessibilityIdentifier = "reading"
    show(0)
  }

  private func show(_ index: Int) {
    let next = module.tables[index]
    if next !== shown { module.left = shown.insets }
    shown.removeFromSuperview()
    shown = next
    next.frame = holder.bounds
    next.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    holder.addSubview(next)
  }

  private var own = 0.0
  private var second = false
  override func update(_ props: Props) {
    if props.second != second {
      second = props.second
      show(second ? 1 : 0)
    }
    if props.own != own {
      own = props.own
      shown.contentInset.bottom = own
    }
  }

  override func destroy() { module.left = shown.insets }
}
