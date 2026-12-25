//! Pictures that an app's own module saved, in the painted window (LLP 1271.003 D1).
#![cfg(feature = "modules")]
mod support;
use exact_linux_api::Raster;
use exact_windows::{Codec, Decode, Display};
use exact_windows_api::{admit, describe, encode, App, Art};
use exact_windows_app::{check_linked, modules::link};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::Duration,
};
use support::*;

const BUILT: &str = "this build";
/// More than the four megapixels that a picture from the network can have.
const LARGE: (u32, u32) = (3000, 1500);

fn page(shot: &str) -> String {
    format!(
        r##"component App:
  state there = true
  state loads = 0
  state failures = 0
  state shot = "{shot}"
  action loaded:
    loads = loads + 1
  action failed(reason: string):
    failures = failures + 1
  action turn:
    there = !there
  view:
    column align-items="start":
      if there:
        image shot alt="A red field" testId="shot" load=loaded error=failed
      button press=turn testId="turn":
        text "Turn"
      text `${{loads}} loaded, ${{failures}} failed` testId="told"
"##
    )
}

/// Open a page whose program keeps its modules' files in `folder`.
fn open(source: &str, folder: &Path, size: (u32, u32)) -> Page {
    open_with(source, folder, size, None)
}

/// `codec` stands for what Windows finds installed.
fn open_with(source: &str, folder: &Path, size: (u32, u32), codec: Option<Decode>) -> Page {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter");
    let plan = contract::compile(source).unwrap();
    let app = App {
        providers: Some(BUILT.into()),
        ..describe(&root, false).unwrap()
    };
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let linked = link(BUILT, || Ok(Vec::new()), |_| Some(folder.into()));
    let (_, plan, mut page) = check_linked(&bytes, runner, linked).unwrap();
    if let Some(codec) = codec {
        let artwork = Arc::make_mut(page.artwork.as_mut().unwrap());
        artwork.codec = Codec(Arc::new(Mutex::new(codec)));
    }
    Page::open(|wake| Display::with_calls(plan, page, size, 96, wake).unwrap())
}

/// A white picture with one pixel of another colour at its far corner.
fn png((w, h): (u32, u32), corner: [u8; 3]) -> Vec<u8> {
    let mut pixels = vec![0xff; (w * h * 3) as usize];
    let last = pixels.len() - 3;
    pixels[last..].copy_from_slice(&corner);
    encoded((w, h), png::ColorType::Rgb, &pixels)
}

fn encoded((w, h): (u32, u32), color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w, h);
    encoder.set_color(color);
    if color == png::ColorType::Grayscale {
        encoder.set_depth(png::BitDepth::One);
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

fn write(folder: &Path, name: &str, bytes: &[u8]) {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

#[test]
fn seeded_a_modules_picture_is_in_the_frame_at_its_own_size_each_time_it_shows() {
    let data = tempfile::tempdir().unwrap();
    let name = "modules/screens/still.png";
    write(data.path(), name, &png(LARGE, [0x12, 0x34, 0x56]));
    // The plan names this one. The other test's source comes from state.
    let named = format!("image \"app:/data/{name}\" alt");
    let source = page("").replace("image shot alt", &named);
    let mut page = open(&source, data.path(), (LARGE.0, LARGE.1 + 100));
    let (right, bottom) = (LARGE.0 as i32 - 1, LARGE.1 as i32 - 1);
    for loads in 1..=2 {
        page.says(&format!("{loads} loaded, 0 failed"));
        show(&mut page.display);
        let size = [0, 0, LARGE.0 as i32, LARGE.1 as i32];
        assert_eq!(bounds(&page.display, "shot"), size);
        assert_eq!(pixel(&page.display, right, bottom), 0x123456);
        assert_eq!(pixel(&page.display, right - 1, bottom), 0xffffff);
        // The page drops the picture and asks for it again.
        click(&mut page.display, "turn");
        assert!(page.display.host.find("shot").is_none());
        click(&mut page.display, "turn");
    }
}

/// Open a page on `name`, and expect what it tells to stay.
fn said(folder: &Path, name: &str, told: &str) {
    let mut page = open(&page(&format!("app:/data/{name}")), folder, SIZE);
    page.says(told);
    for _ in 0..3 {
        show(&mut page.display);
    }
    let host = &page.display.host;
    assert_eq!(host.text("told").as_deref(), Some(told), "{name}");
}

/// Make `link` lead to the folder `target`. Neither way needs a privilege.
fn join(link: &Path, target: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let mut make = std::process::Command::new("cmd");
        make.args(["/c", "mklink", "/J"]).arg(link).arg(target);
        assert!(make.output().unwrap().status.success());
    }
}

#[test]
fn seeded_every_format_can_hold_a_whole_display() {
    let all = tempfile::tempdir().unwrap();
    let data = all.path().join("moved");
    let (w, h) = (3840, 2160);
    let display = vec![0x80; (w * h * 4) as usize];
    write(
        &data,
        "display.png",
        &encoded((w, h), png::ColorType::Rgba, &display),
    );
    let most = vec![0x80; 4096 * 4096 * 4];
    write(
        &data,
        "most.png",
        &encoded((4096, 4096), png::ColorType::Rgba, &most),
    );
    let photo = image::RgbImage::from_pixel(w, h, image::Rgb([0x20, 0x40, 0x60]));
    photo.save(data.join("photo.jpg")).unwrap();
    photo.save(data.join("photo.webp")).unwrap();
    // The system can keep the person's folders on another drive, behind a link.
    let link = all.path().join("profile");
    join(&link, &data);
    for folder in [&data, &link] {
        for name in ["display.png", "most.png", "photo.jpg", "photo.webp"] {
            said(folder, name, "1 loaded, 0 failed");
        }
    }
}

/// Whether Windows itself decodes `bytes`. No other system has the codecs.
fn decodes(_bytes: &[u8]) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::{Graphics::Imaging::*, System::Com::*};
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let read = || -> windows::core::Result<()> {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(_bytes)?;
            let keep = WICDecodeMetadataCacheOnDemand;
            let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), keep)?;
            let source =
                WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &decoder.GetFrame(0)?)?;
            let first = WICRect {
                X: 0,
                Y: 0,
                Width: 1,
                Height: 1,
            };
            source.CopyPixels(&first, 4, &mut [0; 4])
        };
        let read = read().is_ok();
        CoUninitialize();
        return read;
    }
    #[cfg(not(windows))]
    false
}

