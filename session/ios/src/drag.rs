use super::*;
use exact_apple_tool::{strings, tool_command};

impl Ios {
    pub(super) fn drag(&mut self, record: &Record, ms: u32) -> Result<Answered, Box<Diagnostic>> {
        if !(1..=10000).contains(&ms) {
            return Err(refused("Give --drag-ms from 1 to 10000."));
        }
        let Answered::DragPath { from, to } = self.exchange(record)? else {
            return Err(refused("The iOS host did not return a drag path."));
        };
        let driven = self.run_drag(from, to, ms);
        let delivered = self.exchange(&Record::FinishDrag);
        driven.map_err(|error| {
            Box::new(Diagnostic::new(
                ids::SESSION_REFUSED,
                format!("XCTest drag failed. Check the simulator and Xcode. {error}"),
            ))
        })?;
        delivered
    }

    fn run_drag(&self, from: [f64; 2], to: [f64; 2], ms: u32) -> Result<(), String> {
        let device = self.device_id().ok_or("the iOS host is closed")?;
        let bundle = &self.publication().identifier;
        let dir = self.lease.with_file_name("drag");
        let project = dir.join("Observe.xcodeproj");
        let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
        checked(fs::create_dir_all(project.join("xcshareddata/xcschemes")))?;
        checked(fs::write(
            project.join("project.pbxproj"),
            include_bytes!(
                "../../../apple/tool/tests/dialog_access/Observe.xcodeproj/project.pbxproj"
            ),
        ))?;
        checked(fs::write(project.join(scheme), include_bytes!(
            "../../../apple/tool/tests/dialog_access/Observe.xcodeproj/xcshareddata/xcschemes/Observe.xcscheme"
        )))?;
        let [x, y] = from;
        let [u, v] = to;
        let speed = (x - u).hypot(y - v) * 1000. / f64::from(ms);
        let receipt = format!("drag-{}", exact_session_host::lease::now_ms());
        let source = format!(
            r#"import XCTest
final class Drag: XCTestCase {{
  func testDrag() throws {{
    let receipt = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("{receipt}")
    defer {{
      let passed = testRun?.totalFailureCount == 0
      try? Data([passed ? 1 : 0]).write(to: receipt, options: .atomic)
    }}
    let app = XCUIApplication(bundleIdentifier: "{bundle}")
    guard app.state == .runningForeground else {{ return XCTFail("Bring the app to the foreground") }}
    let origin = app.coordinate(withNormalizedOffset: .zero)
    let start = origin.withOffset(CGVector(dx: {x}, dy: {y}))
    let end = origin.withOffset(CGVector(dx: {u}, dy: {v}))
    start.press(forDuration: 0.05, thenDragTo: end, withVelocity: {speed}, thenHoldForDuration: 0)
  }}
}}
"#
        );
        checked(fs::write(dir.join("Observe.swift"), source))?;
        let log = checked(fs::File::create(dir.join("xcodebuild.log")))?;
        let mut child = checked(
            tool_command("xcodebuild")
                .current_dir(&dir)
                .stdout(checked(log.try_clone())?)
                .stderr(log)
                .args(strings(&[
                    "-project",
                    "Observe.xcodeproj",
                    "-scheme",
                    "Observe",
                    "-derivedDataPath",
                    "build",
                    "-destination",
                    &format!("id={device}"),
                    "-parallel-testing-enabled",
                    "NO",
                    "-jobs",
                    "2",
                    "CODE_SIGNING_ALLOWED=NO",
                    "-quiet",
                    "test",
                ]))
                .spawn(),
        )?;
        // XCTest can wait minutes for the crash reporter after the gesture. End the
        // runner once the action has returned, then check the pan on the target.
        let receipt = dir.join(receipt);
        let until = Instant::now() + Duration::from_secs(60);
        while !receipt.exists() && Instant::now() < until {
            if checked(child.try_wait())?.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if checked(child.try_wait())?.is_none() {
            let _ = std::process::Command::new("/bin/kill")
                .args(["-INT", &child.id().to_string()])
                .status();
            let limit = Instant::now() + Duration::from_secs(3);
            while checked(child.try_wait())?.is_none() && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            checked(child.wait())?;
        }
        match fs::read(receipt) {
            Ok(bytes) if bytes == [1] => Ok(()),
            _ => Err(format!(
                "No successful gesture. See {}",
                dir.join("xcodebuild.log").display()
            )),
        }
    }
}
