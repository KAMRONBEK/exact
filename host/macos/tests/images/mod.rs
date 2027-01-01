use super::*;

fn check_app_files(program: &str) -> std::process::Output {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    fs::write(&source, program).unwrap();
    let header = dir.path().join("Scene.h");
    fs::write(&header, exact_scene_images::C_HEADER).unwrap();
    Command::new("xcrun")
        .args(["swift", "-import-objc-header"])
        .arg(header)
        .arg(source)
        .env("EXACT_IMAGE_TEST_DIR", dir.path())
        .output()
        .unwrap()
}

#[test]
#[ignore = "compiles the AppKit image loader once for each seeded mutation"]
fn seeded_app_image_files_are_read_afresh_inside_their_roots() {
    let mut program = exact_apple_tool::build::image_loader_swift(false, false);
    program.push_str(concat!(
        include_str!("../../../../apple/image-pipeline/ExactAppFiles.swift"),
        include_str!("../../../../apple/image-pipeline/ImagePixels.swift"),
        include_str!("../../swift/ActualSize.swift"),
        include_str!("../../swift/NoAccessSets.swift"),
        include_str!("../../swift/IdentifiedView.swift"),
        include_str!("../../swift/Borders.swift"),
        include_str!("../../../../modules/apple-runtime/ExactAppModules.swift"),
        include_str!("../../swift/ImageOriginal.swift"),
        include_str!("../../swift/Images.swift"),
        include_str!("../../../../apple/image-pipeline/SymbolVariantStub.swift"),
        include_str!("../../../../apple/share-files/ShareCopies.swift"),
        include_str!("AppImageFiles.swift"),
        "final class SessionView: NSView { var views: [UInt32: NSView] = [:] }\n",
        "MainActor.assumeIsolated { try! MacImageLoader.checkAppFiles() }\n",
    ));
    let unmutated = check_app_files(&program);
    assert!(
        unmutated.status.success(),
        "{}",
        String::from_utf8_lossy(&unmutated.stderr)
    );
    let seeds = [
        (
            "bundle lookup",
            "let appFile = relPath.utf8.starts(with: \"app:/\".utf8)",
            "let appFile = false",
            "could not load app:/",
        ),
        (
            "shared pending read",
            r#"appFile ? CacheKey("app:/\(UUID())", pixels, fit, bundled: true) : kept"#,
            "kept",
            "a replaced file stayed cached",
        ),
        (
            "every view reads the file again",
            "!appFile || img.file?.isCurrent == true",
            "!appFile",
            "an unchanged file was read again",
        ),
        (
            "held pixels without a look at the file",
            "cached.file?.isCurrent != false",
            "true",
            "a recycled row showed the file before this one",
        ),
        (
            "whole seconds",
            "a.tv_sec == b.tv_sec && a.tv_nsec == b.tv_nsec",
            "a.tv_sec == b.tv_sec",
            "a rewritten file stayed held",
        ),
        (
            "a link to the held file",
            "AT_SYMLINK_NOFOLLOW_ANY",
            "0",
            "held pixels were reached through a link",
        ),
        (
            "recycled app file",
            "      !source.utf8.starts(with: \"app:/\".utf8),\n",
            "",
            "a recycled row kept a file the app can replace",
        ),
        (
            "unresolved root",
            "realpath(root.base, nil)",
            "strdup(root.base)",
            "could not load app:/",
        ),
        (
            "link inside the root",
            " | O_NOFOLLOW_ANY",
            "",
            "inside.png was not refused",
        ),
        (
            "parent component",
            "$0 != \"..\"",
            "true",
            "was not refused with NSCocoaErrorDomain 258",
        ),
        (
            "an image's limit on a player's file",
            "== mode_t(S_IFREG)\n",
            "== mode_t(S_IFREG), info.st_size <= 16 << 20\n",
            "a player has the size limit of an image",
        ),
        (
            "any file at the same path",
            "let now, file.same(now)\n",
            "now != nil\n",
            "export read a replacement file",
        ),
        (
            "bytes kept for a moved file",
            "      else { return nil }\n      return bytes\n",
            "      else { return files.url(name) == nil ? Data() : nil }\n      return bytes\n",
            "export read a moved file",
        ),
        (
            "bytes that outlive their picture",
            concat!(
                "guard kind == 1, currentImage != nil, rasterTarget != nil else { return nil }\n",
                "    return original.read(source)\n  }\n\n",
                "  private func clearImage() {\n    original = MacImageOriginal()\n",
            ),
            concat!(
                "guard currentImage != nil else { return nil }\n",
                "    return original.read(source)\n  }\n\n  private func clearImage() {\n",
            ),
            "a symbol exported the last file",
        ),
        (
            "a file from a sibling directory",
            r#"path.utf8.starts(with: ($0 + "/").utf8)"#,
            "path.utf8.starts(with: $0.utf8)",
            "shared drafts/words.csv",
        ),
        (
            "a partial export",
            "copy.st_size == info.st_size, ",
            "",
            "shared a short copy",
        ),
        (
            "the folder of a failed copy",
            "if !copied {",
            "if false {",
            "a failed copy blocked the next file",
        ),
        (
            "more files than a request allows",
            "count < 20,",
            "",
            "shared a twenty-first file",
        ),
        (
            "no check after the read",
            "fstat(file.fileDescriptor, &now) == 0 && read.same(now) ? read : nil",
            "fstat(file.fileDescriptor, &now) == 0 ? read : nil",
            "a file can change while it is read",
        ),
    ];
    std::thread::scope(|scope| {
        let runs = seeds.map(|(seed, from, to, refusal)| {
            assert_eq!(program.matches(from).count(), 1, "{seed}");
            let mutated = program.replacen(from, to, 1);
            let run = scope.spawn(move || check_app_files(&mutated));
            (seed, refusal, run)
        });
        for (seed, refusal, run) in runs {
            let output = run.join().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                !output.status.success() && stderr.contains(refusal),
                "{seed}: {stderr}"
            );
        }
    });
}

