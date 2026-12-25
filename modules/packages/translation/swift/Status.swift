import ExactModules

extension ExactTranslationModule {
  func translationStatus(context: CallContext, args: ExactTranslation_TranslationStatusArgs)
    async throws -> String
  {
    await LanguagePair(args.source, args.target).status()
  }
}
