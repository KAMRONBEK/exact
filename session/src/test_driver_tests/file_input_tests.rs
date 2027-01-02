//! The files that a test picks: an upload of their bytes, and an import that fails.
use super::script_http_tests::HTTP;
use super::{failures, request, Dir};

const PHOTO: &[u8] = b"\xff\xd8\xff\xe0half-open\xff\xd9";

const UPLOAD: &str = r#"component App:
  mutation sent as shape string
  action attach(files: Picked[]):
    send sent = sendPart(files.map(f => f.path).join(""))
  view:
    column:
      input type="file" change=attach aria-label="Photo" testId="photo"
      if failed(sent):
        text "Not sent" testId="failed"
"#;

const SCRIPT: &str = r#"import { fetch } from "exact:http";
async function sendPart(path) {
  const exactBodyFrom = PART;
  const reply = await fetch("https://up.example.test/part", { method: "PUT", exactBodyFrom });
  return reply.status + ":" + reply.headers["etag"];
}
export { sendPart };
"#;

/// Each test's failures, for an app whose function sends `part` of the picked file.
fn uploads(manifest: &str, part: &str, tests: &str) -> Vec<(String, Vec<String>)> {
    let dir = Dir::fresh().unwrap();
    let script = SCRIPT.replace("PART", part);
    let grants = "net.fetch https://up.example.test\nfs.read app:/tmp";
    for (name, bytes) in [
        ("app.json", manifest.as_bytes()),
        ("app.contract", UPLOAD.as_bytes()),
        ("app.ts", script.as_bytes()),
        ("grants.txt", grants.as_bytes()),
        ("app.test.contract", tests.as_bytes()),
        ("photo.jpg", PHOTO),
        ("other.jpg", b"\xff\xd8\xff\xe0half-shut\xff\xd9"),
    ] {
        std::fs::write(dir.0.join(name), bytes).unwrap();
    }
    let outcome = crate::cli::test_with_builder(&request(&dir.0, "app.test.contract"), HTTP);
    assert!(!outcome.text.contains("unknown"), "{:?}", outcome.findings);
    failures(&outcome)
}

const PLAIN: &str = r#"{"app":{"id":"dev.exact.upload","name":"Upload"}}"#;
const ACTOR: &str = r#"{"app":{"id":"dev.exact.upload","name":"Upload"},
  "dataActor":{"scope":"session-reset","sources":["sendPart"]}}"#;

#[test]
fn a_picked_file_uploads_the_bytes_of_its_fixture() {
    for manifest in [PLAIN, ACTOR] {
        let rows = uploads(
            manifest,
            "{ path, start: 4, end: 8 }",
            r#"answer fetch "https://up.example.test/" with 200 header "ETag" "p1" ""

test "the part":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" file "photo.jpg" bytes 4 8
  expect state sent == "200:p1"
  expect no failures
test "the same bytes as JSON":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" "half"
test "one byte more":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" file "photo.jpg" bytes 4 9
test "past the end of the fixture":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" file "photo.jpg" bytes 4 16
"#,
        );
        assert_eq!(rows[0].1, [""; 0], "{rows:?}");
        for (row, why) in rows[1..].iter().zip([
            "released PUT https://up.example.test/part half",
            r#"with 5 bytes of "photo.jpg", released PUT https://up.example.test/part half (the bodies differ from byte 4)"#,
            r#""photo.jpg" has 15 bytes, not 16"#,
        ]) {
            assert!(row.1.len() == 1 && row.1[0].contains(why), "{row:?}");
        }
    }
}

#[test]
fn an_upload_sends_a_whole_file_and_refuses_a_range_past_its_end() {
    let answer =
        "answer fetch \"https://up.example.test/\" with 200 header \"ETag\" \"all\" \"\"\n";
    let whole = format!(
        r#"{answer}test "whole":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" file "photo.jpg"
  expect state sent == "200:all"
test "another file":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part" file "other.jpg"
test "no body named":
  pick "photo" "photo.jpg"
  expect request PUT "https://up.example.test/part"
"#
    );
    let rows = uploads(PLAIN, "path", &whole);
    assert_eq!(rows[0].1, [""; 0], "{rows:?}");
    assert!(rows[1].1[0].contains("differ from byte 9"), "{rows:?}");
    assert!(
        rows[2].1[0].contains("(15 bytes) (request carried bytes"),
        "{rows:?}"
    );

    let past = format!(
        r#"{answer}test "past the end":
  pick "photo" "photo.jpg"
  expect no requests
  expect tree has "failed"
  expect no failures
"#
    );
    let rows = uploads(PLAIN, "{ path, start: 4, end: 16 }", &past);
    let [failure] = rows[0].1.as_slice() else {
        panic!("{rows:?}");
    };
    assert!(
        failure.contains("has 15 bytes, not the bytes from 4 to 16"),
        "{failure}"
    );
}

