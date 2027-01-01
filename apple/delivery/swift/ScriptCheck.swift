func deliveryScriptRefusal(_ plan: Data, _ script: () -> Data?) -> String? {
  guard let bytes = script(), !bytes.isEmpty else { return "missing app.ibc" }
  var error = [UInt8](repeating: 0, count: 1024)
  var native = deliveryNativeSources
  let loads = native.withUTF8 { names in
    plan.withUnsafeBytes { input in
      bytes.withUnsafeBytes { code in
        exact_ibex_update_loads(
          input.bindMemory(to: UInt8.self).baseAddress, input.count,
          code.bindMemory(to: UInt8.self).baseAddress, code.count,
          names.baseAddress, names.count, &error, error.count)
      }
    }
  }
  if loads { return nil }
  let detail = String(decoding: error.prefix { $0 != 0 }, as: UTF8.self)
  return "cannot load the update's app.ts: \(detail)"
}
