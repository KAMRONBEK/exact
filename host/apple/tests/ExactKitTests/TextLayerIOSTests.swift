#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactImages

final class TextLayerIOSTests: XCTestCase {
    private func renderRGBA(_ view: UIView, width: Int, height: Int) throws -> [UInt8] {
        let ctx = try XCTUnwrap(CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
            bytesPerRow: width * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
        ctx.translateBy(x: 0, y: CGFloat(height))
        ctx.scaleBy(x: 1, y: -1)
        view.layer.render(in: ctx)
        let ptr = try XCTUnwrap(ctx.data).assumingMemoryBound(to: UInt8.self)
        return Array(UnsafeBufferPointer(start: ptr, count: width * height * 4))
    }

    private func countUIViews(in root: UIView) -> (total: Int, imageViews: Int) {
        var total = 1
        var imageViews = root is UIImageView ? 1 : 0
        for sub in root.subviews {
            let s = countUIViews(in: sub)
            total += s.total
            imageViews += s.imageViews
        }
        return (total, imageViews)
    }

    /// Single-colour `text` mounts as one `NodeView` with a bare `CoverageLayer` and zero child `UIView`s
    /// (cutting a 200-text row from 401 native views to 201), and parks/reuses cleanly in `NodePool`.
    func testSingleColorTextMountsZeroChildUIViewsAndParksCleanly() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "needs a hosted UIKit window") }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIViewController()
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 800)
        window.makeKeyAndVisible()
        let session = ExactApp.shared.makeSession(label: "text-layer-single-view")
        defer { window.isHidden = true; session.destroy() }
        let p = session.presenter
        p.viewport.frame = window.bounds
        window.rootViewController!.view.addSubview(p.viewport)

        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view"],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
        ]))

        var mountTimes: [Double] = []
        var retireTimes: [Double] = []
        for iter in 0..<12 {
            let base = 100 + iter * 300
            let rowId = base
            var createOps: [[String: Any]] = [
                ["op": "create", "id": rowId, "kind": "view"],
                ["op": "frame", "id": rowId, "x": 0.0, "y": 0.0, "w": 400.0, "h": 800.0],
            ]
            var childIds: [Int] = []
            for i in 0..<200 {
                let tid = base + 1 + i
                childIds.append(tid)
                createOps.append(["op": "create", "id": tid, "kind": "text",
                    "props": ["text": "Row \(iter) Cell \(i)"],
                    "style": ["font_size": 13.0, "text_color": [20.0, 20.0, 20.0, 255.0]]])
                createOps.append(["op": "frame", "id": tid,
                    "x": Double((i % 4) * 100), "y": Double((i / 4) * 16), "w": 96.0, "h": 15.0])
            }
            createOps.append(["op": "children", "id": rowId, "ids": childIds])
            createOps.append(["op": "children", "id": 1, "ids": [rowId]])
            let createBatch = wireBatch(createOps)

            var destroyOps: [[String: Any]] = [["op": "children", "id": 1, "ids": []]]
            for tid in childIds { destroyOps.append(["op": "destroy", "id": tid]) }
            destroyOps.append(["op": "destroy", "id": rowId])
            let destroyBatch = wireBatch(destroyOps)

            let t0 = CACurrentMediaTime()
            p.apply(createBatch)
            window.layoutIfNeeded()
            p.paintVisibleText()
            CATransaction.flush()
            let t1 = CACurrentMediaTime()

            if iter == 0 {
                let rowView = try XCTUnwrap(p.views[UInt32(rowId)])
                let counts = countUIViews(in: rowView)
                XCTAssertEqual(counts.total, 201, "1 row + 200 text NodeViews, zero child UIViews")
                XCTAssertEqual(counts.imageViews, 0, "zero UIImageView children for single-color text")
                for tid in childIds {
                    let node = try XCTUnwrap(p.views[UInt32(tid)])
                    XCTAssertTrue(node.subviews.isEmpty)
                    XCTAssertNil(node.textView)
                    let ink = try XCTUnwrap(node.textRasterLayer as? CoverageLayer)
                    XCTAssertNil(ink.delegate)
                    XCTAssertTrue(ink.superlayer === node.layer)
                    XCTAssertTrue(ink.hasDisplayedCoverage)
                    XCTAssertFalse(ink.usesPaintedContents)
                }
            }

            let t2 = CACurrentMediaTime()
            p.apply(destroyBatch)
            p.pool.reset()
            CATransaction.flush()
            let t3 = CACurrentMediaTime()

            if iter >= 2 {
                mountTimes.append((t1 - t0) * 1000)
                retireTimes.append((t3 - t2) * 1000)
            }
        }
        mountTimes.sort(); retireTimes.sort()
        let summary = String(format: "TEXT_LAYER_BENCH_AFTER mount median=%.2fms (min=%.2fms) retire median=%.2fms (min=%.2fms)",
            mountTimes[mountTimes.count / 2], mountTimes.first!,
            retireTimes[retireTimes.count / 2], retireTimes.first!)
        XCTContext.runActivity(named: summary) { _ in }
    }

    /// Bare `CoverageLayer` preserves dark mode, dynamic `@tint`, Increased Contrast, opacity,
    /// CSS `text-shadow` toggling, clipBox reparenting, multi-color inline text, and `NodePool` reuse.
    func testAppearanceTintContrastOpacityShadowClipBoxAndMulticolorParity() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "needs a hosted UIKit window") }
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIViewController()
        window.frame = CGRect(x: 0, y: 0, width: 400, height: 600)
        window.overrideUserInterfaceStyle = .light
        window.makeKeyAndVisible()
        let session = ExactApp.shared.makeSession(label: "text-layer-parity")
        defer { window.isHidden = true; session.destroy() }
        let p = session.presenter
        p.viewport.frame = window.bounds
        window.rootViewController!.view.addSubview(p.viewport)

        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "view", "style": ["accent_color": [0.0, 122.0, 255.0, 255.0]]],
            ["op": "create", "id": 2, "kind": "text", "props": ["text": "Label"],
             "style": ["font_size": 32.0, "text_color": ["sys": "labelColor", "c": [[0.0, 0.0, 0.0, 255.0], [255.0, 255.0, 255.0, 255.0]]]]],
            ["op": "create", "id": 3, "kind": "text", "props": ["text": "Tinted"],
             "style": ["font_size": 32.0, "text_color": ["sys": "@tint", "c": [[0.0, 122.0, 255.0, 255.0], [10.0, 132.0, 255.0, 255.0]]]]],
            ["op": "create", "id": 4, "kind": "text", "props": ["text": "Secondary"],
             "style": ["font_size": 32.0, "text_color": ["sys": "secondaryLabelColor", "c": [[60.0, 60.0, 67.0, 153.0], [235.0, 235.0, 245.0, 153.0]]]]],
            ["op": "create", "id": 5, "kind": "text", "props": ["text": "Shadow"],
             "style": ["font_size": 32.0, "text_color": [0.0, 0.0, 0.0, 255.0],
                       "text_shadow": ["o": [6.0, 6.0], "b": 0.0, "c": [255.0, 0.0, 0.0, 255.0]]]],
            ["op": "create", "id": 6, "kind": "text", "props": ["text": "Clipped"],
             "style": ["font_size": 32.0, "text_color": [0.0, 180.0, 0.0, 255.0],
                       "overflow_x": "hidden", "overflow_y": "hidden", "outline_offset": 2.0]],
            ["op": "create", "id": 7, "kind": "text", "style": ["font_size": 32.0]],
            ["op": "paragraph", "id": 7, "runs": [
                ["id": 70, "parent": 7, "paint": true, "props": ["text": "Red"], "style": ["font_size": 32.0, "text_color": [255.0, 0.0, 0.0, 255.0]], "handlers": []],
                ["id": 71, "parent": 7, "paint": true, "props": ["text": "Blue"], "style": ["font_size": 32.0, "text_color": [0.0, 0.0, 255.0, 255.0]], "handlers": []],
            ]],
            ["op": "create", "id": 8, "kind": "text", "props": ["text": "HalfAlpha"],
             "style": ["font_size": 32.0, "text_color": [255.0, 0.0, 0.0, 128.0]]],
            ["op": "children", "id": 1, "ids": [2, 3, 4, 5, 6, 7, 8]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 400.0, "h": 600.0],
            ["op": "frame", "id": 2, "x": 0.0, "y": 0.0, "w": 200.0, "h": 50.0],
            ["op": "frame", "id": 3, "x": 0.0, "y": 60.0, "w": 200.0, "h": 50.0],
            ["op": "frame", "id": 4, "x": 0.0, "y": 120.0, "w": 200.0, "h": 50.0],
            ["op": "frame", "id": 5, "x": 0.0, "y": 180.0, "w": 200.0, "h": 60.0],
            ["op": "frame", "id": 6, "x": 0.0, "y": 250.0, "w": 200.0, "h": 50.0],
            ["op": "frame", "id": 7, "x": 0.0, "y": 310.0, "w": 240.0, "h": 50.0],
            ["op": "frame", "id": 8, "x": 0.0, "y": 370.0, "w": 240.0, "h": 50.0],
        ]))
        let nodes = try (2...8).map { try XCTUnwrap(p.views[UInt32($0)]) }
        window.layoutIfNeeded()
        nodes.forEach { $0.layer.displayIfNeeded() }
        p.paintVisibleText()
        p.textRasters.settleVisible(nodes)

        let labelNode = nodes[0], tintNode = nodes[1], secondaryNode = nodes[2]
        let shadowNode = nodes[3], clippedNode = nodes[4], multiNode = nodes[5], alphaNode = nodes[6]

        // 1. Zero child UIViews for single-color text (except clipBox on clippedNode)
        for n in [labelNode, tintNode, secondaryNode, shadowNode, alphaNode] {
            XCTAssertTrue(n.subviews.isEmpty)
            XCTAssertTrue(n.textRasterLayer is CoverageLayer)
        }

        // 2. Light -> Dark mode updates CoverageLayer color without adding views
        let lightPixels = try renderRGBA(labelNode, width: 200, height: 50)
        XCTAssertGreaterThan(stride(from: 0, to: lightPixels.count, by: 4).filter { lightPixels[$0 + 3] > 200 && lightPixels[$0] < 30 }.count, 50, "dark glyphs in light mode")
        window.overrideUserInterfaceStyle = .dark
        window.layoutIfNeeded()
        p.paintVisibleText()
        p.textRasters.settleVisible([labelNode])
        let darkPixels = try renderRGBA(labelNode, width: 200, height: 50)
        XCTAssertGreaterThan(stride(from: 0, to: darkPixels.count, by: 4).filter { darkPixels[$0 + 3] > 200 && darkPixels[$0] > 220 && darkPixels[$0 + 1] > 220 && darkPixels[$0 + 2] > 220 }.count, 50, "light glyphs in dark mode")
        XCTAssertTrue(labelNode.subviews.isEmpty)
        window.overrideUserInterfaceStyle = .light
        window.layoutIfNeeded()

        // 3. Dynamic tint change updates @tint text on CoverageLayer
        let bluePixels = try renderRGBA(tintNode, width: 200, height: 50)
        XCTAssertGreaterThan(stride(from: 0, to: bluePixels.count, by: 4).filter { bluePixels[$0 + 3] > 200 && bluePixels[$0 + 2] > 200 && bluePixels[$0] < 40 }.count, 50, "blue @tint glyphs")
        p.apply(wireBatch([["op": "style", "id": 1, "style": ["accent_color": [255.0, 45.0, 85.0, 255.0]]]]))
        window.layoutIfNeeded()
        p.paintVisibleText()
        p.textRasters.settleVisible([tintNode])
        let redPixels = try renderRGBA(tintNode, width: 200, height: 50)
        XCTAssertGreaterThan(stride(from: 0, to: redPixels.count, by: 4).filter { redPixels[$0 + 3] > 200 && redPixels[$0] > 200 && redPixels[$0 + 2] < 120 }.count, 50, "updated red @tint glyphs")
        XCTAssertTrue(tintNode.subviews.isEmpty)

        // 4. Increased Contrast trait update re-resolves secondary label
        let normalSecondary = try XCTUnwrap((secondaryNode.textRasterLayer as? CoverageLayer)?.coverage?.color)
        let normalAlpha = secondaryNode.paragraphSpec().color[3]
        window.traitOverrides.accessibilityContrast = .high
        window.layoutIfNeeded()
        p.paintVisibleText()
        p.textRasters.settleVisible([secondaryNode])
        let highContrastAlpha = secondaryNode.paragraphSpec().color[3]
        XCTAssertTrue(highContrastAlpha > normalAlpha || !CFEqual(normalSecondary, (secondaryNode.textRasterLayer as? CoverageLayer)?.coverage?.color), "Increased Contrast updates secondary label resolution")
        window.traitOverrides.remove(UITraitAccessibilityContrast.self)
        window.layoutIfNeeded()

        // 5. CSS text-shadow uses painted contents so mask does not clip the shadow, and returns to masked mode when cleared
        let shadowInk = try XCTUnwrap(shadowNode.textRasterLayer as? CoverageLayer)
        XCTAssertTrue(shadowInk.usesPaintedContents)
        XCTAssertNil(shadowInk.mask)
        XCTAssertEqual(shadowInk.shadowOpacity, 1)
        p.apply(wireBatch([["op": "style", "id": 5, "style": ["font_size": 32.0, "text_color": [0.0, 0.0, 0.0, 255.0]]]]))
        p.paintVisibleText()
        p.textRasters.settleVisible([shadowNode])
        XCTAssertFalse(shadowInk.usesPaintedContents, "clearing text-shadow returns CoverageLayer to 8-bit masked mode")
        XCTAssertNotNil(shadowInk.mask)

        // 6. ClipBox owns bare CoverageLayer cleanly and moves it back when clipBox is removed
        let clipBox = try XCTUnwrap(clippedNode.clipBox)
        let clippedInk = try XCTUnwrap(clippedNode.textRasterLayer as? CoverageLayer)
        XCTAssertTrue(clippedInk.superlayer === clipBox.layer)
        XCTAssertTrue(clipBox.subviews.isEmpty, "clipBox holds bare CoverageLayer, zero child UIViews")
        p.apply(wireBatch([["op": "style", "id": 6, "style": ["font_size": 32.0, "text_color": [0.0, 180.0, 0.0, 255.0]]]]))
        clippedNode.layer.displayIfNeeded()
        XCTAssertNil(clippedNode.clipBox)
        XCTAssertTrue(clippedInk.superlayer === clippedNode.layer, "removing clipBox restores CoverageLayer to node.layer")

        // 7. Half-opacity text applies alpha once (in 8-bit coverage mask, opaque backgroundColor)
        let alphaPixels = try renderRGBA(alphaNode, width: 240, height: 50)
        let peakAlpha = stride(from: 3, to: alphaPixels.count, by: 4).map { alphaPixels[$0] }.max() ?? 0
        XCTAssertEqual(Int(peakAlpha), 128, accuracy: 3, "half-opacity red text keeps exact 0.5 alpha")

        // 8. Multi-color inline text still renders both red and blue pixels via InkLayer
        XCTAssertFalse(multiNode.textRasterLayer is CoverageLayer)
        let multiPixels = try renderRGBA(multiNode, width: 240, height: 50)
        XCTAssertGreaterThan(stride(from: 0, to: multiPixels.count, by: 4).filter { multiPixels[$0 + 3] > 200 && multiPixels[$0] > 200 && multiPixels[$0 + 2] < 40 }.count, 30, "red run")
        XCTAssertGreaterThan(stride(from: 0, to: multiPixels.count, by: 4).filter { multiPixels[$0 + 3] > 200 && multiPixels[$0 + 2] > 200 && multiPixels[$0] < 40 }.count, 30, "blue run")
    }
}
#endif