#[test]
fn a_picked_path_lasts_until_the_app_reloads() {
    let rows = uploads(
        PLAIN,
        r#""app:/tmp/picked/1/0""#,
        r#"answer fetch "https://up.example.test/" with 200 header "ETag" "x" ""

test "picked before a reload":
  pick "photo" "photo.jpg"
  expect state sent == "200:x"
  reload
  pick "photo" "photo.jpg"
  expect no requests
"#,
    );
    assert_eq!(rows[0].1, [""; 0], "{rows:?}");
}

#[test]
fn a_failed_import_runs_only_the_error_action() {
    let outcome = super::run_fixture(
        r#"component App:
  state names: string[] = []
  state log = ""
  action preview(files: Picked[]):
    log = log + "input "
  action loaded(files: Picked[]):
    names = files.map(f => f.name)
    log = log + "change "
  action cancelled:
    log = log + "cancel "
  action failedImport(reason: string):
    log = log + reason + " "
  view:
    column:
      input type="file" multiple=true input=preview change=loaded cancel=cancelled error=failedImport aria-label="Import" testId="import"
      input type="file" change=loaded aria-label="Silent" testId="silent"
      input type="file" disabled=true error=failedImport aria-label="Off" testId="off"
"#,
        r#"test "fails once and keeps the draft":
  pick "import" error
  expect state log == "copy-failed "
  expect state names.length == 0
  expect no failures
test "without an error action":
  pick "silent" error
  expect state log == ""
  expect no failures
test "disabled":
  pick "off" error
"#,
    );
    assert_eq!(outcome.text, "3 tests, 1 failed", "{:?}", outcome.findings);
    let rows = failures(&outcome);
    assert!(rows[..2].iter().all(|row| row.1.is_empty()), "{rows:?}");
    assert!(
        rows[2].1[0].contains("visible, enabled file input"),
        "{rows:?}"
    );
}

/// The second import fails, and the third is the retry.
#[test]
fn a_retry_after_a_failed_import_takes_the_files() {
    let dir = Dir::fresh().unwrap();
    std::fs::write(dir.0.join("a.png"), PHOTO).unwrap();
    std::fs::write(dir.0.join("b.png"), PHOTO).unwrap();
    std::fs::write(
        dir.0.join("app.contract"),
        r#"component App:
  state names = ""
  state log = ""
  action loaded(files: Picked[]):
    names = files.map(f => f.name).join(",")
    log = log + "change "
  action failedImport(reason: string):
    log = log + reason + " "
  view:
    input type="file" multiple=true change=loaded error=failedImport aria-label="Import" testId="import"
"#,
    )
    .unwrap();
    std::fs::write(
        dir.0.join("app.test.contract"),
        r#"test "retry":
  pick "import" "a.png"
  pick "import" error
  expect state names == "a.png"
  expect state log == "change copy-failed "
  pick "import" "a.png" "b.png"
  expect state names == "a.png,b.png"
  expect state log == "change copy-failed change "
"#,
    )
    .unwrap();
    let outcome = super::exact_test(&dir.0, "app.test.contract");
    assert_eq!(outcome.text, "1 tests, 0 failed", "{:?}", outcome.findings);
    let inputs = outcome.result["tests"][0]["inputs"].to_string();
    assert!(inputs.contains("pick import error"), "{inputs}");
}

/// A test moves to another line or file without a change to the paths it names.
#[test]
fn a_picked_path_counts_the_picks_of_its_test() {
    let app = r#"component App:
  state paths: string[] = []
  action loaded(files: Picked[]):
    paths = files.map(f => f.path)
  view:
    input type="file" multiple=true change=loaded aria-label="Import" testId="import"
"#;
    let test = r#"test "two picks":
  pick "import" "photo.jpg"
  expect state paths == ["app:/tmp/picked/1/0"]
  pick "import" cancel
  pick "import" "photo.jpg" "photo.jpg"
  expect state paths == ["app:/tmp/picked/3/0", "app:/tmp/picked/3/1"]
"#;
    for before in ["", "\n\n"] {
        let dir = Dir::fresh().unwrap();
        let tests = format!("{before}{test}{test}");
        for (name, bytes) in [
            ("app.contract", app.as_bytes()),
            ("app.test.contract", tests.as_bytes()),
            ("photo.jpg", PHOTO),
        ] {
            std::fs::write(dir.0.join(name), bytes).unwrap();
        }
        let outcome = crate::cli::test_with_builder(&request(&dir.0, "app.test.contract"), HTTP);
        assert_eq!(outcome.text, "2 tests, 0 failed", "{:?}", outcome.findings);
    }
}
