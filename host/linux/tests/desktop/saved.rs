//! A picture that a module of the app saves (LLP 1231.000 D29).
use super::*;
use crate::providers::{Context, Fields, Package, Service, Services};
use cairo::Context as Canvas;
use exact_module_door::SessionGrants;
use exact_module_schema::{local, Target};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);

const PAGE: &str = r#"use take from "local/still"
component App:
  state name = "red"
  state told = ""
  resource shot = take(name=name) as shape string else empty()
  action show(next: string):
    name = next
  action loaded:
    told = `${told}loaded.`
  action failed(reason: string):
    told = `${told}failed.`
  view:
    column:
      button "Blue" press=show("blue") testId="blue"
      button "Gone" press=show("gone") testId="gone"
      button "Link" press=show("link") testId="link"
      if shot != "":
        image shot alt="Still" width=8 height=8 load=loaded error=failed
      text told testId="told"
"#;

/// Saves a still in the colour that its name says. `gone` and `link` have no file of the app.
struct Still;
impl Service for Still {
    fn invoke(
        &mut self,
        context: &Context,
        _: &str,
        args: &Fields,
    ) -> Result<serde_json::Value, String> {
        let name = args["name"].as_str().unwrap();
        let folder = context.data_dir()?;
        std::fs::create_dir_all(folder).unwrap();
        let file = folder.join(format!("{name}.png"));
        match name {
            "red" => std::fs::write(file, still([255, 0, 0])).unwrap(),
            "blue" => std::fs::write(file, still([0, 0, 255])).unwrap(),
            "link" => std::os::unix::fs::symlink(folder.join("red.png"), file).unwrap(),
            _ => {}
        }
        Ok(format!("app:/data/modules/still/{name}.png").into())
    }
}

fn still(color: [u8; 3]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&color.repeat(4)).unwrap();
    writer.finish().unwrap();
    bytes
}

/// The app's sources, with or without the module that the page names.
fn compile(root: &std::path::Path, page: &str) -> exact_plan::Plan {
    let module = root.join("modules/still");
    if !module.join("app.rs").exists() {
        std::fs::create_dir_all(module.join("linux")).unwrap();
        std::fs::write(module.join("linux/lib.rs"), "// boundary double").unwrap();
    }
    let declared = "module:\n  read take(name: string) -> string\n";
    std::fs::write(module.join("module.contract"), declared).unwrap();
    let manifest = r#"{"app":{"id":"test.still","name":"Still"},"packages":["local/still"]}"#;
    std::fs::write(root.join("app.json"), manifest).unwrap();
    std::fs::write(root.join("app.contract"), page).unwrap();
    contract::compile_path(&root.join("app.contract")).unwrap()
}

/// What the picture draws in its box.
pub(super) fn painted(image: &Decoded) -> [u8; 3] {
    let mut shown = ImageSurface::create(Format::ARgb32, 8, 8).unwrap();
    let cr = Canvas::new(&shown).unwrap();
    cr.scale(4., 4.);
    image.paint_natural(&cr, &image.pattern((8, 8))).unwrap();
    drop(cr);
    let data = shown.data().unwrap();
    let [_, r, g, b] = u32::from_ne_bytes(data[..4].try_into().unwrap()).to_be_bytes();
    [r, g, b]
}

