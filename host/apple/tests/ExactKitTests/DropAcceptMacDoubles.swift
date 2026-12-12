// Test doubles for `DropAcceptMacTests`: a promise receiver the test completes
// by hand, a scripted `NSDraggingInfo`, and a dragging item carrying a promise.
#if os(macOS)
import AppKit

final class ControlledPromiseReceiver: NSFilePromiseReceiver {
    private let _fileTypes: [String]
    private let _fileNames: [String]
    private var completions: [(URL?, Error?) -> Void] = []
    private(set) var startCount = 0
    private(set) var lastDestinationDir: URL?

    init(fileTypes: [String], fileNames: [String]) {
        self._fileTypes = fileTypes
        self._fileNames = fileNames
        super.init()
    }

    required init?(pasteboardPropertyList propertyList: Any, ofType type: NSPasteboard.PasteboardType) { nil }

    override var fileTypes: [String] { _fileTypes }
    override var fileNames: [String] { startCount > 0 ? _fileNames : [] }

    /// Calls the reader on the queue AppKit was given, as AppKit does, and returns once it has run
    override func receivePromisedFiles(atDestination destinationDir: URL, options: [AnyHashable: Any] = [:], operationQueue: OperationQueue, reader: @escaping (URL, Error?) -> Void) {
        startCount += 1
        lastDestinationDir = destinationDir
        completions.append { url, error in
            let read = BlockOperation { reader(url ?? destinationDir.appendingPathComponent("failed"), error) }
            operationQueue.addOperation(read)
            read.waitUntilFinished()
        }
    }

    func deliver(urls: [URL]) {
        precondition(!completions.isEmpty, "deliver before any receivePromisedFiles: nothing reads the promise")
        for url in urls { completions[0](url, nil) }
    }

    func fail() {
        precondition(!completions.isEmpty, "fail before any receivePromisedFiles: nothing reads the promise")
        completions[0](nil, CocoaError(.fileReadUnknown))
    }
}

final class MockDraggingInfo: NSObject, NSDraggingInfo {
    let board: NSPasteboard
    var location: NSPoint
    weak var window: NSWindow?
    let operations: NSDragOperation
    let source: Any?
    let sequence: Int
    let promises: [NSFilePromiseReceiver]
    let promisesByIndex: [Int: NSFilePromiseReceiver]
    var mockSpringHighlight: NSSpringLoadingHighlight = .none
    var resetSpringLoadingCount = 0
    var lastImageComponentCounts: [Int] = []
    private var dragItems: [NSDraggingItem] = []

    init(board: NSPasteboard, location: NSPoint, window: NSWindow, operations: NSDragOperation = .copy,
         source: Any? = nil, sequence: Int = 1, promises: [NSFilePromiseReceiver] = [],
         promisesByIndex: [Int: NSFilePromiseReceiver]? = nil) {
        self.board = board
        self.location = location
        self.window = window
        self.operations = operations
        self.source = source
        self.sequence = sequence
        self.promises = promises
        let pbItems = board.pasteboardItems ?? []
        if let promisesByIndex {
            self.promisesByIndex = promisesByIndex
        } else {
            let promiseTypes = Set(NSFilePromiseReceiver.readableDraggedTypes)
            var mapped: [Int: NSFilePromiseReceiver] = [:]
            var next = 0
            for (idx, pb) in pbItems.enumerated() where pb.types.contains(where: { promiseTypes.contains($0.rawValue) }) {
                if next < promises.count { mapped[idx] = promises[next]; next += 1 }
            }
            self.promisesByIndex = mapped
        }
        super.init()
        self.dragItems = pbItems.map { pb in
            let item = NSDraggingItem(pasteboardWriter: pb)
            let comp = NSDraggingImageComponent(key: .icon)
            comp.frame = NSRect(x: 0, y: 0, width: 16, height: 16)
            item.imageComponentsProvider = { [comp] }
            return item
        }
    }

    var draggingDestinationWindow: NSWindow? { window }
    var draggingSourceOperationMask: NSDragOperation { operations }
    var draggingLocation: NSPoint { location }
    var draggedImageLocation: NSPoint { location }
    var draggedImage: NSImage? { nil }
    var draggingPasteboard: NSPasteboard { board }
    var draggingSource: Any? { source }
    var draggingSequenceNumber: Int { sequence }
    func slideDraggedImage(to screenPoint: NSPoint) {}
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    var springLoadingHighlight: NSSpringLoadingHighlight { mockSpringHighlight }
    func resetSpringLoading() { resetSpringLoadingCount += 1 }

    func enumerateDraggingItems(
        options enumOpts: NSDraggingItemEnumerationOptions = [],
        for view: NSView?,
        classes classArray: [AnyClass],
        searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:],
        using block: @escaping (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void
    ) {
        var stop: ObjCBool = false
        let wantsPb = classArray.contains { ObjectIdentifier($0) == ObjectIdentifier(NSPasteboardItem.self) }
        let wantsPromises = classArray.contains { ObjectIdentifier($0) == ObjectIdentifier(NSFilePromiseReceiver.self) }
        if wantsPb && wantsPromises {
            for (idx, item) in dragItems.enumerated() {
                if let promise = promisesByIndex[idx] {
                    block(PromiseDraggingItem(promise: promise), idx, &stop)
                } else {
                    block(item, idx, &stop)
                }
                if stop.boolValue { break }
            }
            return
        }
        if wantsPb {
            for (idx, item) in dragItems.enumerated() {
                block(item, idx, &stop)
                if stop.boolValue { break }
            }
            lastImageComponentCounts = dragItems.map { $0.imageComponentsProvider?().count ?? 0 }
            return
        }
        let wantsURLs = classArray.contains { ObjectIdentifier($0) == ObjectIdentifier(NSURL.self) }
        var outIndex = 0
        if wantsPromises {
            for promise in promises {
                let wrapped = PromiseDraggingItem(promise: promise)
                block(wrapped, outIndex, &stop)
                outIndex += 1
                if stop.boolValue { return }
            }
        }
        if wantsURLs {
            for item in (board.pasteboardItems ?? []) {
                guard let string = item.string(forType: .fileURL), let url = URL(string: string), url.isFileURL else { continue }
                block(NSDraggingItem(pasteboardWriter: url as NSURL), outIndex, &stop)
                outIndex += 1
                if stop.boolValue { return }
            }
        }
    }
}

final class PromiseDraggingItem: NSDraggingItem {
    private let promise: NSFilePromiseReceiver
    init(promise: NSFilePromiseReceiver) {
        self.promise = promise
        super.init(pasteboardWriter: NSPasteboardItem())
    }
    override var item: Any { promise }
}
#endif
