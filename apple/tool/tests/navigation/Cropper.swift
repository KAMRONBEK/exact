import ExactAppModules
import UIKit

import struct ExactModules.CallContext
import enum ExactModules.ModuleCallError

// Exercise Badge's operation without linking the external cropping framework.
final class CropperModule: ExactModule {
  // The second session can present from the live picker. Only the window
  // reservation should prevent its provider from starting.
  private func contend(_ picker: UIViewController, _ first: CallContext) async -> String {
    let host = ExactSDKHost(anchor: picker.view)
    defer { host.close() }
    let module = ExactModuleContext()
    let call = CallContext(
      sessionId: first.sessionId &+ 1, generation: 1, owner: 1, requestId: first.requestId,
      origin: .userGesture, userActivation: true, foreground: true)
    // Lose the second presenter before delivering the refusal. Only a call
    // that actually presented should depend on its continued presence.
    host.begin(call, resolve: { starting in starting ? picker : nil }, live: { true })
    host.bind(module, call, grants: [])
    do {
      return try await module.present(call) { _, reply in
        reply.send("started")
        return {}
      }
    } catch ModuleCallError.busy(resource: "presentation") {
      return host.ownsPresentation(call.requestId) ? "busy" : "marked presenting"
    } catch {
      return "unexpected refusal"
    }
  }

  func edit(context: CallContext, args: LocalCropper_EditArgs) async throws -> Crop {
    try await self.context.present(context) { presenter, reply in
      let picker = UIViewController()
      picker.view.backgroundColor = .systemBackground
      let stack = UIStackView(frame: CGRect(x: 40, y: 80, width: 220, height: 60))
      picker.view.addSubview(stack)
      for title in ["Cancel", "Done"] {
        let value =
          title == "Cancel" ? Crop(token: "", size: "") : Crop(token: "crop", size: "96 px")
        let action = UIAction(title: title) { [weak picker] _ in
          picker?.dismiss(animated: false) { reply.send(value) }
        }
        let button = UIButton(type: .system)
        button.setTitle(title, for: .normal)
        button.accessibilityLabel = title
        button.addAction(action, for: .touchUpInside)
        stack.addArrangedSubview(button)
      }
      let attempt = UIAction(title: "Contend") { [weak picker] action in
        guard let picker, let button = action.sender as? UIButton else { return }
        Task { @MainActor in button.accessibilityLabel = await self.contend(picker, context) }
      }
      let button = UIButton(primaryAction: attempt)
      button.accessibilityLabel = attempt.title
      stack.addArrangedSubview(button)
      presenter.present(picker, animated: false)
      return { [weak picker] in
        picker?.dismiss(animated: false)
        precondition(!reply.send(Crop(token: "late", size: "late")))
      }
    }
  }
}