#[test]
fn seeded_an_image_shows_the_file_that_a_module_saved() {
    let app = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let plan = compile(app.path(), PAGE);
    let package = Package {
        schema: local::load(app.path(), "local/still", Target::Linux).unwrap(),
        open: Box::new(|| Box::new(Still)),
    };
    let grants = SessionGrants::default();
    let folder = Some(data.path());
    let calls = Services::start(&plan, vec![package], grants, folder, Target::Linux).unwrap();
    let packed = api::providers::describe(app.path(), &plan, false, [0; 32]).unwrap();
    let mut images = packed.images;
    images.open_saved(&plan, folder.map(Into::into));
    assert!(images.folder.as_ref().unwrap().decoders.is_empty());

    let links = api::providers::links(&plan);
    let mut host = crate::Host::boot_product(plan, "/", calls, (), (320, 240), links).unwrap();
    let (wake, ready) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    let (send, events) = mpsc::channel();
    let mut cache = Cache::new(images, send);
    host.frame().unwrap();
    let mut seen: Option<(Arc<Decoded>, [u8; 3])> = None;
    for (name, color, told) in [
        ("red", [255, 0, 0], "loaded."),
        ("blue", [0, 0, 255], "loaded.loaded."),
        ("gone", [0, 0, 255], "loaded.loaded.failed."),
        ("link", [0, 0, 255], "loaded.loaded.failed.failed."),
    ] {
        if name != "red" {
            host.press(host.find(name).unwrap()).unwrap();
        }
        let source = format!("app:/data/modules/still/{name}.png");
        let rows = loop {
            host.settle().unwrap();
            host.frame().unwrap();
            let rows = host.engine.image_and_vector_rows().unwrap().0;
            if rows.first().is_some_and(|row| row.source == source) {
                break rows;
            }
            ready.recv_timeout(LIMIT).unwrap();
        };
        cache.resolve(&(), host.snapshot(), &rows, 16.);
        let Ok(Action::Image(url, serial, image)) = events.recv_timeout(LIMIT) else {
            panic!("{name} is not read")
        };
        cache.finish(url, serial, image);
        let (photos, _) = cache.resolve(&(), host.snapshot(), &rows, 16.);
        // A picture that cannot load leaves the last one in its place.
        let Some(Asset::Pixels(image)) = &photos[&rows[0].node].asset else {
            panic!("{name} shows no picture")
        };
        // The first drawing takes the pixels.
        let seen = match seen.take() {
            Some(old) if Arc::ptr_eq(&old.0, image) => seen.insert(old),
            _ => seen.insert((image.clone(), painted(image))),
        };
        assert_eq!(seen.1, color, "{name}");
        let outcomes = cache.outcomes(host.snapshot(), &rows, &HashMap::new(), 16.);
        deliver(&mut host.engine, outcomes).unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("told").as_deref(), Some(told), "{name}");
    }
}

#[test]
fn seeded_only_an_app_with_a_module_names_its_own_file() {
    let root = tempfile::tempdir().unwrap();
    let shows = "  view:\n    image \"app:/data/modules/still/red.png\"\n";
    let calls = "use take from \"local/still\"\ncomponent App:\n  \
                 resource shot = take(name=\"red\") as shape string else empty()\n";
    let plan = compile(root.path(), &format!("{calls}{shows}"));
    let images = api::providers::describe(root.path(), &plan, false, [0; 32]).unwrap();
    assert!(images.images.files.is_empty() && !images.images.remote());
    let cache = format!("{calls}{}", shows.replace("/data/", "/cache/"));
    let plan = compile(root.path(), &cache);
    assert!(api::providers::describe(root.path(), &plan, false, [0; 32]).is_err());
    let plan = compile(root.path(), &format!("component App:\n{shows}"));
    let refused = api::describe(root.path(), &plan, false).unwrap_err();
    assert!(
        refused.contains("app:/data/modules/still/red.png"),
        "{refused}"
    );
}

/// The address can come from a server. Without a module of its own the app shows no file for it,
/// also when it calls one of Exact's.
#[test]
fn seeded_only_an_app_with_a_module_opens_its_folder() {
    let folder = tempfile::tempdir().unwrap();
    let text = "component App:\n  view:\n    text \"No module\"\n";
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages");
    let copies = contract::compile_path(&packages.join("clipboard/tests/copy/app.contract"));
    let own = |page| compile(tempfile::tempdir().unwrap().path(), page);
    for (plan, opens) in [
        (own(PAGE), true),
        (own(text), false),
        (copies.unwrap(), false),
    ] {
        let mut images = api::Images::default();
        images.open_saved(&plan, Some(folder.path().into()));
        let cache = Cache::new(images, mpsc::channel().0);
        assert_eq!(cache.permits("app:/data/red.png"), opens);
        let mut images = api::Images::default();
        images.open_saved(&plan, None);
        let cache = Cache::new(images, mpsc::channel().0);
        assert!(!cache.permits("app:/data/red.png"));
    }
}

