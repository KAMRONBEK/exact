use exact_apple_tool::build::native_views::local::fixture;
use std::{fs, path::Path, process::Command};
use tempfile::TempDir;

pub(super) enum Target<'a> {
    Mac { explicit_folder: bool },
    Simulator(&'a super::HumanSimulator),
}

pub(super) struct Store {
    setup: String,
    pub(super) display: Option<Vec<u8>>,
    pub(super) folder: TempDir,
    #[cfg(target_os = "macos")]
    connection: Option<UnixStream>,
}

// A linked provider restarts on a layout edit. Carry its committed main database
// over a private socket so no copy of the database needs a file.
#[cfg(target_os = "macos")]
use std::os::unix::net::{UnixListener, UnixStream};

pub(super) struct Handoff {
    #[cfg(target_os = "macos")]
    socket: UnixListener,
    #[cfg(target_os = "macos")]
    image: Vec<u8>,
}

impl Handoff {
    pub(super) fn stage(
        candidate: &mut Option<Store>,
        current: Option<&Store>,
    ) -> Result<Option<Self>, String> {
        let Some(store) = candidate.as_ref().or(current).filter(|s| s.memory()) else {
            return Ok(None);
        };
        #[cfg(not(target_os = "macos"))]
        return Err(format!("Preview setup {} requires a Mac.", store.setup));
        #[cfg(target_os = "macos")]
        {
            use std::io::Write;
            let image = if candidate.is_none() {
                let mut previous = store
                    .connection
                    .as_ref()
                    .ok_or("Reset the preview to open the database.")?;
                previous.write_all(&[1]).map_err(|e| {
                    format!("Cannot reach the preview database: {e}. Press r to reset.")
                })?;
                let image = Self::receive(previous)?;
                if image.is_empty() {
                    return Err("The preview sent an empty database. Press r to reset.".into());
                }
                *candidate = Some(Store::empty(&store.setup)?);
                image
            } else {
                Vec::new()
            };
            let path = candidate.as_ref().unwrap().folder.path().join("database");
            let socket = UnixListener::bind(path).map_err(|e| e.to_string())?;
            Ok(Some(Self { socket, image }))
        }
    }

    #[cfg(target_os = "macos")]
    fn receive(mut stream: &UnixStream) -> Result<Vec<u8>, String> {
        use std::io::Read;
        let mut header = [0; 8];
        stream.read_exact(&mut header).map_err(|e| e.to_string())?;
        let size = i64::from_be_bytes(header);
        if size.unsigned_abs() > 64 * 1024 * 1024 {
            return Err(
                "The preview database exceeds 64 MiB. Use a smaller fixture or a file.".into(),
            );
        }
        let mut data = vec![0; size.unsigned_abs() as usize];
        stream.read_exact(&mut data).map_err(|e| e.to_string())?;
        if size < 0 {
            return Err(String::from_utf8_lossy(&data).into_owned());
        }
        Ok(data)
    }

    #[cfg(target_os = "macos")]
    pub(super) fn finish(self, store: &mut Store) -> Result<(), String> {
        use rustix::event::{poll, PollFd, PollFlags, Timespec};
        use std::{io::Write, time::Duration};
        let mut sockets = [PollFd::new(&self.socket, PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: 30,
            tv_nsec: 0,
        };
        if rustix::io::retry_on_intr(|| poll(&mut sockets, Some(&timeout)))
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err(
                "The Swift provider did not start. Check its launch logs and press r.".into(),
            );
        }
        let connect = || -> std::io::Result<UnixStream> {
            let (mut connection, _) = self.socket.accept()?;
            let timeout = Some(Duration::from_secs(30));
            connection.set_read_timeout(timeout)?;
            connection.set_write_timeout(timeout)?;
            connection.write_all(&(self.image.len() as u64).to_be_bytes())?;
            connection.write_all(&self.image)?;
            Ok(connection)
        };
        let connection = connect().map_err(|why| {
            format!("Cannot start the preview database: {why}. Check the provider and press r.")
        })?;
        Self::receive(&connection)?;
        store.connection = Some(connection);
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn finish(self, _: &mut Store) -> Result<(), String> {
        unreachable!()
    }
}

impl Store {
    pub(super) fn memory(&self) -> bool {
        contract::previews::memory_setup(&self.setup).is_some()
    }

