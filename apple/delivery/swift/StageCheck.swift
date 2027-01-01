func deliveryAdmitsStage(
  _ host: UnsafeMutableRawPointer, _ sequence: UInt64,
  _ digest: UnsafeBufferPointer<UInt8>
) -> Bool {
  let files = deliveryStageFiles
  return exact_delivery_check_stage(
    host, sequence, digest.baseAddress, digest.count, files.script, files.vectors
  ) { bytes, count, script, length in
    guard let bytes else { return false }
    let plan = Data(
      bytesNoCopy: UnsafeMutableRawPointer(mutating: bytes), count: count, deallocator: .none)
    let refusal =
      deliveryStageRefusal(plan)
      ?? deliveryScriptRefusal(plan) {
        guard let script else { return nil }
        return Data(
          bytesNoCopy: UnsafeMutableRawPointer(mutating: script), count: length, deallocator: .none)
      }
    guard let refusal else { return true }
    NSLog("ExactDelivery: session refused the update: %@", refusal)
    return false
  }
}