/// A saved picture can be larger than one from the web, in the page and beside the clock.
#[test]
fn seeded_a_saved_picture_above_4_megapixels_loads() {
    let folder = tempfile::tempdir().unwrap();
    let (w, h) = (2100, 2000);
    let mut encoder = png::Encoder::new(
        std::fs::File::create(folder.path().join("big.png")).unwrap(),
        w,
        h,
    );
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![90; (w * h) as usize])
        .unwrap();
    writer.finish().unwrap();
    let mut images = api::Images::default();
    images.folder = Some(Box::new(api::providers::Saved {
        reads: None,
        root: Some(folder.path().into()),
        decoders: Default::default(),
    }));
    let (send, events) = mpsc::channel();
    let mut cache = Cache::new(images, send);
    let tray = cfg!(feature = "tray").then(|| format!("{ICON}app:/data/big.png"));
    for key in [Some("app:/data/big.png".to_owned()), tray]
        .into_iter()
        .flatten()
    {
        cache.start(&(), &key, (w, h), &mut None);
        let Ok(Action::Image(url, serial, image)) = events.recv_timeout(LIMIT) else {
            panic!("{key:?} is not read")
        };
        cache.finish(url, serial, image);
        let State::Ready(Asset::Pixels(image)) = &cache.current[&key] else {
            panic!("{key:?} shows no picture")
        };
        assert_eq!((image.width, image.height), (w, h));
    }
}

/// A module's picture has enough pixels before the layout knows its box, and for a larger box.
#[test]
#[cfg(not(feature = "uniform"))]
fn a_module_decodes_again_only_for_a_larger_box() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().join("modules/still");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("auto"), b"DOT").unwrap();
    std::fs::write(dir.join("fixed"), b"DOT").unwrap();
    let (asked, targets) = mpsc::channel();
    let decoder: api::providers::Decoder = Arc::new(move |_, target| {
        asked.send(target).unwrap();
        // It fits the picture in the target, so one side stays shorter.
        let width = target.0.clamp(1, 4000);
        let height = width * 3 / 4;
        let rgba = vec![255; (width * height * 4) as usize];
        let raster = api::Raster {
            width,
            height,
            rgba,
        };
        Some(Ok((raster, (4000, 3000))))
    });
    let mut images = api::Images::default();
    images.folder = Some(Box::new(api::providers::Saved {
        reads: None,
        root: Some(folder.path().into()),
        decoders: [("still".into(), decoder)].into(),
    }));
    let (send, events) = mpsc::channel();
    let mut cache = Cache::new(images, send);
    let mut shown = |name: &str, boxes: &[(u32, u32)]| {
        let source = format!("app:/data/modules/still/{name}");
        cache.start(&(), &source, boxes[0], &mut None);
        for (w, h) in boxes {
            while cache.pending > 0 {
                let Ok(Action::Image(url, serial, image)) = events.recv_timeout(LIMIT) else {
                    panic!("no picture")
                };
                cache.finish(url, serial, image);
            }
            let Some(State::Ready(Asset::Pixels(image))) = cache.current.get(source.as_str())
            else {
                panic!("no pixels")
            };
            image.covers(0, (*w as i32, *h as i32));
            if let Ok(Action::Image(url, serial, image)) = events.try_recv() {
                cache.finish(url, serial, image);
                cache.start(&(), &source, (*w, *h), &mut None);
            }
        }
        targets.try_iter().collect::<Vec<_>>()
    };
    assert_eq!(
        shown("auto", &[(300, 0), (300, 225), (2500, 1875), (2500, 1875)]),
        [(2048, 2048), (2500, 1875)]
    );
    assert_eq!(
        shown("fixed", &[(100, 100), (100, 100), (900, 900), (900, 900)]),
        [(100, 100), (900, 900)]
    );
}

