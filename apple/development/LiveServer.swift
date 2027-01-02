import UIKit

// The Simulator's client of the development server that `EXACT_IOS_LIVE_SERVER` names.
@MainActor func startLiveDevReloader(_ screen: ScreenController) {
  guard argument("--host-socket") == nil, LiveDevReloader.serverBaseURL() != nil else { return }
  LiveDevReloader.attach(to: screen).startIfConfigured()
}

@MainActor func stopLiveDevReloader(_ screen: ScreenController?) {
  guard let screen else { return }
  LiveDevReloader.detach(from: screen)
}

@MainActor func followsLiveRevisions() -> Bool { argument("--live-revision") != nil }
