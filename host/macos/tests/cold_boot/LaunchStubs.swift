@MainActor func installMacDocuments() {}
@MainActor func addMacServices(to menu: NSMenu) {}
@MainActor func identifyMacMenu(_ item: NSMenuItem, _ name: String) {}
@MainActor func addMacListDelete(to menu: NSMenu) {}
@MainActor func closeMacUpdates(_ app: ExactMacAppDelegate) {}
@MainActor func finishMacStreams() {}
func macQuitReply(_: ExactMacAppDelegate, _ reply: NSApplication.TerminateReply)
  -> NSApplication.TerminateReply
{ reply }
func reopenMacUpdate(_: ExactMacAppDelegate) -> Bool { false }
func macRelaunchAfterQuit(_: ExactMacAppDelegate) -> (() -> Void)? { nil }
@MainActor func installMacWorkspace(_ win: ExactWindow, _ view: SessionView) {}
@MainActor func closeAuxiliarySessions(_ app: ExactMacAppDelegate) {}
@MainActor func createMacExactApp(_ plan: Data) -> UnsafeMutableRawPointer? { nil }
@MainActor func destroyMacExactApp(_ app: UnsafeMutableRawPointer) {}
@MainActor func startMacCalls(_ view: SessionView, _ plan: Data) -> Bool { true }
@MainActor func bindMacServicePaste(_ item: NSMenuItem, _ app: ExactMacAppDelegate) {}
@MainActor func reviewMacServicesQuit(_ view: SessionView?) -> NSApplication.TerminateReply {
  .terminateNow
}
func prepareMacUniform() {}