/// Answers a request with the bytes that the address ends in.
struct Web;
impl crate::Http for Web {
    fn image(&self, url: String, answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        let mut bytes = url.rsplit('/').next().unwrap().as_bytes().to_vec();
        if bytes == b"ONE-large" {
            bytes.resize((8 << 20) + 1, 0);
        }
        answer(Some(bytes));
        true
    }
}

/// The modules are asked in the order of their names, away from the thread that brings a picture.
/// A saved file asks its own module alone.
#[test]
fn modules_decode_pictures_of_every_source_and_only_their_own_files() {
    const HEIC: &[u8] = include_bytes!("../photos/quarters.heic");
    const WEB: &str = "https://photos.example/";
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/a.heic"), HEIC).unwrap();
    let web = [
        "ONE-red",
        "TWO-blue",
        "BOTH",
        "NONE",
        "ONE-torn",
        "ONE-large",
    ];
    let web = web.map(|name| format!("{WEB}{name}"));
    let page = web.iter().map(|url| format!("      image \"{url}\"\n"));
    let page = page.collect::<String>();
    let page =
        format!("component App:\n  view:\n    column:\n      image \"assets/a.heic\"\n{page}");
    let plan = contract::compile(&page).unwrap();
    let mut images = api::describe(root.path(), &plan, false).unwrap().images;

    let large = [b"ONE".as_slice(), &[0; 8 << 20]].concat();
    for (file, bytes) in [
        ("one/a", b"ONE-green".as_slice()),
        ("two/a", b"ONE-green"),
        ("one/large", &large),
    ] {
        let file = root.path().join("modules").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    let (asked, calls) = mpsc::channel();
    let caller = thread::current().id();
    let module = |name: &'static str, prefix: &'static [u8], color: [u8; 3]| {
        let asked = asked.clone();
        let decoder: api::providers::Decoder = Arc::new(move |file, _| {
            assert_ne!(thread::current().id(), caller);
            asked.send(name).unwrap();
            if !file.starts_with(prefix) && file != b"BOTH" {
                return None;
            }
            if file.ends_with(b"torn") {
                return Some(Err("the rows end early".into()));
            }
            let [r, g, b] = match file {
                b"ONE-red" => [255, 0, 0],
                b"ONE-green" => [0, 255, 0],
                _ => color,
            };
            let raster = api::Raster {
                width: 2,
                height: 2,
                rgba: [r, g, b, 255].repeat(4),
            };
            Some(Ok((raster, (2, 2))))
        });
        (name.to_owned(), decoder)
    };
    images.folder = Some(Box::new(api::providers::Saved {
        reads: None,
        root: Some(root.path().into()),
        decoders: [
            module("two", b"TWO", [0, 0, 255]),
            module("one", b"ONE", [255, 255, 0]),
            module("zoo", &HEIC[..12], [255, 0, 255]),
        ]
        .into(),
    }));
    let (send, events) = mpsc::channel();
    let codec = heif::Codec::decoding(|_, _| Err("no codec".into()));
    let mut cache = Cache::with_codec(images, send, codec);
    #[cfg(feature = "commands")]
    for (name, bytes) in [("0", b"TWO-picked".as_slice()), ("1", &large)] {
        let preview = forms::files::tests::picked("photo", bytes);
        let source = format!("app:/tmp/picked/test/{name}");
        cache.imports.previews.insert(source, preview);
    }
    let mut show = |source: &str, asks: &[&str], shown: Result<[u8; 3], &str>| {
        cache.start(&Web, source, (2, 2), &mut None);
        let Ok(Action::Image(url, serial, image)) = events.recv_timeout(LIMIT) else {
            panic!("{source} is not read")
        };
        cache.finish(url, serial, image);
        let got = match &cache.current[source] {
            State::Ready(Asset::Pixels(image)) => Ok(painted(image)),
            State::Failed(error) | State::Undecoded(error) => Err(error.clone()),
            _ => panic!("{source} is not there"),
        };
        match (&got, shown) {
            (Err(error), Err(reason)) => assert!(error.contains(reason), "{source}: {error}"),
            _ => assert_eq!(got, shown.map_err(String::from), "{source}"),
        }
        assert_eq!(calls.try_iter().collect::<Vec<_>>(), asks, "{source}");
    };
    show(&web[0], &["one"], Ok([255, 0, 0]));
    show(&web[1], &["one", "two"], Ok([0, 0, 255]));
    show(&web[2], &["one"], Ok([255, 255, 0]));
    let (unknown, large) = match cfg!(feature = "uniform") {
        true => (
            Err("could not be determined"),
            Err("could not be determined"),
        ),
        false => (Err("expected a complete PNG"), Err("8 MiB")),
    };
    show(&web[3], &["one", "two", "zoo"], unknown);
    show(&web[4], &["one"], Err("the rows end early"));
    show(&web[5], &[], large);
    show("assets/a.heic", &["one", "two", "zoo"], Ok([255, 0, 255]));
    show("app:/data/modules/one/a", &["one"], Ok([0, 255, 0]));
    show("app:/data/modules/one/large", &["one"], Ok([255, 255, 0]));
    show("app:/data/modules/two/a", &["two"], unknown);
    #[cfg(feature = "commands")]
    {
        show("app:/tmp/picked/test/0", &["one", "two"], Ok([0, 0, 255]));
        show("app:/tmp/picked/test/1", &[], large);
    }
}

#[test]
#[cfg(not(feature = "uniform"))]
#[cfg(feature = "app-code")]
#[ignore = "builds the app's provider library with Cargo"]
fn a_module_decodes_its_still_once_for_two_images() {
    use std::fs;
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    use crate::app_code::{AppCode, AppIdentity};
    let module = root.join("modules/still");
    fs::create_dir_all(&module).unwrap();
    fs::write(module.join("app.rs"),r#"
use exact_types::TakeOptions;
#[derive(Default)]
struct Provider;
exact_app::export!(Provider: take; decodeImage);
impl Provider {
    async fn take(&self, args: TakeOptions) -> Result<String,exact_app::Error> {
        Ok(format!("app:/data/modules/still/{}", args.name))
    }
}
#[allow(non_snake_case)]
fn decodeImage(file:&[u8],width:f64,height:f64)->Vec<u8>{
    let Some(kind)=file.strip_prefix(b"DOT") else {return Vec::new()};
    if kind == b"panic" { panic!("bad file") }
    if kind == b"torn" { return [0u32.to_le_bytes().as_slice(),b"the rows end early"].concat() }
    let width = (width as u32).clamp(1, 4000);
    let height = (height as u32).clamp(1, 3000);
    let mut bytes: Vec<_> = [4000,3000,width,height].into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.extend([0,0,255,255].repeat((width * height) as usize));
    if kind == b"short" { bytes.pop(); }
    bytes
}
"#).unwrap();
    let page = PAGE.replace(
        "width=8 height=8",
        "width=100 height=100\n        image shot alt=\"Copy\" width=100 height=100",
    ).replace("      if shot", "      button \"Leave\" press=show(\"left\") testId=\"leave\"\n      if name != \"left\" && shot");
    let plan = compile(root, &page);
    use std::path::Path;
    let plans = contract::app_code_plans(root, Some(&plan), Some("linux")).unwrap();
    let lib = root.join("calls.so");
    let manifest = serde_json::from_slice(&fs::read(root.join("app.json")).unwrap()).unwrap();
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    exact_library_build::build_shared(
        root,
        &sdk,
        &root.join("target"),
        exact_library_build::Host::Linux,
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
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("modules/still");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("red"), still([255, 0, 0])).unwrap();
    fs::write(dir.join("blue"), b"DOT").unwrap();
    fs::write(dir.join("gone"), b"DOTshort").unwrap();
    fs::write(dir.join("link"), b"DOTpanic").unwrap();
    assert!(open(&root.join("missing.so"), None).is_err());
    assert!(open(&lib, Some([0; 32])).is_err());
    let start = |folder: Option<&std::path::Path>| {
        let calls = open(&lib, None).unwrap();
        let mut inputs = api::Images::default();
        inputs.open_saved(&plan, folder.map(Into::into));
        calls.add_decoders(&mut inputs.folder.as_mut().unwrap().decoders);
        (calls, inputs)
    };
    let (_calls, inputs) = start(None);
    let decoder = &inputs.folder.as_ref().unwrap().decoders["still"];
    assert!(decoder(b"DOT", (1, 1)).unwrap().is_ok());
    let (calls, mut inputs) = start(Some(data.path()));
    let files = inputs.folder.as_mut().unwrap();
    let decoder = files.decoders.get_mut("still").unwrap();
    // A picture from the web can need the module before the page calls it.
    assert!(decoder(b"DOT", (1, 1)).is_some_and(|picture| picture.is_ok()));
    let original = decoder.clone();
    let (asked, requests) = mpsc::channel();
    *decoder = Arc::new(move |bytes, cover| {
        asked.send((bytes.to_vec(), cover)).unwrap();
        original(bytes, cover)
    });
    let links = api::providers::links(&plan);
    let mut host = crate::Host::boot_product(plan, "/", calls, (), (320, 480), links).unwrap();
    let (wake, ready) = mpsc::channel();
    host.wake_with(Box::new(move || {
        let _ = wake.send(());
    }));
    let (send, events) = mpsc::channel();
    let mut cache = Cache::new(inputs, send);
    host.frame().unwrap();
    let mut last = Weak::new();
    for (name, told) in [
        ("red", "loaded."),
        ("blue", "loaded.loaded."),
        ("gone", "loaded.loaded.failed."),
        ("link", "loaded.loaded.failed.failed."),
    ] {
        if name != "red" {
            host.press(host.find(name).unwrap()).unwrap();
        }
        let rows = loop {
            host.settle().unwrap();
            host.frame().unwrap();
            let rows = host.engine.image_and_vector_rows().unwrap().0;
            if rows.len() == 2 && rows.iter().all(|r| r.source.ends_with(name)) {
                break rows;
            }
            ready.recv_timeout(LIMIT).unwrap();
        };
        cache.resolve(&(), host.snapshot(), &rows, 16.);
        assert_eq!(cache.pending, 1);
        let Ok(Action::Image(url, serial, image)) = events.recv_timeout(LIMIT) else {
            panic!("no picture")
        };
        cache.finish(url, serial, image);
        let (photos, _) = cache.resolve(&(), host.snapshot(), &rows, 16.);
        let pixels = |i: usize| {
            let Some(Asset::Pixels(image)) = &photos[&rows[i].node].asset else {
                panic!("no pixels")
            };
            image.clone()
        };
        let image = pixels(0);
        assert!(Arc::ptr_eq(&image, &pixels(1)));
        if name == "blue" {
            assert_eq!((image.width, image.height, image.bytes), (100, 100, 40000));
            assert_eq!(image.natural, (4000, 3000));
            assert_eq!(painted(&image), [0, 0, 255]);
            last = Arc::downgrade(&image);
        }
        let outcomes = cache.outcomes(host.snapshot(), &rows, &HashMap::new(), 16.);
        deliver(&mut host.engine, outcomes).unwrap();
        host.settle().unwrap();
        host.frame().unwrap();
        assert_eq!(host.text("told").as_deref(), Some(told));
    }
    assert_eq!(
        requests.try_iter().collect::<Vec<_>>(),
        [b"DOT".as_slice(), b"DOTshort", b"DOTpanic"].map(|file| (file.to_vec(), (100, 100)))
    );
    let decoder = &cache.opening.inputs.folder.as_ref().unwrap().decoders["still"];
    let refused = decoder(b"DOTtorn", (1, 1)).unwrap().err();
    assert_eq!(refused.as_deref(), Some("the rows end early"));
    assert!(decoder(b"GIF", (1, 1)).is_none());
    host.press(host.find("leave").unwrap()).unwrap();
    host.settle().unwrap();
    host.frame().unwrap();
    let rows = host.engine.image_and_vector_rows().unwrap().0;
    assert!(rows.is_empty());
    cache.resolve(&(), host.snapshot(), &rows, 16.);
    assert!(last.upgrade().is_none());
}
