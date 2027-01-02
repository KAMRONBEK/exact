//! Pictures that an app's own module saved, in the painted window (LLP 1271.003 D1).
#![cfg(feature = "modules")]
#[path = "../../../linux/tests/photos/large.rs"]
mod large;
mod support;
use exact_linux_api::Raster;
use exact_windows::{Codec, Decode, Display};
use exact_windows_api::{admit, describe, encode, App, Art};
use exact_windows_app::{check_linked, modules::link};
use std::{
    fs,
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

fn linked(source: &str, folder: &Path) -> (exact_plan::Plan, exact_windows_app::Standard) {
    with_art(source, folder, Art::default())
}

fn with_art(
    source: &str,
    folder: &Path,
    art: Art,
) -> (exact_plan::Plan, exact_windows_app::Standard) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter");
    let plan = contract::compile(source).unwrap();
    let app = App {
        providers: Some(BUILT.into()),
        ..describe(&root, false).unwrap()
    };
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &art).unwrap();
    let linked = link(BUILT, || Ok(Vec::new()), |_| Some(folder.into()));
    let (_, plan, page) = check_linked(&bytes, runner, linked).unwrap();
    (plan, page)
}

/// `codec` stands for what Windows finds installed.
fn open_with(source: &str, folder: &Path, size: (u32, u32), codec: Option<Decode>) -> Page {
    let (plan, mut page) = linked(source, folder);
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
    let small = image::RgbImage::from_pixel(64, 48, image::Rgb([0x20, 0x40, 0x60]));
    small.save(data.join("small.jpg")).unwrap();
    // A camera appends its own records.
    for (from, name) in [("photo.jpg", "DSC_0001.JPG"), ("small.jpg", "DSC_0002.JPG")] {
        let mut taken = fs::read(data.join(from)).unwrap();
        taken.extend(b"a camera's own records");
        write(&data, name, &taken);
    }
    // The system can keep the person's folders on another drive, behind a link.
    let link = all.path().join("profile");
    join(&link, &data);
    for folder in [&data, &link] {
        for name in [
            "display.png",
            "most.png",
            "photo.jpg",
            "photo.webp",
            "DSC_0001.JPG",
            "DSC_0002.JPG",
        ] {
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
        .map(|address: String| {
            format!("      image \"{address}\" alt=\"\" width=9 height=9 load=loaded\n")
        })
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
fn seeded_a_module_can_supply_a_picture_below_app_data() {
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
    let shows = |source: &str| format!("  view:\n    image \"{source}\" alt=\"\"\n");
    let uses = "use unit from \"local/meter\"\n\n";
    let calls = "  resource label = unit(count=1) as shape string else empty()\n";
    let own = shows("app:/data/a.png");
    assert_eq!(refused(uses, &format!("{calls}{own}")), "");
    let named = "or from `app:/data/` in an app that calls TypeScript or a native module";
    assert!(refused("", &own).contains(named));
    // A photo that the program itself could show.
    let photo = include_bytes!("../../tests/files/red.heic");
    write(app.path(), "assets/red.heic", photo);
    let packed = refused("", &shows("assets/red.heic"));
    assert!(packed.contains("PNG, JPEG or WebP"), "{packed}");
    let cache = shows("app:/cache/a.png");
    assert!(refused(uses, &format!("{calls}{cache}")).contains(named));
}

#[test]
fn seeded_a_large_jpeg_of_a_module_follows_its_box() {
    let data = tempfile::tempdir().unwrap();
    // More than the 16 megapixels that a whole picture can have.
    write(data.path(), "photo.jpg", &large::jpeg(6000, 4000));
    let source = page("app:/data/photo.jpg").replace("alt=", "width=300 height=200 alt=");
    let mut page = open(&source, data.path(), SIZE);
    page.says("1 loaded, 0 failed");
    show(&mut page.display);
    for ((x, y), corner) in [(0, 0), (299, 0), (0, 199), (299, 199)]
        .into_iter()
        .zip(large::TURNED[0])
    {
        let [_, r, g, b] = pixel(&page.display, x, y).to_be_bytes();
        assert!(large::near([r, g, b], corner), "{x},{y}: {r},{g},{b}");
    }
}

#[test]
fn seeded_a_large_jpeg_of_a_module_sharpens_when_its_box_grows() {
    let data = tempfile::tempdir().unwrap();
    write(data.path(), "photo.jpg", &large::striped(4000, 3000));
    let source = page("app:/data/photo.jpg")
        .replace("there", "small")
        .replace("if small:", "column:")
        .replace(
            "alt=",
            "width=(small ? 80 : 2000) height=(small ? 60 : 1500) alt=",
        )
        .replace("testId=\"shot\"", "testId=\"photo\"");
    let mut page = open(&source, data.path(), SIZE);
    page.says("1 loaded, 0 failed");
    click(&mut page.display, "turn");
    sharpens(&mut page, "app:/data/photo.jpg");
    page.says("1 loaded, 0 failed");
}

#[test]
fn seeded_only_the_apps_own_heic_can_have_more_than_8_mib() {
    let mut photo = include_bytes!("../../tests/files/red.heic").to_vec();
    photo.resize((8 << 20) + 1, 0);
    let data = tempfile::tempdir().unwrap();
    write(data.path(), "red.heic", &photo);
    for (address, told) in [
        ("app:/data/red.heic".into(), "1 loaded, 0 failed"),
        (serve(photo), "0 loaded, 1 failed"),
    ] {
        open_with(&page(&address), data.path(), SIZE, Some(red)).says(told);
    }
}

#[cfg(all(feature = "provider-images", feature = "app-code"))]
#[test]
#[ignore = "builds a provider with Cargo"]
fn saved_decoder() {
    use exact_windows::app_code::{AppCode, AppIdentity};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "app.json",
        br#"{"app":{"id":"test.exact.photo","name":"Photo"},"packages":["local/photo"]}"#,
    );
    write(
        root,
        "modules/photo/module.contract",
        b"module:\n  read picture() -> string\n",
    );
    write(
        root,
        "modules/photo/app.rs",
        br#"
#[derive(Default)]
struct Photo;
exact_app::export!(Photo: picture; decodeImage);
impl Photo {
    async fn picture(&self) -> Result<String,exact_app::Error> {
        Ok("app:/data/modules/photo/a".into())
    }
}
#[allow(non_snake_case)]
fn decodeImage(file:&[u8], width:f64,height:f64) -> Vec<u8> {
    let error=|reason:&str| [0u32.to_le_bytes().as_slice(),reason.as_bytes()].concat();
    if file==b"panic" {panic!("bad file")}
    if file==b"bad" {return error("torn rows")}
    let (width,height)=(width as u32,height as u32);
    let color=match (width,height) {
        (80,60)=>[255,0,0,255],
        (160,120)=>[0,0,255,255],
        _=>return error("unexpected target"),
    };
    let mut bytes:Vec<_>=[4000,3000,width,height].into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend(color.repeat((width*height) as usize));
    if file==b"short" {bytes.pop();}
    bytes
}
"#,
    );
    let source = r#"use picture from "local/photo"
component App:
  resource shot = picture() as shape string else empty()
  state small = true
  state told = ""
  action loaded:
    told = `${told}loaded.`
  action failed(reason: string):
    told = reason
  action grow:
    small = false
  view:
    column align-items="start":
      if shot != "":
        image shot width=(small ? 40 : 80) height=(small ? 30 : 60) alt="First" load=loaded error=failed
        image shot width=40 height=30 alt="Copy" load=loaded
      button "Grow" press=grow testId="grow"
      text told testId="told"
"#;
    write(root, "app.contract", source.as_bytes());
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&root.join("app.contract"), "windows").unwrap()
    else {
        panic!()
    };
    let plans = contract::app_code_plans(root, Some(&plan), Some("windows")).unwrap();
    let lib = root.join("calls.dll");
    let manifest = serde_json::from_slice(&fs::read(root.join("app.json")).unwrap()).unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    exact_library_build::build_shared(
        root,
        &sdk,
        &root.join("target"),
        exact_library_build::Host::Windows,
        exact_toolchain_api::TARGET,
        &manifest,
        Some(&plans),
        false,
        &lib,
    )
    .unwrap();
    let open = |file: &Path, expected| {
        AppCode::open_file(
            file,
            expected,
            &plan,
            false,
            AppIdentity::new(&plan.app_id, false),
        )
    };
    let photo = include_bytes!("../../tests/files/red.heic");
    let open = |file: &[u8], codec: Decode| {
        write(root, "modules/photo/a", file);
        let code = open(&lib, None).unwrap();
        let mut page = exact_windows_app::Standard::default();
        page.app_code = Some(code);
        let art = Arc::make_mut(page.artwork.get_or_insert_with(Default::default));
        art.folder = Some(root.into());
        page.app_code
            .as_ref()
            .unwrap()
            .add_decoders(&mut art.decoders.get_or_insert_with(Default::default).0);
        art.codec = Codec(Arc::new(Mutex::new(codec)));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let decoder = art.decoders.as_mut().unwrap().0.get_mut("photo").unwrap();
        // A picture can need the library before the page calls the module.
        assert!(decoder(photo, (80, 60)).is_some_and(|picture| picture.is_ok()));
        let original = decoder.clone();
        *decoder = Arc::new(move |file, size| {
            log.lock().unwrap().push(size);
            original(file, size)
        });
        let page =
            Page::open(|wake| Display::with_calls(plan.clone(), page, SIZE, 192, wake).unwrap());
        (page, asked)
    };
    let missing: Decode = |_, _| Err("no codec".into());
    let (mut page, asked) = open(photo, missing);
    page.says("loaded.loaded.");
    assert_eq!(pixel(&page.display, 1, 1), 0xff0000);
    assert_eq!(pixel(&page.display, 1, 35), 0xff0000);
    assert_eq!(*asked.lock().unwrap(), [(80, 60)]);
    // The software frame is stretched to twice its size on the display.
    let (x, y) = middle(&page.display, "grow");
    press(&mut page.display, x * 2, y * 2);
    assert_eq!(middle(&page.display, "grow").1, y + 30);
    wait_for_color(&mut page, 0xff);
    assert_eq!(*asked.lock().unwrap(), [(80, 60), (160, 120)]);
    for (file, why) in [
        ("bad", "torn rows"),
        ("panic", "panicked"),
        ("short", "wrong size"),
    ] {
        open(file.as_bytes(), missing).0.says(why);
    }
    for (file, codec) in [
        (photo.as_slice(), red as Decode),
        (png((1, 1), [0, 255, 0]).as_slice(), missing),
    ] {
        let (mut page, asked) = open(file, codec);
        page.says("loaded.loaded.");
        assert!(asked.lock().unwrap().is_empty());
    }
}

#[cfg(feature = "provider-images")]
fn wait_for_color(page: &mut Page, color: u32) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        show(&mut page.display);
        if pixel(&page.display, 1, 1) == color {
            break;
        }
        page.woken
            .recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
    }
}

