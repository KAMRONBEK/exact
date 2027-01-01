//! The upload worker reaches the mounted preview through its Apple session.
use exact_apple_world::{AppleWindow, RenderedWorld, Sides, WorldRow, WorldSession};
use exact_game_3d::{LateModels, ModelAssets, Solids};
use exact_game_asset::{catalogue, Shelf};
use exact_game_core::{data, Identity, ViewId};
#[path = "../../../game/asset-bake/tests/models/mod.rs"]
mod files;
#[path = "support/triangle.rs"]
mod triangle;
use exact_game_host::ViewFacts;
use exact_game_hosted::HostedWorld;
use exact_game_model_preview::{Args, Preview, STAGE};
use exact_game_post::Post;
use exact_game_session::{Origin, Session};
use std::sync::Arc;
use std::time::Duration;
use triangle::bundle;

fn preview_row() -> WorldRow {
    WorldRow {
        surface: "preview",
        saves: false,
        make: |_, kept, at, sides| {
            let mut session = Session::new(0, 1);
            session
                .make(|| {
                    Ok(Origin::of::<Preview>(
                        Identity::default(),
                        data::encode(&Args {}),
                        1,
                        |renderer| {
                            renderer.add(Post::builtins().lit());
                            renderer.light(ViewId(0));
                        },
                    ))
                })
                .unwrap();
            let uploads = session
                .reserve(|renderer| {
                    let assets =
                        ModelAssets::new(Shelf::default(), &catalogue::write(0, [0; 2], &[], &[]))?
                            .reserve(LateModels {
                                places: vec![STAGE, exact_game_asset::Model::named("other")],
                                colour_layers: [1, 0, 0, 0],
                                data_layers: [1, 0, 0, 0],
                                vertices: 3,
                                triangles: 1,
                                parts: 1,
                                ..LateModels::default()
                            })?;
                    let mut solids = Solids::new();
                    solids.models(assets.clone());
                    renderer.add(solids);
                    Ok(assets)
                })
                .unwrap();
            let mut world = HostedWorld::new(session, None)?;
            sides.install_models(&mut world, uploads)?;
            RenderedWorld::from_hosted(world, sides, kept, at)
        },
    }
}

#[test]
fn mounted_preview_waits_for_picture_receipts_and_returns_the_place() {
    let row = preview_row();
    let (wake, events) = std::sync::mpsc::channel();
    let sides = Sides::new(Arc::new(move || {
        let _ = wake.send(());
    }));
    let preview = WorldSession::start_row_with(
        &row,
        AppleWindow::Headless,
        ViewFacts {
            points: [96., 64.],
            scale: 1.,
            safe: [0.; 4],
        },
        sides,
        None,
    )
    .unwrap();
    let timeout = Duration::from_secs(10);
    while !preview.ready() {
        assert!(!preview.ended(), "{:?}", preview.refusal());
        events.recv_timeout(timeout).unwrap();
    }
    let models = preview.models().unwrap();
    let triangle = bundle(false);
    let large = bundle(true);
    let load = |place, bytes: &[u8]| {
        models
            .read_model(place, bytes, bytes.len())
            .unwrap()
            .recv_timeout(timeout)
            .unwrap()
    };
    let before = preview.frame_count();
    assert_eq!(load("stage", &triangle), Ok(true));
    // The headless display accepts pictures without a presentation time.
    assert!(preview.frame_count() >= before + 4);
    let mut stream = triangle.as_slice();
    assert!(models.read_model("stage", &mut stream, 8).is_err());
    assert_eq!(stream.len(), triangle.len() - 9);
    struct Offline;
    impl std::io::Read for Offline {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("offline"))
        }
    }
    let broken = std::io::Read::chain(&triangle[..8], Offline);
    let why = models.read_model("stage", broken, 8).unwrap_err().0;
    assert!(why.contains("offline") && why.contains("retry"), "{why}");
    assert!(load("stage", &[0]).unwrap_err().starts_with("E0533:"));
    assert!(load("stage", &large).unwrap_err().starts_with("E0532:"));
    // The sole texture layer stays occupied through every refusal.
    let full = load("other", &triangle).unwrap_err();
    assert!(
        full.starts_with("E0532:") && full.contains("layers"),
        "{full}"
    );
    assert_eq!(
        models
            .unload_model("stage")
            .unwrap()
            .recv_timeout(timeout)
            .unwrap(),
        Ok(false)
    );
    assert_eq!(load("other", &triangle), Ok(true));
    assert!(preview.pictures() > 0);
    drop(preview);
    assert!(models.unload_model("stage").is_err());
}

