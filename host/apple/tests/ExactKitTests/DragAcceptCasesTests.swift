import XCTest
@testable import ExactKit

/// Every vector of `plan/src/drag_accept/cases.json`, which the plan's Rust
/// `drag_accept` shares, run through the Apple hosts' `DragAccept` (LLP 1094.002 D8).
final class DragAcceptCasesTests: XCTestCase {
    private struct Cases: Decodable {
        let custom_types: [CustomTypeCase]
        let apple_types: [AppleTypeCase]
        let drop_accept_literals: [DropAcceptLiteralCase]
        let drop_accept_bound: [DropAcceptBoundCase]
        let drop_reject_wire: [DropRejectWireCase]
        let drop_reject_equality: [DropRejectEqCase]
        let offer_matching: [OfferMatchCase]
        let golden_items: [GoldenItemsCase]
        let budget_ordering: [BudgetCase]
        let negative_wire: [String: [String]]
        let ending_literals: [DropAcceptLiteralCase]
        let ending_bound: [DropAcceptBoundCase]
        let ending_matching: [OfferMatchCase]
    }

    private struct CustomTypeCase: Decodable { let input: String; let valid: Bool }
    private struct AppleTypeCase: Decodable { let raw: String; let exact: String?; let reserved: Bool }
    private struct DropAcceptLiteralCase: Decodable { let input: String; let ok: Bool; let tokens: [String]?; let is_none: Bool? }
    private struct DropAcceptBoundCase: Decodable { let input: String?; let kind: String; let tokens: [String]; let refusals: Int }
    private struct DropRejectWireCase: Decodable { let wire: String; let decoded: [String]? }
    private struct DropRejectEqCase: Decodable { let value: String; let reject: [String]; let rejected: Bool }

    private struct OfferItemJson: Decodable {
        let has_text: Bool?
        let has_url: Bool?
        let has_file: Bool?
        let file_mimes: [String]?
        let unknown_file_type: Bool?
        let provisional_uri_list: Bool?
        let provisional_text_link: Bool?
        let file_name: String?
        let unknown_file_name: Bool?
        let custom_types: [String]?
        let local_custom_data: [String]?

        var item: DragAccept.OfferItem {
            DragAccept.OfferItem(
                hasText: has_text ?? false,
                hasUrl: has_url ?? false,
                hasFile: has_file ?? false,
                fileMimes: file_mimes ?? [],
                unknownFileType: unknown_file_type ?? false,
                provisionalUriList: provisional_uri_list ?? false,
                provisionalTextLink: provisional_text_link ?? false,
                fileName: file_name,
                unknownFileName: unknown_file_name ?? false,
                customTypes: custom_types ?? [],
                localCustomData: local_custom_data.flatMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
            )
        }
    }

    private struct OfferMatchCase: Decodable {
        let name: String
        let accept: String?
        let reject: [String]?
        let local_provenance: Bool?
        let items: [OfferItemJson]
        let expected: Bool
        let expected_types: [String]?
        let expected_count: Int?
    }

    private struct GoldenItemsCase: Decodable {
        let name: String
        let accept: String
        let offered: [[String]]
        let expected_winners: [String?]
    }

    private struct RepeatStringJson: Decodable {
        let char: String
        let len: Int
    }

    private struct BudgetItemJson: Decodable {
        let index: Int
        let type: String
        let data_len: Int
        let data: String?
        let data_char: String?
    }

    private struct BudgetCase: Decodable {
        let name: String
        let reject: [String]
        let reject_repeat: [RepeatStringJson]?
        let items: [BudgetItemJson]
        let expected_indices: [Int]
        let expected_skipped_budget: Int
    }