#[cfg(feature = "provider-images")]
fn saved_page(folder: &Path, dpi: u32) -> (Page, std::sync::mpsc::Receiver<(u32, u32)>) {
    let file = "modules/photo/a";
    write(folder, file, b"DOT");
    let source = page(&format!("app:/data/{file}"))
        .replace("image shot", r#"image shot width="100%" height=30"#);
    let (plan, mut page) = linked(&source, folder);
    let art = Arc::make_mut(page.artwork.as_mut().unwrap());
    let (report, asked) = std::sync::mpsc::channel();
    let decoders = art.decoders.get_or_insert_with(Default::default);
    decoders.0.insert(
        "photo".into(),
        Arc::new(move |_, (width, height)| {
            report.send((width, height)).unwrap();
            let color = match width {
                400 => [255, 0, 0, 255],
                500 => [0, 255, 0, 255],
                _ => [0, 0, 255, 255],
            };
            let raster = Raster {
                width,
                height,
                rgba: color.repeat((width * height) as usize),
            };
            Some(Ok((raster, (4000, 3000))))
        }),
    );
    let mut page = Page::open(|wake| Display::with_calls(plan, page, SIZE, dpi, wake).unwrap());
    page.says("1 loaded, 0 failed");
    (page, asked)
}

#[cfg(feature = "provider-images")]
#[test]
fn saved_decoder_measures_the_new_layout_at_the_new_dpi() {
    use exact_windows::Input;
    let data = tempfile::tempdir().unwrap();
    let (mut page, asked) = saved_page(data.path(), 192);
    assert_eq!(asked.try_recv().unwrap(), (400, 60));
    // Both the layout and the DPI change on this move.
    send(&mut page.display, Input::Resize((500, 400), 96));
    assert_eq!(
        asked.recv_timeout(Duration::from_secs(10)).unwrap(),
        (500, 30)
    );
    wait_for_color(&mut page, 0x00ff00);
    // The logical size stays put while the DPI doubles.
    send(&mut page.display, Input::Resize((1000, 800), 192));
    wait_for_color(&mut page, 0x0000ff);
    assert_eq!(asked.try_recv().unwrap(), (1000, 60));
}

#[cfg(feature = "provider-images")]
#[test]
fn saved_decoder_reports_a_missing_file_after_remount() {
    let data = tempfile::tempdir().unwrap();
    let (mut page, _asked) = saved_page(data.path(), 96);
    click(&mut page.display, "turn");
    assert!(page.display.host.find("shot").is_none());
    send(
        &mut page.display,
        exact_windows::Input::Resize((600, 400), 96),
    );
    fs::rename(
        data.path().join("modules/photo/a"),
        data.path().join("gone"),
    )
    .unwrap();
    click(&mut page.display, "turn");
    page.says("1 loaded, 1 failed");
}

#[cfg(feature = "provider-images")]
#[test]
fn decoder_draws_packaged_web_and_chosen_files() {
    use exact_windows::files::Files;
    let folder = tempfile::tempdir().unwrap();
    let url = serve(b"web".to_vec());
    let source = r#"component App:
  state shot = ""
  state loads = 0
  state failures = 0
  action picked(files: Picked[]):
    shot = files.at(1)?.path ?? ""
  action loaded:
    loads = loads + 1
  action failed(reason: string):
    failures = failures + 1
  view:
    column align-items="start":
      image "URL" width=40 height=30 alt="Web" load=loaded error=failed
      image "assets/photo.heic" width=40 height=30 alt="Package" load=loaded error=failed
      if shot != "":
        image shot width=40 height=30 alt="Selection" load=loaded error=failed
      input type="file" multiple change=picked aria-label="Open" testId="pick"
      text `${loads + failures} finished` testId="told"
"#
    .replace("URL", &url);
    let photo = include_bytes!("../../tests/files/red.heic");
    let mut package = Art::default();
    package
        .pictures
        .insert("assets/photo.heic".into(), photo.to_vec());
    let (plan, mut calls) = with_art(&source, folder.path(), package);
    let art = Arc::make_mut(calls.artwork.as_mut().unwrap());
    art.codec = Codec(Arc::new(Mutex::new(red)));
    let window = std::thread::current().id();
    let (send, received) = std::sync::mpsc::channel();
    let decoders = art.decoders.get_or_insert_with(Default::default);
    decoders.0.insert(
        "photo".into(),
        Arc::new(move |file, size| {
            let file = if file == photo {
                b"package".as_slice()
            } else {
                file
            };
            send.send((file.to_vec(), size, std::thread::current().id() == window))
                .unwrap();
            let rgba = match file {
                b"web" => [255, 0, 0, 255],
                b"package" => [0, 255, 0, 255],
                b"chosen" => [0, 0, 255, 255],
                _ => return None,
            };
            Some(Ok((
                Raster {
                    width: 4,
                    height: 3,
                    rgba: rgba.repeat(12),
                },
                (4, 3),
            )))
        }),
    );
    let mut page = Page::open(|wake| Display::with_calls(plan, calls, SIZE, 192, wake).unwrap());
    page.says("2 finished");
    let mut files = Files::default();
    let host = &mut page.display.host;
    host.press(host.find("pick").unwrap()).unwrap();
    let dialog = files.take(host).unwrap().unwrap();
    let paths = ["skip", "chosen"].map(|name| {
        let path = folder.path().join(name);
        fs::write(&path, name).unwrap();
        path
    });
    let (tx, rx) = std::sync::mpsc::channel();
    dialog.show(|_, _, _| Ok(paths.into()), move || tx.send(()).unwrap());
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    files.finish(host).unwrap();
    page.says("3 finished");
    let mut calls: Vec<_> = received.try_iter().collect();
    calls.sort();
    assert_eq!(
        calls,
        ["chosen", "package", "web"].map(|name| (name.as_bytes().to_vec(), (80, 60), false))
    );
    assert_eq!(
        [1, 31, 61].map(|y| pixel(&page.display, 1, y)),
        [0xff0000, 0xff00, 0xff]
    );
}

#[cfg(feature = "provider-images")]
#[test]
fn packaged_heic_is_checked_before_decoding() {
    let folder = tempfile::tempdir().unwrap();
    let name = "assets/photo.heic";
    let plan = contract::compile(
        r#"component App:
  view:
    image "assets/photo.heic" alt="Photo"
"#,
    )
    .unwrap();
    let photo = include_bytes!("../../tests/files/red.heic");
    write(folder.path(), name, photo);
    assert_eq!(
        Art::collect_with(
            folder.path(),
            &plan,
            exact_linux_api::providers::Saved::accepts
        )
        .unwrap()
        .pictures[name],
        photo.as_slice()
    );
    write(folder.path(), name, &photo[..32]);
    assert!(Art::collect_with(
        folder.path(),
        &plan,
        exact_linux_api::providers::Saved::accepts
    )
    .is_err());
}

#[cfg(feature = "provider-images")]
#[test]
fn decoder_refusals_leave_a_web_photo_to_windows() {
    let folder = tempfile::tempdir().unwrap();
    let url = serve(include_bytes!("../../tests/files/red.heic").to_vec());
    let source = page(&url).replace("image shot", "image shot width=40 height=20");
    let (plan, mut calls) = linked(&source, folder.path());
    let art = Arc::make_mut(calls.artwork.as_mut().unwrap());
    art.codec = Codec(Arc::new(Mutex::new(red)));
    let (send, received) = std::sync::mpsc::channel();
    for name in ["second", "first"] {
        let send = send.clone();
        art.decoders.get_or_insert_with(Default::default).0.insert(
            name.into(),
            Arc::new(move |_, _| {
                send.send(name).unwrap();
                None
            }),
        );
    }
    let mut page = Page::open(|wake| Display::with_calls(plan, calls, SIZE, 96, wake).unwrap());
    page.says("1 loaded, 0 failed");
    assert_eq!(received.try_iter().collect::<Vec<_>>(), ["first", "second"]);
    assert_eq!(pixel(&page.display, 1, 1), 0xff00ff);
}

#[cfg(feature = "provider-images")]
#[test]
fn decoder_reads_what_a_source_answers() {
    let folder = tempfile::tempdir().unwrap();
    let heic = include_bytes!("../../tests/files/red.heic");
    let open = |body: &[u8]| {
        let source = r#"source photo(id: string, token: string) -> Image:
  url "ORIGIN/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state there = true
  state loads = 0
  resource shot = photo("a", "demo")
  action loaded:
    loads = loads + 1
  action turn:
    there = !there
  view:
    column align-items="start":
      if there && shot.src != "":
        image shot.src width=40 height=30 alt="Lake" testId="shot" load=loaded
      button "Turn" press=turn testId="turn"
      if failed(shot):
        text "failed" testId="told"
      else:
        text `${shot.width} by ${shot.height}, ${loads} loaded` testId="told"
"#
        .replace("ORIGIN", &serve(body.to_vec()));
        let (plan, mut calls) = linked(&source, folder.path());
        let art = Arc::make_mut(calls.artwork.as_mut().unwrap());
        // A HEIC that no module takes is red.
        art.codec = Codec(Arc::new(Mutex::new(red)));
        let (send, asked) = std::sync::mpsc::channel();
        art.decoders.get_or_insert_with(Default::default).0.insert(
            "photo".into(),
            Arc::new(move |file, (width, height)| {
                send.send((width, height)).unwrap();
                match file {
                    b"torn" => return Some(Err("torn rows".into())),
                    b"other" => return None,
                    _ => (),
                }
                let raster = Raster {
                    width,
                    height,
                    rgba: [0, 0, 0xff, 0xff].repeat((width * height) as usize),
                };
                Some(Ok((raster, (4000, 3000))))
            }),
        );
        let page = Page::open(|wake| Display::with_calls(plan, calls, SIZE, 192, wake).unwrap());
        (page, asked)
    };
    for file in [b"DOT".as_slice(), heic] {
        let (mut page, asked) = open(file);
        page.says("4000 by 3000, 1 loaded");
        wait_for_color(&mut page, 0xff);
        // The resource needs only the size of the original, and the image the pixels of its box.
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [(1, 1), (80, 60)]);
        for _ in 0..2 {
            let (x, y) = middle(&page.display, "turn");
            press(&mut page.display, x * 2, y * 2);
        }
        page.says("4000 by 3000, 2 loaded");
        wait_for_color(&mut page, 0xff);
        assert_eq!(asked.try_iter().count(), 0, "the page still has the pixels");
    }
    for file in [b"torn".as_slice(), b"other"] {
        let (mut page, asked) = open(file);
        page.says("failed");
        assert_eq!(asked.try_iter().count(), 1);
    }
}