#[test]
fn canvas_worker_owns_each_stream_and_answer() {
    use exact_apple_world::ffi::{models::*, *};
    use std::sync::mpsc::Sender;
    extern "C" fn wake(context: usize) {
        let events = unsafe { &*(context as *const Sender<()>) };
        let _ = events.send(());
    }
    extern "C" fn release(context: usize) {
        drop(unsafe { Box::from_raw(context as *mut Sender<()>) });
    }
    extern "C" fn answer(context: usize, shown: bool, error: *const u8, len: usize) {
        let results = unsafe { &mut *(context as *mut Vec<Result<bool, String>>) };
        results.push(if error.is_null() {
            Ok(shown)
        } else {
            let bytes = unsafe { std::slice::from_raw_parts(error, len) };
            Err(String::from_utf8(bytes.to_vec()).unwrap())
        });
    }
    #[derive(Default)]
    struct List {
        clips: Vec<(String, f64)>,
        answers: Vec<Result<bool, String>>,
    }
    extern "C" fn clip(context: usize, name: *const u8, len: usize, seconds: f64) {
        let list = unsafe { &mut *(context as *mut List) };
        let name = unsafe { std::slice::from_raw_parts(name, len) };
        list.clips
            .push((String::from_utf8(name.to_vec()).unwrap(), seconds));
    }
    extern "C" fn listed(context: usize, shown: bool, error: *const u8, len: usize) {
        let list = unsafe { &mut *(context as *mut List) };
        answer(&mut list.answers as *mut _ as usize, shown, error, len);
    }
    let (signal, events) = std::sync::mpsc::channel::<()>();
    let triangle = bundle(false);
    // The mount owns signal until release. Each finish borrows results synchronously.
    unsafe {
        let canvas = mount_in(
            &[WorldRow {
                surface: "preview",
                saves: false,
                make: exact_game_animated_preview::apple_world,
            }],
            Some("preview"),
            None,
            std::ptr::null_mut(),
            [96, 64],
            1.,
            Box::into_raw(Box::new(signal)) as usize,
            Some(wake),
            Some(release),
        );
        let begin = |limit| exact_world_model_begin(canvas, b"stage".as_ptr(), 5, limit);
        let first = loop {
            let request = begin(triangle.len());
            if !request.is_null() {
                break request;
            }
            assert!(!exact_world_ended(canvas));
            events.recv_timeout(Duration::from_secs(10)).unwrap();
        };
        let begin = |limit| {
            let request = begin(limit);
            assert!(!request.is_null());
            request
        };
        let mut results: Vec<Result<bool, String>> = vec![];
        let context = &mut results as *mut _ as usize;
        assert!(exact_world_model_append(first, triangle.as_ptr(), 8));
        let second = begin(triangle.len());
        exact_world_model_cancel(first);
        for chunk in triangle.chunks(4096) {
            assert!(exact_world_model_append(
                second,
                chunk.as_ptr(),
                chunk.len()
            ));
        }
        exact_world_model_finish(second, true, context, answer);
        let raw = triangle::glb(false);
        let upload = begin(raw.len());
        for chunk in raw.chunks(3) {
            assert!(exact_world_model_append(
                upload,
                chunk.as_ptr(),
                chunk.len()
            ));
        }
        exact_world_model_finish(upload, true, context, answer);
        let change = |bytes: Option<Vec<u8>>| {
            let mut list = List::default();
            let request = begin(bytes.as_ref().map_or(0, Vec::len));
            if let Some(bytes) = &bytes {
                assert!(exact_world_model_append(
                    request,
                    bytes.as_ptr(),
                    bytes.len()
                ));
            }
            exact_world_model_finish_with_clips(
                request,
                bytes.is_some(),
                &mut list as *mut _ as usize,
                clip,
                listed,
            );
            assert_eq!(list.answers.len(), 1);
            (list.answers.pop().unwrap(), list.clips)
        };
        let moving = change(Some(files::moving_triangle(files::THREE)));
        assert_eq!(
            moving,
            (
                Ok(true),
                vec![
                    ("Left".into(), 0.5),
                    ("Look up ↑".into(), 1.25),
                    ("Right".into(), 2.)
                ]
            )
        );
        let (failed, clips) = change(Some(vec![0]));
        assert!(failed.unwrap_err().starts_with("E0533:") && clips.is_empty());
        assert_eq!(
            change(Some(files::moving_triangle(&[("Down", 3.)]))),
            (Ok(true), vec![("Down".into(), 3.)])
        );
        assert_eq!(change(Some(raw)), (Ok(true), vec![]));
        assert_eq!(change(None), (Ok(false), vec![]));
        let bad = begin(8);
        assert!(exact_world_model_append(bad, triangle.as_ptr(), 8));
        exact_world_model_finish(bad, true, context, answer);
        let over = begin(8);
        assert!(exact_world_model_append(over, triangle.as_ptr(), 8));
        assert!(!exact_world_model_append(over, triangle.as_ptr(), 1));
        exact_world_model_finish(over, true, context, answer);
        exact_world_model_finish(begin(0), false, context, answer);
        let stale = begin(0);
        exact_world_close(canvas);
        exact_world_model_finish(stale, false, context, answer);
        let [bundle, glb, bad, over, clear, stale] = results.as_slice() else {
            panic!("expected one answer per submission: {results:?}");
        };
        assert_eq!(bundle, &Ok(true));
        assert_eq!(glb, &Ok(true));
        assert!(bad.as_ref().unwrap_err().starts_with("E0533:"));
        assert!(over.as_ref().unwrap_err().contains("8 bytes"));
        assert_eq!(clear, &Ok(false));
        assert!(stale.as_ref().unwrap_err().contains("closed"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn swift_canvas_replaces_bounds_and_cancels_downloads() {
    use std::process::Command;
    let exe = std::env::temp_dir().join(format!("world-models-{}", std::process::id()));
    let bridge = Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "swiftc",
            "-typecheck",
            "-import-objc-header",
            "include/exact_world_models.h",
            "swift/WorldModels.swift",
        ])
        .status()
        .unwrap();
    assert!(bridge.success());
    let build = Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "swiftc",
            "-parse-as-library",
            "-enable-actor-data-race-checks",
            "-swift-version",
            "5",
            "swift/WorldModels.swift",
            "swift/ModelCanvas.swift",
            "tests/swift/ModelCanvasTests.swift",
            "tests/swift/WorldModelsTests.swift",
            "-o",
        ])
        .arg(&exe)
        .status()
        .unwrap();
    let result = if build.success() {
        Command::new(&exe).status()
    } else {
        Ok(build)
    };
    if exe.try_exists().unwrap() {
        std::fs::remove_file(exe).unwrap();
    }
    assert!(result.unwrap().success());
}
