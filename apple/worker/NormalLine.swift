// Runs that agree on a normal line share it, as in `normalLineHeight`.
func workerNormalLine(
  _: WorkerCoreTextMeasurer, _ fonts: @autoclosure () -> [CTFont]
) -> CGFloat? {
  let lines = fonts().map { normalLineHeight($0 as UIFont) }
  return lines.allSatisfy { $0 == lines[0] } ? lines[0] : nil
}
