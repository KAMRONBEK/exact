import ExactAppModules

/// AppKit shares the first controller that a process creates.
@MainActor func installMacDocuments() { _ = ExactDocumentController() }

/// AppKit's document asks the window for edits that Swift has not seen yet.
extension SessionView: ExactDocumentEditor {
  func commitDocumentEdits() -> Bool {
    _ = finishAppFieldComposition(self)
    return commitActiveFieldDraft() && macLocalTurnsSettled(self) && macModulesSettled(self)
  }

  func documentOpened() { remountMacMenus(self) }
}
