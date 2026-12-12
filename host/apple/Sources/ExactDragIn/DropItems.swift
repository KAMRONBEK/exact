// What a drop's items carry (LLP 1094.001 D4, LLP 1094.002 D1, D4), decided
// from the types each item registers, best first as its source lists them,
// and the system's type tree. Exact keeps no list of file types, so a type
// iOS adds needs no change here, and every call is iOS 14 or earlier, below
// Exact's iOS 17 floor.
#if os(iOS)
import ExactKit
import Foundation
import UniformTypeIdentifiers

enum DropItems {
    /// What an item is where no `dropAccept` is written (LLP 1094.001 D4), from
    /// its registered types alone, the reserved `dev.exact.type.*` ones aside,
    /// so that every load starts in UIKit's release callback, as UIKit requires.
    enum Kind: Equatable {
        /// A file, by the type to load it as.
        case file(String)
        /// A link that is not a file, plain text, or both, each read alone.
        case words(url: Bool, text: Bool)
        /// An Exact node's file with its link and text, each read.
        case fileAndWords(String, url: Bool, text: Bool)
        /// Nothing usable: a bare `file:` URL, which another app's is not
        /// readable, or only types the system cannot name.
        case none
    }

    /// What an item offers to a written `dropAccept` (LLP 1094.002 D4): its file
    /// candidates, each once and best first (the files it offers to open in place,
    /// an Exact node's file, then its declared and then its dynamic types outside
    /// `public.url`, `public.text` and `UTType.flatRTFD`; for an item of words, its
    /// types that name a file format of plain text), their MIME types, whether it
    /// carries text or a link, and its valid custom types.
    struct ExplicitInfo: Equatable {
        var fileCandidates: [String]
        var fileMimes: [String]
        var hasText: Bool
        var hasUrl: Bool
        var customTypes: [String]
    }

    /// The valid custom types `x-exact/<name>` that `provider` offers, each once,
    /// read from its raw identifiers before any `UTType` lookup; none it registers
    /// to open in place (LLP 1094.002 D1)
    static func customTypes(of provider: NSItemProvider) -> [String] {
        let openInPlace = Set(provider.registeredTypeIdentifiers(fileOptions: [.openInPlace]))
        var out: [String] = []
        for raw in provider.registeredTypeIdentifiers {
            guard !openInPlace.contains(raw), let exact = DragAccept.fromAppleCustomType(raw) else { continue }
            if !out.contains(where: { DragAccept.utf8Equal($0, exact) }) { out.append(exact) }
        }
        return out
    }

    /// 1. A file the item offers to open in place is a file.
    /// 2. An Exact node's file item, which carries `NodeItem.type`, leading
    /// with a type outside `public.text` and `public.url`, is that file, with
    /// its link and text read too, as the web's drop gives every type a drag
    /// carries (LLP 1094.000 D4).
    /// 3. An item that registers a URL that is not a file URL, or a type in
    /// `public.plain-text`'s tree, gives its link and its plain text: a link
    /// card its link and title, rich text its plain-text form. Text asks the
    /// tree because `loadObject(ofClass: NSString.self)` answers a link-only
    /// item with the link's own string.
    /// 4. Otherwise the item is a file, by its first type the system declares
    /// that is not a URL, else its first dynamic one, as Exact's own file card
    /// of an unknown extension registers. UIKit's pictures lead with a type the
    /// system cannot name (`com.apple.uikit.image`), so one arrives by its first
    /// declared type, such as `public.heic`.
    /// No step sees a reserved `dev.exact.type.*` identifier, so an item that
    /// carries only custom data is none of these (LLP 1094.002 D1).
    static func kind(of provider: NSItemProvider) -> Kind {
        let openInPlace = provider.registeredTypeIdentifiers(fileOptions: [.openInPlace])
            .filter { !DragAccept.isReservedAppleCustomType($0) && $0 != NodeItem.type }
        if let offered = openInPlace.first { return .file(offered) }
        let types = provider.registeredTypeIdentifiers.filter { !DragAccept.isReservedAppleCustomType($0) }
        let url = types.contains(UTType.url.identifier) && !types.contains(UTType.fileURL.identifier)
        let text = types.contains { UTType($0)?.conforms(to: .plainText) == true }
        // An Exact node's file item puts its formatted text first (LLP 1094.000 D19): its file is the first type past those forms
        let formatted = [UTType.flatRTFD.identifier, UTType.rtf.identifier, UTType.html.identifier]
        if types.contains(NodeItem.type),
           let first = types.first(where: { $0 != NodeItem.type && !formatted.contains($0) }),
           let lead = UTType(first), !lead.conforms(to: .text), !lead.conforms(to: .url) {
            return url || text ? .fileAndWords(first, url: url, text: text) : .file(first)
        }
        if url || text { return .words(url: url, text: text) }
        let named = types.filter { $0 != NodeItem.type }.compactMap { id in
            UTType(id).flatMap { $0.conforms(to: .url) ? nil : (id, $0) }
        }
        return (named.first { $0.1.isDeclared } ?? named.first { $0.1.isDynamic }).map { Kind.file($0.0) } ?? .none
    }

