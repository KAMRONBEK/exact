import Foundation

@_cdecl("exact_display_locale")
public func displayLocale(
  _ tag: UnsafePointer<CChar>, _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int
) -> Int {
  let name = String(cString: tag)
  if name.isEmpty {
    return copyLanguageResult(Locale.current.identifier(.bcp47), output, capacity)
  }
  guard Locale.availableIdentifiers.contains(name.replacingOccurrences(of: "-", with: "_")) else {
    return 0
  }
  return copyLanguageResult(name, output, capacity)
}

// Foundation chooses the local form and supplies one width per identifier.
@_cdecl("exact_display_name")
public func displayName(
  _ tag: UnsafePointer<CChar>, _ type: UnsafePointer<CChar>, _ code: UnsafePointer<CChar>,
  _ output: UnsafeMutablePointer<UInt8>, _ capacity: Int
) -> Int {
  let display = Locale(identifier: String(cString: tag))
  let id = String(cString: code)
  let name: String?
  switch String(cString: type) {
  case "language": name = display.localizedString(forIdentifier: id)
  case "region": name = display.localizedString(forRegionCode: id)
  case "script": name = display.localizedString(forScriptCode: id)
  case "currency": name = display.localizedString(forCurrencyCode: id)
  default: return 0
  }
  return copyLanguageResult(name, output, capacity)
}
