@MainActor func readPlatformPaint(_ pages: UniformPages) {
  guard let host = pages.host else { return }
  exact_uniform_platform_paint(
    pages.view, Unmanaged.passUnretained(host).toOpaque(),
    { context, node, bytes, count, output in
      MainActor.assumeIsolated {
        guard let context, let bytes, let output else { return false }
        let host = Unmanaged<SessionView>.fromOpaque(context).takeUnretainedValue()
        let name = String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
        guard let scene = host.snapshot, let pair = resolvedPaint(host, scene, node, name)
        else { return false }
        (output[0], output[1]) = pair
        return true
      }
    },
    { context, node, row in
      MainActor.assumeIsolated {
        guard let context, let row else { return }
        let host = Unmanaged<SessionView>.fromOpaque(context).takeUnretainedValue()
        if let scene = host.snapshot { resolveGradient(host, scene, node, &row.pointee) }
      }
    })
}

// An app with no named stops leaves the mixer out.
@inline(__always) private func resolveGradient<T>(
  _: SessionView, _: Snapshot, _: UInt32, _: inout T
) {}
