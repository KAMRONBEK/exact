// UIKit draws pre-wrapped text with these hints, which keep the segments of a path together.
func workerParagraph(
  _: WorkerCoreTextMeasurer, _ text: CFAttributedString, _ whitespace: UInt32
) -> CFAttributedString {
  whitespace == SceneKernelWhiteSpace.prewrap.rawValue
    ? prewrappedLayout(text as NSAttributedString) : text
}