    fn empty(setup: &str) -> Result<Self, String> {
        Ok(Self {
            setup: setup.to_owned(),
            display: None,
            folder: super::make_listener(true)
                .map_err(|e| e.to_string())?
                .unwrap(),
            #[cfg(target_os = "macos")]
            connection: None,
        })
    }

    fn seed(app: &Path, setup: &str, target: Target<'_>) -> Result<Self, String> {
        if contract::previews::memory_setup(setup).is_some() {
            return Self::empty(setup);
        }
        let (module, function) = setup.split_once('/').expect("validated preview setup");
        let source = fixture(app, module, function)?;
        let fail = |e: std::io::Error| format!("Preview setup {}: {e}", source.display());
        // A separate executable cannot open the app's providers or enter the app bundle.
        let work = tempfile::tempdir().map_err(fail)?;
        let main = work.path().join("PreviewSetup.swift");
        fs::write(
            &main,
            format!(
                r#"import Foundation
@main enum PreviewSetup {{
  static func main() {{
    do {{
      try {function}(URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true))
    }} catch {{
      FileHandle.standardError.write(Data("\(error)\n".utf8))
      exit(1)
    }}
  }}
}}
"#
            ),
        )
        .map_err(fail)?;
        let exe = work.path().join("seed");
        let run = |command: &mut Command| {
            let output = command.env_remove(super::DATA_DIR).output().map_err(fail)?;
            if output.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "Preview setup {setup} ({}): {}",
                    output.status,
                    String::from_utf8_lossy(&output.stderr)
                ))
            }
        };
        let mut compiler = Command::new("xcrun");
        if matches!(target, Target::Simulator(_)) {
            let minimum = exact_apple_stamp::plist::LINKED_MINIMUM;
            compiler
                .args(["--sdk", "iphonesimulator", "swiftc", "-target"])
                .arg(format!("arm64-apple-ios{minimum}-simulator"));
        } else {
            compiler.args(["--sdk", "macosx", "swiftc"]);
        }
        run(compiler
            .arg("-parse-as-library")
            .arg(&source)
            .arg(main)
            .arg("-o")
            .arg(&exe))?;
        let folder = tempfile::tempdir().map_err(fail)?;
        if let Target::Simulator(sim) = target {
            super::interactive::boot_and_raise(sim).map_err(|e| e.to_string())?;
            run(Command::new("xcrun")
                .args(["simctl", "spawn", &sim.udid])
                .arg(exe)
                .arg(folder.path()))?;
        } else {
            run(Command::new(exe).arg(folder.path()))?;
        }
        Ok(Self {
            setup: setup.to_owned(),
            display: None,
            folder,
            #[cfg(target_os = "macos")]
            connection: None,
        })
    }
}