const SHAPE: &str = r#"<svg viewBox="-2 -1 12 8" fill="currentColor"><path fill-rule="evenodd" d="M0 0h7v6H0ZM1 1h4v4H1Z"/><path fill-rule="evenodd" d="M8 0h1v2H8Z"/><path fill-rule="evenodd" d="M8 0h1v2H8Z"/></svg>"#;
const FORMA: &str =
    "forma app\n\ntheme\n  ink = #000000\n\nicons\n  icon.shape = icon(svg \"shape.svg\")\n";

#[test]
fn macos_links_the_icon_reader_only_for_a_named_icon() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(dir.join("assets/shape.svg"), SHAPE).unwrap();
    fs::write(dir.join("app.forma"), FORMA).unwrap();
    for (symbol, linked) in [("icon.shape", true), ("search", false)] {
        let source =
            format!("component App:\n  view:\n    image \"symbol:{symbol}\" aria-label=\"Icon\"\n");
        fs::write(dir.join("app.contract"), source).unwrap();
        let (plan, _) = exact_macos::build::compile_app_plan(dir).unwrap();
        let config = exact_macos::MacosAppConfig::defaults_for("Icon");
        let selected = exact_macos::select::select_for_plan(&plan, &config, true);
        let (_, swift) = exact_macos::build::emit_links(&selected);
        assert_eq!(swift.contains("let templateIcons"), linked, "{symbol}");
        assert_eq!(selected.template_icons, linked, "{symbol}");
        assert_eq!(
            exact_apple_stamp::vectors::needed(&plan),
            linked,
            "{symbol}"
        );
    }
}

