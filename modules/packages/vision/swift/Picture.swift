import CoreGraphics
@_spi(Camera) import ExactAppModules
import ExactModules
import Foundation
import ImageIO

#if !os(watchOS)
  import Vision
#endif

struct Picture {
  let image: CGImage
  var width: Double { Double(image.width) }
  var height: Double { Double(image.height) }

  #if !os(watchOS)
    func perform(_ request: VNRequest) throws {
      #if targetEnvironment(simulator)
        // The simulator cannot create the default inference context.
        if #available(iOS 17, *) {
          for (stage, devices) in try request.supportedComputeStageDevices {
            for device in devices {
              if case .cpu = device { request.setComputeDevice(device, for: stage) }
            }
          }
        } else {
          request.usesCPUOnly = true
        }
      #endif
      try VNImageRequestHandler(cgImage: image).perform([request])
    }

    func box(_ rect: CGRect) -> VisionBox {
      VisionBox(
        x: rect.minX * width, y: (1 - rect.maxY) * height,
        width: rect.width * width, height: rect.height * height)
    }

  #endif
  static func decode(_ bytes: Data, side: Int) throws -> CGImage {
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: side,
      kCGImageSourceShouldCacheImmediately: true,
    ]
    guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
      CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete,
      let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { throw CocoaError(.fileReadCorruptFile) }
    return image
  }
}

final class ExactVisionModule: ExactModule {
  func scan<Result: Sendable>(
    _ name: String, _ call: CallContext, side: Int = 4096,
    _ detect: @escaping @Sendable (Picture) throws -> Result
  ) async throws -> Result {
    let task = Task.detached { [context] in
      try Task.checkCancellation()
      let image: CGImage
      do {
        if name.hasPrefix("app:/") {
          image = try await Picture.decode(context.imageData(name, for: call), side: side)
        } else {
          #if EXACT_CAMERA_SHOTS
            guard let shot = try await context.shot(name, for: call) else {
              throw CocoaError(.fileReadNoSuchFile)
            }
            image = shot
          #else
            throw CocoaError(.fileReadNoSuchFile)
          #endif
        }
      } catch let error as ModuleCallError {
        throw error
      } catch CocoaError.fileReadCorruptFile {
        throw ModuleCallError.custom(
          code: "InvalidStateError", message: "Choose a decodable picture up to 50 MiB.")
      } catch {
        throw ModuleCallError.custom(
          code: "NotFoundError", message: "Choose a picture that still exists.")
      }
      try Task.checkCancellation()
      do {
        return try detect(Picture(image: image))
      } catch let error as ModuleCallError {
        throw error
      } catch {
        throw ModuleCallError.custom(code: "OperationError", message: error.localizedDescription)
      }
    }
    return try await withTaskCancellationHandler {
      let result = try await task.value
      try Task.checkCancellation()
      return result
    } onCancel: {
      task.cancel()
    }
  }
}