/// Answer every request with `body`.
fn serve(body: Vec<u8>) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/photo", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(&stream).lines();
            lines.map_while(Result::ok).find(|line| line.is_empty());
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n", body.len());
            let _ = write!(stream, "{head}Connection: close\r\n\r\n");
            let _ = stream.write_all(&body);
        }
    });
    address
}

/// A codec's answer: a photo of 2000 by 1000 pixels, reduced as asked. It is red, and pink
/// where a picture from the web is to be reduced.
fn red(_: &[u8], limit: u16) -> Result<(Raster, u32, u32), String> {
    let width = 2000.min(u32::from(limit));
    let height = width / 2;
    let blue = if limit == 1024 { 0xff } else { 0 };
    let rgba = [0xff, 0, blue, 0xff].repeat((width * height) as usize);
    let raster = Raster {
        width,
        height,
        rgba,
    };
    Ok((raster, 2000, 1000))
}

#[test]
fn seeded_a_photo_without_its_codec_fails_and_the_page_goes_on() {
    let photo = include_bytes!("../../tests/files/red.heic");
    let data = tempfile::tempdir().unwrap();
    write(data.path(), "red.heic", photo);
    for (address, color) in [
        ("app:/data/red.heic".into(), 0xff0000),
        (serve(photo.into()), 0xff00ff),
    ] {
        let source = page(&address);
        let mut shown = open_with(&source, data.path(), (2100, 1100), Some(red));
        shown.says("1 loaded, 0 failed");
        show(&mut shown.display);
        assert_eq!(bounds(&shown.display, "shot"), [0, 0, 2000, 1000]);
        assert_eq!(pixel(&shown.display, 1999, 999), color, "{address}");

        let missing: Decode = |_, _| Err("The component cannot be found.".into());
        let mut page = open_with(&source, data.path(), SIZE, Some(missing));
        page.says("0 loaded, 1 failed");
        page.says("A red field");
        click(&mut page.display, "turn");
        assert!(page.display.host.find("shot").is_none());
    }
}

#[test]
fn seeded_a_window_decodes_one_photo_at_a_time() {
    static NOW: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    let slow: Decode = |bytes, _| {
        MOST.fetch_max(NOW.fetch_add(1, SeqCst) + 1, SeqCst);
        // The work of a codec.
        std::thread::sleep(Duration::from_millis(50));
        NOW.fetch_sub(1, SeqCst);
        red(bytes, 64)
    };
    let photo = include_bytes!("../../tests/files/red.heic");
    let data = tempfile::tempdir().unwrap();
    write(data.path(), "red.heic", photo);
    let web = serve(photo.into());
    let images: String = ["app:/data/red.heic".into()]
        .into_iter()
        .chain((0..4).map(|n| format!("{web}/{n}")))
        .map(|address: String| format!("      image \"{address}\" width=9 height=9 load=loaded\n"))
        .collect();
    let source = page("").replace("      if there:\n", &format!("{images}      if there:\n"));
    let mut page = open_with(&source, data.path(), SIZE, Some(slow));
    page.says("5 loaded");
    assert_eq!(MOST.load(SeqCst), 1);
}

