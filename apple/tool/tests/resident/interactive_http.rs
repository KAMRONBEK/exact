use exact_apple_stamp::{
    classify::Target,
    stamp::{assemble, StampRequest, StampResult, Tools},
    SdkTarget,
};
use exact_apple_tool::{
    build::{dev_host, module_pack, resident},
    interactive::{self, HumanSimulator},
    root, sign,
    simulator::{self, Simulator},
};
use resident::Resident;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

const APP: &str = r#"type Word = {
  word: string,
}
type Saved = {
  saved: string,
}
api desk:
  url "ORIGIN"
  source ask() -> Word:
    get "/word"
  source save(word: string) -> Saved:
    post "/save"
    body json
component App:
  resource answer = desk.ask() as shape Word
  resource loud = shout(answer.word) when answer.word != "" as shape string
  mutation saved as shape Saved
  task record when loud != "":
    after(1, keep)
  action keep:
    send saved = desk.save(loud)
  view:
    text loud overflow-wrap="anywhere"
"#;

const SHOUT: &str = "export const shout = (word: string): string => word.toUpperCase();\n";

/// A function that awaits the module, up to the text it answers.
const METER: &str = "import { read } from \"local/meter\";
export const shout = async (word: string): Promise<string> => `";

/// The write, sent by `app.ts` in place of the Contract source.
const POST: &str = r#"import { fetch } from "exact:http";
export const grants = "net.fetch ORIGIN";
export function post(word: string): { saved: string } {
  const reply = fetch("ORIGIN/save", { method: "POST", body: JSON.stringify({ word }) });
  return { saved: String(reply.status) };
}
"#;

/// Write the app and answer its two requests.
fn serve(app: &Path, code: &str) -> Receiver<(String, String)> {
    std::fs::create_dir_all(app).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::fs::write(app.join("app.contract"), APP.replace("ORIGIN", &origin)).unwrap();
    std::fs::write(app.join("app.ts"), code.replace("ORIGIN", &origin)).unwrap();
    let manifest = r#"{"app":{"id":"org.example.interactive","name":"Interactive"}}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let (mut head, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                stream.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                head += &line;
            }
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let answer = if head.starts_with("GET /word ") {
                r#"{"word":"tea"}"#
            } else {
                r#"{"saved":"yes"}"#
            };
            write!(
                stream.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .unwrap();
            let request = head.lines().next().unwrap().to_string();
            if sent
                .send((request, String::from_utf8(body).unwrap()))
                .is_err()
            {
                return;
            }
        }
    });
    received
}

/// Launch the bundle on a simulator of its own. Answer the body of its write.
fn written(bundle: &Path, identifier: &str, received: &Receiver<(String, String)>) -> String {
    let mut device = Simulator::named(&format!("interactive-http-{}", std::process::id())).unwrap();
    let pin = simulator::pin();
    let sim = HumanSimulator {
        udid: device.id.clone(),
        name: "Interactive fixture".into(),
        runtime: pin.runtime.into(),
        state: "Booted".into(),
        device_type: pin.device_type.into(),
    };
    interactive::launch_bundle(&sim, bundle, identifier, "exact3:///")
        .unwrap()
        .expect("interactive launch returned a PID");
    let limit = Duration::from_secs(20);
    let requests = [received.recv_timeout(limit), received.recv_timeout(limit)];
    simulator::simctl(&["terminate", &sim.udid, identifier]).unwrap();
    device.delete().unwrap();
    let [read, write] = requests.map(|request| request.expect("the app sent no request"));
    assert_eq!(read.0, "GET /word HTTP/1.1");
    assert_eq!(write.0, "POST /save HTTP/1.1");
    let body: serde_json::Value = serde_json::from_str(&write.1).unwrap();
    body["word"].as_str().unwrap().into()
}

/// The write carries the read's answer after `app.ts` changes it, so its body shows that
/// the host sent a request, delivered the answer and ran the code without a session's client.
#[test]
#[ignore = "launches the interactive iOS host on a simulator against a local server"]
fn prebuilt_interactive_host_sends_requests_and_runs_app_code() {
    let dir = root().join(format!("target/interactive-http-{}", std::process::id()));
    let app = dir.join("app");
    let received = serve(&app, SHOUT);
    Resident::preflight_interactive("dev-interactive", &app).unwrap();
    let publication = Resident::launch_live("dev-interactive", &dir.join("out"), &app).unwrap();
    let word = written(&publication.bundle, &publication.identifier, &received);
    drop(publication);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(word, "TEA");
}

/// A module's Swift. It answers with a number from C++, a text of a package in the app and one of
/// a resource bundle.
const PROVIDER: &str = r#"import ExactAppModules
import struct ExactModules.CallContext
import Foundation
import MeterKit

final class MeterModule: ExactModule {
    func read(context: CallContext, args: LocalMeter_ReadArgs) async throws -> String {
        let file = Bundle.main.url(forResource: "Ink.bundle/version", withExtension: "txt")!
        return try reading() + String(contentsOf: file, encoding: .utf8)
    }
}
"#;

/// The body also carries an answer that `app.ts` awaits from the app's own Swift, and `app.ts`
/// sends it through `exact:http`. An edit to `app.ts` or a resource changes it without changing
/// the executable. A second launch finds the module SDK of the first.
#[test]
#[ignore = "packs the simulator module SDK and launches an app linked with it"]
fn prebuilt_module_host_sends_requests_and_runs_app_code_beside_swift() {
    let dir = root().join(format!("target/module-http-{}", std::process::id()));
    let app = dir.join("app");
    let received = serve(&app, &format!("{METER}${{await read()}}`;\n{POST}"));
    let edit = |file: &str, from: &str, to: &str| {
        let text = std::fs::read_to_string(app.join(file)).unwrap();
        assert!(text.contains(from), "{file}: {from}");
        std::fs::write(app.join(file), text.replace(from, to)).unwrap();
    };
    edit("app.contract", "desk.save(loud)", "post(loud)");
    let manifest =
        r#"{"app":{"id":"org.example.modules","name":"Modules"},"packages":["local/meter"]}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    for (name, text) in exact_module_schema::local::install::starter("meter") {
        let path = app.join("modules/meter").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let package = |name: &str, targets: &str| {
        format!(
            r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "{name}", products: [.library(name: "{name}", targets: ["{name}"])],
  {targets})
"#
        )
    };
    let uses = r#"dependencies: [.package(path: "../../Packages/Lexicon")],
  targets: [.target(name: "MeterKit", dependencies: ["Lexicon", "CScore"]), .target(name: "CScore")],
  cxxLanguageStandard: .cxx17"#;
    let lexicon = "modules/meter/ios/Packages/Lexicon/Sources/Lexicon/Lexicon.swift";
    let version = "modules/meter/ios/Resources/Ink.bundle/version.txt";
    for (name, text) in [
        ("modules/meter/ios/Meter.swift", PROVIDER.into()),
        (
            "modules/meter/ios/SDK/MeterKit/Package.swift",
            package("MeterKit", uses),
        ),
        (
            "modules/meter/ios/SDK/MeterKit/Sources/MeterKit/MeterKit.swift",
            "import CScore\nimport Lexicon\npublic func reading() -> String { \"\\(score()) \" + answer() }\n"
                .into(),
        ),
        (
            "modules/meter/ios/SDK/MeterKit/Sources/CScore/include/Score.h",
            "#define SCALE 7\n#ifdef __cplusplus\nextern \"C\"\n#endif\nint score(void);\n".into(),
        ),
        (
            "modules/meter/ios/SDK/MeterKit/Sources/CScore/Score.cpp",
            "#include \"Score.h\"\n#include <vector>\nint score(void) { return std::vector<int>(SCALE).size(); }\n"
                .into(),
        ),
        (
            "modules/meter/ios/Packages/Lexicon/Package.swift",
            package("Lexicon", r#"targets: [.target(name: "Lexicon")]"#),
        ),
        (
            lexicon,
            "public func answer() -> String { \"from the first lexicon \" }\n".into(),
        ),
        (version, "1".into()),
    ] {
        let path = app.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let launch = |prepare: &dyn Fn()| {
        dev_host::checkout_pack(&app, || {
            prepare();
            Ok(())
        })
        .unwrap()
    };
    let pack = launch(&|| ());
    assert_eq!(
        launch(&|| panic!("the second launch built another SDK")),
        pack
    );
    let executable = module_pack::SimulatorLink::default();
    let build = |out: &str| stamp(&app, &pack, &dir.join(out), &executable);
    let first = build("first");
    edit("app.ts", "${await read()}", "${word} ${await read()}");
    edit(version, "1", "2");
    let second = build("second");
    let product = &second.product;
    let word = written(&product.bundle, &product.identifier, &received);
    edit(lexicon, "first", "second");
    std::fs::remove_dir_all(app.join("modules/meter/ios/Resources")).unwrap();
    let third = build("third").product.bundle;
    let names = std::fs::read_dir(&third).unwrap();
    let mut names = names.map(|entry| entry.unwrap().file_name());
    assert!(!names.any(|name| name == "Ink.bundle"));
    let linked = std::fs::read(third.join(product.bundle.file_stem().unwrap())).unwrap();
    let text = b"from the second lexicon";
    assert!(linked.windows(text.len()).any(|bytes| bytes == text));
    std::fs::remove_dir_all(&dir).unwrap();
    let digest = |built: &StampResult| built.cohort.executable_sha256.clone();
    assert_eq!(digest(&first), digest(&second));
    assert_eq!(word, "tea 7 from the first lexicon 2");
}

fn stamp(
    app: &Path,
    pack: &Path,
    out: &Path,
    executable: &module_pack::SimulatorLink,
) -> StampResult {
    assemble(
        &StampRequest {
            app_dir: app,
            host_pack_dir: pack,
            out_dir: out,
            sdk: SdkTarget::Simulator,
            host_target: Target::MacArm64,
            host_env: resident::simulator_environment(),
            expected_commit: None,
            allow_unpinned_host_pack: false,
            bundle_id_override: None,
            version_override: None,
            build_number_override: None,
            part_pin: None,
        },
        |_| {},
        Tools {
            link: Some(&|input| executable.link(input)),
            prepare_signer: Some(&|_| sign::simulator(true)),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
#[ignore = "links the simulator SDK with and without a Swift provider"]
fn prebuilt_module_sdk_runs_app_code_alone_and_adopts_a_launch_provider() {
    let dir = root().join(format!("target/module-startup-{}", std::process::id()));
    let app = dir.join("app");
    let received = serve(&app, SHOUT);
    let pack = dev_host::checkout_pack(&app, || Ok(())).unwrap();
    let run = |name: &str, requests: &Receiver<_>| {
        let product = stamp(&app, &pack, &dir.join(name), &Default::default()).product;
        written(&product.bundle, &product.identifier, requests)
    };
    assert_eq!(run("plain", &received), "TEA");

    let received = serve(&app, &format!("{METER}${{word}} ${{await read()}}`;\n"));
    std::fs::write(app.join("app.json"), r#"{"app":{"id":"org.example.startup","name":"Startup"},"packages":["local/meter"],"grants":["app.launch"]}"#).unwrap();
    let module = app.join("modules/meter");
    std::fs::create_dir_all(module.join("ios")).unwrap();
    std::fs::write(
        module.join("module.contract"),
        "module:\n  requires app.launch\n  async read() -> string\n",
    )
    .unwrap();
    std::fs::write(
        module.join("ios/Meter.swift"),
        r#"import ExactAppModules
import struct ExactModules.CallContext
import UIKit

final class MeterModule: ExactModule {
    private var starts = 0
    func launch() {
        starts += UIApplication.shared.connectedScenes.isEmpty ? 1 : 100
    }
    func read(context: CallContext, args: LocalMeter_ReadArgs) async throws -> String {
        String(starts)
    }
}
"#,
    )
    .unwrap();
    assert_eq!(run("launched", &received), "tea 1");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "links a standalone Simulator app and stamps the same app on a development host"]
fn ios_game_bundle_matches_the_stamped_app() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    fs::create_dir_all(app.join("data")).unwrap();
    fs::write(app.join("data/colors.json"), b"[]").unwrap();
    fs::create_dir(app.join("levels")).unwrap();
    fs::write(app.join("levels/first"), b"1").unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "component App\n  view\n    text \"Gallery\"\n").unwrap();
    fs::write(
        app.join("app.json"),
        r#"{
        "app":{"id":"org.example.gallery","name":"Palette"},
        "host":{"ios":{"gameMode":true,"resources":[
            {"from":"data/colors.json","to":"Gallery/colors.json"},
            {"from":"levels","to":"Gallery/levels"}
        ]}}
    }"#,
    )
    .unwrap();
    let pack = dev_host::checkout_pack(&app, || Ok(())).unwrap();
    let stamped = stamp(&app, &pack, &dir.path().join("out"), &Default::default());
    let linked = exact_apple_tool::build::build_simulator_app("gallery-game", &source).unwrap();
    let settings = |bundle: &Path| {
        let xml = fs::read_to_string(bundle.join("Info.plist")).unwrap();
        let keys = ["LSSupportsGameMode", "CADisableMinimumFrameDurationOnPhone"]
            .map(|key| xml.contains(&format!("<key>{key}</key><true/>")));
        let files = exact_apple_stamp::fs_confined::dir_bytes(&bundle.join("Gallery"))
            .map(|(_, files)| files)
            .unwrap_or_default();
        (keys, files)
    };
    let expected = settings(&stamped.product.bundle);
    assert_eq!(expected.0, [true, true]);
    assert_eq!(
        expected.1,
        [("colors.json".into(), 2), ("levels/first".into(), 1)]
    );
    assert_eq!(settings(&linked.bundle), expected);
    assert_eq!(
        fs::read(linked.bundle.join("Gallery/colors.json")).unwrap(),
        b"[]"
    );
}
