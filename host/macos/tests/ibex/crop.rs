use super::server::Server;
use exact_apple_tool::{build, simulator::Simulator, Result};
use exact_module_schema::local::vision::PACKAGE_ID;
use std::{fs, io::Cursor, path::Path, time::Duration};

const PHOTO: &[u8] = include_bytes!("../../../../modules/packages/vision/tests/corners.png");
const SIDEWAYS: &[u8] = include_bytes!("../../../../modules/packages/vision/tests/sideways.jpg");

fn app(dir: &Path, server: &Server, id: &str) -> Result<()> {
    fs::write(
        dir.join("app.json"),
        serde_json::json!({
            "app": {"id": id, "name": "Crop"},
            "packages": [PACKAGE_ID],
            "grants": ["fs.read app:/tmp/corners.png", "fs.read app:/tmp/sideways.jpg"],
        })
        .to_string(),
    )?;
    fs::write(
        dir.join("app.contract"),
        r#"use cropImage, resizeImage, ResizedImage, VisionBox from "VISION"

component App:
  mutation invalid as shape string on failed(e):
    send cropped = cropImage(image="app:/tmp/corners.png", crop=VisionBox(x=2.4, y=1.2, width=4.5, height=3.6))
  mutation cropped as shape string then upload
  mutation status as shape number then shrink
  mutation impossible as shape ResizedImage on failed(e):
    send small = resizeImage(image="app:/tmp/sideways.jpg", maxSide=160, maxBytes=2500)
  mutation small as shape ResizedImage then uploadSmall
  mutation smallStatus as shape number then shrinkPart
  mutation part as shape ResizedImage then uploadPart
  mutation partStatus as shape number

  action prepare:
    send invalid = cropImage(image="app:/tmp/corners.png", crop=VisionBox(x=2, y=1, width=8, height=4))
  action upload:
    send status = sendPhoto(cropped ?? "")
  action shrink:
    send impossible = resizeImage(image="app:/tmp/sideways.jpg", maxBytes=1)
  action uploadSmall:
    if (small?.width ?? 120) < 120 && (small?.size ?? 9999) <= 2500:
      send smallStatus = sendPhoto(small?.path ?? "")
  action shrinkPart:
    send part = resizeImage(image="app:/tmp/sideways.jpg", crop=VisionBox(x=120, y=0, width=120, height=160))
  action uploadPart:
    send partStatus = sendPhoto(part?.path ?? "")
  task start mount:
    after(1, prepare)
  view:
    text `${status ?? 0}`
"#.replace("VISION", PACKAGE_ID),
    )?;
    fs::write(
        dir.join("app.ts"),
        include_str!("../../../../modules/packages/vision/tests/visitor/app.ts")
            .replace("https://uploads.example.com", &server.origin),
    )?;
    Ok(())
}

fn receive(server: &mut Server) -> usize {
    (0..3)
        .map_while(|_| {
            let (_, mut socket) = server.next_within(Duration::from_secs(20))?;
            Server::answer(&mut socket, 201, b"");
            Some(())
        })
        .count()
}

fn body(server: &Server, i: usize) -> Vec<u8> {
    assert_eq!(server.received[i]["method"], "PUT");
    serde_json::from_value(server.received[i]["body"].clone()).unwrap()
}

/// Returns the size and the colors near the four corners.
fn jpeg(bytes: &[u8]) -> ((usize, usize), [[u8; 3]; 4]) {
    // Image I/O adds an EXIF block with the size and color space of the copy. It must hold
    // no orientation (0112), GPS block (8825) or text from the source.
    for tag in [
        &b"\x01\x12\x00\x03"[..],
        b"\x88\x25\x00\x04",
        b"Test camera",
        b"2026:01:02",
    ] {
        assert!(!bytes.windows(tag.len()).any(|part| part == tag));
    }
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    let pixels = decoder.decode().unwrap();
    let (w, h) = decoder.dimensions().unwrap();
    let color = |x, y| {
        let i = (y * w + x) * 3;
        // JPEG changes flat colors slightly.
        [0, 1, 2].map(|c| if pixels[i + c] > 127 { 255 } else { 0 })
    };
    (
        (w, h),
        [
            color(3, 3),
            color(w - 4, 3),
            color(3, h - 4),
            color(w - 4, h - 4),
        ],
    )
}