    /// What `provider` offers to a written `dropAccept` (LLP 1094.002 D1, D4)
    static func explicitInfo(of provider: NSItemProvider, includeCustom: Bool = true) -> ExplicitInfo {
        let openInPlace = provider.registeredTypeIdentifiers(fileOptions: [.openInPlace])
            .filter { !DragAccept.isReservedAppleCustomType($0) && $0 != NodeItem.type }
        let nonReserved = provider.registeredTypeIdentifiers.filter { !DragAccept.isReservedAppleCustomType($0) }
        let hasNodeItem = nonReserved.contains(NodeItem.type)
        let nonMarker = nonReserved.filter { $0 != NodeItem.type }
        let formatted: Set<String> = [UTType.flatRTFD.identifier, UTType.rtf.identifier, UTType.html.identifier]

        var fileCandidates: [String] = []
        func appendCandidate(_ id: String) {
            if !fileCandidates.contains(id) { fileCandidates.append(id) }
        }

        // First the files it offers to open in place, in its order
        for id in openInPlace { appendCandidate(id) }

        // Then an Exact node's file: its first type past the formatted text that is not a URL
        var hasExactTextFile = false
        if hasNodeItem {
            let exactFile = nonMarker.first { id in
                !formatted.contains(id) && !(UTType(id)?.conforms(to: .url) ?? false)
            } ?? nonMarker.first { id in
                !(UTType(id)?.conforms(to: .url) ?? false)
            }
            if let exactFile {
                appendCandidate(exactFile)
                hasExactTextFile = UTType(exactFile)?.conforms(to: .text) == true
            }
        }

        let rawUrl = nonMarker.contains(UTType.url.identifier) && !nonMarker.contains(UTType.fileURL.identifier)
        let rawText = nonMarker.contains { UTType($0)?.conforms(to: .plainText) == true }

        // Then its text and link, and its other file candidates
        let hasUrl: Bool
        let hasText: Bool
        if fileCandidates.isEmpty {
            if rawUrl || rawText {
                hasUrl = rawUrl
                hasText = rawText
                // Another app's copy-only `rows.csv` is a file as well as text: the iOS 27 SDK puts
                // `public.comma-separated-values-text` in plain text's tree, while a dragged string
                // registers plain text alone (`public.utf8-plain-text`)
                for id in nonMarker where isTextFileFormat(id) { appendCandidate(id) }
            } else {
                hasUrl = false
                hasText = false
                appendFallbackCandidates(from: nonMarker, into: &fileCandidates)
            }
        } else {
            if hasNodeItem {
                // An Exact node puts a text file's caption and link in an item of their own
                // (`DragItems.swift`), so its `.txt` or `.csv` file item carries no words
                hasUrl = hasExactTextFile ? false : rawUrl
                hasText = hasExactTextFile ? false : rawText
            } else {
                // A file offered to open in place, such as a `.txt` from Files, carries no words,
                // so it never counts as `text/plain`
                hasUrl = false
                hasText = false
            }
            appendFallbackCandidates(from: nonMarker, into: &fileCandidates)
        }

        var fileMimes: [String] = []
        for id in fileCandidates {
            for mime in mimes(for: id) where !fileMimes.contains(where: { DragAccept.utf8Equal($0, mime) }) {
                fileMimes.append(mime)
            }
        }

        let custom = includeCustom ? customTypes(of: provider) : []
        return ExplicitInfo(
            fileCandidates: fileCandidates,
            fileMimes: fileMimes,
            hasText: hasText,
            hasUrl: hasUrl,
            customTypes: custom
        )
    }