    func testSharedCasesJsonMatchesSwiftImplementation() throws {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .appendingPathComponent("../../../../plan/src/drag_accept/cases.json")
            .standardizedFileURL
        let raw = try Data(contentsOf: url)
        let cases = try JSONDecoder().decode(Cases.self, from: raw)

        for c in cases.custom_types {
            XCTAssertEqual(DragAccept.isValidCustomType(c.input), c.valid, "custom_type \(c.input.debugDescription)")
            if c.valid {
                let apple = try XCTUnwrap(DragAccept.appleCustomType(c.input), "apple mapping for \(c.input)")
                XCTAssertEqual(DragAccept.fromAppleCustomType(apple), c.input)
            }
        }

        for c in cases.apple_types {
            XCTAssertEqual(DragAccept.fromAppleCustomType(c.raw), c.exact, "apple_type \(c.raw)")
            XCTAssertEqual(DragAccept.isReservedAppleCustomType(c.raw), c.reserved, "apple reserved \(c.raw)")
        }

        for c in cases.drop_accept_literals + cases.ending_literals {
            let parsed = DragAccept.parseDropAcceptLiteral(c.input)
            switch parsed {
            case .success(let rule):
                XCTAssertTrue(c.ok, "expected failure for literal \(c.input.debugDescription)")
                if c.is_none == true {
                    XCTAssertEqual(rule, .none, "literal \(c.input)")
                } else if let expectedTokens = c.tokens {
                    guard case .tokens(let got) = rule else {
                        return XCTFail("expected tokens for \(c.input)")
                    }
                    XCTAssertEqual(got.map(\.string), expectedTokens, "literal \(c.input)")
                }
            case .failure:
                XCTAssertFalse(c.ok, "expected success for literal \(c.input.debugDescription)")
            }
        }

        for c in cases.drop_accept_bound + cases.ending_bound {
            let (rule, refusals) = DragAccept.parseDropAcceptBound(c.input)
            XCTAssertEqual(refusals.count, c.refusals, "bound refusals \(String(describing: c.input))")
            switch c.kind {
            case "omitted":
                XCTAssertEqual(rule, .omitted)
            case "none":
                XCTAssertEqual(rule, .none)
            case "tokens":
                guard case .tokens(let got) = rule else {
                    return XCTFail("expected tokens for \(String(describing: c.input))")
                }
                XCTAssertEqual(got.map(\.string), c.tokens, "bound tokens \(String(describing: c.input))")
            default:
                XCTFail("unknown kind \(c.kind)")
            }
        }

        for c in cases.drop_reject_wire {
            let got = DragAccept.decodeDropReject(c.wire)
            if let expected = c.decoded {
                let actual = try XCTUnwrap(got, "expected decoded for \(c.wire.debugDescription)")
                XCTAssertEqual(actual.count, expected.count, "dropReject count \(c.wire.debugDescription)")
                for (a, b) in zip(actual, expected) {
                    XCTAssertTrue(DragAccept.utf8Equal(a, b), "dropReject item mismatch")
                }
                let reencoded = DragAccept.encodeDropReject(expected)
                XCTAssertEqual(reencoded, c.wire, "canonical encode for \(expected)")
                XCTAssertEqual(DragAccept.decodeDropReject(reencoded)?.count, expected.count)
            } else {
                XCTAssertNil(got, "expected nil for malformed wire \(c.wire.debugDescription)")
            }
        }

        // `a\r\n` ends with the byte `\n` and decodes as `["a\r"]`, though Swift reads `\r\n` as one grapheme
        XCTAssertEqual(DragAccept.decodeDropReject("a\r\n"), ["a\r"])

        for c in cases.drop_reject_equality {
            XCTAssertEqual(
                DragAccept.isRejectedValue(c.value, in: c.reject),
                c.rejected,
                "reject eq \(c.value.debugDescription) in \(c.reject)"
            )
        }

        for c in cases.offer_matching + cases.ending_matching {
            let (rule, _) = DragAccept.parseDropAcceptBound(c.accept)
            let items = c.items.map(\.item)
            let reject = c.reject ?? []
            let local = c.local_provenance ?? false
            XCTAssertEqual(
                DragAccept.offerAccepts(items, rule: rule, reject: reject, localProvenance: local),
                c.expected,
                "offer_matching \(c.name)"
            )
            if let expectedTypes = c.expected_types {
                XCTAssertEqual(DragAccept.offerTypes(items), expectedTypes, "offer_types \(c.name)")
            }
            if let expectedCount = c.expected_count {
                XCTAssertEqual(
                    DragAccept.countMatchingItems(items, rule: rule, reject: reject, localProvenance: local),
                    expectedCount,
                    "count_matching_items \(c.name)"
                )
            }
        }

        for c in cases.golden_items {
            guard case .success(let rule) = DragAccept.parseDropAcceptLiteral(c.accept) else {
                return XCTFail("invalid accept \(c.accept)")
            }
            let winners = c.offered.map { rule.winningCustomType(from: $0) }
            XCTAssertEqual(winners, c.expected_winners, "golden \(c.name)")
            let decoded: [DragAccept.DecodedCustomItem] = winners.enumerated().compactMap { index, winner in
                guard let winner else { return nil }
                return DragAccept.DecodedCustomItem(index: index, customType: winner, data: "v\(index)")
            }
            let (admitted, skipped) = DragAccept.filterAndBudgetCustomItems(decoded, reject: [])
            XCTAssertEqual(skipped, 0, "golden budget \(c.name)")
            let json = try XCTUnwrap(DragAccept.dropJSON(files: [], text: "", url: "", types: [], items: admitted))
            let parsed = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [Any])
            let tuples = try XCTUnwrap(parsed[4] as? [[Any]])
            let expectedTuples: [(Int, String, String)] = c.expected_winners.enumerated().compactMap { i, w in
                w.map { (i, $0, "v\(i)") }
            }
            XCTAssertEqual(tuples.count, expectedTuples.count, "golden tuple count \(c.name)")
            for (got, exp) in zip(tuples, expectedTuples) {
                XCTAssertEqual(got[0] as? Int, exp.0, "golden index \(c.name)")
                XCTAssertEqual(got[1] as? String, exp.1, "golden type \(c.name)")
                XCTAssertEqual(got[2] as? String, exp.2, "golden data \(c.name)")
            }
        }