fn check(server: Server) {
    let mut reader = png::Decoder::new(Cursor::new(body(&server, 0)))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    // EXIF 6 turns the 7 × 9 file upright. The rectangle touches five columns and four rows.
    assert_eq!((frame.width, frame.height), (5, 4));
    let stride = frame.color_type.samples();
    let rgb = |i| &pixels[i * stride..][..3];
    assert_eq!(rgb(0), [255, 0, 0]);
    assert_eq!(rgb(4), [0, 255, 0]);
    assert_eq!(rgb(15), [0, 0, 255]);
    assert_eq!(rgb(19), [255, 255, 0]);

    let small = body(&server, 1);
    assert!(small.len() <= 2500, "{} bytes", small.len());
    let ((w, h), corners) = jpeg(&small);
    // Lower quality alone does not fit 120 × 160 in the limit.
    assert!(
        w < 120 && h < 160 && (w * 4).abs_diff(h * 3) <= 4,
        "{w} × {h}"
    );
    let green = [0, 255, 0];
    assert_eq!(corners, [[255, 0, 0], green, [0, 0, 255], [255, 255, 0]]);
    let (size, corners) = jpeg(&body(&server, 2));
    assert_eq!(size, (120, 160));
    assert_eq!([corners[0], corners[1]], [green; 2]);
}

#[test]
#[ignore = "builds an app and sends the picture from AppKit"]
fn macos() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut server = Server::new();
    let tmp = tempfile::Builder::new()
        .prefix("dev.exact.crop-")
        .tempdir()?;
    let id = tmp.path().file_name().unwrap().to_str().unwrap();
    app(dir.path(), &server, id)?;
    let product = exact_macos::build_app(
        dir.path(),
        &exact_macos::MacosBuildOptions {
            unsigned: true,
            release: true,
            ..Default::default()
        },
    )
    .unwrap();
    fs::write(tmp.path().join("corners.png"), PHOTO)?;
    fs::write(tmp.path().join("sideways.jpg"), SIDEWAYS)?;
    let mut child = std::process::Command::new(product.executable)
        .arg("--exact-background")
        .spawn()?;
    let received = receive(&mut server);
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    child.wait()?;
    assert_eq!(received, 3);
    check(server);
    Ok(())
}

#[test]
#[ignore = "builds an app and sends the picture from the iOS simulator"]
fn ios() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut server = Server::new();
    app(dir.path(), &server, "dev.exact.crop")?;
    let product = build::build_simulator_app("crop", &dir.path().join("app.contract"))?;
    let mut device = Simulator::named("crop")?;
    device.install(&product)?;
    let tmp = device.documents(&product)?.join("../tmp");
    fs::write(tmp.join("corners.png"), PHOTO)?;
    fs::write(tmp.join("sideways.jpg"), SIDEWAYS)?;
    let pid = device.start(&product, &[])?;
    let received = receive(&mut server);
    device.stop(pid)?;
    device.delete()?;
    assert_eq!(received, 3);
    check(server);
    Ok(())
}

