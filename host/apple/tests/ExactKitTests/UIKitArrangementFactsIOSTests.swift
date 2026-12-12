#if os(iOS)
import UIKit
import XCTest

/// What UIKit's own arrangement does for its panes' scrollers under a navigation bar, with no Exact in it: a
/// navigation controller that prefers large titles, a route holding a `UIArrangementViewController` and two table
/// panes (LLP 1123, the insets model's rule 4; D13, "A box that holds an owner"). Whichever controller registers the
/// first pane's table on its top edge, the pane's own, the arrangement's, the route's or none, each shown pane's
/// table takes the route's top band as its inset, UIKit draws the scroll edge effect over the pane that scrolled and
/// over no other, and the bar keeps its height. The iPhone Duo, the one device whose runtime has arrangements, shows
/// its title inline, so no large title collapses with a pane there.
final class UIKitArrangementFactsIOSTests: XCTestCase {
    private var window: UIWindow?

    func testAHandBuiltArrangementGivesEachPaneItsOwnInsetAndEdgeEffect() throws {
        guard #available(iOS 27.1, *) else { throw XCTSkip("arrangements require iOS 27.1") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit lays bars out in a scene's window") }
        try assertPanes(in: scene)
    }

    func testAHandBuiltArrangementSideBySideGivesEachPaneItsOwnInsetAndEdgeEffect() throws {
        guard #available(iOS 27.1, *) else { throw XCTSkip("arrangements require iOS 27.1") }
        guard let scene = hostedWindowScene() else { throw missing("scene", "UIKit lays bars out in a scene's window") }
        guard scene.coordinateSpace.bounds.width > 700 else { throw missing("hinge", "the scene must show both panes side by side") }
        try assertPanes(in: scene)
    }

    @available(iOS 27.1, *)
    private func assertPanes(in scene: UIWindowScene) throws {
        for registered in ["none", "pane", "arrangement", "route"] {
            let route = UIViewController()
            route.title = "Panes"
            route.navigationItem.largeTitleDisplayMode = .always
            route.view.backgroundColor = .systemBackground
            let nav = UINavigationController(rootViewController: route)
            nav.navigationBar.prefersLargeTitles = true
            let window = UIWindow(windowScene: scene)
            window.frame = scene.coordinateSpace.bounds
            window.rootViewController = nav
            window.makeKeyAndVisible()
            self.window = window
            let arrangement = UIArrangementViewController()
            arrangement.updateArrangement(.split.axes(.horizontal), animated: false)
            let panes = [TablePane(), TablePane()]
            arrangement.setViewController(panes[0], for: .primary)
            arrangement.setViewController(panes[1], for: .secondary)
            route.addChild(arrangement)
            arrangement.view.frame = route.view.bounds
            arrangement.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            route.view.addSubview(arrangement.view)
            arrangement.didMove(toParent: route)
            switch registered {
            case "pane": panes[0].setContentScrollView(panes[0].table, for: .top)
            case "arrangement": arrangement.setContentScrollView(panes[0].table, for: .top)
            case "route": route.setContentScrollView(panes[0].table, for: .top)
            default: break
            }
            let settle = { for _ in 0..<4 { window.layoutIfNeeded(); RunLoop.current.run(until: Date().addingTimeInterval(0.1)) } }
            settle()
            let shown = panes.filter { $0.viewIfLoaded?.window != nil && !$0.view.bounds.isEmpty }
            XCTAssertFalse(shown.isEmpty, registered)
            let bar = nav.navigationBar.frame.height, band = route.view.safeAreaInsets.top
            XCTAssertGreaterThan(band, 0, registered)
            for pane in shown {
                let others = shown.filter { $0 !== pane }
                XCTAssertEqual(pane.table.adjustedContentInset.top, band, accuracy: 0.5, "\(registered): a pane's table is inset by the route's band")
                XCTAssertEqual(scrollEdgeEffectAlpha(of: pane.table) ?? 0, 0, "\(registered): a pane at its start has no edge effect")
                pane.table.setContentOffset(CGPoint(x: 0, y: 300 - band), animated: false)
                settle()
                XCTAssertEqual(scrollEdgeEffectAlpha(of: pane.table), 1, "\(registered): UIKit draws the edge effect over the pane that scrolled")
                for other in others {
                    XCTAssertEqual(scrollEdgeEffectAlpha(of: other.table) ?? 0, 0, "\(registered): and over no other pane")
                }
                XCTAssertEqual(nav.navigationBar.frame.height, bar, accuracy: 0.5, "\(registered): the bar keeps its height as a pane scrolls")
                pane.table.setContentOffset(CGPoint(x: 0, y: -band), animated: false)
                settle()
                XCTAssertEqual(scrollEdgeEffectAlpha(of: pane.table) ?? 0, 0, "\(registered): the edge effect goes as the pane returns to its start")
            }
        }
    }

    private final class TablePane: UIViewController, UITableViewDataSource {
        let table = UITableView(frame: .zero, style: .plain)
        override func viewDidLoad() {
            super.viewDidLoad()
            table.frame = view.bounds
            table.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            table.dataSource = self
            view.addSubview(table)
        }
        func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int { 80 }
        func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
            let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
            cell.textLabel?.text = "Row \(indexPath.row)"
            return cell
        }
    }
}

/// The opacity of the scroll edge effect UIKit draws in `scroll`, or nil where it has made none. Matched as
/// `AgentNativeIOS.swift`'s `inspectionAccount` matches it: a passthrough container holding the effect's view.
func scrollEdgeEffectAlpha(of scroll: UIScrollView) -> CGFloat? {
    scroll.subviews.lazy.filter { String(describing: type(of: $0)) == "_UITouchPassthroughView" }
        .flatMap(\.subviews).first { String(describing: type(of: $0)) == "ScrollEdgeEffectView" }?.alpha
}
#endif