        try verifyNegativeWireCases(cases.negative_wire)

        for c in cases.budget_ordering {
            var reject = c.reject
            for r in c.reject_repeat ?? [] {
                reject.append(String(repeating: r.char, count: r.len))
            }
            let decoded = c.items.map { it in
                DragAccept.DecodedCustomItem(
                    index: it.index,
                    customType: it.type,
                    data: it.data ?? String(repeating: it.data_char ?? "a", count: it.data_len)
                )
            }
            let (admitted, skipped) = DragAccept.filterAndBudgetCustomItems(decoded, reject: reject)
            XCTAssertEqual(admitted.map(\.index), c.expected_indices, "budget \(c.name)")
            XCTAssertEqual(skipped, c.expected_skipped_budget, "budget skip \(c.name)")
        }
    }

    /// The release rule `plan/src/drag_accept.rs`'s `allows_file_decides_release_by_mime_and_name` checks
    func testAllowsFileDecidesReleaseByMimeAndName() throws {
        func rule(_ literal: String) throws -> DragAccept.DropAcceptRule { try DragAccept.parseDropAcceptLiteral(literal).get() }
        let csvOnly = try rule(".csv")
        XCTAssertTrue(csvOnly.allowsAnyFile)
        XCTAssertTrue(csvOnly.explicitTakesFilesOrCustom)
        XCTAssertFalse(csvOnly.allowsFileMime("text/csv"))
        XCTAssertTrue(csvOnly.allowsFile(mimes: ["application/vnd.ms-excel"], name: "rows.csv"))
        XCTAssertTrue(csvOnly.allowsFile(mimes: [], name: "ROWS.CSV"))
        XCTAssertFalse(csvOnly.allowsFile(mimes: ["text/csv"], name: "notes.txt"))
        XCTAssertFalse(csvOnly.allowsFile(mimes: ["text/csv"], name: nil))
        XCTAssertFalse(csvOnly.allowsFile(mimes: [], name: "README"))

        let both = try rule("text/csv, .csv")
        XCTAssertTrue(both.allowsFile(mimes: ["text/csv"], name: "export.dat"))
        XCTAssertTrue(both.allowsFile(mimes: ["application/vnd.ms-excel"], name: "rows.csv"))
        XCTAssertFalse(both.allowsFile(mimes: ["text/plain"], name: "notes.txt"))

        let kelvin = try rule(".k")
        XCTAssertFalse(kelvin.allowsFile(mimes: [], name: "report.\u{212A}"))
        XCTAssertTrue(kelvin.allowsFile(mimes: [], name: "report.K"))

        XCTAssertTrue(try rule("files").allowsFile(mimes: [], name: nil))
        XCTAssertTrue(DragAccept.DropAcceptRule.omitted.allowsFile(mimes: [], name: nil))
        XCTAssertFalse(DragAccept.DropAcceptRule.none.allowsFile(mimes: ["text/csv"], name: "rows.csv"))
    }

    func testVerdictRules() {
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: false, sourceAllowsCopy: true, fieldKeepsNative: false, isOwnSourceSelfHover: false, accepts: true), .cancel)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: true, fieldKeepsNative: true, isOwnSourceSelfHover: false, accepts: true), .cancel)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: true, fieldKeepsNative: false, isOwnSourceSelfHover: false, accepts: true), .copy)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: true, fieldKeepsNative: false, isOwnSourceSelfHover: false, accepts: false), .forbidden)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: false, fieldKeepsNative: false, isOwnSourceSelfHover: false, accepts: true), .forbidden)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: true, fieldKeepsNative: false, isOwnSourceSelfHover: true, accepts: false), .cancel)
        XCTAssertEqual(DragAccept.computeVerdict(hasDrop: true, sourceAllowsCopy: true, fieldKeepsNative: false, isOwnSourceSelfHover: true, accepts: true), .copy)
    }

    private func verifyNegativeWireCases(_ negativeWire: [String: [String]]) throws {
        let planPath = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_DRAG_WIRE_PLAN"], "build.mjs compiles drag-wire.contract")
        let plan = try Data(contentsOf: URL(fileURLWithPath: planPath))
        let session = ExactApp.shared.makeSession(label: "drag-wire-\(UUID().uuidString)")
        defer { session.destroy() }
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 300, height: 200)).error)
        let target = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "target" })

        func firedCount() throws -> Int {
            let state = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(session.agent(#"{"op":"state"}"#).utf8)) as? [String: Any])
            return try XCTUnwrap((state["slots"] as? [String: Any])?["fired"] as? Int)
        }

        let kinds: [(String, UInt32)] = [
            ("kind38", 38), ("kind55", 55), ("kind56", 56),
            ("kind69", 69), ("kind70", 70), ("kind71", 71),
        ]
        for (key, kind) in kinds {
            let vectors = try XCTUnwrap(negativeWire[key], "missing \(key) in cases.json")
            XCTAssertFalse(vectors.isEmpty, "empty \(key)")
            for payload in vectors {
                session.presenter.clipboard(target.id, kind, payload)
                XCTAssertEqual(try firedCount(), 0, "negative wire \(key) fires nothing: \(payload.debugDescription)")
            }
        }

        // A valid payload of each kind fires its handler, so the payloads above do reach the runner
        let positives: [(UInt32, String)] = [
            (38, "5,6,7,8\n[[],\"a\",\"\",[\"text/plain\"],[]]"),
            (55, "1,2,3,4\n[\"text/plain\"]"),
            (56, "1,2,3,4\n[\"text/plain\"]"),
            (69, "1,2,3,4"),
            (70, "1,2,3,4\ncopy"),
            (71, "1,2,3,4\ncopy\n[\"text/plain\"]"),
        ]
        for (idx, (kind, payload)) in positives.enumerated() {
            session.presenter.clipboard(target.id, kind, payload)
            XCTAssertEqual(try firedCount(), idx + 1, "a valid kind \(kind) payload fires")
        }
    }
}
