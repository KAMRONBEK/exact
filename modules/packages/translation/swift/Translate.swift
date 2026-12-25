import ExactModules
import Translation

extension ExactTranslationModule {
  func translate(context: CallContext, args: ExactTranslation_TranslateArgs) async throws
    -> TranslatedText
  {
    guard #available(iOS 26, macOS 26, *) else {
      throw ModuleCallError.declaredRefusal(reason: "Inline translation needs iOS or macOS 26.")
    }
    let pair = LanguagePair(args.source, args.target)
    let session = TranslationSession(installedSource: pair.source, target: pair.target)
    let response = try await session.translate(args.text)
    return TranslatedText(id: args.id, text: response.targetText)
  }
}