    /// Whether `typeIdentifier` names a file format of plain text: in `public.plain-text`'s tree, not plain
    /// text itself, with a filename extension of its own (`.csv`, `.md`); `public.utf8-plain-text` has none
    private static func isTextFileFormat(_ typeIdentifier: String) -> Bool {
        guard let ut = UTType(typeIdentifier), ut != .plainText, ut.conforms(to: .plainText) else { return false }
        return ut.preferredFilenameExtension != nil
    }

    private static func appendFallbackCandidates(from nonMarker: [String], into candidates: inout [String]) {
        let flatRTFD = UTType.flatRTFD.identifier
        var declared: [String] = []
        var dynamic: [String] = []
        for id in nonMarker {
            if candidates.contains(id) || id == flatRTFD { continue }
            guard let ut = UTType(id), !ut.conforms(to: .url), !ut.conforms(to: .text) else { continue }
            if ut.isDeclared {
                if !declared.contains(id) { declared.append(id) }
            } else if ut.isDynamic {
                if !dynamic.contains(id) { dynamic.append(id) }
            }
        }
        for id in declared where !candidates.contains(id) { candidates.append(id) }
        for id in dynamic where !candidates.contains(id) { candidates.append(id) }
    }

    /// The lowercase MIME type of a type identifier: its `preferredMIMEType`, else
    /// its first `.mimeType` tag
    static func mimes(for typeIdentifier: String) -> [String] {
        guard let ut = UTType(typeIdentifier) else { return [] }
        if let preferred = ut.preferredMIMEType {
            let lower = DragAccept.lowerAscii(preferred)
            if !lower.isEmpty { return [lower] }
        }
        if let first = ut.tags[.mimeType]?.first {
            let lower = DragAccept.lowerAscii(first)
            if !lower.isEmpty { return [lower] }
        }
        return []
    }

    /// The offer's items for `providers`, the first at index `start`, the same
    /// over every target: custom types only at indices in `0..<256`, and, for a
    /// drag of the app's own, the custom data its snapshot holds where the item
    /// offers that type
    static func offerItems(of providers: [NSItemProvider], own: OwnDrag?, start: Int = 0) -> [DragAccept.OfferItem] {
        providers.enumerated().map { offset, provider in
            let index = start + offset
            let inCustomRange = index < DragAccept.maxDropCustomItems
            let info = explicitInfo(of: provider, includeCustom: inCustomRange)
            var local: (type: String, data: String)?
            if inCustomRange, let snap = own?.snapshot(for: provider, at: index),
               let ty = snap.customType, let data = snap.customData,
               info.customTypes.contains(where: { DragAccept.utf8Equal($0, ty) }) {
                local = (ty, data)
            }
            return DragAccept.OfferItem(
                hasText: info.hasText,
                hasUrl: info.hasUrl,
                hasFile: !info.fileCandidates.isEmpty,
                fileMimes: info.fileMimes,
                unknownFileType: false,
                provisionalUriList: false,
                provisionalTextLink: false,
                // UIKit gives a file's name only with the file, at the drop; `suggestedName` is optional
                unknownFileName: info.fileCandidates.contains(where: mayBeRegularFile),
                customTypes: info.customTypes,
                localCustomData: local
            )
        }
    }

