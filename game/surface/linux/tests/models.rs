//! Models in the places of an app's own game, through the C interface that a window calls.
#![cfg(target_os = "linux")]
use exact_game_animated_preview as preview;
use exact_game_bake::{bake_spec, BakeSpec, RendererKind, TargetKind};
use exact_game_host::ViewFacts;
use exact_linux_surface::ffi::{self, Host, Row, Session};
use exact_linux_surface::games::Game;
use std::ffi::c_void;

#[path = "../../../asset-bake/tests/models/mod.rs"]
mod files;

const PERIOD: u64 = 16_666_667;
const SIZE: [u32; 2] = [96, 64];

fn convert(glb: &[u8]) -> Vec<u8> {
    let model = exact_game_glb::convert(glb, "triangle.glb", 60, &Default::default());
    model.unwrap().bundle().unwrap()
}

fn game(places: bool) -> Game {
    Game {
        hosted: preview::hosted_world,
        hosted_with_assets: Some(preview::hosted_world_with_assets),
        assets: None,
        places: places.then_some(preview::places),
    }
}

extern "C" fn nothing(_: *mut c_void) {}

struct Window {
    session: *mut Session,
    at: u64,
    picture: Vec<u8>,
}
// SAFETY, for each call below: The session is open on this thread, and what a call lends lives
// until it returns.
impl Window {
    fn open(name: &str) -> Self {
        let spec = BakeSpec {
            name: "animated-preview",
            renderer: RendererKind::ForPost,
            producers: preview::producers,
            make_world: |caps, eager| preview::hosted(caps, eager, None).map(|(world, _)| world),
            view: ViewFacts {
                points: [272.0; 2],
                scale: 1.0,
                safe: [0.0; 4],
            },
            frames: 8,
            period_ns: PERIOD,
            probes: &[],
            compute_shaders: None,
            render_shaders: None,
        };
        let shaders = bake_spec(&spec, TargetKind::Vulkan).unwrap().bundle;
        let shaders: &[u8] = Vec::leak(shaders);
        // SAFETY: They were just baked.
        let rows = Vec::leak(vec![
            unsafe { Row::game("stage", game(true), shaders) },
            unsafe { Row::game("bare", game(false), shaders) },
        ]);
        let host = Host {
            context: std::ptr::null_mut(),
            signal: nothing,
            release: nothing,
        };
        let session = unsafe { ffi::open(rows, name.as_ptr(), name.len(), host) };
        let mut window = Self {
            session,
            at: 0,
            picture: Vec::new(),
        };
        window.show(true);
        window
    }
    fn show(&mut self, shown: bool) {
        unsafe { ffi::exact_linux_surface_state_v1(self.session, self.at, 2 + u8::from(shown)) };
    }
    fn pass(&mut self, at: u64, kind: u8, bytes: &[u8]) {
        let (ptr, len) = (bytes.as_ptr(), bytes.len());
        unsafe { ffi::exact_linux_surface_pass_v1(self.session, at, kind, ptr, len) };
    }
    fn change(&mut self, request: u64, place: &str, bundle: Option<&[u8]>) {
        self.pass(request, 6, place.as_bytes());
        match bundle {
            Some(bundle) => self.pass(request, 7, bundle),
            None => self.pass(request, 8, &[]),
        }
    }
    fn frame(&mut self) -> u64 {
        self.at += PERIOD;
        let mut rgba = std::ptr::null();
        let [w, h] = SIZE;
        let again = unsafe {
            ffi::exact_linux_surface_frame_v1(self.session, w, h, 1.0, self.at, PERIOD, &mut rgba)
        };
        if !rgba.is_null() {
            let picture = unsafe { std::slice::from_raw_parts(rgba, (w * h * 4) as usize) };
            self.picture = picture.to_vec();
        }
        again
    }
    fn take(&mut self, kind: u8) -> Option<String> {
        let (mut ptr, mut len) = (std::ptr::null(), 0);
        let found =
            unsafe { ffi::exact_linux_surface_take_v1(self.session, kind, &mut ptr, &mut len) };
        found.then(|| {
            let text = unsafe { std::slice::from_raw_parts(ptr, len) };
            String::from_utf8(text.to_vec()).unwrap()
        })
    }
    /// Draws while the game asks for it, and takes the answer of the last frame.
    fn answer(&mut self) -> String {
        for _ in 0..240 {
            let again = self.frame();
            if let Some(answer) = self.take(6) {
                return answer;
            }
            assert_eq!(self.take(3), None);
            assert_eq!(again, 1, "the game rests before its answer");
        }
        panic!("no answer in 240 frames");
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe { ffi::exact_linux_surface_close_v1(self.session) };
    }
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_page_fills_empties_and_fills_a_place_again() {
    let mut window = Window::open("stage");
    window.change(1, "stage", None);
    assert_eq!(window.answer(), "1 emptied");
    let empty = window.picture.clone();

    let moving = convert(&files::moving_triangle(files::THREE));
    window.change(2, "stage", Some(&moving));
    let clips: String = files::THREE
        .iter()
        .map(|(name, seconds)| format!(" {seconds} {} {name}", name.len()))
        .collect();
    assert_eq!(window.answer(), format!("2 loaded{clips}"));
    let shown = window.picture.clone();
    assert!(shown != empty);

    // A refusal keeps the picture.
    window.change(3, "stage", Some(&moving[..40]));
    assert!(window.answer().starts_with("3 failed "));
    window.change(4, "attic", Some(&moving));
    let why = window.answer();
    assert!(why.contains("reserves no place"), "{why}");
    assert!(window.picture == shown);

    // Requests that come together are answered in their order, one picture each.
    let still = convert(&files::triangle("", ""));
    window.change(5, "stage", None);
    window.change(6, "stage", Some(&still));
    assert_eq!(window.answer(), "5 emptied");
    assert!(window.picture == empty);
    assert_eq!(window.answer(), "6 loaded");
    assert!(window.picture != empty);

    // A hidden game rests, and goes on when it shows.
    window.show(false);
    window.change(7, "stage", None);
    assert_ne!(window.frame(), 1);
    assert_eq!(window.take(6), None);
    window.show(true);
    assert_eq!(window.answer(), "7 emptied");
    assert!(window.picture == empty);
}

#[test]
#[ignore = "requires SPIRV-Tools 2025.1 and a Vulkan device"]
fn a_game_without_places_says_so() {
    let mut window = Window::open("bare");
    window.change(1, "stage", None);
    let why = window.answer();
    assert!(
        why.starts_with("1 failed The game has no places for models."),
        "{why}"
    );
    window.frame();
    assert_eq!(window.take(3), None);
}
