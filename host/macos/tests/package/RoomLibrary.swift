import CoreSpotlight
import ExactAppModules
import Foundation
import UniformTypeIdentifiers

import struct ExactModules.CallContext

final class LibraryModule: ExactModule {
  static func spotlightRoute(for id: String) -> String {
    ["general", "random"].contains(id) ? "/rooms/" + id : "/"
  }

  func indexRoom(context: CallContext, args: LocalLibrary_IndexRoomArgs) async throws {
    let attributes = CSSearchableItemAttributeSet(contentType: .text)
    attributes.title = args.title
    let item = CSSearchableItem(
      uniqueIdentifier: args.id, domainIdentifier: "rooms", attributeSet: attributes)
    try await CSSearchableIndex.default().indexSearchableItems([item])
  }

  func removeRoom(context: CallContext, args: LocalLibrary_RemoveRoomArgs) async throws {
    try await CSSearchableIndex.default().deleteSearchableItems(withIdentifiers: [args.id])
  }
}