    /// Whether a file candidate may load as a regular file, the only kind whose name an ending matches:
    /// not a folder or a package (LLP 1094.002 D2)
    private static func mayBeRegularFile(_ typeIdentifier: String) -> Bool {
        UTType(typeIdentifier)?.conforms(to: .directory) != true
    }

    /// One representation of an item to load at release (LLP 1094.002 D4). One that only an ending may
    /// take (`byName`) opens in place where the item offers it so, and keeps its own name; one that `files`
    /// or a listed MIME type takes loads as UIKit's copy, which carries the type's extension, so adding an
    /// ending never cancels a MIME match on an extensionless file.
    struct FileCandidate: Equatable {
        let typeIdentifier: String
        let byName: Bool
    }

    /// The most representations of one item loaded under a rule that names an ending, all started in
    /// UIKit's release callback
    private static let maxFileCandidatesPerItem = 32

    /// The representations of `info` to load for `rule`, in provider order (LLP 1094.002 D4). Under `files`,
    /// or a rule without an ending, the first the rule takes. Under a rule with an ending, whose name UIKit
    /// gives only with the file, each the rule may take, up to `maxFileCandidatesPerItem`: one a listed MIME
    /// type matches, and any other that may load as a regular file (`byName`). The first in provider order
    /// that loads and is taken is the item's file.
    static func fileCandidates(from info: ExplicitInfo, rule: DragAccept.DropAcceptRule) -> [FileCandidate] {
        guard rule.allowsAnyFile else { return [] }
        switch rule {
        case .omitted:
            return info.fileCandidates.first.map { [FileCandidate(typeIdentifier: $0, byName: false)] } ?? []
        case .none:
            return []
        case .tokens(let tokens):
            if tokens.contains(.files) {
                return info.fileCandidates.first.map { [FileCandidate(typeIdentifier: $0, byName: false)] } ?? []
            }
            if !rule.hasEndings {
                for id in info.fileCandidates {
                    if mimes(for: id).contains(where: { rule.allowsFileMime($0) }) {
                        return [FileCandidate(typeIdentifier: id, byName: false)]
                    }
                }
                return []
            }
            var out: [FileCandidate] = []
            for id in info.fileCandidates where out.count < maxFileCandidatesPerItem {
                if mimes(for: id).contains(where: { rule.allowsFileMime($0) }) {
                    out.append(FileCandidate(typeIdentifier: id, byName: false))
                } else if mayBeRegularFile(id) {
                    out.append(FileCandidate(typeIdentifier: id, byName: true))
                }
            }
            return out
        }
    }

    /// The first candidate identifier `rule` would try for `info`.
    static func chosenFileIdentifier(from info: ExplicitInfo, rule: DragAccept.DropAcceptRule) -> String? {
        fileCandidates(from: info, rule: rule).first?.typeIdentifier
    }

    private static func resolvedMimes(for url: URL) -> [String] {
        var out: [String] = []
        if let ut = (try? url.resourceValues(forKeys: [.contentTypeKey]))?.contentType {
            for m in mimes(for: ut.identifier) where !out.contains(where: { DragAccept.utf8Equal($0, m) }) {
                out.append(m)
            }
        }
        let ext = url.pathExtension
        if !ext.isEmpty, let ut = UTType(filenameExtension: ext) {
            for m in mimes(for: ut.identifier) where !out.contains(where: { DragAccept.utf8Equal($0, m) }) {
                out.append(m)
            }
        }
        return out
    }

