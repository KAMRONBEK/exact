use exact_game_2d::{Atlas, Sprite, Sprites};
use exact_game_core::math::{Pose, Vec2};
use exact_game_core::*;
use exact_game_render_core::{
    Changes, Pass, Producer, Records, Registrar, Reported, Role, ViewMath,
};
use exact_game_web::{Adding, Capabilities, Renderer, Session, WebGame};

struct Sheet;
impl Game for Sheet {
    type Args = u32;
    fn registration() -> Registration {
        Registration::new()
            .list(exact_game_2d::list())
            .list(exact_game_render_core::list())
    }
    fn setup(_: &mut World, _: &u32) {}
    fn tick(_: &mut World, _: &Input, _: &u32) {}
    fn view(_: &Read, view: &mut ViewTick) {
        view.camera(Camera::new(Pose::IDENTITY, Lens::orthographic(3.0)));
        view.instance("sheet")
            .look(Sprite::cell(0, Vec2::new(3., 3.)));
    }
}
impl WebGame for Sheet {
    fn producers(renderer: &mut Renderer) {
        assert_eq!(renderer.shaders().len(), 1, "sheet must register first");
    }
    fn identity() -> Identity {
        Identity {
            logic: 1,
            content: 0,
        }
    }
}

struct Masked {
    sprites: Sprites,
    hits: u16,
}
impl Producer for Masked {
    fn register(&mut self, r: &mut Registrar<'_>) {
        self.sprites.register(r);
    }
    fn sync(&mut self, changes: &Changes<'_>, out: &mut Records<'_>) {
        self.sprites.sync(changes, out);
    }
    fn draw(&self, role: Role, pass: &mut Pass<'_>) {
        assert_eq!(self.hits, 1 << 4, "only the centre accepts hits");
        self.sprites.draw(role, pass);
    }
    fn report(&self, view: &ViewMath, out: &mut Reported<'_>) {
        self.sprites.report(view, out);
    }
}
fn prepare(r: &mut Adding<'_>, rgba: Vec<u8>) -> Result<(), &'static str> {
    if rgba.len() != 36 {
        return Err("supply a 3 by 3 RGBA sheet");
    }
    assert_eq!(r.capabilities(), Capabilities::TEXTURE_COMPRESSION_BC);
    r.add(Masked::from_rgba(rgba));
    Ok(())
}
impl Masked {
    fn from_rgba(rgba: Vec<u8>) -> Self {
        let mut hits = 0;
        let (pixels, _) = rgba.as_chunks::<4>();
        for (i, &[_, _, _, alpha]) in pixels.iter().enumerate() {
            hits |= u16::from(alpha != 0) << i;
        }
        Self {
            sprites: Sprites::new(Atlas::new([3, 3], [1, 1], rgba)),
            hits,
        }
    }
}
exact_game_web::export!(Sheet, presentation = prepare);

fn start(s: &mut Session) -> u32 {
    s.bytes = data::encode(&3u32);
    s.bytes.extend(7u64.to_le_bytes());
    make(s)
}

#[test]
fn the_first_frame_uses_this_sessions_sheet_and_the_world_never_sees_it() {
    let mut sessions = [Session::new(1, 0), Session::new(1, 0)];
    let sheets = [[17, 40, 5, 255], [65, 33, 92, 255]].map(|centre| {
        let mut rgba = vec![0; 36];
        rgba[16..20].copy_from_slice(&centre);
        rgba
    });
    for (s, sheet) in sessions.iter_mut().zip(&sheets) {
        set_capabilities(s, Capabilities::TEXTURE_COMPRESSION_BC.0);
        s.bytes = sheet.clone();
        assert_eq!(presentation(s), 0);
    }
    for (s, sheet) in sessions.iter_mut().zip(&sheets).rev() {
        assert_eq!(start(s), 0, "{}", s.message);
        assert_eq!(attach(s, 0, 30., 30., 1.), 0);
        assert_eq!(frame(s, 0, 1.), 0, "{}", s.message);
        assert!(s.output.windows(sheet.len()).any(|window| window == sheet));
        assert_eq!(presentation(s), 1);
        assert_eq!(save(s), 0);
    }
    assert_eq!(sessions[0].output, sessions[1].output);
    for s in &mut sessions {
        assert_eq!(hash(s), 0);
    }
    assert_eq!(sessions[0].output, sessions[1].output);
}

#[test]
fn missing_truncated_and_reused_sheets_refuse_before_registration() {
    let mut s = Session::new(1, 0);
    assert_eq!(start(&mut s), 1);
    assert!(s.message.contains("presentation"), "{}", s.message);
    s.bytes = vec![1; 35];
    assert_eq!(presentation(&mut s), 0);
    s.bytes = vec![2; 36];
    assert_eq!(presentation(&mut s), 1);
    assert_eq!(start(&mut s), 1);
    assert!(s.message.contains("3 by 3"), "{}", s.message);
    assert_eq!(start(&mut s), 1);
    assert!(s.message.contains("presentation"), "{}", s.message);
    assert!(s.world().is_none());
}

#[test]
fn a_hit_in_the_border_is_observed_on_the_first_draw() {
    let mut s = Session::new(1, 0);
    set_capabilities(&mut s, Capabilities::TEXTURE_COMPRESSION_BC.0);
    s.bytes = vec![0; 36];
    s.bytes[19] = 255;
    s.bytes[3] = 255;
    assert_eq!(presentation(&mut s), 0);
    assert_eq!(start(&mut s), 0);
    assert_eq!(attach(&mut s, 0, 30., 30., 1.), 0);
    assert_eq!(frame(&mut s, 0, 1.), 2);
    assert!(s.message.contains("only the centre"), "{}", s.message);
}

#[test]
fn a_new_generation_prepares_its_own_sheet_before_adoption() {
    let mut old = Session::new(1, 0);
    set_capabilities(&mut old, Capabilities::TEXTURE_COMPRESSION_BC.0);
    old.bytes = vec![0; 36];
    assert_eq!(presentation(&mut old), 0);
    assert_eq!(start(&mut old), 0);
    assert_eq!(old.save_with_content(), 0);
    let args = data::encode(&3u32);
    let mut blob = (args.len() as u32).to_le_bytes().to_vec();
    blob.extend(args);
    blob.extend(7u64.to_le_bytes());
    blob.extend(old.output);
    let mut next = Session::new(2, 0);
    set_capabilities(&mut next, Capabilities::TEXTURE_COMPRESSION_BC.0);
    let adopt = |s: &mut Session| {
        s.bytes = blob.clone();
        s.adopt_staged_inner::<Sheet>(0, exact_game_web::Origin::of::<Sheet>, Some(prepare))
    };
    for bad in [vec![0; 3], u32::MAX.to_le_bytes().to_vec(), vec![0; 11]] {
        next.bytes = bad;
        assert_eq!(next.adopt_staged::<Sheet>(0), 1);
        assert_eq!(next.code, "E0198");
    }
    assert_eq!(adopt(&mut next), 1);
    assert!(next.message.contains("presentation"));
    next.bytes = vec![0; 36];
    next.bytes[19] = 255;
    assert_eq!(presentation(&mut next), 0);
    assert_eq!(adopt(&mut next), 0, "{}", next.message);
    assert_eq!(attach(&mut next, 0, 30., 30., 1.), 0);
    assert_eq!(frame(&mut next, 0, 1.), 0, "{}", next.message);
}

#[test]
fn unshelved_generated_rows_replay_before_the_web_draw_hook() {
    use exact_gpu_device::{decode, Command};

    struct Masks;
    impl Producer for Masks {
        fn register(&mut self, r: &mut Registrar<'_>) {
            r.name("masks");
            r.shader("@vertex fn vertex() -> @builtin(position) vec4f { return vec4f(0.0); }");
            r.pipeline(exact_game_render_core::Pipeline::new(
                Role::DepthOnly,
                "vertex",
                &[],
            ));
            r.texture(1, [1, 1], b"rgba");
            r.texture_rows(2, [1024, 512], |y, row| {
                assert_eq!(row.len(), 4096);
                row.fill((y / 3) as u8);
            });
        }
        fn sync(&mut self, _: &Changes<'_>, _: &mut Records<'_>) {}
        fn draw(&self, _: Role, _: &mut Pass<'_>) {}
        fn report(&self, _: &ViewMath, _: &mut Reported<'_>) {}
    }
    let origin = || {
        Ok(exact_game_web::Origin::of::<Sheet>(
            Sheet::identity(),
            data::encode(&3u32),
            7,
            |r| {
                r.add(Masks);
                r.add(Sprites::new(Atlas::flat(1, 1, &[[255; 4]])));
            },
        ))
    };
    let mut s = Session::new(1, 0);
    s.shared().make(origin).unwrap();
    assert_eq!(attach(&mut s, 0, 30., 30., 1.), 0);
    assert_ne!(frame(&mut s, 1, 1.), 0);
    assert_ne!(frame(&mut s, 0, f32::NAN), 0);
    for generation in [1, 2, 3] {
        if generation == 2 {
            assert_eq!(rebuild(&mut s, 2), 0);
        } else if generation == 3 {
            let save = s.shared().save().unwrap();
            s = Session::new(3, 1);
            s.shared().adopt_staged(origin, &save, None, false).unwrap();
            assert_eq!(attach(&mut s, 0, 30., 30., 1.), 0);
        }
        let (mut y, mut hooks, mut borrowed) = (0, 0, 0);
        for _ in 0..4 {
            let answer = if generation == 1 {
                frame(&mut s, 0, 1.)
            } else {
                s.frame_with(0, 1., |_, _| {
                    hooks += 1;
                    Ok(())
                })
            };
            assert_eq!(answer, 0, "{}", s.message);
            let f = decode(&s.output).unwrap();
            if output_staged(&mut s) != 2 {
                assert!(f
                    .commands
                    .iter()
                    .any(|c| matches!(c, Command::Present { .. })));
                break;
            }
            assert!(f.bytes.len() <= 2 << 20);
            for c in f.commands {
                if let Command::WriteTexture(t, r, b, pitch, 0) = c {
                    let bytes = &f.bytes[b.offset as usize..][..b.length as usize];
                    assert_eq!(t.generation, generation);
                    if pitch == 4 {
                        borrowed += usize::from(bytes == b"rgba");
                    } else {
                        assert_eq!(r.y, y);
                        for row in bytes.as_chunks::<4096>().0 {
                            assert!(row.iter().all(|&v| v == (y / 3) as u8));
                            y += 1;
                        }
                    }
                }
            }
        }
        assert_eq!((y, borrowed, hooks), (512, 1, u32::from(generation != 1)));
    }
}