#[test]
fn seeded_a_photo_shows_with_the_codecs_installed_in_windows() {
    let data = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        (
            "red.heic",
            &include_bytes!("../../tests/files/red.heic")[..],
        ),
        (
            "red.avif",
            &include_bytes!("../../tests/files/red.avif")[..],
        ),
    ] {
        let known = decodes(bytes);
        eprintln!("{name}: this computer has the codec: {known}");
        write(data.path(), name, bytes);
        write(data.path(), "cut", &bytes[..64]);
        for (address, shown) in [
            (format!("app:/data/{name}"), known),
            (serve(bytes.into()), known),
            ("app:/data/cut".into(), false),
            (serve(bytes[..64].into()), false),
        ] {
            let mut page = open(&page(&address), data.path(), (1200, 700));
            page.says(&format!("{} loaded, {} failed", shown as u8, !shown as u8));
            show(&mut page.display);
            if shown {
                assert_eq!(bounds(&page.display, "shot"), [0, 0, 1152, 576]);
                let [_, red, green, blue] = pixel(&page.display, 1151, 575).to_be_bytes();
                assert!(red > 240 && green < 15 && blue < 15, "{address}");
            }
        }
    }
}

#[test]
fn seeded_a_file_that_is_not_the_apps_own_picture_reports_one_error() {
    let all = tempfile::tempdir().unwrap();
    let good = png((2, 2), [0; 3]);
    let data = all.path().join("mine");
    write(all.path(), "other/a.png", &good);
    write(&data, "a.png", &good);
    write(&data, "sub/a.png", &good);
    write(&data, "50%.png", &good);
    write(&data, "empty.png", b"");
    write(&data, "text.png", b"words");
    // One bit for each pixel keeps this file small. It has 24 megapixels.
    let (w, h) = (6000, 4000);
    let wide = vec![0; (w / 8 * h) as usize];
    let wide = encoded((w, h), png::ColorType::Grayscale, &wide);
    write(&data, "wide.png", &wide);
    // Both are whole pictures. Only their length differs.
    for (name, length) in [("full.png", 32 << 20), ("heavy.png", (32 << 20) + 1)] {
        write(&data, name, &good);
        let file = fs::File::options().write(true).open(data.join(name));
        file.unwrap().set_len(length).unwrap();
    }
    join(&data.join("out"), &all.path().join("other"));
    assert!(data.join("out/a.png").exists());

    said(&data, "sub/a.png", "1 loaded, 0 failed");
    said(&data, "full.png", "1 loaded, 0 failed");
    for name in [
        "missing.png",
        "../other/a.png",
        "sub/../a.png",
        "sub//a.png",
        "./a.png",
        "50%.png",
        "out/a.png",
        "sub",
        "empty.png",
        "text.png",
        "wide.png",
        "heavy.png",
    ] {
        said(&data, name, "0 loaded, 1 failed");
    }

    // The page does not read the file again at every turn. A read would wake it.
    let mut page = open(&page("app:/data/missing.png"), &data, SIZE);
    page.says("0 loaded, 1 failed");
    while page.woken.try_recv().is_ok() {}
    show(&mut page.display);
    let woken = page.woken.recv_timeout(Duration::from_millis(200));
    assert!(woken.is_err(), "the file is read again");
}

#[test]
fn seeded_only_an_app_with_modules_can_name_its_own_picture() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter");
    let app = tempfile::tempdir().unwrap();
    for name in [
        "app.json",
        "modules/meter/module.contract",
        "modules/meter/windows/lib.rs",
    ] {
        write(app.path(), name, &fs::read(fixture.join(name)).unwrap());
    }
    let refused = |head: &str, body: &str| {
        let source = format!("{head}component App:\n{body}");
        write(app.path(), "app.contract", source.as_bytes());
        let compiled = contract::CompileSession::new()
            .compile_path_ported_for_target(&app.path().join("app.contract"), "windows")
            .unwrap_or_else(|errors| panic!("{}", contract::format_compile_errors(&errors)));
        let contract::PortCompiled::Ordinary(plan, _) = compiled else {
            panic!("the page has no collection")
        };
        let refusals = Art::collect(app.path(), &plan).err().unwrap_or_default();
        refusals.into_iter().map(|r| r.message).collect::<String>()
    };
    let shows = |source: &str| format!("  view:\n    image \"{source}\"\n");
    let uses = "use unit from \"local/meter\"\n\n";
    let calls = "  resource label = unit(count=1) as shape string else empty()\n";
    let own = shows("app:/data/a.png");
    assert_eq!(refused(uses, &format!("{calls}{own}")), "");
    let named = "or from `app:/data/` in an app with native modules";
    assert!(refused("", &own).contains(named));
    // A photo that the program itself could show.
    let photo = include_bytes!("../../tests/files/red.heic");
    write(app.path(), "assets/red.heic", photo);
    let packed = refused("", &shows("assets/red.heic"));
    assert!(packed.contains("PNG, JPEG or WebP"), "{packed}");
    let cache = shows("app:/cache/a.png");
    assert!(refused(uses, &format!("{calls}{cache}")).contains(named));
}