    /// The file to copy and mint for the loaded `url` when `rule`, the `dropAccept` as it stood at release,
    /// takes it; none when it does not (LLP 1094.002 D4). `files` takes what loaded. A file type or an ending
    /// decides by the regular file `url` is or links to, its content type, extension and name, so a link
    /// `link.csv` to `notes.txt` is no CSV, and a folder, a dangling link or a missing file is refused.
    static func acceptedFile(_ url: URL, rule: DragAccept.DropAcceptRule) -> URL? {
        switch rule {
        case .omitted: return url
        case .none: return nil
        case .tokens(let tokens):
            if tokens.contains(.files) { return url }
            guard let regular = DragAccept.regularFile(of: url) else { return nil }
            return rule.allowsFile(mimes: resolvedMimes(for: regular), name: regular.lastPathComponent) ? regular : nil
        }
    }

    /// What one file candidate of an item gave: the copy of a file the rule takes, or why there is none
    private struct FileOutcome {
        let copy: URL?
        let refusal: String?

        init(copy: URL?, refusal: String?) {
            assert(copy == nil || refusal == nil, "a candidate gives a copy or a refusal, not both")
            (self.copy, self.refusal) = (copy, refusal)
        }
    }

    /// What the items drop as `rule` admits them, in their order, every load started
    /// in UIKit's release callback (`performDrop` or `willPerformDrop`): each file
    /// copied out of UIKit's temporary one into `folder`, made for this drop; each
    /// item's plain text, joined by line breaks; the first link; and the custom items.
    /// Custom data comes from the first 256 items only, each at most 64 KiB of valid
    /// UTF-8, and a value `reject` holds goes before the 1 MiB budget is charged in
    /// index order; files, text and links come from every item. An item's file is the
    /// first of its candidates in provider order that loads and is taken, settled once
    /// it and every candidate before it have reported: a later candidate still loading
    /// cannot change it, so its load is cancelled and its copy removed. `done` runs on
    /// the main queue once every item has settled and every other load has finished;
    /// an item none of whose candidates is taken, and a folder, are journaled (`log`)
    /// and left out. Nothing is minted here: the copies become the session's only when
    /// the drop is delivered.
    static func read(
        _ providers: [NSItemProvider],
        rule: DragAccept.DropAcceptRule = .omitted,
        reject: [String] = [],
        log: @escaping (String) -> Void,
        done: @escaping (_ files: [URL], _ text: String, _ url: String, _ items: [DragAccept.DecodedCustomItem], _ folder: URL) -> Void
    ) {
        dispatchPrecondition(condition: .onQueue(.main))
        let say = { (line: String) in DispatchQueue.main.async { log(line) } }
        var files = [URL?](repeating: nil, count: providers.count)
        var texts = [String?](repeating: nil, count: providers.count)
        var urls = [String?](repeating: nil, count: providers.count)
        let customLimit = min(providers.count, DragAccept.maxDropCustomItems)
        var decodedCustom = [DragAccept.DecodedCustomItem?](repeating: nil, count: customLimit)
        // Each item's file candidates in provider order, on the main queue: what each gave (`nil` until it
        // reports), its load, and whether the item's file is settled
        var outcomes = [[FileOutcome?]](repeating: [], count: providers.count)
        var loads = [[Progress]](repeating: [], count: providers.count)
        var settled = [Bool](repeating: false, count: providers.count)

        let group = DispatchGroup()
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("exact-dropped", isDirectory: true)
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        // Made once, before any file loads: a copy that arrives after the drop removed it finds no folder to go in
        var madeFolder = false

        if rule.acceptsCustom && providers.count > DragAccept.maxDropCustomItems {
            say("drop: skipped \(providers.count - DragAccept.maxDropCustomItems) custom items past the \(DragAccept.maxDropCustomItems)-item limit")
        }

        /// Removes `copy`, which no item delivers, with the folder of its own that `copied` made
        func discard(_ copy: URL) {
            do { try FileManager.default.removeItem(at: copy.deletingLastPathComponent()) } catch {
                log("drop: an unused copy of \(copy.lastPathComponent) could not be removed: \(error.localizedDescription)")
            }
        }

        /// Records what candidate `slot` of item `index` gave, and settles the item's file once the first
        /// candidate with a copy and every one before it have reported, or once all have
        func report(_ index: Int, _ slot: Int, _ outcome: FileOutcome) {
            dispatchPrecondition(condition: .onQueue(.main))
            guard !settled[index] else {
                if let copy = outcome.copy { discard(copy) }
                return
            }
            assert(outcomes[index][slot] == nil, "a candidate reports once")
            outcomes[index][slot] = outcome
            let known = outcomes[index].prefix { $0 != nil }
            let winner = known.firstIndex { $0?.copy != nil }
            guard winner != nil || known.count == outcomes[index].count else { return }
            settled[index] = true
            if let winner {
                files[index] = outcomes[index][winner]?.copy
                for (other, outcome) in outcomes[index].enumerated() where other != winner {
                    assert(other > winner || outcome?.copy == nil, "no candidate before the winner gave a copy")
                    if let copy = outcome?.copy { discard(copy) }
                    if outcome == nil { loads[index][other].cancel() }
                }
            } else {
                for refusal in outcomes[index].compactMap({ $0?.refusal }) { log(refusal) }
            }
            group.leave()
        }

        // Start every load before returning, as UIKit requires
        for (index, provider) in providers.enumerated() {
            // Custom data, from the first 256 items only
            if rule.acceptsCustom && index < customLimit {
                let offered = customTypes(of: provider)
                if let winner = rule.winningCustomType(from: offered), let appleId = DragAccept.appleCustomType(winner) {
                    group.enter()
                    _ = provider.loadDataRepresentation(forTypeIdentifier: appleId) { data, error in
                        var item: DragAccept.DecodedCustomItem?
                        if let data {
                            if data.count > DragAccept.maxCustomDataBytes {
                                say("drop: custom item \(index) (\(winner)) exceeds 64 KiB")
                            } else if let str = DragAccept.decodeStrictUTF8(data) {
                                item = DragAccept.DecodedCustomItem(index: index, customType: winner, data: str)
                            } else {
                                say("drop: custom item \(index) (\(winner)) is not valid UTF-8")
                            }
                        } else {
                            say("drop: custom item \(index) (\(winner)) did not arrive: \(error?.localizedDescription ?? "UIKit gave none")")
                        }
                        DispatchQueue.main.async {
                            decodedCustom[index] = item
                            group.leave()
                        }
                    }
                }
            }

            let openInPlace = rule.hasEndings ? Set(provider.registeredTypeIdentifiers(fileOptions: [.openInPlace])) : []
            let loadCandidates = { (candidates: [FileCandidate]) in
                guard !candidates.isEmpty else { return }
                assert(outcomes[index].isEmpty, "an item's candidates load once")
                if !madeFolder {
                    madeFolder = true
                    do { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) } catch {
                        say("drop: the folder for its files could not be made: \(error.localizedDescription)")
                    }
                }
                group.enter()
                outcomes[index] = Array(repeating: nil, count: candidates.count)
                for (slot, candidate) in candidates.enumerated() {
                    let finish = { (copy: URL?, refusal: String?) in
                        DispatchQueue.main.async { report(index, slot, FileOutcome(copy: copy, refusal: refusal)) }
                    }
                    let take = { (loaded: URL) -> (URL?, String?) in
                        guard let file = Self.acceptedFile(loaded, rule: rule) else {
                            return (nil, "drop: \(loaded.lastPathComponent) did not match dropAccept after resolution")
                        }
                        var copyError: String?
                        let copy = copied(file, into: folder) { copyError = $0 }
                        return (copy, copyError)
                    }
                    if candidate.byName && openInPlace.contains(candidate.typeIdentifier) {
                        // The file opened in place and the copy made in its stead are both read through a coordinator,
                        // which keeps a copy until it relinquishes its read (`NSItemProvider.h`)
                        loads[index].append(provider.loadInPlaceFileRepresentation(forTypeIdentifier: candidate.typeIdentifier) { url, _, error in
                            guard let url else {
                                return finish(nil, "drop: an item's file did not arrive: \(error?.localizedDescription ?? "UIKit gave none")")
                            }
                            let scoped = url.startAccessingSecurityScopedResource()
                            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                            var coordError: NSError?
                            var outcome: (URL?, String?) = (nil, nil)
                            NSFileCoordinator().coordinate(readingItemAt: url, options: [], error: &coordError) { accessURL in
                                outcome = take(accessURL)
                            }
                            if let coordError {
                                outcome.1 = outcome.1 ?? "drop: \(url.lastPathComponent) could not be read: \(coordError.localizedDescription)"
                            }
                            finish(outcome.0, outcome.1)
                        })
                    } else {
                        loads[index].append(provider.loadFileRepresentation(forTypeIdentifier: candidate.typeIdentifier) { url, error in
                            // UIKit removes its file once this returns, so it is checked against `rule` and copied here
                            guard let url else {
                                return finish(nil, "drop: an item's file did not arrive: \(error?.localizedDescription ?? "UIKit gave none")")
                            }
                            let outcome = take(url)
                            finish(outcome.0, outcome.1)
                        })
                    }
                }
                assert(loads[index].count == candidates.count, "every candidate's load started")
            }

            let loadWords = { (wantUrl: Bool, wantText: Bool) in
                if wantUrl {
                    group.enter()
                    _ = provider.loadObject(ofClass: URL.self) { link, _ in
                        DispatchQueue.main.async { urls[index] = link.flatMap { $0.isFileURL ? nil : $0.absoluteString }; group.leave() }
                    }
                }
                if wantText {
                    group.enter()
                    _ = provider.loadObject(ofClass: String.self) { words, _ in
                        DispatchQueue.main.async { texts[index] = words; group.leave() }
                    }
                }
            }

            // Files, text and links, from every item
            switch rule {
            case .omitted:
                switch kind(of: provider) {
                case .file(let type): loadCandidates([FileCandidate(typeIdentifier: type, byName: false)])
                case .words(let url, let text): loadWords(url, text)
                case .fileAndWords(let type, let url, let text): loadCandidates([FileCandidate(typeIdentifier: type, byName: false)]); loadWords(url, text)
                case .none:
                    say("drop: an item offers nothing to take (\(provider.registeredTypeIdentifiers.joined(separator: ", ")))")
                }
            case .none:
                break
            case .tokens:
                let info = explicitInfo(of: provider, includeCustom: false)
                loadCandidates(fileCandidates(from: info, rule: rule))
                loadWords(info.hasUrl && rule.allowsUrl, info.hasText && rule.allowsText)
            }
        }

