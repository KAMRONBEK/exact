//! The signatures that the module guide gives beside its table of hosts.

use super::*;

#[cfg(target_os = "macos")]
#[test]
fn swift_providers_compile_with_the_signatures_of_the_guide() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let guide = fs::read_to_string(root().join("modules/AUTHORING.md")).unwrap();
    let (_, guide) = guide
        .split_once("## Implement the same member on each host")
        .unwrap();
    let perform = guide_code(guide, "override func perform");
    let level = guide_code(guide, "func level(");
    let stream = guide_code(guide, "stream level(");
    let provider = app.join("modules/meter/apple");
    fs::create_dir_all(&provider).unwrap();
    let files = [
        (
            "app.json",
            r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter"]}"#
                .into(),
        ),
        (
            "app.contract",
            r#"use level, dial-face from "local/meter"
component App:
  resource now = level(name="left") as shape number else empty()
  action turn:
    dial-face.turn(target="dial", by=2)
  view:
    column:
      dial-face id="dial" height=40
      button `${now}` press=turn
"#
            .into(),
        ),
        (
            "modules/meter/module.contract",
            format!("module:\n  {stream}\n  view dial-face:\n    command turn(by: number) once\n"),
        ),
        (
            "modules/meter/apple/Meter.swift",
            format!(
                r#"import ExactAppModules
import struct ExactModules.CallContext
#if os(macOS)
import AppKit
#else
import UIKit
#endif

final class MeterModule: ExactModule {{
  override class var views: [String: ExactNativeFactory] {{
    [Dial.tag: Dial.factory {{ _, events in Dial(events: events) }}]
  }}
  {level} {{
    AsyncStream {{ output in
      output.yield(1)
      output.finish()
    }}
  }}
}}

final class Dial: LocalMeter_DialFace {{
  var turned = 0.0
  let control = ExactNativeView(frame: .zero)
  override var view: ExactNativeView {{ control }}
  {perform} {{
    switch command {{ case .turn(let by): turned += by }}
  }}
}}
"#
            ),
        ),
    ];
    for (file, text) in files {
        fs::write(app.join(file), text).unwrap();
    }
    for host in ["ios", "macos"] {
        compile(host, &packages_for(app, host));
    }
}
