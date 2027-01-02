@MainActor func reportPopover(_ dialogs: DialogHost, _ shown: NativeTarget, open: Bool) {
  let id = shown.target.node
  guard let host = dialogs.host, let scene = host.snapshot,
    scene.node(id)?.generation == shown.target.generation, !scene.inert(id),
    dialogs.declaredDialog(id)?.reportsToggle == true,
    let target = dialogTarget(shown, in: host)
  else { return }
  host.nativeInput(target, .toggle, value: open ? "closed,open" : "open,closed", reportError: false)
}
