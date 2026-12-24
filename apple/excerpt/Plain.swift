/// An app that shares no HTML. Excerpt.swift replaces this.
struct ShareExcerpt {
  @inline(__always) mutating func read(_: UInt32, _: UInt32) {}
  @inline(__always) func item(_ text: String) -> String { text }
  @inline(__always) func sheet<Sheet>(_: [Any], _: String) -> Sheet? { nil }
}