pub(super) fn prepare(
    app: &Path,
    setup: Option<&str>,
    current: Option<&Store>,
    reset: bool,
    target: Target<'_>,
) -> Result<Option<Store>, String> {
    match setup {
        None if current.is_some() => Err("This preview lost its setup. Restore setup or restart exact dev to open it without the fixture.".into()),
        None => Ok(None),
        Some(_) if matches!(target, Target::Mac { explicit_folder: true }) => Err("Preview setup creates a private folder. Omit --data-dir to run it.".into()),
        Some(name) if !reset && current.is_some_and(|s| s.setup == name) => Ok(None),
        Some(name) => Store::seed(app, name, target).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use std::path::PathBuf;

    #[cfg(target_os = "macos")]
    #[test]
    fn oversized_preview_messages_are_refused_before_reading_the_body() {
        use std::io::Write;
        let (mut sender, reader) = UnixStream::pair().unwrap();
        for size in [64_i64 * 1024 * 1024 + 1, i64::MIN] {
            sender.write_all(&size.to_be_bytes()).unwrap();
        }
        drop(sender);
        for _ in 0..2 {
            assert!(Handoff::receive(&reader).unwrap_err().contains("64 MiB"));
        }
    }

    #[test]
    fn ios_preview_setup_requires_a_provider_in_the_selected_sample() {
        let app = tempfile::tempdir().unwrap();
        fs::write(
            app.path().join("app.json"),
            r#"{"app":{"id":"org.example.words","name":"Words"}}"#,
        )
        .unwrap();
        fs::write(
            app.path().join("app.contract"),
            r#"component App:
  view:
    text "Words"

preview "Empty"(setup="words/empty"):
  App()
"#,
        )
        .unwrap();
        let mut runner = super::super::IosRunner::new(app.path().to_owned());
        runner.preview = Some("Empty".into());
        let error = runner.preflight(std::io::sink()).unwrap_err().to_string();
        assert!(
            error.contains("words/empty needs a Swift provider"),
            "{error}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "opens two Swift previews on the Simulator named by EXACT_SIM"]
    fn ios_preview_stores_survive_edits_and_reset_independently() {
        use super::super::{pid_alive, InputWatch, IosRunner};
        use std::time::{Duration, Instant};

        let app = tempfile::tempdir().unwrap();
        let root = app.path();
        let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
        fs::create_dir_all(root.join("modules/words/ios")).unwrap();
        fs::create_dir(root.join("modules/words/previews")).unwrap();
        write(
            "app.json",
            r#"{"app":{"id":"org.example.words","name":"Words"},"packages":["local/words"]}"#,
        );
        write("app.contract", "use Words from \"./words.contract\"\ncomponent App:\n  view:\n    text \"Ordinary root\"\n");
        let source = r#"use read from "local/words"
component Words:
  resource value = read() as shape string
  view:
    text value

preview "Three words"(setup="words/threeWords", width=320, height=400, scheme="dark", text-scale=1.5, reduced-motion=true):
  Words()

preview "Empty"(setup="words/empty"):
  Words()
"#;
        write("words.contract", source);
        write(
            "modules/words/module.contract",
            "module:\n  read read() -> string\n",
        );
        write(
            "modules/words/ios/Words.swift",
            &r#"import ExactAppModules
import struct ExactModules.CallContext
import Foundation

final class WordsModule: ExactModule {
  func read(context: CallContext, args: LocalWords_ReadArgs) async throws -> String {
    let folder = self.context.developmentDataDirectory!
    let file = folder.appendingPathComponent("words")
    var words = try String(contentsOf: file, encoding: .utf8).split(separator: ",")
    let marker = URL(fileURLWithPath: "ROOT/archive")
    if words.count == 3 && FileManager.default.fileExists(atPath: marker.path) {
      try FileManager.default.removeItem(at: marker)
      words.removeFirst()
      try words.joined(separator: ",").write(to: file, atomically: true, encoding: .utf8)
    }
    let result = "\(words.count) " + words.joined(separator: ",")
    try result.write(to: folder.appendingPathComponent("seen"), atomically: true, encoding: .utf8)
    return result
  }
}
"#
            .replace("ROOT", root.to_str().unwrap()),
        );
        let fixture = r#"import Foundation
#if !targetEnvironment(simulator)
#error("Run the fixture on the simulator")
#endif
func threeWords(_ folder: URL) throws {
  try "one,two,three".write(to: folder.appendingPathComponent("words"), atomically: true, encoding: .utf8)
}
"#;
        let file = "modules/words/previews/threeWords.swift";
        write(file, fixture);
        write(
            "modules/words/previews/empty.swift",
            &fixture
                .replace("threeWords", "empty")
                .replace("one,two,three", ""),
        );
        let sim = std::env::var("EXACT_SIM").unwrap();
        let open = |name: &str| {
            let mut runner = IosRunner::new(root.to_owned());
            runner.preview = Some(name.into());
            let host = runner.choose(Some(&sim), false, None).unwrap();
            runner.stamp_and_launch(host).unwrap();
            runner
        };
        let seen = |runner: &IosRunner, expected: &str| {
            let start = Instant::now();
            let folder = runner.store.as_ref().unwrap().folder.path().to_owned();
            let reply = folder.join("seen");
            while !reply.exists() {
                assert!(
                    pid_alive(runner.launched_pid.unwrap())
                        && start.elapsed() < Duration::from_secs(30)
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(fs::read_to_string(&reply).unwrap(), expected);
            folder
        };
        let empty = open("Empty");
        let zero = seen(&empty, "0 ");
        write("archive", "");
        let mut three = open("Three words");
        let original = seen(&three, "2 two,three");
        assert_ne!(original, zero);
        let launched = three.launched_pid.unwrap();
        let settings =
            r#", width=320, height=400, scheme="dark", text-scale=1.5, reduced-motion=true"#;
        let save = |path: &str| InputWatch::saving(root, path);
        let check = |runner: &IosRunner| {
            let dir = runner.listener.as_ref().expect("setup preview listener");
            let display = super::super::ios::preview(dir.path(), &serde_json::json!(true)).unwrap();
            assert_eq!(runner.launched_pid, Some(launched));
            assert!(pid_alive(launched));
            assert_eq!(seen(runner, "2 two,three"), original);
            display
        };
        let initial = check(&three);
        assert_eq!(initial["width"], 320);
        assert_eq!(initial["height"], 400);
        assert_eq!(initial["dark"], true);
        assert_eq!(initial["font"], 24);
        assert_eq!(initial["reducedMotion"], true);
        let socket = three.listener.as_ref().unwrap().path().join("edit");
        {
            use std::io::{BufRead, BufReader, Write};
            use std::os::unix::net::UnixStream;
            let mut client = UnixStream::connect(&socket).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            client.write_all(b"{\"preview\":true}\nextra").unwrap();
            let mut line = String::new();
            BufReader::new(client).read_line(&mut line).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&line).unwrap()["width"],
                320
            );
        }
        let mut edit = |options: &str| {
            write("words.contract", &source.replace(settings, options));
            three.reload(Some(&mut save("words.contract"))).unwrap();
            check(&three)
        };
        assert_eq!(edit(&settings.replace("320", "300"))["width"], 300);
        assert_eq!(edit(&settings.replace("400", "500"))["height"], 500);
        assert_eq!(edit(&settings.replace("dark", "light"))["dark"], false);
        assert_eq!(edit(&settings.replace("1.5", "1"))["font"], 16);
        assert_eq!(
            edit(&settings.replace("true", "false"))["reducedMotion"],
            false
        );
        let plain = edit("");
        assert_ne!(plain["width"], 320);
        assert_eq!(plain["font"], 17);
        let restored = edit(settings);
        for key in ["width", "height", "dark", "font", "reducedMotion"] {
            assert_eq!(restored[key], initial[key], "{key}: {restored}");
        }
        // Disconnect the display socket. A no-op needs no connection, but a
        // display change must now reopen the preview with the same data.
        fs::remove_file(&socket).unwrap();
        fs::write(&socket, "").unwrap();
        three.reload(Some(&mut save("words.contract"))).unwrap();
        assert_eq!(three.launched_pid, Some(launched));
        fs::remove_file(original.join("seen")).unwrap();
        write("words.contract", &source.replace("320", "300"));
        three.reload(Some(&mut save("words.contract"))).unwrap();
        assert_ne!(three.launched_pid, Some(launched));
        assert_eq!(seen(&three, "2 two,three"), original);
        fs::remove_file(original.join("seen")).unwrap();
        write(
            "words.contract",
            &source.replace("text value", "text value padding=8"),
        );
        three.reload(Some(&mut save("words.contract"))).unwrap();
        assert_eq!(seen(&three, "2 two,three"), original);
        let pid = three.launched_pid.unwrap();
        write(file, "import Foundation\nfunc threeWords(_ folder: URL) throws {\n  throw NSError(domain: \"seed failed\", code: 1)\n}\n");
        let error = three.reload(None).unwrap_err().to_string();
        for detail in ["words/threeWords", "words.contract:7", "seed failed"] {
            assert!(error.contains(detail), "{error}");
        }
        assert!(pid_alive(pid));
        write(file, "import Foundation\n#error(\"broken fixture\")\n");
        let error = three.reload(None).unwrap_err().to_string();
        assert!(error.contains("threeWords.swift:2:"), "{error}");
        write(file, fixture);
        three.reload(Some(&mut save(file))).unwrap();
        assert_eq!(three.launched_pid, Some(pid));
        three.reload(None).unwrap();
        let reset = seen(&three, "3 one,two,three");
        assert!(!original.exists());
        assert!(pid_alive(empty.launched_pid.unwrap()));
        assert_eq!(fs::read_to_string(zero.join("seen")).unwrap(), "0 ");
        drop((three, empty));
        assert!(!reset.exists() && !zero.exists());
    }

    #[test]
    fn edits_keep_only_the_same_setup_and_reset_requires_a_new_seed() {
        let app = tempfile::tempdir().unwrap();
        let store = Store::empty("words/empty").unwrap();
        let edit = |setup, reset, explicit| {
            prepare(
                app.path(),
                setup,
                Some(&store),
                reset,
                Target::Mac {
                    explicit_folder: explicit,
                },
            )
        };
        let same = Some("words/empty");
        assert!(edit(same, false, false).unwrap().is_none());
        assert!(edit(None, false, false)
            .err()
            .unwrap()
            .contains("lost its setup"));
        assert!(edit(same, false, true)
            .err()
            .unwrap()
            .contains("--data-dir"));
        fs::create_dir_all(app.path().join("modules/words/previews")).unwrap();
        for (setup, reset, file) in [
            (same, true, "empty.swift"),
            (Some("words/threeWords"), false, "threeWords.swift"),
        ] {
            let error = edit(setup, reset, false).err().unwrap();
            assert!(error.contains(file), "{error}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn linked_module_keeps_fixtures_inside_its_previews_folder() {
        use std::os::unix::fs::symlink;
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        fs::write(root.join("package.json"), r#"{"workspaces":["app"]}"#).unwrap();
        let app = root.join("app");
        let module = root.join("shared");
        let previews = module.join("previews");
        fs::create_dir_all(&previews).unwrap();
        fs::create_dir_all(app.join("modules")).unwrap();
        symlink(&module, app.join("modules/words")).unwrap();
        let external = tempfile::tempdir().unwrap();
        symlink(external.path(), app.join("modules/external")).unwrap();
        assert!(fixture(&app, "external", "empty")
            .unwrap_err()
            .contains("npm workspace"));
        let source = previews.join("empty.swift");
        fs::write(&source, "").unwrap();
        assert_eq!(
            fixture(&app, "words", "empty").unwrap(),
            app.join("modules/words/previews/empty.swift")
        );
        let outside = module.join("other.swift");
        fs::write(&outside, "").unwrap();
        symlink(outside, previews.join("other.swift")).unwrap();
        assert!(fixture(&app, "words", "other")
            .unwrap_err()
            .contains("inside modules/words/previews"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "opens two AppKit previews"]
    fn mac_memory_previews() {
        memory_previews(None)
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "opens two previews on the Simulator named by EXACT_SIM"]
    fn simulator_memory_previews() {
        const CHILD: &str = "EXACT_MEMORY_PREVIEW_TEST";
        if std::env::var_os(CHILD).is_some() {
            return memory_previews(Some(std::env::var("EXACT_SIM").unwrap()));
        }
        let test = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--nocapture",
                "--exact",
                std::thread::current().name().unwrap(),
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let log = String::from_utf8(test.stderr).unwrap();
        eprint!("{log}");
        assert!(test.status.success());
        let save = log
            .split_once("layout save")
            .unwrap()
            .1
            .split_once("layout applied")
            .unwrap()
            .0;
        assert!(
            !save.contains("linking Swift") && !save.contains("relinking"),
            "{save}"
        );
        assert!(
            save.contains("reusing the linked simulator executable"),
            "{save}"
        );
    }

    #[cfg(target_os = "macos")]
    fn memory_previews(sim: Option<String>) {
        use super::super::{pid_alive, InputWatch, IosRunner, MacosRunner};
        use std::time::{Duration, Instant};

        let app = tempfile::tempdir().unwrap();
        let root = app.path();
        let write = |file: &str, value: &str| {
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        };
        write(
            "app.json",
            r#"{"app":{"id":"org.example.words","name":"Words"},"packages":["local/words"]}"#,
        );
        let guide = include_str!("../../../../docs/site/pages/platforms/ios.md")
            .split_once("### Seed a Swift preview")
            .unwrap()
            .1;
        let example = |path: &str| {
            guide
                .split_once(&format!(" {path}\n"))
                .unwrap()
                .1
                .split_once("\n```")
                .unwrap()
                .0
        };
        let source = example("app.contract");
        let file = "modules/words/previews/threeWords.swift";
        let fixture = example(file);
        for path in [
            "app.contract",
            "modules/words/module.contract",
            file,
            "modules/words/previews/empty.swift",
        ] {
            write(path, example(path));
        }
        let provider = example("modules/words/ios/Words.swift")
            .replace("  private var installed:", r#"  required init(context: ExactModuleContext) {
    super.init(context: context)
    precondition(context.previewDatabase != nil)
    FileManager.default.createFile(atPath: "ROOT/opened", contents: nil)
  }

  private var installed:"#)
            .replace("ROOT", root.to_str().unwrap())
            .replace("        return \"\\(words.count)", r#"        precondition(String(cString: sqlite3_db_filename(db, "main")) == "")
        let folder = self.context.developmentDataDirectory!
        let result = "\(words.count) " + words.joined(separator: ",")
        try result.write(to: folder.appendingPathComponent("seen"), atomically: true, encoding: .utf8)
        return "\(words.count)"#);
        let host = if sim.is_some() { "ios" } else { "macos" };
        write(&format!("modules/words/{host}/Words.swift"), &provider);
        enum Step {
            Save,
            InterruptedSave,
            Reset,
        }
        use Step::*;
        let open = |name: &str| {
            let sim = sim.as_deref();
            let mut ios = IosRunner::new(root.to_owned());
            let mut mac = MacosRunner::new(root.to_owned());
            let mut inputs = InputWatch::new(root);
            ios.preview = Some(name.into());
            mac.preview = Some(name.into());
            move |step: Step| -> Result<(PathBuf, u32), String> {
                let reset = matches!(step, Reset);
                if let Some(sim) = &sim {
                    if ios.store.is_none() {
                        let host = ios
                            .choose(Some(sim), false, None)
                            .map_err(|e| e.to_string())?;
                        ios.stamp_and_launch(host).map_err(|e| e.to_string())?;
                    } else {
                        let mut changes = InputWatch::saving(root, "app.contract");
                        if matches!(step, InterruptedSave) {
                            let sim = ios.active_sim.clone().unwrap();
                            ios.active_sim.as_mut().unwrap().udid = "missing-simulator".into();
                            let error = ios.reload(Some(&mut changes)).unwrap_err().to_string();
                            ios.active_sim = Some(sim);
                            assert!(error.contains("missing-simulator"), "{error}");
                            let generations = fs::read_dir(&ios.run_root)
                                .unwrap()
                                .map(|e| e.unwrap().file_name())
                                .filter(|name| name.to_string_lossy().starts_with("gen-"))
                                .collect::<Vec<_>>();
                            let live = ios
                                .current_dir
                                .as_ref()
                                .unwrap()
                                .file_name()
                                .unwrap()
                                .to_owned();
                            assert_eq!(generations, [live], "{error}");
                        }
                        ios.reload((!reset).then_some(&mut changes))
                            .map_err(|e| e.to_string())?;
                    }
                    Ok((
                        ios.store.as_ref().unwrap().folder.path().to_owned(),
                        ios.launched_pid.unwrap(),
                    ))
                } else {
                    mac.active = true;
                    mac.rebuild(&mut inputs, reset).map_err(|e| e.to_string())?;
                    Ok((
                        mac.store.as_ref().unwrap().folder.path().to_owned(),
                        mac.child.as_ref().unwrap().id(),
                    ))
                }
            }
        };
        let seen = |(folder, pid): (PathBuf, u32), expected: &str| {
            let start = Instant::now();
            loop {
                let result = fs::read_to_string(folder.join("seen")).unwrap_or_default();
                if result == expected {
                    break;
                }
                assert!(
                    pid_alive(pid) && start.elapsed() < Duration::from_secs(30),
                    "{result:?}, expected {expected:?}"
                );
                std::thread::sleep(Duration::from_millis(50));
            }
            eprintln!("{host} {pid} read {expected}");
            (folder, pid)
        };
        let mut empty = open("Empty");
        let zero = seen(empty(Save).unwrap(), "0 ");
        let mut three = open("Three words");
        seen(three(Save).unwrap(), "3 one,two,three");
        write(
            "app.contract",
            &source.replace(
                "  action archiveFirst:",
                "  task exercise mount:\n    after(100, archiveFirst)\n  action archiveFirst:",
            ),
        );
        let (archived, _) = seen(three(Save).unwrap(), "2 two,three");
        fs::remove_file(archived.join("seen")).unwrap();
        let layout = source.replace("padding=24", "padding=8");
        write("app.contract", &layout);
        eprintln!("layout save");
        let (_, pid) = seen(three(InterruptedSave).unwrap(), "2 two,three");
        eprintln!("layout applied");
        if sim.is_some() {
            write(
                "app.contract",
                &layout.replace("scheme=\"dark\"", "scheme=\"light\""),
            );
            assert_eq!(seen(three(Save).unwrap(), "2 two,three").1, pid);
        }
        fs::remove_file(root.join("opened")).unwrap();
        write(file, "import Foundation\nfunc threeWords(_ db: OpaquePointer) throws { throw NSError(domain: \"seed failed\", code: 1) }");
        let error = three(Reset).unwrap_err();
        assert!(
            error.contains("seed failed")
                && error.contains("words/threeWords")
                && error.contains("app.contract:"),
            "{error}"
        );
        assert!(pid_alive(pid));
        assert!(!root.join("opened").exists());
        write(file, fixture);
        seen(three(Reset).unwrap(), "3 one,two,three");
        assert!(pid_alive(zero.1));
        fs::remove_file(zero.0.join("seen")).unwrap();
        seen(empty(Save).unwrap(), "0 ");
    }
}
