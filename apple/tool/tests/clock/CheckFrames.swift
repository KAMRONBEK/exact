import UIKit

func mainAxis(_ scroll: UIScrollView) -> (across: Bool, inset: Double) { (false, 0) }

@main
struct CheckFrames {
  static func main() {
    let tick = CADisplayLink(target: NSObject(), selector: #selector(NSObject.copy))
    defer { tick.invalidate() }
    func capture(_ count: Int) -> String {
      let span = FrameSpan(name: "test", target: nil, scroll: nil)
      for _ in 0..<count { span.sample(tick) }
      switch span.end() {
      case .failure(let error): return error.domain
      case .success(let report): return String((report["samples"] as! [Any]).count)
      }
    }
    guard capture(1).contains("longer span") else { exit(1) }
    guard capture(2) == "2", capture(7201) == "7201" else { exit(2) }
    guard capture(7202).contains("shorter span") else { exit(3) }

    let window = UIWindow(frame: UIScreen.main.bounds)
    let scroll = UIScrollView(frame: window.bounds)
    window.addSubview(scroll)
    guard scroll.window === window else { exit(4) }
    let span = FrameSpan(name: "pager", target: "s", scroll: scroll)
    span.sample(tick)
    span.sample(tick)
    scroll.removeFromSuperview()
    withExtendedLifetime(scroll) { span.sample(tick) }
    guard case .failure(let error) = span.end(), error.domain.contains("left the window")
    else { exit(5) }
  }
}
