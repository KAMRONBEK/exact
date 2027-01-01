import Foundation

func copyLanguageResult(
  _ value: String?, _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int
) -> Int {
  guard let value else { return 0 }
  let size = value.utf8.count
  if size <= capacity {
    _ = UnsafeMutableBufferPointer(start: output, count: size).initialize(from: value.utf8)
  }
  return size
}

@_cdecl("exact_canonical_language")
public func canonicalLanguage(
  _ tag: UnsafePointer<CChar>, _ maximize: Bool, _ output: UnsafeMutablePointer<UInt8>,
  _ capacity: Int
) -> Int {
  let id = String(cString: tag)
  let name =
    maximize
    ? Locale.Language(identifier: id).maximalIdentifier : Locale(identifier: id).identifier(.bcp47)
  return copyLanguageResult(name, output, capacity)
}
