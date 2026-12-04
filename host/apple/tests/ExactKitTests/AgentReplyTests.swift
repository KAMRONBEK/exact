#if os(iOS) || os(macOS)
#if os(iOS)
import UIKit
#else
import AppKit
#endif
import XCTest
@testable import ExactKit

/// Agent reply JSON encoding and #3195 reproduction: a child passing behind the
/// eye of a `perspective` box must never break JSON serialization of replies.
final class AgentReplyTests: XCTestCase {
    #if os(iOS)
    private var windows: [UIWindow] = []
    #else
    private var windows: [NSWindow] = []
    #endif

    override func tearDown() { MainActor.assumeIsolated {
        #if os(macOS)
        for window in windows { window.close() }
        #endif
        windows.removeAll()
    } }

    private func decode(_ data: Data) throws -> [String: Any] {
        try XCTUnwrap(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    private func nonFiniteReport(in reply: [String: Any]) throws -> (paths: [[Any]], more: Int, counts: [String: Int]) {
        let diag = try XCTUnwrap(reply[Agent.nonFiniteKey] as? [String: Any])
        XCTAssertEqual(diag["reason"] as? String, Agent.nonFiniteReason)
        let list = try XCTUnwrap(diag["paths"] as? [[Any]])
        let more = try XCTUnwrap(diag["more"] as? Int)
        let counts = try XCTUnwrap(diag["counts"] as? [String: Int])
        return (list, more, counts)
    }

    private func pathStrings(_ paths: [[Any]]) -> [String] {
        paths.map { $0.map { "\($0)" }.joined(separator: ".") }
    }

    @MainActor
    private func boot(_ key: String) throws -> (ExactSession, Agent, [String: Int]) {
        let session = ExactApp.shared.makeSession(label: "agent-reply-\(key)")
        let plan = try fixturePlan(key)
        let size = CGSize(width: 390, height: 844)
        #if os(iOS)
        let window = UIWindow(frame: CGRect(origin: .zero, size: size))
        session.presenter.viewport.frame = window.bounds
        window.addSubview(session.presenter.viewport)
        window.makeKeyAndVisible()
        windows.append(window)
        #else
        _ = NSApplication.shared
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = ExactView(session: session)
        windows.append(window)
        #endif
        XCTAssertNil(session.boot(plan: plan, size: size).error)
        #if os(iOS)
        window.layoutIfNeeded()
        #else
        window.orderFront(nil)
        session.presenter.viewport.layoutSubtreeIfNeeded()
        #endif
        let treeData = Data(session.agent("{\"op\":\"tree\"}").utf8)
        let tree = try decode(treeData)
        let nodes = try XCTUnwrap(tree["nodes"] as? [[String: Any]])
        var ids: [String: Int] = [:]
        for node in nodes {
            if let id = node["id"] as? Int, let testId = (node["props"] as? [String: Any])?["testId"] as? String {
                ids[testId] = id
            }
        }
        return (session, Agent(session: session), ids)
    }

    @MainActor
    private func dispatch(_ agent: Agent, _ req: [String: Any]) throws -> [String: Any] {
        let op = try XCTUnwrap(req["op"] as? String)
        let reqData = try JSONSerialization.data(withJSONObject: req)
        let line = String(decoding: reqData, as: UTF8.self)
        let pipe = Pipe()
        let saved = Agent.out
        Agent.out = pipe.fileHandleForWriting
        defer { Agent.out = saved }
        agent.handle(op: op, req, line: line)
        try pipe.fileHandleForWriting.close()
        let emitted = try XCTUnwrap(pipe.fileHandleForReading.readToEnd())
        let text = String(decoding: emitted, as: UTF8.self)
        XCTAssertTrue(text.hasSuffix("\n"), "reply for \(op) must end with newline")
        return try decode(Data(text.trimmingCharacters(in: .newlines).utf8))
    }

    func testEncodeReplySanitizesNonFiniteAndPreservesValidLargeNumbers() throws {
        let inf = CGRect.infinite
        let below = InspectionValue.unavailableMagnitude.nextDown
        let reply: [String: Any] = [
            "topNaN": Double.nan, "topPosInf": Double.infinity, "topNegInf": -Double.infinity,
            "topInfX": Agent.r2(inf.minX), "topInfW": Agent.r2(inf.width), "topNegThreshold": Agent.r2(-CGFloat(InspectionValue.unavailableMagnitude)),
            "nested": [
                "doubleNaN": Double.nan, "doublePosInf": Double.infinity, "doubleNegInf": -Double.infinity,
                "floatNaN": Float.nan, "floatInf": Float.infinity, "cgInfY": Agent.r2(inf.minY), "cgInfH": Agent.r2(inf.height),
                "nsNaN": NSNumber(value: Double.nan), "nsPosInf": NSNumber(value: Double.infinity),
                "nsNegInf": NSNumber(value: -Double.infinity), "nsInf": NSNumber(value: InspectionValue.r2(inf.width)),
                "decNaN": Decimal.nan, "nsDecNaN": NSDecimalNumber.notANumber,
            ] as [String: Any],
            "arr": [1.5, Double.nan, Double.infinity, -Double.infinity, Agent.r2(inf.minX), Agent.r2(inf.width)] as [Any],
            "nodes": [["id": 12, "space": ["viewport": InspectionGeometry.rect(inf)]] as [String: Any]],
            "okBoolTrue": true, "okBoolFalse": false, "okNSBool": NSNumber(value: true),
            "okInt": 42, "okNegInt": -7, "okZero": 0.0, "okBelow": below, "okNegBelow": -below,
            "okLarge": 1e308, "okNegLarge": -1e308,
            "okString": "NaN", "okNull": NSNull(),
        ]
        XCTAssertFalse(InspectionValue.isFiniteCoordinate(inf.minX))
        XCTAssertFalse(InspectionValue.isFiniteCoordinate(inf.width))
        XCTAssertTrue(InspectionValue.isFiniteCoordinate(42))

        let data = try XCTUnwrap(Agent.encodeReply(reply))
        let decoded = try decode(data)

        for key in ["topNaN", "topPosInf", "topNegInf", "topInfX", "topInfW", "topNegThreshold"] {
            XCTAssertTrue(decoded[key] is NSNull, "\(key) must encode as null")
        }
        let nested = try XCTUnwrap(decoded["nested"] as? [String: Any])
        for key in ["doubleNaN", "doublePosInf", "doubleNegInf", "floatNaN", "floatInf", "cgInfY", "cgInfH", "nsNaN", "nsPosInf", "nsNegInf", "nsInf", "decNaN", "nsDecNaN"] {
            XCTAssertTrue(nested[key] is NSNull, "nested.\(key) must encode as null")
        }
        let arr = try XCTUnwrap(decoded["arr"] as? [Any])
        XCTAssertEqual(arr.count, 6)
        XCTAssertEqual(arr[0] as? Double, 1.5)
        for index in 1..<6 { XCTAssertTrue(arr[index] is NSNull, "arr[\(index)] must encode as null") }

        let nodes = try XCTUnwrap(decoded["nodes"] as? [[String: Any]])
        let viewport = try XCTUnwrap((nodes[0]["space"] as? [String: Any])?["viewport"] as? [String: Any])
        for axis in ["x", "y", "w", "h"] { XCTAssertTrue(viewport[axis] is NSNull) }

        XCTAssertEqual(decoded["okBoolTrue"] as? Bool, true)
        XCTAssertEqual(decoded["okBoolFalse"] as? Bool, false)
        XCTAssertEqual(decoded["okNSBool"] as? Bool, true)
        XCTAssertEqual(decoded["okInt"] as? Int, 42)
        XCTAssertEqual(decoded["okNegInt"] as? Int, -7)
        XCTAssertEqual(decoded["okZero"] as? Double, 0.0)
        XCTAssertEqual(decoded["okBelow"] as? Double, below)
        XCTAssertEqual(decoded["okNegBelow"] as? Double, -below)
        XCTAssertEqual(decoded["okLarge"] as? Double, 1e308)
        XCTAssertEqual(decoded["okNegLarge"] as? Double, -1e308)
        XCTAssertEqual(decoded["okString"] as? String, "NaN")
        XCTAssertTrue(decoded["okNull"] is NSNull)

        let report = try nonFiniteReport(in: decoded)
        XCTAssertEqual(report.more, 0)
        XCTAssertEqual(report.counts, [
            "arr": 5, "nested": 13, "nodes": 4,
            "topInfW": 1, "topInfX": 1, "topNaN": 1, "topNegInf": 1, "topNegThreshold": 1, "topPosInf": 1,
        ])
        let expected = [
            "arr.1", "arr.2", "arr.3", "arr.4", "arr.5",
            "nested.cgInfH", "nested.cgInfY", "nested.decNaN", "nested.doubleNaN", "nested.doubleNegInf", "nested.doublePosInf",
            "nested.floatInf", "nested.floatNaN", "nested.nsDecNaN", "nested.nsInf", "nested.nsNaN", "nested.nsNegInf", "nested.nsPosInf",
            "nodes.0.space.viewport.h", "nodes.0.space.viewport.w", "nodes.0.space.viewport.x", "nodes.0.space.viewport.y",
            "topInfW", "topInfX", "topNaN", "topNegInf", "topNegThreshold", "topPosInf",
        ]
        XCTAssertEqual(pathStrings(report.paths), expected)

        // Existing top-level `"unavailable"` flags are preserved alongside `"nonFinite"` diagnostics.
        let flaggedBool = try decode(try XCTUnwrap(Agent.encodeReply(["unavailable": true, "box": ["x": Double.nan, "y": 10]])))
        XCTAssertEqual(flaggedBool["unavailable"] as? Bool, true)
        XCTAssertTrue((flaggedBool["box"] as? [String: Any])?["x"] is NSNull)
        XCTAssertEqual((flaggedBool["box"] as? [String: Any])?["y"] as? Int, 10)
        let flaggedBoolReport = try nonFiniteReport(in: flaggedBool)
        XCTAssertEqual(pathStrings(flaggedBoolReport.paths), ["box.x"])
        XCTAssertEqual(flaggedBoolReport.more, 0)
        XCTAssertEqual(flaggedBoolReport.counts, ["box": 1])

        let flaggedString = try decode(try XCTUnwrap(Agent.encodeReply(["unavailable": "no pixels", "box": ["w": Double.infinity]])))
        XCTAssertEqual(flaggedString["unavailable"] as? String, "no pixels")
        XCTAssertTrue((flaggedString["box"] as? [String: Any])?["w"] is NSNull)
        XCTAssertEqual(pathStrings(try nonFiniteReport(in: flaggedString).paths), ["box.w"])

        // Clean replies — including valid large finite numbers — pass untouched to Foundation and stay byte-identical.
        let clean: [String: Any] = [
            "clock": 0, "epoch": 3, "viewport": ["w": 390, "h": 844],
            "nodes": [
                ["id": 1, "x": 60, "y": 80, "w": 98, "h": 131, "visible": true, "note": NSNull()],
                ["id": 2, "x": 60.25, "y": 211.5, "w": 120, "h": 44, "visible": false],
            ],
            "published": ["limit": 1e308],
            "tags": ["a", "b"],
        ]
        let direct = try JSONSerialization.data(withJSONObject: clean)
        let encodedClean = try XCTUnwrap(Agent.encodeReply(clean))
        XCTAssertEqual(encodedClean, direct)
        XCTAssertNil(try decode(encodedClean)[Agent.nonFiniteKey])
    }

    func testEncodeReplyPreservesDeepNestingDistinctNSStringKeysAndRejectsInvalid() throws {
        // Clean nesting beyond Foundation's 512-container reader limit stays byte-identical to Foundation's writer.
        for depth in [128, 511, 512, 600] {
            var clean: [String: Any] = ["leaf": 42]
            for _ in 0..<depth { clean = ["child": clean] }
            let direct = try JSONSerialization.data(withJSONObject: clean)
            let encoded = try XCTUnwrap(Agent.encodeReply(clean), "clean nesting at \(depth + 1) containers must encode")
            XCTAssertEqual(encoded, direct, "clean nesting at \(depth + 1) containers must be byte-identical to Foundation")

            var dirty: [String: Any] = ["leaf": Agent.r2(CGRect.infinite.width)]
            for _ in 0..<depth { dirty = ["child": dirty] }
            let dirtyData = try XCTUnwrap(Agent.encodeReply(dirty), "dirty nesting at \(depth + 1) containers must sanitize")
            let text = String(decoding: dirtyData, as: UTF8.self)
            XCTAssertTrue(text.contains("\"leaf\":null"), "dirty leaf at depth \(depth + 1) must encode as null")
            XCTAssertTrue(text.contains("\"counts\":{\"child\":1}"), "dirty nesting at depth \(depth + 1) must record top-level count")
        }

        // Nested NSDictionary with canonically equivalent NSString keys (`\u00e9` vs `e\u0301`) keeps both keys distinct
        // during both scanning and sanitization (never merging through Swift String equality).
        let composed = "\u{00e9}" as NSString
        let decomposed = "e\u{0301}" as NSString
        let dirtyKeys = NSMutableDictionary()
        dirtyKeys.setObject(NSNumber(value: Double.infinity), forKey: composed)
        dirtyKeys.setObject(NSNumber(value: 2), forKey: decomposed)
        let dirtyKeysData = try XCTUnwrap(Agent.encodeReply(["labels": dirtyKeys]))
        let dirtyKeysText = String(decoding: dirtyKeysData, as: UTF8.self)
        XCTAssertTrue(dirtyKeysText.contains("\"\u{00e9}\":null"), "non-finite value under composed key must become null: \(dirtyKeysText)")
        XCTAssertTrue(dirtyKeysText.contains("\"e\u{0301}\":2"), "sibling decomposed key must survive: \(dirtyKeysText)")

        let cleanKeys = NSMutableDictionary()
        cleanKeys.setObject(NSNumber(value: 1e308), forKey: composed)
        cleanKeys.setObject(NSNumber(value: 2), forKey: decomposed)
        let withSiblingNaN = try XCTUnwrap(Agent.encodeReply(["labels": cleanKeys, "bad": Double.nan]))
        let siblingText = String(decoding: withSiblingNaN, as: UTF8.self)
        XCTAssertTrue(siblingText.contains("\"\u{00e9}\":1e+308"), "valid large finite value under composed key must survive: \(siblingText)")
        XCTAssertTrue(siblingText.contains("\"e\u{0301}\":2"), "decomposed key must survive separate sanitization: \(siblingText)")
        XCTAssertTrue(siblingText.contains("\"bad\":null"))

        // Shared DAG sub-containers encode cleanly, while reference cycles and invalid JSON types return nil.
        let shared = NSMutableDictionary(dictionary: ["ok": 1])
        XCTAssertNotNil(Agent.encodeReply(["a": shared, "b": shared]))
        let cyclic = NSMutableDictionary()
        cyclic.setObject(cyclic, forKey: "self" as NSString)
        XCTAssertNil(Agent.encodeReply(["loop": cyclic]))
        XCTAssertNil(Agent.encodeReply(["when": Date()]))
        XCTAssertNil(Agent.encodeReply(["url": URL(string: "https://example.com")!, "bad": Double.nan]))
        XCTAssertNil(Agent.encodeReply(["intKeys": [1: "a"] as [Int: Any]]))
    }

    func testEncodeReplyBoundsNonFinitePathsAndHatchDiagnosticsFit() throws {
        let total = Agent.nonFinitePathLimit + 7
        let reply: [String: Any] = ["values": Array(repeating: Double.nan, count: total)]
        let data = try XCTUnwrap(Agent.encodeReply(reply))
        let decoded = try decode(data)
        let values = try XCTUnwrap(decoded["values"] as? [Any])
        XCTAssertEqual(values.count, total)
        XCTAssertTrue(values.allSatisfy { $0 is NSNull })
        let report = try nonFiniteReport(in: decoded)
        XCTAssertEqual(report.paths.count, Agent.nonFinitePathLimit)
        XCTAssertEqual(report.more, 7)
        XCTAssertEqual(report.counts, ["values": total])
        XCTAssertEqual(report.paths.first?.map { "\($0)" }, ["values", "0"])
        XCTAssertEqual(report.paths.last?.map { "\($0)" }, ["values", "\(Agent.nonFinitePathLimit - 1)"])

        // 17 unprojectable nodes alongside ordinary statusBar nulls record counts strictly under `nodes`.
        let layoutLike: [String: Any] = [
            "nodes": (0..<17).map { i in
                ["id": i + 1, "x": Agent.r2(CGRect.infinite.minX), "y": Agent.r2(CGRect.infinite.minY),
                 "w": Agent.r2(CGRect.infinite.width), "h": Agent.r2(CGRect.infinite.height)] as [String: Any]
            },
            "statusBar": ["style": "default", "source": NSNull(), "hidden": false, "hiddenSource": NSNull()] as [String: Any],
        ]
        let layoutReport = try nonFiniteReport(in: try decode(try XCTUnwrap(Agent.encodeReply(layoutLike))))
        XCTAssertEqual(layoutReport.paths.count, Agent.nonFinitePathLimit)
        XCTAssertEqual(layoutReport.more, 4)
        XCTAssertEqual(layoutReport.counts, ["nodes": 68])

        // Valid published hatch snapshots (including large finite numbers like 1e308) stay byte-identical to Foundation.
        let diag = HatchDiagnostics()
        _ = diag.record(kind: 5, node: 0, scope: "module", name: "limits", value: 0, text: Data("{\"limit\":1e308}".utf8))
        let stateReply = diag.state(words: [:])
        let stateDirect = try JSONSerialization.data(withJSONObject: stateReply)
        let stateEncoded = try XCTUnwrap(Agent.encodeReply(stateReply))
        XCTAssertEqual(stateEncoded, stateDirect)
        let stateDecoded = try decode(stateEncoded)
        XCTAssertNil(stateDecoded[Agent.nonFiniteKey])
        let scopes = try XCTUnwrap(stateDecoded["scopes"] as? [String: Any])
        let moduleScope = try XCTUnwrap(scopes["module"] as? [String: Any])
        let published = try XCTUnwrap(moduleScope["published"] as? [String: Any])
        let limits = try XCTUnwrap(published["limits"] as? [String: Any])
        XCTAssertEqual(limits["limit"] as? Double, 1e308)

        // `perf hatches` whose summed timing overflows to +infinity sanitizes only `sum`, preserving finite `max`/`p50`/`p95`.
        _ = diag.record(kind: 2, node: 0, scope: "module", name: "huge", value: 1e308, text: Data())
        _ = diag.record(kind: 2, node: 0, scope: "module", name: "huge", value: 1e308, text: Data())
        let hatchReply = diag.perf(tags: ["clock": 0])
        let hatchData = try XCTUnwrap(Agent.encodeReply(hatchReply))
        let hatchDecoded = try decode(hatchData)
        let timings = try XCTUnwrap((hatchDecoded["timings"] as? [String: Any])?["module"] as? [String: Any])
        let huge = try XCTUnwrap(timings["huge"] as? [String: Any])
        XCTAssertTrue(huge["sum"] is NSNull, "overflowed sum must encode as null: \(huge)")
        XCTAssertEqual(huge["max"] as? Double, 1e308)
        XCTAssertEqual(huge["p50"] as? Double, 1e308)
        XCTAssertEqual(huge["p95"] as? Double, 1e308)
        XCTAssertEqual(pathStrings(try nonFiniteReport(in: hatchDecoded).paths), ["timings.module.huge.sum"])
    }

    @MainActor
    func testAgentReplyPipeAndAttachRawUseSharedEncoder() throws {
        let pipe = Pipe()
        let saved = Agent.out
        Agent.out = pipe.fileHandleForWriting
        defer { Agent.out = saved }
        Agent.reply(["x": Double.nan, "w": Agent.r2(CGRect.infinite.width), "ok": 3])
        try pipe.fileHandleForWriting.close()
        let emitted = try XCTUnwrap(pipe.fileHandleForReading.readToEnd())
        let decoded = try decode(Data(String(decoding: emitted, as: UTF8.self).trimmingCharacters(in: .newlines).utf8))
        XCTAssertTrue(decoded["x"] is NSNull)
        XCTAssertTrue(decoded["w"] is NSNull)
        XCTAssertEqual(decoded["ok"] as? Int, 3)
        let report = try nonFiniteReport(in: decoded)
        XCTAssertEqual(pathStrings(report.paths), ["w", "x"])
        XCTAssertEqual(report.more, 0)

        #if EXACT_ATTACH
        let raw = AttachRequest.raw(7, ["x": Double.infinity, "ok": 9])
        let attachDecoded = try decode(Data(raw.utf8))
        XCTAssertEqual(attachDecoded["request"] as? Int, 7)
        XCTAssertTrue(attachDecoded["x"] is NSNull)
        XCTAssertEqual(attachDecoded["ok"] as? Int, 9)
        let attachReport = try nonFiniteReport(in: attachDecoded)
        XCTAssertEqual(pathStrings(attachReport.paths), ["x"])
        XCTAssertEqual(attachReport.more, 0)
        #endif
    }

    @MainActor
    func testPerspectiveChildBehindEyeEndToEnd() throws {
        let (behindSession, behindAgent, behindIds) = try boot("AGENT_PERSPECTIVE_BEHIND")
        defer { behindSession.destroy() }
        let (plainSession, plainAgent, plainIds) = try boot("AGENT_PERSPECTIVE_PLAIN")
        defer { plainSession.destroy() }

        let eyeId = try XCTUnwrap(behindIds["eye"])
        let wideId = try XCTUnwrap(behindIds["wide"])
        let siblingId = try XCTUnwrap(behindIds["sibling"])

        let tree = try dispatch(behindAgent, ["op": "tree"])
        XCTAssertNil(tree["error"])
        XCTAssertNil(tree[Agent.nonFiniteKey])
        let treeNodes = try XCTUnwrap(tree["nodes"] as? [[String: Any]])
        XCTAssertTrue(treeNodes.contains { ($0["id"] as? Int) == eyeId })
        XCTAssertTrue(treeNodes.contains { ($0["id"] as? Int) == wideId })

        let behindLayout = try dispatch(behindAgent, ["op": "layout"])
        let plainLayout = try dispatch(plainAgent, ["op": "layout"])
        XCTAssertNil(behindLayout["error"])
        XCTAssertNil(plainLayout["error"])
        XCTAssertNil(plainLayout[Agent.nonFiniteKey])

        let layoutReport = try nonFiniteReport(in: behindLayout)
        XCTAssertFalse(layoutReport.paths.isEmpty)
        XCTAssertEqual(layoutReport.more, 0)

        let behindNodes = try XCTUnwrap(behindLayout["nodes"] as? [[String: Any]])
        let plainNodes = try XCTUnwrap(plainLayout["nodes"] as? [[String: Any]])
        let behindById = Dictionary(uniqueKeysWithValues: behindNodes.compactMap { n in (n["id"] as? Int).map { ($0, n) } })
        let plainById = Dictionary(uniqueKeysWithValues: plainNodes.compactMap { n in (n["id"] as? Int).map { ($0, n) } })

        let eyeRow = try XCTUnwrap(behindById[eyeId])
        for axis in ["x", "y", "w", "h"] { XCTAssertTrue(eyeRow[axis] is NSNull, "eye.\(axis) must be null in layout") }
        #if os(iOS)
        let wideRow = try XCTUnwrap(behindById[wideId])
        for axis in ["x", "y", "w", "h"] { XCTAssertTrue(wideRow[axis] is NSNull, "wide.\(axis) must be null in iOS layout") }
        #endif

        for testId in ["root", "col", "stage", "spine", "sibling"] {
            let bNode = try XCTUnwrap(behindById[try XCTUnwrap(behindIds[testId])])
            let pNode = try XCTUnwrap(plainById[try XCTUnwrap(plainIds[testId])])
            for axis in ["x", "y", "w", "h"] {
                let bVal = try XCTUnwrap(bNode[axis] as? Double, "\(testId).\(axis) missing in behind layout")
                let pVal = try XCTUnwrap(pNode[axis] as? Double, "\(testId).\(axis) missing in plain layout")
                XCTAssertEqual(bVal, pVal, accuracy: 0.01, "\(testId).\(axis) changed with perspective child present")
            }
        }

        let eyeDetail = try dispatch(behindAgent, ["op": "layout", "id": eyeId])
        XCTAssertNil(eyeDetail["error"])
        let eyeViewport = try XCTUnwrap(((eyeDetail["node"] as? [String: Any])?["space"] as? [String: Any])?["viewport"] as? [String: Any])
        for axis in ["x", "y", "w", "h"] { XCTAssertTrue(eyeViewport[axis] is NSNull) }
        XCTAssertFalse(try nonFiniteReport(in: eyeDetail).paths.isEmpty)

        #if os(iOS)
        let wideDetail = try dispatch(behindAgent, ["op": "layout", "id": wideId])
        XCTAssertNil(wideDetail["error"])
        let wideViewport = try XCTUnwrap(((wideDetail["node"] as? [String: Any])?["space"] as? [String: Any])?["viewport"] as? [String: Any])
        for axis in ["x", "y", "w", "h"] { XCTAssertTrue(wideViewport[axis] is NSNull) }

        let boxes = try dispatch(behindAgent, ["op": "boxes"])
        XCTAssertNil(boxes["error"])
        let boxMap = try XCTUnwrap(boxes["boxes"] as? [String: [Any]])
        for id in [wideId, eyeId] {
            let rect = try XCTUnwrap(boxMap["\(id)"])
            XCTAssertEqual(rect.count, 4)
            XCTAssertTrue(rect.allSatisfy { $0 is NSNull }, "boxes[\(id)] must encode as [null, null, null, null]")
        }
        let siblingRect = try XCTUnwrap(boxMap["\(siblingId)"] as? [Double])
        XCTAssertEqual(siblingRect.count, 4)
        XCTAssertTrue(siblingRect.allSatisfy(\.isFinite))
        XCTAssertFalse(try nonFiniteReport(in: boxes).paths.isEmpty)
        #endif

        let state = try dispatch(behindAgent, ["op": "state"])
        XCTAssertNil(state["error"])

        let tapSibling = try dispatch(behindAgent, ["op": "tap", "id": siblingId])
        XCTAssertNil(tapSibling["error"], "tap on unaffected sibling must succeed: \(tapSibling)")
        XCTAssertEqual(tapSibling["tapped"] as? Int, siblingId)
    }
}
#endif