        group.notify(queue: .main) {
            assert(outcomes.indices.allSatisfy { settled[$0] || outcomes[$0].isEmpty }, "every item with a file candidate settled")
            let (admitted, skippedBudget) = DragAccept.filterAndBudgetCustomItems(
                decodedCustom.compactMap { $0 },
                reject: reject
            )
            if skippedBudget > 0 {
                log("drop: skipped \(skippedBudget) custom items past the 1 MiB limit")
            }
            done(
                files.compactMap { $0 },
                texts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n"),
                urls.compactMap { $0 }.first ?? "",
                admitted,
                folder
            )
        }
    }

    /// A copy of the file `url` in a folder of its own under `folder`, so two
    /// items of one name both arrive; none for a folder (D4), a failed copy, or a
    /// `folder` the drop has already removed.
    private static func copied(_ url: URL, into folder: URL, say: (String) -> Void) -> URL? {
        if (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true {
            say("drop: \(url.lastPathComponent) is a folder; iOS drops files, not folders")
            return nil
        }
        let place = folder.appendingPathComponent(UUID().uuidString, isDirectory: true)
        let copy = place.appendingPathComponent(url.lastPathComponent)
        do {
            try FileManager.default.createDirectory(at: place, withIntermediateDirectories: false)
            try FileManager.default.copyItem(at: url, to: copy)
            return copy
        } catch {
            say("drop: \(url.lastPathComponent) could not be copied: \(error.localizedDescription)")
            return nil
        }
    }
}
#endif