#[test]
#[ignore = "draws a named icon in a page, buttons, the toolbar and the menu bar"]
fn named_icons_draw_wherever_a_symbol_does() {
    // Equal drawings share a record, which the icon reader has to step over.
    let drawing =
        "          svg width=8 height=8 viewBox=\"0 0 8 8\":\n            path d=\"M0 0H8V8H0Z\"\n";
    for drawings in [String::new(), drawing.repeat(2)] {
        let app = tempfile::tempdir().unwrap();
        let dir = app.path();
        fs::create_dir(dir.join("assets")).unwrap();
        fs::write(dir.join("assets/shape.svg"), SHAPE).unwrap();
        fs::write(dir.join("app.forma"), FORMA).unwrap();
        fs::write(
            dir.join("app.json"),
            r#"{"app":{"name":"Named","id":"org.example.named"},"host":{"macos":{"workerEngine":false}}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("app.contract"),
            format!(
                r##"routes nav:
  home "/"
component App:
  state count = 0
  action add:
    count = count + 1
  view:
    main navigationKey=`${{top(nav).id}}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` navigationBar="auto" position="absolute" inset=0 align-items="flex-start":
          header:
            h1 "Icons"
            button aria-label="Bar" press=add:
              image "symbol:icon.shape"
          image "symbol:icon.shape" alt="Picture" testId="natural" font-size=30
          image "symbol:icon.shape" alt="Picture" testId="red" color="#ff0000" width=24 height=16
          image "symbol:icon.shape" alt="Picture" testId="layers" color="#ff0000" -exact-symbol-rendering="hierarchical" width=24 height=16
          button appearance="auto" aria-label="Native" testId="native" press=add:
            image "symbol:icon.shape" font-size=18
          button appearance="auto" aria-label="Blue" testId="blue" press=add:
            image "symbol:icon.shape" font-size=18 -exact-tint-color="#0000ff"
          button appearance="auto" aria-label="Veil" testId="veil" press=add:
            image "symbol:icon.shape" font-size=18 -exact-tint-color="#0000ff80"
          button -exact-menu="status" aria-label="Status" press=add:
            image "symbol:icon.shape"
{drawings}"##
            ),
        )
        .unwrap();
        exercise_window(
            dir,
            &workspace_root().join("target/macos-named-icons"),
            "Named",
            include_str!("NamedIcons.swift"),
            false,
        );
    }
}

#[test]
#[ignore = "loads a complete image URL supplied through an AppKit input in a release window"]
fn image_source_from_input() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Picture","id":"org.example.picture"},"host":{"macos":{"workerEngine":false}}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state url = ""
  action edit(value: string):
    url = value
  view:
    column:
      input value=url input=edit aria-label="Image URL" testId="source"
      column width=224 height=178 padding=16 gap=8 background-color="white" testId="card":
        text "Preview" color="black" font-size=14
        image (url) width=192 height=128 alt="Preview" testId="preview"
"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-image-input"),
        "Picture",
        include_str!("ImageInput.swift"),
        false,
    );
}

#[test]
#[ignore = "loads a protected thumbnail into a release AppKit window"]
fn source_picture_in_a_window() {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Thumbnail","id":"org.example.thumbnail"}}"#,
    )
    .unwrap();
    let source = r#"source thumb(id: string, token: string) -> Image
  url "http://ADDRESS/{id}"
  header "Authorization" "Bearer {token}"

component App
  state shown = "yes"
  resource photo = thumb("test", "ticket") when shown == "yes"
  action edit(value: string)
    shown = value
  view
    column
      input value=shown input=edit aria-label="Shown" testId="shown"
      if photo.width == 40 && photo.height == 20
        image photo.src width=64 height=64 alt="Thumbnail" testId="photo"
"#;
    fs::write(
        app.path().join("app.contract"),
        source.replace("ADDRESS", &listener.local_addr().unwrap().to_string()),
    )
    .unwrap();
    let home = build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-source-picture"),
        "Thumbnail",
        include_str!("SourcePicture.swift"),
        WindowMode::Offscreen,
    );
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let request: Vec<_> = BufReader::new(&socket)
            .lines()
            .map(Result::unwrap)
            .take_while(|l| !l.is_empty())
            .collect();
        assert!(request[0].starts_with("GET /test HTTP/"));
        assert!(request
            .iter()
            .any(|l| l.eq_ignore_ascii_case("authorization: Bearer ticket")));
        let png = include_bytes!("../mail/assets/sender.png");
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", png.len()).unwrap();
        socket.write_all(png).unwrap();
    });
    run_window(&home, "Thumbnail", ["--exact-background"]);
    server.join().unwrap();
}

#[test]
#[ignore = "compares a mounted symbol with AppKit in a release window"]
fn variable_symbol_follows_state() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Signal","id":"org.example.signal"},"host":{"macos":{"workerEngine":false}}}"#,
    ).unwrap();
    fs::write(
        app.path().join("app.contract"),
        r##"component App:
  state level = 0
  action toggle:
    level = 1 - level
  view:
    main:
      image "symbol:sf/wifi" alt="Wi-Fi" testId="wifi" width=48 height=48 font-size=32 color="#ff0000" -exact-symbol-value=level
      image "symbol:sf/wifi" alt="" testId="replace" width=48 height=48 font-size=32 color="#ff0000" -exact-symbol-value=level -exact-symbol-effect="replace"
      button "Toggle" testId="toggle" press=toggle
"##,
    ).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-variable-symbol"),
        "Signal",
        include_str!("VariableSymbol.swift"),
        false,
    );
}

