import Foundation

@_cdecl("exact_minimal_language")
public func minimalLanguage(
  _ tag: UnsafePointer<CChar>, _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int
) -> Int {
  let language = Locale.Language(identifier: String(cString: tag))
  return copyLanguageResult(language.minimalIdentifier, output, capacity)
}