fn attachment_files(dir: &Path) -> Result<()> {
    let module = dir.join("modules/outbox");
    fs::create_dir_all(module.join("macos"))?;
    fs::write(
        module.join("module.contract"),
        "module:\n  requires fs.write\n  async inspectPhoto() -> number\n",
    )?;
    fs::write(
        module.join("macos/Outbox.swift"),
        r#"import ExactAppModules
import ExactModules
import Foundation

final class OutboxModule: ExactModule {
  func inspectPhoto(context: CallContext, args: LocalOutbox_InspectPhotoArgs) async throws -> Double {
    let files = FileManager.default
    let support = try files.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                appropriateFor: nil, create: false)
    let mail = support.appendingPathComponent(Bundle.main.bundleIdentifier!)
      .appendingPathComponent("data/mail")
    let folder = mail.appendingPathComponent("outbox")
    try files.createDirectory(at: folder, withIntermediateDirectories: false)
    let copy = folder.appendingPathComponent("part")
    try files.copyItem(at: mail.appendingPathComponent("photo.jpg"), to: copy)
    let size = try copy.resourceValues(forKeys: [.fileSizeKey]).fileSize
    let input = try FileHandle(forReadingFrom: copy)
    defer { try? input.close() }
    try input.seek(toOffset: 1024)
    guard let part = try input.read(upToCount: 64), part.count == 64 else {
      throw CocoaError(.fileReadCorruptFile)
    }
    try part.write(to: copy, options: .atomic)
    try input.seek(toOffset: 1024)
    guard try input.read(upToCount: 64) == part, try Data(contentsOf: copy) == part else {
      throw CocoaError(.fileWriteUnknown)
    }
    try files.removeItem(at: folder)
    return Double(size ?? 0)
  }
}
"#,
    )?;
    Ok(())
}