#[test]
#[ignore = "opens a unified AppKit toolbar with a bundled title image"]
fn toolbar_wordmark() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(
        dir.join("assets/mark.png"),
        include_bytes!("../../../../game/fixtures/easel/assets/art/tiles.png"),
    )
    .unwrap();
    fs::write(dir.join("assets/broken.png"), b"invalid").unwrap();
    fs::write(dir.join("app.json"), r#"{"app":{"name":"Mark","id":"org.example.mark"},"host":{"macos":{"workerEngine":false}}}"#).unwrap();
    fs::write(dir.join("app.contract"), r#"routes nav:
  tab home "/":
    detail "/detail"
  tab other "/other"
component App:
  state broken = false
  state renamed = false
  action rename:
    renamed = true
  action swap:
    broken = !broken
  action pick(name: string):
    nav = select(nav, name)
  action open:
    nav = push(nav, "/detail")
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for t in nav.tabs key=t.name:
        column role="tabpanel" id=`panel-${t.name}` position="absolute" inset=0:
          for e in t.stack key=e.id:
            column navigationKey=`${e.id}` navigationBar="auto" position="absolute" inset=0:
              if e.name == "home":
                header:
                  button "Settings" press=swap
                  row:
                    image (broken ? "assets/broken.png" : "assets/mark.png") alt=""
                    h2 "Library"
                  button "Add" press=open
              else:
                header:
                  h2 (renamed ? "Edited" : "Detail")
                  button "Rename" press=rename
      row role="tablist" toolbarPlacement="sidebar-adaptable":
        button role="tab" aria-controls="panel-home" aria-selected=(nav.tab == "home") press=pick("home"):
          image "symbol:book"
          text "Library"
        button role="tab" aria-controls="panel-other" aria-selected=(nav.tab == "other") press=pick("other"):
          image "symbol:star"
          text "Other"
"#).unwrap();
    exercise_window(
        dir,
        &workspace_root().join("target/macos-wordmark"),
        "Mark",
        include_str!("Wordmark.swift"),
        false,
    );
}

#[test]
#[ignore = "opens a customizable window toolbar and changes its title image"]
fn toolbar_wordmark_page() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir(dir.join("assets")).unwrap();
    fs::write(dir.join("assets/broken.png"), b"invalid").unwrap();
    for name in ["tiles", "sign"] {
        let path = format!("assets/{name}.png");
        fs::copy(
            workspace_root()
                .join("game/fixtures/easel/assets/art")
                .join(format!("{name}.png")),
            dir.join(path),
        )
        .unwrap();
    }
    fs::write(dir.join("app.json"), r#"{"app":{"name":"PageMark","id":"org.example.pagemark"},"host":{"macos":{"workerEngine":false,"window":{"hiddenTitle":true}}}}"#).unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"routes nav:
  home "/"
component App:
  state step = 0
  action next:
    step = step + 1
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      row role="toolbar" toolbarPlacement="window" id="library":
        button "Next" id="next" press=next
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="auto":
          head title="Collection"
          header:
            row display=(step == 5 ? "none" : "flex"):
              image (step == 11 ? "assets/broken.png" : step == 1 ? "assets/sign.png" : "assets/tiles.png") alt="" display=(step == 7 ? "none" : "flex")
              h2 (step >= 4 ? "Books" : "Library") display=(step == 9 ? "none" : "flex")
          image (step == 3 ? "assets/sign.png" : "assets/tiles.png") alt="Preview"
          text `Step ${step}`
"#,
    )
    .unwrap();
    exercise_window(
        dir,
        &workspace_root().join("target/macos-page-mark"),
        "PageMark",
        include_str!("PageMark.swift"),
        false,
    );
}

#[test]
#[ignore = "compiles the picture decoder"]
fn a_picture_that_its_file_turns_is_upright_without_being_decoded() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    let program = concat!(
        include_str!("../../../../apple/image-pipeline/ImagePixels.swift"),
        include_str!("TurnedPictures.swift"),
    );
    fs::write(&source, program).unwrap();
    let mut swift = Command::new("xcrun");
    swift.args(["swift", "-D", "TURNED_PICTURES"]).arg(&source);
    let output = swift.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
