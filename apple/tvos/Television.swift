import CoreText
import UIKit

@main
final class App: UIResponder, UIApplicationDelegate {
  func application(
    _ application: UIApplication, configurationForConnecting session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) -> UISceneConfiguration {
    let configuration = UISceneConfiguration(name: "Score", sessionRole: session.role)
    configuration.delegateClass = Screen.self
    return configuration
  }
}

final class Screen: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    guard let scene = scene as? UIWindowScene else { return }
    let window = UIWindow(windowScene: scene)
    window.rootViewController = Board()
    self.window = window
    window.makeKeyAndVisible()
  }
}

private enum Input {
  case press(ExactSceneTarget)
  #if GAME
    case record(String)
  #endif
}

private actor Worker {
  private var remote: Remote?

  func open(size: CGSize, font: Float) throws -> Panel {
    guard let path = Bundle.main.url(forResource: "score", withExtension: "plan") else {
      throw Refusal(description: "Build and bundle score.plan")
    }
    let game = try Remote(plan: Data(contentsOf: path), size: size, font: font) {
      bytes, count, points, width, output in
      let text = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
      let font = UIFont.systemFont(ofSize: CGFloat(points))
      let line = CTLineCreateWithAttributedString(
        NSAttributedString(string: text, attributes: [.font: font]))
      output?.pointee = ExactSceneMetrics(
        width: min(width, Float(ceil(CTLineGetTypographicBounds(line, nil, nil, nil)))),
        height: Float(ceil(font.lineHeight)), baseline: Float(font.ascender))
    }
    guard let first = try game.take() else {
      throw Refusal(description: "The plan produced no initial revision")
    }
    remote = game
    return first
  }

  func send(_ input: Input) throws -> Panel? {
    switch input {
    case .press(let target): try remote!.press(target)
    #if GAME
      case .record(let json): try remote!.record(json)
    #endif
    }
    return try remote!.take()
  }

  #if GAME
    func commands() throws -> [String] { try remote!.commands() }
  #endif

  func presented(_ receipt: ExactSceneAcknowledgement) throws {
    try remote!.presented(receipt)
  }
}

private final class Board: UIViewController {
  private let worker = Worker()
  private let inputs = AsyncStream<Input>.makeStream()
  private var controls: [Panel.Key: UIView] = [:]
  private var targets: [ObjectIdentifier: ExactSceneTarget] = [:]
  private var play: Task<Void, Never>?

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard play == nil else { return }
    view.backgroundColor = UIColor { $0.userInterfaceStyle == .dark ? .black : .white }
    #if GAME
      let world = makeWorld(view.bounds)
      world.autoresizingMask = [.flexibleWidth, .flexibleHeight]
      world.surfaceName = gameSurface
      world.onRecord = { [inputs] json in inputs.continuation.yield(.record(json)) }
      world.onRefusal = { [weak self] reason in self?.refuse(Refusal(description: reason)) }
      view.insertSubview(world, at: 0)
      guard world.failure == nil else { return }
    #endif
    let size = view.safeAreaLayoutGuide.layoutFrame.size
    let font = Float(UIFont.preferredFont(forTextStyle: .body).pointSize)
    play = Task { [weak self, worker, inputs] in
      do {
        let first = try await worker.open(size: size, font: font)
        try await self?.show(first)
        for await input in inputs.stream {
          let next = try await worker.send(input)
          #if GAME
            for command in try await worker.commands() {
              guard world.postMessage(command) else {
                throw Refusal(description: "World refused \(command)")
              }
            }
          #endif
          if let next { try await self?.show(next) }
        }
      } catch {
        self?.refuse(error)
      }
    }
  }

  deinit { play?.cancel() }

  private func refuse(_ error: Error) {
    play?.cancel()
    for child in view.subviews { child.removeFromSuperview() }
    let message = UILabel(frame: view.safeAreaLayoutGuide.layoutFrame)
    message.numberOfLines = 0
    message.text = String(describing: error)
    view.addSubview(message)
  }

  private func show(_ panel: Panel) async throws {
    await withCheckedContinuation { (completion: CheckedContinuation<Void, Never>) in
      CATransaction.begin()
      CATransaction.setCompletionBlock { completion.resume() }
      apply(panel.items)
      view.layoutIfNeeded()
      CATransaction.commit()
    }
    try await worker.presented(panel.receipt)
  }

  private func apply(_ items: [Panel.Item]) {
    let origin = view.safeAreaLayoutGuide.layoutFrame.origin
    var next: [Panel.Key: UIView] = [:]
    targets.removeAll(keepingCapacity: true)
    for item in items {
      let control: UIView
      if item.button {
        let button: UIButton
        if let mounted = controls[item.key] as? UIButton {
          button = mounted
        } else {
          button = UIButton(type: .system)
          button.addTarget(self, action: #selector(selectPoint(_:)), for: .primaryActionTriggered)
        }
        let title = button.configuration?.attributedTitle.map { String($0.characters) }
        if title != item.title || button.bounds.size != item.frame.size {
          var style = UIButton.Configuration.filled()
          style.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 6, bottom: 0, trailing: 6)
          let font = UIFont.preferredFont(forTextStyle: .body)
          let width = (item.title as NSString).size(withAttributes: [.font: font]).width
          let scale = min(1, max(1, item.frame.width - 16) / max(1, width))
          var title = AttributedString(item.title)
          title.font = font.withSize(font.pointSize * scale)
          style.attributedTitle = title
          button.configuration = style
        }
        button.isEnabled = item.target != nil
        button.isUserInteractionEnabled = button.isEnabled
        targets[ObjectIdentifier(button)] = item.target
        control = button
      } else {
        let label = controls[item.key] as? UILabel ?? UILabel()
        label.font = .systemFont(ofSize: item.size)
        label.text = item.title
        control = label
      }
      control.accessibilityLabel = item.name
      control.frame = item.frame.offsetBy(dx: origin.x, dy: origin.y)
      if control.superview == nil { view.addSubview(control) }
      next[item.key] = control
    }
    for (key, old) in controls where old !== next[key] { old.removeFromSuperview() }
    controls = next
    if !controls.values.contains(where: { $0.isFocused && $0.isUserInteractionEnabled }) {
      setNeedsFocusUpdate()
      updateFocusIfNeeded()
    }
  }

  @objc private func selectPoint(_ button: UIButton) {
    if let target = targets[ObjectIdentifier(button)] { inputs.continuation.yield(.press(target)) }
  }
}
