import ExactAppModules
import ExactModules
import SwiftUI
import Translation

extension ExactTranslationModule {
  func prepareTranslation(context call: CallContext, args: ExactTranslation_PrepareTranslationArgs)
    async throws -> String
  {
    let pair = LanguagePair(args.source, args.target)
    let current = await pair.status()
    guard #available(iOS 26, macOS 26, *), current == "supported" else { return current }
    let _: Void = try await context.present(call) { presenter, reply in
      let owner = Preparation(reply)
      let view = Setup(pair: pair, owner: owner)
      #if os(macOS)
        let sheet = NSPanel(contentViewController: NSHostingController(rootView: view))
        sheet.styleMask = [.titled]
        owner.dismiss = { [weak sheet, weak presenter] done in
          if let sheet { presenter?.endSheet(sheet) }
          done()
        }
        presenter.beginSheet(sheet) { _ in owner.finish(.failure(CancellationError())) }
      #else
        let sheet = UIHostingController(rootView: view)
        sheet.isModalInPresentation = true
        sheet.modalPresentationStyle = .formSheet
        owner.dismiss = { [weak sheet] done in
          // Dismiss the setup screen together with any download prompt it owns.
          guard let presenter = sheet?.presentingViewController else { return done() }
          presenter.dismiss(animated: false, completion: done)
        }
        presenter.present(sheet, animated: false)
        guard sheet.presentingViewController != nil else {
          throw ModuleCallError.busy(resource: "presentation")
        }
      #endif
      return { owner.finish(.failure(CancellationError())) }
    }
    // Preparation can return while the download is still in progress.
    return await pair.status()
  }
}

@MainActor
private final class Preparation {
  private var reply: ExactSDKReply<Void>?
  var dismiss: ((@escaping () -> Void) -> Void)?

  init(_ reply: ExactSDKReply<Void>) { self.reply = reply }

  func finish(_ result: Result<Void, Error>) {
    guard let reply else { return }
    self.reply = nil
    dismiss? {
      switch result {
      case .success: reply.send(())
      case .failure(let error): reply.fail(error)
      }
    }
  }
}

@available(iOS 26, macOS 26, *)
private struct Setup: View {
  let pair: LanguagePair
  let owner: Preparation

  var body: some View {
    VStack {
      ProgressView("Preparing translation…")
      Button("Cancel") { owner.finish(.failure(CancellationError())) }
    }
    .padding()
    .translationTask(source: pair.source, target: pair.target, action: Self.prepare(owner))
  }

  nonisolated static func prepare(_ owner: Preparation)
    -> @Sendable (TranslationSession) async -> Void
  {
    { session in
      do {
        try Task.checkCancellation()
        try await session.prepareTranslation()
        await owner.finish(.success(()))
      } catch {
        await owner.finish(.failure(error))
      }
    }
  }
}
