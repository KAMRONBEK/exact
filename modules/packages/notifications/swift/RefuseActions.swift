import ExactModules

func prepareActions(
  _ args: ExactNotifications_ScheduleLocalArgs, _: ExactNotificationsSession,
  _: CallContext
) throws -> PrepareReminder? {
  guard let actions = args.actions, !actions.isEmpty else { return nil }
  throw ModuleCallError.invalidArgument(
    field: "actions", detail: "Bind notificationclick to handle reminder buttons.")
}
