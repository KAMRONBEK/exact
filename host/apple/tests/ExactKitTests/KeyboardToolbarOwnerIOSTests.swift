#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit

/// LLP 1123 D7, over `host/apple/tests/fixtures/keyboard-toolbar.contract`: under
/// `overlays-content` the keyboard toolbar rides the keys, and the transcript ending on it, which D14's writer holds,
/// takes the kernel's term for the lift as its bottom inset, so its content ends on the raised toolbar. A transcript
/// that follows its end and rests there keeps its content on the toolbar in every frame the keys' animation shows.
final class KeyboardToolbarOwnerIOSTests: XCTestCase {
    private var window: UIWindow?
    private var session: ExactSession?

    override func tearDown() {
        session?.destroy()
        window?.isHidden = true
        (window, session) = (nil, nil)
        super.tearDown()
    }

    func testATranscriptOnAKeyboardToolbarTakesItsLift() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the system keyboard needs the hosted app's window scene") }
        let session = try mount("EXACT_KEYBOARD_TOOLBAR_PLAN", in: scene)
        let p = session.presenter
        func named(_ id: String) -> NodeView? { p.views.values.first { $0.props["testId"] == id && $0.window != nil } }
        func screen(_ v: UIView) -> CGRect { v.convert(v.bounds, to: nil) }
        waitFor("the route shows its transcript and composer") { named("transcript")?.scrollView?.window != nil && named("message")?.field != nil }
        let bar = try XCTUnwrap(named("composer")), field = try XCTUnwrap(named("message")?.field)
        let transcript = try XCTUnwrap(named("transcript")?.scrollView)
        let facts = { "lift \(bar.keyboardLift) inset \(transcript.adjustedContentInset) transcript \(screen(transcript)) composer \(screen(bar)) keys \(String(describing: p.keyboardTop))" }
        // At rest at its end, which it follows
        let end = { transcript.contentSize.height + transcript.adjustedContentInset.bottom - transcript.bounds.height }
        transcript.contentOffset.y = end()
        // Where the content ends and where the composer's top lies in each presented frame, in the window
        let frames = PresentedFrames {
            let composer = bar.layer.presentation()?.affineTransform().ty ?? bar.transform.ty
            let top = screen(bar).minY - bar.transform.ty + composer
            let content = screen(transcript).minY + transcript.contentSize.height - (transcript.layer.presentation()?.bounds.origin.y ?? transcript.contentOffset.y)
            return (composer, top - content)
        }
        let settled = { bar.layer.presentation()?.affineTransform().ty == bar.transform.ty && transcript.layer.presentation()?.bounds.origin.y == transcript.contentOffset.y }
        let shown = expectation(forNotification: UIResponder.keyboardDidShowNotification, object: nil)
        XCTAssertTrue(field.becomeFirstResponder())
        wait(for: [shown], timeout: 10)
        waitFor("the composer rides the keys and the transcript's content ends on it", facts: facts) {
            bar.keyboardLift > 0 && abs(screen(transcript).maxY - transcript.adjustedContentInset.bottom - screen(bar).minY) < 1 && settled()
        }
        frames.check("as the keys come")
        let hidden = expectation(forNotification: UIResponder.keyboardDidHideNotification, object: nil)
        XCTAssertTrue(field.resignFirstResponder())
        wait(for: [hidden], timeout: 10)
        waitFor("the composer and the transcript's inset come back", facts: facts) {
            bar.keyboardLift == 0 && abs(screen(transcript).maxY - transcript.adjustedContentInset.bottom - screen(bar).minY) < 1 && settled()
        }
        frames.check("as the keys go")
        frames.stop()
    }

    /// Rows shorter than the port that the lift pushes past its end rest their last row on the raised toolbar, and
    /// rows the lift leaves inside the port do not move, yet the keys send the port above the toolbar in a scroll event.
    func testAShortTranscriptRisesOnlyByWhatTheToolbarCoversAndHearsTheNewPort() throws {
        guard let scene = hostedWindowScene() else { throw missing("scene", "the system keyboard needs the hosted app's window scene") }
        let session = try mount("EXACT_KEYBOARD_TOOLBAR_SHORT_PLAN", in: scene)
        let p = session.presenter
        func named(_ id: String) -> NodeView? { p.views.values.first { $0.props["testId"] == id && $0.window != nil } }
        waitFor("the route shows its transcript and composer") { named("transcript")?.scrollView?.window != nil && named("message")?.field != nil }
        let field = try XCTUnwrap(named("message")?.field), transcript = try XCTUnwrap(named("transcript")?.scrollView)
        var ports: [Double] = []
        let report = p.onScroll
        p.onScroll = { id, metrics in ports.append(metrics[5]); report?(id, metrics) }
        // The port and the offset below the top band the transcript takes where it reaches under the status bar
        let top = transcript.adjustedContentInset.top, port = transcript.bounds.height - top
        let lift = { transcript.adjustedContentInset.bottom }
        let offset = { transcript.contentOffset.y + top }
        let facts = { "port \(port) rows \(named("rows")?.bounds.height ?? -1) lift \(lift()) content \(transcript.contentSize.height) offset \(offset()) ports \(ports.suffix(3))" }
        func keys(up: Bool) {
            let name = up ? UIResponder.keyboardDidShowNotification : UIResponder.keyboardDidHideNotification
            let done = expectation(forNotification: name, object: nil)
            XCTAssertTrue(up ? field.becomeFirstResponder() : field.resignFirstResponder())
            wait(for: [done], timeout: 10)
        }
        var rows = try XCTUnwrap(named("rows")).bounds.height
        XCTAssertLessThan(rows, port, "the rows are shorter than the port")
        XCTAssertEqual(transcript.contentSize.height, port, accuracy: 0.5, "with no keys the content fills the port")
        keys(up: true)
        waitFor("the last row to rest on the raised toolbar", facts: facts) {
            lift() > 0 && rows + lift() > port && abs(offset() - (rows + lift() - port)) < 0.5
        }
        XCTAssertEqual(transcript.contentSize.height, rows, accuracy: 0.5, "the lift leaves the content's least height")
        XCTAssertLessThan(offset(), lift() - 1, "the rows rise by what the toolbar covers of them, not by the whole lift")
        keys(up: false)
        waitFor("the rows to come back to the port's start", facts: facts) {
            lift() == 0 && abs(offset()) < 0.5 && abs(transcript.contentSize.height - port) < 0.5
        }
        p.press(try XCTUnwrap(named("fewer")).id)
        waitFor("fewer rows", facts: facts) { (named("rows")?.bounds.height ?? rows) < rows }
        rows = try XCTUnwrap(named("rows")).bounds.height
        ports = []
        keys(up: true)
        waitFor("the port above the raised toolbar in a scroll event", facts: facts) {
            lift() > 0 && ports.last.map { abs($0 - Double(port - lift())) < 0.5 } == true
        }
        XCTAssertLessThan(rows + lift(), port, "the lift leaves the rows inside the port")
        XCTAssertEqual(offset(), 0, accuracy: 0.5)
        keys(up: false)
        waitFor("the whole port in a scroll event, though the offset never moved", facts: facts) {
            lift() == 0 && ports.last.map { abs($0 - Double(port)) < 0.5 } == true
        }
        XCTAssertEqual(offset(), 0, accuracy: 0.5)
    }

    /// A session of the plan `variable` names, its view filling a window of `scene`.
    private func mount(_ variable: String, in scene: UIWindowScene) throws -> ExactSession {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment[variable], "build.mjs --test --ios compiles the fixture")
        let session = ExactApp.shared.makeSession(label: "keyboard-toolbar-owner")
        self.session = session
        let view = ExactView(session: session), host = UIViewController()
        let window = UIWindow(windowScene: scene)
        window.frame = scene.coordinateSpace.bounds
        window.rootViewController = host
        window.makeKeyAndVisible()
        self.window = window
        view.frame = host.view.bounds
        host.view.addSubview(view)
        XCTAssertNil(session.boot(plan: try Data(contentsOf: URL(fileURLWithPath: path)), size: view.bounds.size).error)
        view.layoutIfNeeded()
        return session
    }
}

/// Samples, in each frame the display link shows, the composer's presented translation and the gap between its top and
/// the transcript's presented content end; `check` asserts the gap stays shut in every frame since the last check and
/// that the frames saw the composer move.
private final class PresentedFrames: NSObject {
    private var link: CADisplayLink?, seen: [(composer: CGFloat, gap: CGFloat)] = []
    private let sample: () -> (CGFloat, CGFloat)
    init(_ sample: @escaping () -> (CGFloat, CGFloat)) {
        self.sample = sample
        super.init()
        link = CADisplayLink(target: self, selector: #selector(tick))
        link?.add(to: .main, forMode: .common)
    }
    @objc private func tick() { seen.append(sample()) }
    func check(_ when: String) {
        let moving = Set(seen.map { ($0.composer * 2).rounded() }).count
        XCTAssertGreaterThan(moving, 5, "the frames saw the composer move \(when)")
        for (i, frame) in seen.enumerated() where abs(frame.gap) > 0.5 {
            XCTFail("frame \(i) \(when): the content ends \(frame.gap) pt from the composer's top at its translation \(frame.composer)")
            break
        }
        seen = []
    }
    func stop() { link?.invalidate() }
}
#endif