#[test]
#[ignore = "builds a Mac collection and transfers a photo over loopback"]
fn collection_attachment() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut server = Server::new();
    attachment_files(dir.path())?;
    let id = format!("dev.exact.attachment-{}", std::process::id());
    fs::write(
        dir.path().join("app.json"),
        serde_json::json!({
            "app": {"id": id, "name": "Attachment"},
            "packages": [PACKAGE_ID, "local/outbox"],
            "grants": ["fs.write", "clipboard.write", "fs.read app:/data/mail"]
        })
        .to_string(),
    )?;
    fs::write(dir.path().join("app.contract"), r##"use inspectPhoto from "local/outbox"
use resizeImage, ResizedImage from "VISION"

type Message = {
  id: string,
  sent: number,
}

collection messages: Message key id origin:
  order (sent desc)

component App:
  mutation downloaded as shape number then inspect
  mutation measured as shape number then first
  mutation progress as shape number then last
  mutation complete as shape number then shrink
  mutation small as shape ResizedImage
  mutation done as shape number
  action start:
    send downloaded = download()
  action inspect:
    send measured = inspectPhoto()
  action first:
    if (measured ?? 0) == (downloaded ?? 0):
      send progress = sendPart(0, 1024)
  action last:
    send complete = sendPart(progress ?? 0, downloaded ?? 0)
  action shrink:
    send small = resizeImage(image="app:/data/mail/photo.jpg", maxSide=80)
  action copy:
    copyImage("#photo")
    send done = upload(small?.path ?? "")
  task boot mount:
    after(1, start)
  view:
    column:
      list virtualized=true height=200 estimated-item-height=36:
        for message in messages:
          row height=36:
            text message.id
      if !pending(messages) && (downloaded ?? 0) > 0:
        link href="/photo" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/photo.jpg"], names=["Photo.jpg"]):
          image "app:/data/mail/photo.jpg" id="photo" alt="Photo" width=120 height=160
        if (done ?? 0) == 200:
          text "Sent" testId="sent"
        if (small?.size ?? 0) > 0:
          button "Copy" press=copy testId="copy"
        text `${complete ?? progress ?? 0} of ${downloaded ?? 0}`
"##.replace("VISION", PACKAGE_ID))?;
    fs::write(dir.path().join("app.ts"), r#"import { fetch } from "exact:http";
export const grants = "net.fetch ORIGIN\nfs.write app:/data/mail\nfs.read app:/data/mail\nfs.read app:/tmp/picked";
const path = "app:/data/mail/photo.jpg";
export function download(): number {
  const reply = fetch("ORIGIN/photo", { exactBodyTo: path });
  if (!reply.exactBodyTo) throw new Error("Download failed");
  return reply.exactBodyTo.bytes;
}
export function sendPart(start: number, end: number): number {
  const url = "ORIGIN/part/" + start;
  const options = { method: "PUT", exactBodyFrom: { path, start, end } };
  let reply = fetch(url, options);
  if (reply.status === 503) reply = fetch(url, options);
  if (reply.status !== 200) throw new Error("Upload failed");
  return end;
}
export function upload(path: string): number {
  return fetch("ORIGIN/preview", { method: "PUT", exactBodyFrom: path }).status;
}
"#.replace("ORIGIN", &server.origin))?;
    let product = exact_macos::build_app(
        dir.path(),
        &exact_macos::MacosBuildOptions {
            unsigned: true,
            release: true,
            ..Default::default()
        },
    )
    .unwrap();
    let reads = product
        .bundle
        .join("Contents/Resources/ExactDragReads.json");
    assert_eq!(
        serde_json::from_slice::<Vec<String>>(&fs::read(reads)?)?,
        ["app:/data/mail"]
    );
    let mut child = std::process::Command::new(product.executable)
        .args(["--exact-exit-after-probe", "--exact-probe"])
        .arg(dir.path().join("probe.json"))
        .args([
            "--exact-script",
            "wait-for:copy:30000;press:copy;wait-for:sent:20000",
        ])
        .env("CFFIXED_USER_HOME", dir.path())
        .env("TMPDIR", dir.path())
        .args(["--exact-background", "--exact-origin-dir"])
        .arg(dir.path().join("store"))
        .spawn()?;
    let mut paths = Vec::new();
    for (status, data) in [
        (200, SIDEWAYS),
        (503, &[]),
        (200, &[]),
        (200, &[]),
        (200, &[]),
    ] {
        let Some((path, mut socket)) = server.next_within(Duration::from_secs(20)) else {
            break;
        };
        paths.push(path);
        Server::answer(&mut socket, status, data);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(25);
    while paths.len() == 5 && child.try_wait()?.is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    let status = child.wait()?;
    assert_eq!(
        paths,
        ["/photo", "/part/0", "/part/0", "/part/1024", "/preview"]
    );
    let probe: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("probe.json"))?)?;
    assert!(status.success(), "{status}: {probe}");
    assert_eq!(probe["script"]["missed"], serde_json::json!([]), "{probe}");
    assert_eq!(body(&server, 1), &SIDEWAYS[..1024]);
    assert_eq!(body(&server, 2), &SIDEWAYS[..1024]);
    assert_eq!(body(&server, 3), &SIDEWAYS[1024..]);
    assert_eq!(jpeg(&body(&server, 4)).0, (60, 80));
    Ok(())
}

#[test]
fn collection_copy_needs_a_grant_and_local_storage() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let plan = contract::compile(
        r##"component App:
  action copy:
    copyImage("#chart")
  view:
    button "Copy" id="chart" press=copy
"##,
    )
    .unwrap();
    let check = |account| {
        exact_macos::admit::check_macos_product(&plan, dir.path(), None, true, account, true, true)
    };
    let write = |grants: &[&str]| {
        fs::write(
            dir.path().join("app.json"),
            serde_json::json!({
                "app": {"id": "org.example.copy", "name": "Copy"},
                "grants": grants
            })
            .to_string(),
        )
    };
    write(&[])?;
    let missing = check(false).unwrap_err();
    assert!(
        missing
            .iter()
            .any(|f| f.message.contains("clipboard.write")),
        "{missing:?}"
    );
    write(&["clipboard.write"])?;
    check(false).unwrap();
    let account = check(true).unwrap_err();
    assert!(
        account.iter().any(|f| f.message.contains("Use copyImage")),
        "{account:?}"
    );
    Ok(())
}
