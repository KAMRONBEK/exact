import UIKit

// Sample the preceding display interval even when the app publishes no new revision.
final class FrameSpan {
  struct Sample {
    let timestamp: Double
    let target: Double
    let offset: Double?
    let dragging: Bool
    let decelerating: Bool
  }

  let name: String
  let target: String?
  weak var scroll: UIScrollView?
  private var samples = [Sample]()
  private var observer = 0.0
  private var failure: String?
  private var link: CADisplayLink?

  init(name: String, target: String?, scroll: UIScrollView?) {
    self.name = name
    self.target = target
    self.scroll = scroll
    let link = CADisplayLink(target: self, selector: #selector(sample))
    self.link = link
    link.add(to: .main, forMode: .common)
  }

  func invalidate() {
    link?.invalidate()
    link = nil
  }

  @objc func sample(_ sender: CADisplayLink) {
    let begin = CACurrentMediaTime()
    guard samples.count < 7201 else {
      failure = "Capture exceeded 7200 intervals. Start a shorter span."
      return invalidate()
    }
    if target != nil && scroll?.window == nil {
      failure = "The recorded scroll view left the window. Start a new span."
      return invalidate()
    }
    samples.append(
      Sample(
        timestamp: sender.timestamp, target: sender.targetTimestamp,
        offset: scroll.flatMap { view in
          guard let origin = view.layer.presentation()?.bounds.origin else { return nil }
          let axis = mainAxis(view)
          return Double(axis.across ? origin.x : origin.y) + axis.inset
        },
        dragging: scroll?.isDragging == true, decelerating: scroll?.isDecelerating == true))
    observer += CACurrentMediaTime() - begin
  }

  func end() -> Result<[String: Any], NSError> {
    invalidate()
    if let failure { return .failure(NSError(domain: failure, code: 1)) }
    guard samples.count > 1 else {
      return .failure(
        NSError(domain: "No complete display interval. Record a longer span.", code: 1))
    }
    let rows = samples.map { sample -> [String: Any] in
      var row: [String: Any] = [
        "timestamp_ms": sample.timestamp * 1000, "target_ms": sample.target * 1000,
        "dragging": sample.dragging, "decelerating": sample.decelerating,
      ]
      row["offset"] = sample.offset
      return row
    }
    var result: [String: Any] = ["samples": rows, "observer_ms": observer * 1000]
    result["scroll"] = target
    return .success(result)
  }
}
