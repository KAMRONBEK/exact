// @ref LLP 1094.002 D1, D2, D3, D4, D7, D8 — what the Apple hosts share in taking a drop:
// the `dropAccept` grammar, the validation of custom drag data, the `DropReject` wire
// codec, matching an offer item by item, the three verdicts, and the budget of custom
// items at release. It matches `plan/src/drag_accept.rs` and passes every vector in
// `plan/src/drag_accept/cases.json`.
import Foundation

package enum DragAccept {
    /// The most UTF-8 bytes of a custom drag type (`x-exact/<name>`)
    package static let maxCustomTypeBytes = 100
    /// The prefix of Exact's custom drag types
    package static let customTypePrefix = "x-exact/"
    /// The most UTF-8 bytes of `<name>` in `x-exact/<name>`
    package static let maxCustomNameBytes = maxCustomTypeBytes - customTypePrefix.utf8.count
    /// The prefix of the Apple type identifier and pasteboard type that stands for `x-exact/<name>`, one to one
    package static let appleCustomTypePrefix = "dev.exact.type."
    /// The most UTF-8 bytes of one custom `data=` value (64 KiB)
    package static let maxCustomDataBytes = 65_536
    /// The most UTF-8 bytes of custom `items` that one drop delivers, in all (1 MiB)
    package static let maxDropCustomBytes = 1_048_576
    /// The most items of one drop read for custom data
    package static let maxDropCustomItems = 256
    /// The most bytes of a file ending token (`.csv`, `.tar.gz`)
    package static let maxFileEndingBytes = 16

    /// The registered IANA top-level media types that a file MIME type in
    /// `dropAccept` may name (LLP 1094.002 D2)
    package static let ianaFileFamilies: Set<String> = [
        "application", "audio", "font", "haptics", "image",
        "message", "model", "multipart", "text", "video",
    ]

    // MARK: ASCII and UTF-8 byte helpers, matching Rust's `trim_ascii`, `to_ascii_lowercase` and byte equality

    private static func isAsciiWhitespace(_ b: UInt8) -> Bool {
        b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0C || b == 0x0D
    }

    private static func isAsciiLower(_ b: UInt8) -> Bool { b >= 0x61 && b <= 0x7A }
    private static func isAsciiDigit(_ b: UInt8) -> Bool { b >= 0x30 && b <= 0x39 }

    package static func trimAscii(_ s: String) -> String {
        let bytes = Array(s.utf8)
        var start = 0
        var end = bytes.count
        while start < end && isAsciiWhitespace(bytes[start]) { start += 1 }
        while end > start && isAsciiWhitespace(bytes[end - 1]) { end -= 1 }
        if start == 0 && end == bytes.count { return s }
        return String(decoding: bytes[start..<end], as: UTF8.self)
    }

    package static func lowerAscii(_ s: String) -> String {
        var bytes = Array(s.utf8)
        var changed = false
        for i in bytes.indices {
            if bytes[i] >= 0x41 && bytes[i] <= 0x5A {
                bytes[i] &+= 32
                changed = true
            }
        }
        return changed ? String(decoding: bytes, as: UTF8.self) : s
    }

    /// Byte-for-byte UTF-8 equality, unlike Swift's `String ==`, which compares by Unicode canonical equivalence
    package static func utf8Equal(_ a: String, _ b: String) -> Bool {
        a.utf8.elementsEqual(b.utf8)
    }

    private static func splitOnce(_ s: String, byte: UInt8) -> (String, String)? {
        let bytes = Array(s.utf8)
        guard let idx = bytes.firstIndex(of: byte) else { return nil }
        let lhs = String(decoding: bytes[..<idx], as: UTF8.self)
        let rhs = String(decoding: bytes[(idx + 1)...], as: UTF8.self)
        return (lhs, rhs)
    }

    private static func splitAll(_ s: String, byte: UInt8) -> [String] {
        let bytes = Array(s.utf8)
        var out: [String] = []
        var start = 0
        for i in bytes.indices where bytes[i] == byte {
            out.append(String(decoding: bytes[start..<i], as: UTF8.self))
            start = i + 1
        }
        out.append(String(decoding: bytes[start...], as: UTF8.self))
        return out
    }

    // MARK: Custom type grammar and Apple type identifiers

    /// Whether `name` matches `^[a-z0-9][a-z0-9.-]*$` within `maxCustomNameBytes`
    package static func isValidCustomName(_ name: String) -> Bool {
        let bytes = Array(name.utf8)
        guard !bytes.isEmpty && bytes.count <= maxCustomNameBytes else { return false }
        let first = bytes[0]
        guard isAsciiLower(first) || isAsciiDigit(first) else { return false }
        for b in bytes.dropFirst() {
            if !(isAsciiLower(b) || isAsciiDigit(b) || b == 0x2E || b == 0x2D) { return false }
        }
        return true
    }

    /// The `<name>` of a valid custom drag type `x-exact/<name>`
    package static func customTypeName(_ ty: String) -> String? {
        let bytes = Array(ty.utf8)
        let prefix = Array(customTypePrefix.utf8)
        guard bytes.count <= maxCustomTypeBytes, bytes.count > prefix.count else { return nil }
        for i in prefix.indices where bytes[i] != prefix[i] { return nil }
        let name = String(decoding: bytes[prefix.count...], as: UTF8.self)
        return isValidCustomName(name) ? name : nil
    }

    /// Whether `ty` is a valid custom drag type: `^x-exact/[a-z0-9][a-z0-9.-]*$` in 100 bytes at most
    package static func isValidCustomType(_ ty: String) -> Bool {
        customTypeName(ty) != nil
    }

    /// Apple's `dev.exact.type.<name>` for a valid custom type `x-exact/<name>`
    package static func appleCustomType(_ ty: String) -> String? {
        customTypeName(ty).map { appleCustomTypePrefix + $0 }
    }

    /// `x-exact/<name>` for an Apple type identifier or pasteboard type that matches
    /// `^dev\.exact\.type\.([a-z0-9][a-z0-9.-]*)$` with a `<name>` of 92 bytes at most.
    /// It reads the raw string, before any `UTType` lookup.
    package static func fromAppleCustomType(_ raw: String) -> String? {
        let bytes = Array(raw.utf8)
        let prefix = Array(appleCustomTypePrefix.utf8)
        guard bytes.count > prefix.count else { return nil }
        for i in prefix.indices where bytes[i] != prefix[i] { return nil }
        let name = String(decoding: bytes[prefix.count...], as: UTF8.self)
        return isValidCustomName(name) ? customTypePrefix + name : nil
    }

    /// Whether an Apple identifier is in the reserved `dev.exact.type.*`
    /// namespace, which no file candidate list includes
    package static func isReservedAppleCustomType(_ raw: String) -> Bool {
        let bytes = Array(raw.utf8)
        let prefix = Array(appleCustomTypePrefix.utf8)
        guard bytes.count >= prefix.count else { return false }
        for i in prefix.indices where bytes[i] != prefix[i] { return false }
        return true
    }

    /// Whether `data` fits the 64 KiB UTF-8 bound of `DataTransfer(data=)`
    /// The agent's drag from outside the window as one value to compare a held one with: each part's count, then its
    /// paths, words and custom pairs, byte for byte as `dropReject` compares values (LLP 1094.002 D2, D6)
    package static func agentOffer(paths: [String], text: String, url: String, items: [(type: String, data: String)]) -> [[UInt8]] {
        ([String(paths.count)] + paths + [text, url, String(items.count)] + items.flatMap { [$0.type, $0.data] }).map { Array($0.utf8) }
    }

    package static func isValidCustomData(_ data: String) -> Bool {
        data.utf8.count <= maxCustomDataBytes
    }

    /// Whether `ending` is a canonical lowercase file ending (`.csv`, `.tar.gz`): `.` first, 2 to 16
    /// bytes of lowercase ASCII letters, digits, `+` or `.`, and not `.` last (LLP 1094.002 D2)
    package static func isValidFileEnding(_ ending: String) -> Bool {
        let bytes = Array(ending.utf8)
        guard bytes.count >= 2, bytes.count <= maxFileEndingBytes, bytes[0] == 0x2E, bytes[bytes.count - 1] != 0x2E else { return false }
        return bytes.dropFirst().allSatisfy { isAsciiLower($0) || isAsciiDigit($0) || $0 == 0x2B || $0 == 0x2E }
    }

    /// The regular file on disk that `url` is, or resolves to when it is a symbolic link; none for a
    /// folder (a package among them), a special file, a dangling link or a file that is gone
    /// (LLP 1094.002 D2, D4). A non-link keeps `url` itself so staging paths and scopes stay intact.
    package static func regularFile(of url: URL) -> URL? {
        guard url.isFileURL else { return nil }
        var probe = url
        probe.removeAllCachedResourceValues()
        var target = (try? probe.resourceValues(forKeys: [.isSymbolicLinkKey]))?.isSymbolicLink == true
            ? probe.resolvingSymlinksInPath()
            : probe
        target.removeAllCachedResourceValues()
        let values = try? target.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
        return values?.isRegularFile == true && values?.isSymbolicLink != true ? target : nil
    }

    private static func isValidMimeSubtype(_ sub: String) -> Bool {
        let bytes = Array(sub.utf8)
        guard !bytes.isEmpty else { return false }
        let first = bytes[0]
        guard isAsciiLower(first) || isAsciiDigit(first) else { return false }
        for b in bytes.dropFirst() {
            if !(isAsciiLower(b) || isAsciiDigit(b) || b == 0x2E || b == 0x2B || b == 0x2D) { return false }
        }
        return true
    }

    // MARK: `dropAccept` tokens and rule

    package enum AcceptToken: Equatable, Hashable {
        case textPlain
        case textUriList
        case files
        case fileMimeWildcard(String)
        case fileMimeExact(String)
        case ending(String)
        case custom(String)

        package var string: String {
            switch self {
            case .textPlain: return "text/plain"
            case .textUriList: return "text/uri-list"
            case .files: return "files"
            case .fileMimeWildcard(let family): return "\(family)/*"
            case .fileMimeExact(let mime): return mime
            case .ending(let ending): return ending
            case .custom(let ty): return ty
            }
        }

        package var isFilePredicate: Bool {
            switch self {
            case .files, .fileMimeWildcard, .fileMimeExact, .ending: return true
            case .textPlain, .textUriList, .custom: return false
            }
        }

        package var isCustom: Bool {
            if case .custom = self { return true }
            return false
        }

        package var isEnding: Bool {
            if case .ending = self { return true }
            return false
        }

        package func matchesFileMime(_ mime: String) -> Bool {
            let lower = DragAccept.lowerAscii(mime)
            switch self {
            case .files: return true
            case .fileMimeWildcard(let family):
                guard let (fam, sub) = DragAccept.splitOnce(lower, byte: 0x2F) else { return false }
                return DragAccept.utf8Equal(fam, family) && !sub.utf8.isEmpty
            case .fileMimeExact(let want):
                return DragAccept.utf8Equal(lower, want)
            case .textPlain, .textUriList, .ending, .custom:
                return false
            }
        }

        /// Whether `name`, ASCII-lowercased, ends with this file ending, compared as UTF-8 bytes
        package func matchesFileName(_ name: String) -> Bool {
            guard case .ending(let ending) = self else { return false }
            assert(DragAccept.isValidFileEnding(ending), "an ending token is canonical: \(ending)")
            let tail = name.utf8.suffix(ending.utf8.count)
            return tail.count == ending.utf8.count
                && zip(tail, ending.utf8).allSatisfy { ($0 >= 0x41 && $0 <= 0x5A ? $0 &+ 32 : $0) == $1 }
        }
    }

    private static func parseSingleToken(_ lower: String) -> AcceptToken? {
        if utf8Equal(lower, "files") { return .files }
        if utf8Equal(lower, "text/plain") { return .textPlain }
        if utf8Equal(lower, "text/uri-list") { return .textUriList }
        if lower.utf8.first == 0x2E { return isValidFileEnding(lower) ? .ending(lower) : nil }
        if lower.utf8.starts(with: customTypePrefix.utf8) {
            return isValidCustomType(lower) ? .custom(lower) : nil
        }
        guard let (family, sub) = splitOnce(lower, byte: 0x2F), ianaFileFamilies.contains(family) else { return nil }
        if utf8Equal(sub, "*") { return .fileMimeWildcard(family) }
        return isValidMimeSubtype(sub) ? .fileMimeExact(lower) : nil
    }

    package enum DropAcceptRule: Equatable {
        case omitted
        case none
        case tokens([AcceptToken])

        package var acceptsCustom: Bool {
            if case .tokens(let tokens) = self { return tokens.contains { $0.isCustom } }
            return false
        }

        package var explicitTakesFilesOrCustom: Bool {
            if case .tokens(let tokens) = self { return tokens.contains { $0.isFilePredicate || $0.isCustom } }
            return false
        }

        package var allowsText: Bool {
            switch self {
            case .omitted: return true
            case .none: return false
            case .tokens(let tokens): return tokens.contains(.textPlain)
            }
        }

        package var allowsUrl: Bool {
            switch self {
            case .omitted: return true
            case .none: return false
            case .tokens(let tokens): return tokens.contains(.textUriList)
            }
        }

        package var allowsAnyFile: Bool {
            switch self {
            case .omitted: return true
            case .none: return false
            case .tokens(let tokens): return tokens.contains { $0.isFilePredicate }
            }
        }

        package var hasEndings: Bool {
            if case .tokens(let tokens) = self { return tokens.contains(where: \.isEnding) }
            return false
        }

        package func allowsFileMime(_ mime: String) -> Bool {
            switch self {
            case .omitted: return true
            case .none: return false
            case .tokens(let tokens): return tokens.contains { $0.matchesFileMime(mime) }
            }
        }

        /// Whether a regular file is taken at the drop, by its MIME types or its resolved name;
        /// a folder, which has no name here, matches no ending (LLP 1094.002 D4)
        package func allowsFile(mimes: [String], name: String?) -> Bool {
            switch self {
            case .omitted: return true
            case .none: return false
            case .tokens(let tokens):
                return tokens.contains { tok in
                    switch tok {
                    case .files: return true
                    case .fileMimeWildcard, .fileMimeExact: return mimes.contains { tok.matchesFileMime($0) }
                    case .ending: return name.map(tok.matchesFileName) == true
                    case .textPlain, .textUriList, .custom: return false
                    }
                }
            }
        }

        package func winningCustomType(from offeredCustomTypes: [String]) -> String? {
            guard case .tokens(let tokens) = self else { return nil }
            for tok in tokens {
                if case .custom(let name) = tok, offeredCustomTypes.contains(where: { DragAccept.utf8Equal($0, name) }) {
                    return name
                }
            }
            return nil
        }

        package var customTypes: [String] {
            guard case .tokens(let tokens) = self else { return [] }
            return tokens.compactMap { if case .custom(let ty) = $0 { return ty }; return nil }
        }
    }

    package enum DropAcceptError: Error, Equatable {
        case emptyLiteral
        case mixedNone
        case invalidToken(String)
    }

    package static func parseDropAcceptLiteral(_ raw: String) -> Result<DropAcceptRule, DropAcceptError> {
        if trimAscii(raw).utf8.isEmpty { return .failure(.emptyLiteral) }
        let parts = splitAll(raw, byte: 0x2C).map { lowerAscii(trimAscii($0)) }
        if parts.contains(where: { utf8Equal($0, "none") }) {
            return parts.count == 1 ? .success(.none) : .failure(.mixedNone)
        }
        var tokens: [AcceptToken] = []
        tokens.reserveCapacity(parts.count)
        for part in parts {
            if part.utf8.isEmpty { return .failure(.invalidToken("")) }
            guard let tok = parseSingleToken(part) else { return .failure(.invalidToken(part)) }
            if !tokens.contains(tok) { tokens.append(tok) }
        }
        return .success(.tokens(tokens))
    }

    package static func parseDropAcceptBound(_ raw: String?) -> (rule: DropAcceptRule, refusals: [String]) {
        guard let raw else { return (.omitted, []) }
        if trimAscii(raw).utf8.isEmpty { return (.none, []) }
        let parts = splitAll(raw, byte: 0x2C).map { lowerAscii(trimAscii($0)) }
        if parts.contains(where: { utf8Equal($0, "none") }) {
            if parts.count == 1 { return (.none, []) }
            return (.none, ["dropAccept: refused: `none` cannot be combined with other tokens"])
        }
        var tokens: [AcceptToken] = []
        var refused: [String] = []
        for part in parts {
            if part.utf8.isEmpty {
                refused.append("dropAccept: refused: empty token")
                continue
            }
            if let tok = parseSingleToken(part) {
                if !tokens.contains(tok) { tokens.append(tok) }
            } else {
                refused.append("dropAccept: refused: invalid token \"\(part)\"")
            }
        }
        return tokens.isEmpty ? (.none, refused) : (.tokens(tokens), refused)
    }

    // MARK: The `DropReject` wire codec and byte-equal membership

    package static func encodeDropReject(_ values: [String]) -> String {
        let hex: [UInt8] = Array("0123456789ABCDEF".utf8)
        var out: [UInt8] = []
        for v in values {
            for b in v.utf8 {
                let unreserved = (b >= 0x30 && b <= 0x39)
                    || (b >= 0x41 && b <= 0x5A)
                    || (b >= 0x61 && b <= 0x7A)
                    || b == 0x2D || b == 0x5F || b == 0x2E || b == 0x21
                    || b == 0x7E || b == 0x2A || b == 0x27 || b == 0x28 || b == 0x29
                if unreserved {
                    out.append(b)
                } else {
                    out.append(0x25) // '%'
                    out.append(hex[Int(b >> 4)])
                    out.append(hex[Int(b & 0x0F)])
                }
            }
            out.append(0x0A) // '\n'
        }
        return String(decoding: out, as: UTF8.self)
    }

    /// Decodes a `DropReject` prop (LLP 1094.002 D7): every entry ends with `\n`,
    /// so the one trailing `\n` goes before the split on `\n`, and each entry is
    /// percent-decoded as strict UTF-8. So `""` decodes as `[]`, `"\n"` as `[""]`
    /// and `"\n\n"` as `["", ""]`. Nil for a malformed encoding.
    package static func decodeDropReject(_ raw: String) -> [String]? {
        let bytes = Array(raw.utf8)
        if bytes.isEmpty { return [] }
        guard bytes.last == 0x0A else { return nil }
        let body = bytes.dropLast()
        var out: [String] = []
        var start = body.startIndex
        for i in body.indices where body[i] == 0x0A {
            guard let decoded = percentDecodeUtf8(body[start..<i]) else { return nil }
            out.append(decoded)
            start = i + 1
        }
        guard let decoded = percentDecodeUtf8(body[start..<body.endIndex]) else { return nil }
        out.append(decoded)
        return out
    }

    /// Decodes strict RFC 3629 UTF-8, keeping a leading byte order mark, which Foundation's decoding strips
    package static func decodeStrictUTF8<C: Collection>(_ bytes: C) -> String? where C.Element == UInt8 {
        var decoder = UTF8()
        var iter = bytes.makeIterator()
        var scalars = String.UnicodeScalarView()
        while true {
            switch decoder.decode(&iter) {
            case .scalarValue(let scalar):
                scalars.append(scalar)
            case .emptyInput:
                return String(scalars)
            case .error:
                return nil
            }
        }
    }

    private static func percentDecodeUtf8(_ slice: ArraySlice<UInt8>) -> String? {
        var out: [UInt8] = []
        out.reserveCapacity(slice.count)
        var i = slice.startIndex
        while i < slice.endIndex {
            let b = slice[i]
            if b == 0x25 {
                let hiIdx = i + 1
                let loIdx = i + 2
                guard loIdx < slice.endIndex,
                      let hi = hexNibble(slice[hiIdx]),
                      let lo = hexNibble(slice[loIdx]) else { return nil }
                out.append((hi << 4) | lo)
                i += 3
            } else {
                out.append(b)
                i += 1
            }
        }
        return decodeStrictUTF8(out)
    }

    private static func hexNibble(_ b: UInt8) -> UInt8? {
        switch b {
        case 0x30...0x39: return b - 0x30
        case 0x61...0x66: return b - 0x61 + 10
        case 0x41...0x46: return b - 0x41 + 10
        default: return nil
        }
    }

    /// Whether `reject` holds `value`, byte for byte in UTF-8 (LLP 1094.002 D2)
    package static func isRejectedValue(_ value: String, in reject: [String]) -> Bool {
        reject.contains { utf8Equal($0, value) }
    }

    // MARK: Offer matching item by item, types, verdict and budget

    package struct OfferItem: Equatable {
        package var hasText: Bool
        package var hasUrl: Bool
        package var hasFile: Bool
        package var fileMimes: [String]
        package var unknownFileType: Bool
        package var provisionalUriList: Bool
        package var provisionalTextLink: Bool
        /// The resolved regular file's name, where the host reads it while the drag moves; none for a folder
        package var fileName: String?
        /// A file whose name the host cannot read until the drop: it matches an ending token provisionally
        package var unknownFileName: Bool
        package var customTypes: [String]
        package var localCustomData: (type: String, data: String)?

        package init(
            hasText: Bool = false,
            hasUrl: Bool = false,
            hasFile: Bool = false,
            fileMimes: [String] = [],
            unknownFileType: Bool = false,
            provisionalUriList: Bool = false,
            provisionalTextLink: Bool = false,
            fileName: String? = nil,
            unknownFileName: Bool = false,
            customTypes: [String] = [],
            localCustomData: (type: String, data: String)? = nil
        ) {
            assert(fileName == nil || !unknownFileName, "a file's name is read or unseen, not both")
            assert(!unknownFileName || hasFile, "only a file item can have an unseen file name")
            assert(fileName == nil || hasFile, "only a file item can have a file name")
            self.hasText = hasText
            self.hasUrl = hasUrl
            self.hasFile = hasFile
            self.fileMimes = fileMimes
            self.unknownFileType = unknownFileType
            self.provisionalUriList = provisionalUriList
            self.provisionalTextLink = provisionalTextLink
            self.fileName = fileName
            self.unknownFileName = unknownFileName
            self.customTypes = customTypes
            self.localCustomData = localCustomData
        }

        package static func == (lhs: OfferItem, rhs: OfferItem) -> Bool {
            lhs.hasText == rhs.hasText
                && lhs.hasUrl == rhs.hasUrl
                && lhs.hasFile == rhs.hasFile
                && lhs.fileMimes == rhs.fileMimes
                && lhs.unknownFileType == rhs.unknownFileType
                && lhs.provisionalUriList == rhs.provisionalUriList
                && lhs.provisionalTextLink == rhs.provisionalTextLink
                && (lhs.fileName == nil) == (rhs.fileName == nil)
                && DragAccept.utf8Equal(lhs.fileName ?? "", rhs.fileName ?? "")
                && lhs.unknownFileName == rhs.unknownFileName
                && lhs.customTypes == rhs.customTypes
                && lhs.localCustomData?.type == rhs.localCustomData?.type
                && ((lhs.localCustomData == nil && rhs.localCustomData == nil)
                    || (lhs.localCustomData != nil && rhs.localCustomData != nil
                        && DragAccept.utf8Equal(lhs.localCustomData!.data, rhs.localCustomData!.data)))
        }

        package func matchesNonCustom(_ rule: DropAcceptRule) -> Bool {
            switch rule {
            case .omitted:
                return hasFile || unknownFileType || provisionalUriList || hasText || hasUrl || provisionalTextLink
            case .none:
                return false
            case .tokens(let tokens):
                return tokens.contains { tok in
                    switch tok {
                    case .textPlain:
                        return hasText || provisionalTextLink
                    case .textUriList:
                        return hasUrl || provisionalUriList || provisionalTextLink
                    case .files:
                        return hasFile || unknownFileType || provisionalUriList
                    case .fileMimeWildcard, .fileMimeExact:
                        return unknownFileType || provisionalUriList || (hasFile && fileMimes.contains { tok.matchesFileMime($0) })
                    case .ending:
                        return unknownFileName || provisionalUriList || (hasFile && fileName.map(tok.matchesFileName) == true)
                    case .custom:
                        return false
                    }
                }
            }
        }

        package func matchesCustom(_ rule: DropAcceptRule, reject: [String], localProvenance: Bool) -> Bool {
            guard let winner = rule.winningCustomType(from: customTypes) else { return false }
            if !localProvenance { return true }
            if let local = localCustomData, DragAccept.utf8Equal(local.type, winner) {
                return !DragAccept.isRejectedValue(local.data, in: reject)
            }
            return true
        }

        package func matches(_ rule: DropAcceptRule, reject: [String], localProvenance: Bool) -> Bool {
            matchesNonCustom(rule) || matchesCustom(rule, reject: reject, localProvenance: localProvenance)
        }
    }

    package static func offerAccepts(_ items: [OfferItem], rule: DropAcceptRule, reject: [String], localProvenance: Bool) -> Bool {
        items.contains { $0.matches(rule, reject: reject, localProvenance: localProvenance) }
    }

    package static func countMatchingItems(_ items: [OfferItem], rule: DropAcceptRule, reject: [String], localProvenance: Bool) -> Int {
        items.reduce(0) { $0 + ($1.matches(rule, reject: reject, localProvenance: localProvenance) ? 1 : 0) }
    }

    /// `DragEvent.types` for the offer: lowercase, each once, in UTF-8 byte order,
    /// and the same over every target (LLP 1094.002 D1)
    package static func offerTypes(_ items: [OfferItem]) -> [String] {
        var set = Set<String>()
        for item in items {
            if item.hasText || item.provisionalTextLink { set.insert("text/plain") }
            if item.hasUrl || item.provisionalUriList { set.insert("text/uri-list") }
            if item.hasFile || item.unknownFileType {
                set.insert("files")
                for mime in item.fileMimes {
                    let lower = lowerAscii(mime)
                    if let (fam, sub) = splitOnce(lower, byte: 0x2F), ianaFileFamilies.contains(fam), !sub.utf8.isEmpty {
                        set.insert(lower)
                    }
                }
            }
            for custom in item.customTypes where isValidCustomType(custom) {
                set.insert(custom)
            }
        }
        return set.sorted { $0.utf8.lexicographicallyPrecedes($1.utf8) }
    }

    package enum Verdict: Equatable {
        case cancel
        case copy
        case forbidden
    }

    package static func computeVerdict(
        hasDrop: Bool,
        sourceAllowsCopy: Bool,
        fieldKeepsNative: Bool,
        isOwnSourceSelfHover: Bool,
        accepts: Bool
    ) -> Verdict {
        if !hasDrop || fieldKeepsNative { return .cancel }
        if sourceAllowsCopy && accepts { return .copy }
        if isOwnSourceSelfHover { return .cancel }
        return .forbidden
    }

    package struct DecodedCustomItem: Equatable {
        package let index: Int
        package let customType: String
        package let data: String

        package init(index: Int, customType: String, data: String) {
            self.index = index
            self.customType = customType
            self.data = data
        }

        package static func == (lhs: DecodedCustomItem, rhs: DecodedCustomItem) -> Bool {
            lhs.index == rhs.index
                && DragAccept.utf8Equal(lhs.customType, rhs.customType)
                && DragAccept.utf8Equal(lhs.data, rhs.data)
        }
    }

    /// The custom items a drop delivers at release, the same on every run (LLP 1094.002 D1): those
    /// with an index in `0..<256`, a valid custom type and at most 64 KiB of UTF-8 data, the first for
    /// each index, in index order. A value `reject` holds, byte for byte, goes before it counts against
    /// the 1 MiB budget, which the rest are charged in index order; `skippedBudget` counts those left out.
    package static func filterAndBudgetCustomItems(
        _ decoded: [DecodedCustomItem],
        reject: [String]
    ) -> (admitted: [DecodedCustomItem], skippedBudget: Int) {
        let valid = decoded
            .filter { $0.index >= 0 && $0.index < maxDropCustomItems && isValidCustomType($0.customType) && isValidCustomData($0.data) }
            .sorted { $0.index < $1.index }

        var deduped: [DecodedCustomItem] = []
        deduped.reserveCapacity(valid.count)
        var lastIndex: Int?
        for item in valid {
            if lastIndex == item.index { continue }
            lastIndex = item.index
            deduped.append(item)
        }

        var admitted: [DecodedCustomItem] = []
        admitted.reserveCapacity(deduped.count)
        var used = 0
        var skippedBudget = 0
        for item in deduped {
            if isRejectedValue(item.data, in: reject) { continue }
            let len = item.data.utf8.count
            if used + len > maxDropCustomBytes {
                skippedBudget += 1
                continue
            }
            used += len
            admitted.append(item)
        }
        return (admitted, skippedBudget)
    }

    /// The rule and reject list that a node's `dropAccept` and `dropReject` props make, with the refusals to log
    package static func rule(of props: [String: String]) -> (rule: DropAcceptRule, reject: [String], refusals: [String]) {
        let parsed = parseDropAcceptBound(props["dropAccept"])
        var refusals = parsed.refusals
        let reject: [String]
        if let rawReject = props["dropReject"] {
            if let decoded = decodeDropReject(rawReject) {
                reject = decoded
            } else {
                reject = []
                refusals.append("dropReject: refused: malformed wire encoding")
            }
        } else {
            reject = []
        }
        return (parsed.rule, reject, refusals)
    }

    /// `types` as a JSON array (`["files","image/jpeg"]`) for wire kinds 55, 56 and 71
    package static func typesJSON(_ types: [String]) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: types, options: [.withoutEscapingSlashes]) else { return "[]" }
        return String(decoding: data, as: UTF8.self)
    }

    /// `[files, text, url, types, items]` as JSON for wire kind 38 (`drop`)
    package static func dropJSON(files: [String], text: String, url: String, types: [String], items: [DecodedCustomItem]) -> String? {
        let rawItems: [[Any]] = items.map { [$0.index, $0.customType, $0.data] }
        let payload: [Any] = [files, text, url, types, rawItems]
        guard let data = try? JSONSerialization.data(withJSONObject: payload, options: [.withoutEscapingSlashes]) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
