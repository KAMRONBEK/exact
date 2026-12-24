use super::*;

#[path = "../support/ui.rs"]
mod ui;

const PLAYER: &str = r#"component App:
  state log = "log"
  state moved = false
  action ran:
    log = `${log}, play`
  action finished:
    log = `${log}, ended`
  action length(d: number):
    log = `${log}, of ${round(d)}`
  action tick(t: number):
    if t > 4 && !moved:
      moved = true
      log = `${log}, at ${round(t)}`
      fastSeek("tone", 15)
  view:
    column padding=60:
      audio "assets/tone.wav" id="tone" autoplay=true currentTime=3 play=ran ended=finished timeupdate=tick durationchange=length
      text log
"#;

const OBSERVE: &str = r#"import XCTest

final class Observe: XCTestCase {
  @MainActor func testPlayer() throws {
    let app = XCUIApplication(bundleIdentifier: "com.example.player")
    app.launch()
    let log = app.staticTexts["log, of 16, play, at 4, ended"].firstMatch
    // Without the seek, the end is 13 seconds away.
    XCTAssertTrue(log.waitForExistence(timeout: 11), app.debugDescription)
  }
}
"#;

#[test]
#[ignore = "plays a file in a standalone simulator app"]
fn a_player_reports_to_its_app_and_takes_a_seek() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, bytes: &[u8]| fs::write(dir.path().join(name), bytes).unwrap();
    fs::create_dir(dir.path().join("assets")).unwrap();
    write(
        "app.json",
        br#"{"name":"Player","app":{"id":"com.example.player","name":"Player"}}"#,
    );
    write("app.contract", PLAYER.as_bytes());
    // 16 seconds of silence: 8,000 mono samples of 16 bits a second.
    let size = 16 * 16_000_u32;
    let mut tone = b"RIFF".to_vec();
    tone.extend((size + 36).to_le_bytes());
    tone.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data");
    tone.extend(size.to_le_bytes());
    tone.resize(tone.len() + size as usize, 0);
    write("assets/tone.wav", &tone);
    let product = build::build_simulator_app("player", &dir.path().join("app.contract"))?;
    let mut device = Simulator::named_for_automation("player")?;
    device.install(&product)?;
    let result = ui::run_xctest(&device, "testPlayer", OBSERVE);
    device.delete()?;
    result
}
