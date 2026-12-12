#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactGroupedLists

/// A grouped list's layout keeps the heights its rows gave where UIKit's list layout drops them, at a change of its
/// width and at a whole invalidation, and its offset with them, as UIKit's table keeps its rows' heights and offset
/// (`GroupedLayout`); each height only for the width it was measured at. While a scene is in the background UIKit lays
/// it out at other widths for the system's snapshots.
/// UIKit, so a simulator runs it: bun host/apple/build.mjs --test --ios
final class GroupedHeightsIOSTests: XCTestCase {
    private var window: UIWindow?
    private var sources: [AnyObject] = []

    override func tearDown() { window?.isHidden = true; window = nil; sources = []; super.tearDown() }

    func testAListKeepsItsHeightsAtItsWidthAgainAndItsEndThroughAWholeInvalidation() {
        let collection = list()
        let measured = collection.contentSize.height
        collection.contentOffset.y = end(collection)
        collection.layoutIfNeeded()
        collection.collectionViewLayout.invalidateLayout()
        collection.layoutIfNeeded()
        XCTAssertEqual(collection.contentSize.height, measured, accuracy: 0.5, "every row's height after a whole invalidation")
        XCTAssertEqual(collection.contentOffset.y, end(collection), accuracy: 0.5, "and at its end")
        // Other widths and back, then the size classes UIKit flips for the system's snapshots, which set the sections'
        // margins and so the rows' width
        for width in [420, 330, 700] as [CGFloat] {
            collection.frame.size.width = width
            collection.layoutIfNeeded()
        }
        XCTAssertEqual(collection.contentSize.height, measured, accuracy: 0.5, "every row's height at its width again")
        for size in [UIUserInterfaceSizeClass.compact, .regular] {
            window?.rootViewController?.traitOverrides.horizontalSizeClass = size
            collection.layoutIfNeeded()
        }
        XCTAssertEqual(collection.contentSize.height, measured, accuracy: 0.5, "every row's height back in the regular size class")
    }

    /// Rows that wrap measure taller in a narrow column: back at its width, the list gives none of them a height it gave
    /// at the narrow one.
    func testAHeightMeasuredAtOneWidthIsNotGivenBackAtAnother() {
        let collection = list(wrapping: true)
        let measured = collection.contentSize.height
        collection.contentOffset.y = end(collection)
        collection.layoutIfNeeded()
        for width in [330, 700] as [CGFloat] {
            collection.frame.size.width = width
            collection.layoutIfNeeded()
        }
        XCTAssertEqual(collection.contentSize.height, measured, accuracy: 0.5)
    }

    func testAListInItsMiddleKeepsItsOffsetAtOtherWidthsAndAWholeInvalidation() {
        let collection = list()
        collection.contentOffset.y = 1_500
        collection.layoutIfNeeded()
        for width in [420, 700] as [CGFloat] {
            collection.frame.size.width = width
            collection.layoutIfNeeded()
            XCTAssertEqual(collection.contentOffset.y, 1_500, accuracy: 0.5, "at \(width) points")
        }
        collection.collectionViewLayout.invalidateLayout()
        collection.layoutIfNeeded()
        XCTAssertEqual(collection.contentOffset.y, 1_500, accuracy: 0.5, "after a whole invalidation")
    }

    func testAnOffsetGivenAfterTheHeightsDropIsTheOneKept() {
        let collection = list()
        collection.contentOffset.y = 1_500
        collection.layoutIfNeeded()
        collection.collectionViewLayout.invalidateLayout()
        collection.contentOffset.y = 600 // a write before the list is laid out again
        collection.layoutIfNeeded()
        XCTAssertEqual(collection.contentOffset.y, 600, accuracy: 0.5)
    }

    /// 60 rows of 80 and 120 points, each shown once, so the layout has learned every height; `wrapping`, twice as
    /// tall below 500 points wide.
    private func list(wrapping: Bool = false) -> GroupedCollectionView {
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 700, height: 500))
        let root = UIViewController()
        window.rootViewController = root
        window.makeKeyAndVisible()
        self.window = window
        let layout = GroupedLayout { _, environment in .list(using: .init(appearance: .insetGrouped), layoutEnvironment: environment) }
        layout.key = { $0.representedElementCategory == .cell ? .row(UInt32($0.indexPath.item)) : nil }
        let collection = GroupedCollectionView(frame: root.view.bounds, collectionViewLayout: layout)
        let cell = UICollectionView.CellRegistration<SizedCell, Int> { cell, _, item in
            cell.height = item % 3 == 0 ? 120 : 80
            cell.wraps = wrapping
        }
        let source = UICollectionViewDiffableDataSource<Int, Int>(collectionView: collection) { view, path, item in
            view.dequeueConfiguredReusableCell(using: cell, for: path, item: item)
        }
        sources.append(source)
        root.view.addSubview(collection)
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<60))
        source.applySnapshotUsingReloadData(snapshot)
        collection.layoutIfNeeded()
        var y: CGFloat = 0
        while y < collection.contentSize.height {
            collection.contentOffset.y = y
            collection.layoutIfNeeded()
            y += 200
        }
        collection.contentOffset.y = 0
        collection.layoutIfNeeded()
        return collection
    }

    private func end(_ c: UICollectionView) -> CGFloat { c.contentSize.height + c.adjustedContentInset.bottom - c.bounds.height }
}

/// A row as tall as its content says, as a custom row's cell is.
private final class SizedCell: UICollectionViewListCell {
    var height: CGFloat = 80
    var wraps = false
    override func preferredLayoutAttributesFitting(_ attributes: UICollectionViewLayoutAttributes) -> UICollectionViewLayoutAttributes {
        let fitted = attributes.copy() as! UICollectionViewLayoutAttributes
        fitted.size.height = wraps && attributes.size.width < 500 ? 2 * height : height
        return fitted
    }
}
#endif
