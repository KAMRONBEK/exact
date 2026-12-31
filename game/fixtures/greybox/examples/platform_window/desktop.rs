use exact_game_greybox::{hosted, Args};
use exact_game_hosted::exact_game_host::{
    Event, Format, Frame, FrameClock, HostTime, Input, ViewFacts, WallTime, World,
};
use exact_game_hosted::{DeviceEvent, HostedWorld};
use exact_game_session::{core::PointerPhase, At};
use exact_gpu_device::{
    Command, Device, Handle, PresentTarget, ReplyBody, Size, Submissions, SurfaceId,
};
use exact_gpu_wgpu::WgpuDevice;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

const SURFACE: SurfaceId = SurfaceId(1);
const PERIOD: u64 = 16_666_667;

fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    if cfg!(windows) {
        desc.backends = wgpu::Backends::DX12;
    }
    wgpu::Instance::new(desc)
}

#[derive(Clone, Copy)]
enum Contact {
    Button,
    World,
}

struct Game<D = WgpuDevice> {
    hud: Hud,
    paused: bool,
    contact: Option<Contact>,
    cursor: Option<[f64; 2]>,
    world: HostedWorld,
    gpu: D,
    ids: Submissions,
    record: String,
}

impl Game {
    fn new(
        instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        raw: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Self {
        let gpu = pollster::block_on(WgpuDevice::from_device(
            instance.clone(),
            adapter.clone(),
            raw.clone(),
            queue.clone(),
        ))
        .unwrap();
        Self::with_device(gpu)
    }

    fn attach(&mut self, width: u32, height: u32) {
        self.gpu
            .attach(
                SURFACE,
                Handle::new(0, self.gpu.generation()),
                Size { width, height },
            )
            .unwrap();
        self.view(width, height);
    }
}

impl<D: Device> Game<D> {
    fn with_device(gpu: D) -> Self {
        let mut world = hosted(Args::default()).unwrap();
        world
            .shaders(Format::Rgba8Unorm, gpu.generation(), &mut |_| Ok(()))
            .unwrap();
        Self {
            hud: Hud::new(),
            paused: false,
            contact: None,
            cursor: None,
            world,
            gpu,
            ids: Default::default(),
            record: String::new(),
        }
    }

    fn view(&mut self, width: u32, height: u32) {
        self.world
            .view(ViewFacts {
                points: [width as f32, height as f32],
                scale: 1.,
                safe: [0.; 4],
            })
            .unwrap();
    }

    fn poll(&mut self) {
        let replies = self.gpu.poll();
        for r in &replies {
            if matches!(
                r.body,
                ReplyBody::Refused(_) | ReplyBody::Fault { .. } | ReplyBody::DeviceLost { .. }
            ) {
                panic!("{r:?}")
            }
        }
        self.world.replies(&replies);
    }

    fn draw(&mut self, now: u64) -> bool {
        if self.paused {
            return false;
        }
        let mut frame = Frame {
            commands: vec![],
            bytes: vec![],
        };
        let answer = self
            .world
            .frame(
                FrameClock {
                    began: HostTime(now),
                    target: HostTime(now + PERIOD),
                    period: PERIOD,
                },
                &mut frame,
            )
            .unwrap();
        if let Some(texture) = answer.picture {
            frame.commands.push(Command::Present {
                target: PresentTarget::Surface {
                    surface: SURFACE,
                    texture,
                },
            });
        }
        if !frame.commands.is_empty() {
            self.ids.submit(&mut self.gpu, &frame);
            self.poll();
        }
        let update = self.world.record(&mut self.record).unwrap();
        assert!(update.refused.is_empty());
        if update.sequence.is_some() {
            self.hud.record(&self.record);
        }
        answer.picture.is_some()
    }

    fn input(&mut self, event: DeviceEvent, now: u64) {
        if !self.paused {
            self.world
                .admit(Input::Device {
                    at: HostTime(now),
                    event,
                })
                .unwrap();
        }
    }

    fn cancel(&mut self, now: u64) {
        self.pointer(self.cursor.unwrap_or_default(), PointerPhase::Cancel, now);
    }

    fn hide(&mut self, now: u64) {
        self.cancel(now);
        self.world.state(Event::Hide, WallTime(now)).unwrap();
    }

    fn shortcut(&mut self, now: u64) {
        let paused = self.hud.shortcut(self.paused);
        self.pause(paused, now);
    }

    fn pause(&mut self, paused: bool, now: u64) {
        self.cancel(now);
        self.world
            .state(
                if paused {
                    Event::Interrupt
                } else {
                    Event::Restore
                },
                WallTime(now),
            )
            .unwrap();
        self.paused = paused;
    }

    fn mouse(&mut self, event: WindowEvent, now: u64) -> bool {
        use PointerPhase::*;
        let phase = match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some(position.into());
                Move
            }
            WindowEvent::MouseInput {
                button: winit::event::MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    Down
                } else {
                    Up
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                return false;
            }
            WindowEvent::Focused(false) => {
                self.cancel(now);
                self.cursor = None;
                return true;
            }
            _ => return false,
        };
        if let Some(at) = self.cursor {
            self.pointer(at, phase, now);
        } else if phase == Up {
            self.cancel(now);
        }
        phase != Move
    }

    fn pointer(&mut self, at: [f64; 2], phase: PointerPhase, now: u64) {
        use PointerPhase::*;
        if phase == Down {
            self.contact = Some(if self.hud.down(at) {
                Contact::Button
            } else {
                Contact::World
            });
        }
        let contact = self.contact;
        if matches!(phase, Up | Cancel) {
            self.contact = None;
        }
        match contact {
            None => {}
            Some(Contact::Button) if phase == Up => {
                if let Some(paused) = self.hud.up(at) {
                    self.pause(paused, now);
                }
            }
            Some(Contact::Button) if phase == Cancel => self.hud.cancel(),
            Some(Contact::Button) => {}
            Some(Contact::World) => self.input(
                DeviceEvent::Pointer(At {
                    view: exact_game_hosted::VIEW,
                    at,
                    origin: [0.; 2],
                    ratio: 1.,
                    phase,
                }),
                now,
            ),
        }
    }
}

struct Panel<'a> {
    pixels: &'a [u8],
    width: u32,
    height: u32,
    changed: bool,
}

trait Target {
    fn blit(&mut self);
    fn has_panel(&self) -> bool;
    fn upload(&mut self, pixels: &[u8]);
    fn overlay(&mut self, width: u32, height: u32);
    fn present(self);
}

fn compose(mut target: impl Target, hud: &mut Hud) {
    target.blit();
    if let Some(panel) = hud.pixels() {
        if panel.changed || !target.has_panel() {
            target.upload(panel.pixels);
        }
        target.overlay(panel.width, panel.height);
    }
    target.present();
}

struct Picture<'a, F> {
    raw: &'a wgpu::Device,
    blit: &'a wgpu::util::TextureBlitter,
    view: &'a wgpu::TextureView,
    target: &'a wgpu::Texture,
    encoder: wgpu::CommandEncoder,
    buffer: &'a mut Option<wgpu::Buffer>,
    present: F,
}

impl<F: FnOnce()> Target for Picture<'_, F> {
    fn blit(&mut self) {
        self.blit.copy(
            self.raw,
            &mut self.encoder,
            self.view,
            &self.target.create_view(&Default::default()),
        );
    }

    fn has_panel(&self) -> bool {
        self.buffer.is_some()
    }

    fn upload(&mut self, pixels: &[u8]) {
        let buffer = self.buffer.get_or_insert_with(|| {
            self.raw.create_buffer(&wgpu::BufferDescriptor {
                label: Some("HUD"),
                size: pixels.len() as u64,
                usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        self.raw.queue().write_buffer(buffer, 0, pixels);
    }

    fn overlay(&mut self, width: u32, height: u32) {
        let buffer = self.buffer.as_ref().unwrap();
        self.encoder.copy_buffer_to_texture(
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: None,
                },
            },
            self.target.as_image_copy(),
            wgpu::Extent3d {
                width: self.target.width().min(width),
                height: self.target.height().min(height),
                depth_or_array_layers: 1,
            },
        );
    }

    fn present(self) {
        self.raw.queue().submit([self.encoder.finish()]);
        (self.present)();
    }
}

#[test]
fn picture_on_callers_queue() {
    let instance = instance();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (raw, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut game = Game::new(&instance, &adapter, &raw, &queue);
    assert!(game.gpu.presented_view().is_none());
    game.attach(320, 180);
    assert!(game.draw(0));
    let view = game.gpu.presented_view().unwrap();
    assert_eq!(view.texture().width(), 320);
    assert_eq!(view.texture().height(), 180);
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let target = raw.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: view.texture().size(),
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        texture_binding_view_dimension: None,
        view_formats: &[],
    });
    compose(
        Picture {
            raw: &raw,
            blit: &wgpu::util::TextureBlitter::new(&raw, format),
            view: &view,
            target: &target,
            encoder: raw.create_command_encoder(&Default::default()),
            buffer: &mut None,
            present: || {},
        },
        &mut game.hud,
    );
    let pixels = raw.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 320 * 180 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = raw.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &pixels,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(320 * 4),
                rows_per_image: None,
            },
        },
        target.size(),
    );
    raw.queue().submit([encoder.finish()]);
    pixels
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    raw.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(10)),
    })
    .unwrap();
    game.poll();
    let bytes = pixels.slice(..).get_mapped_range().unwrap();
    let world = &bytes[320 * 56 * 4..];
    assert!(world
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[..3] != world[..3]));
    if let Some(panel) = game.hud.pixels() {
        let stride = panel.width as usize * 4;
        for (row, expected) in bytes
            .as_chunks::<{ 320 * 4 }>()
            .0
            .iter()
            .zip(panel.pixels.chunks_exact(stride))
        {
            assert_eq!(&row[..stride], expected);
        }
    }
}

fn surface_usage(supported: wgpu::TextureUsages) -> Result<wgpu::TextureUsages, &'static str> {
    use wgpu::TextureUsages as Usage;
    let mut usage = Usage::RENDER_ATTACHMENT;
    if Hud::BUTTON.is_some() {
        if !supported.contains(Usage::COPY_DST) {
            return Err(
                "choose a surface that supports COPY_DST for the HUD or run platform_window",
            );
        }
        usage |= Usage::COPY_DST;
    }
    Ok(usage)
}

struct WindowHost {
    window: Arc<Window>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    raw: wgpu::Device,
    queue: wgpu::Queue,
    surface: Option<wgpu::Surface<'static>>,
    blit: wgpu::util::TextureBlitter,
    size: (u32, u32),
    game: Game,
    start: Instant,
    buffer: Option<wgpu::Buffer>,
    repaint: bool,
}

impl WindowHost {
    fn open(events: &ActiveEventLoop) -> Self {
        let window = Arc::new(
            events
                .create_window(
                    Window::default_attributes()
                        .with_title("Grey Box")
                        .with_inner_size(winit::dpi::PhysicalSize::new(960, 540)),
                )
                .unwrap(),
        );
        let instance = instance();
        let surface = instance.create_surface(window.clone()).unwrap();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .unwrap();
        let (raw, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let game = Game::new(&instance, &adapter, &raw, &queue);
        let blit = wgpu::util::TextureBlitter::new(&raw, wgpu::TextureFormat::Bgra8Unorm);
        let mut host = Self {
            window,
            instance,
            adapter,
            raw,
            queue,
            surface: None,
            blit,
            size: (0, 0),
            game,
            start: Instant::now(),
            buffer: None,
            repaint: false,
        };
        host.attach(surface);
        // An input event can pause the world before the first turn.
        host.game.draw(0);
        host
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    fn attach(&mut self, surface: wgpu::Surface<'static>) {
        let (width, height) = self.window.inner_size().into();
        let mut config = surface
            .get_default_config(&self.adapter, width, height)
            .unwrap();
        config.format = wgpu::TextureFormat::Bgra8Unorm;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.usage = surface_usage(surface.get_capabilities(&self.adapter).usages).unwrap();
        surface.configure(&self.raw, &config);
        self.game.attach(width, height);
        self.size = (width, height);
        self.surface = Some(surface);
        self.repaint = true;
    }

    fn hide(&mut self) {
        self.game.hide(self.now());
        self.raw
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        self.game.poll();
        self.game.gpu.detach(SURFACE).unwrap();
        self.surface = None;
    }

    fn turn(&mut self) -> bool {
        self.game.poll();
        let size = self.window.inner_size();
        let hidden =
            self.window.is_minimized() == Some(true) || size.width == 0 || size.height == 0;
        if self.surface.is_some() && (hidden || self.size != (size.width, size.height)) {
            self.hide();
        }
        if hidden {
            return false;
        }
        if self.surface.is_none() {
            self.attach(self.instance.create_surface(self.window.clone()).unwrap());
            self.game
                .world
                .state(Event::Show, WallTime(self.now()))
                .unwrap();
        }
        if !self.game.draw(self.now()) && !self.repaint {
            return false;
        }
        let Some(view) = self.game.gpu.presented_view() else {
            return false;
        };
        use wgpu::CurrentSurfaceTexture as Got;
        let target = match self.surface.as_ref().unwrap().get_current_texture() {
            Got::Success(t) | Got::Suboptimal(t) => t,
            Got::Outdated | Got::Lost => {
                self.hide();
                return false;
            }
            Got::Timeout | Got::Occluded => {
                self.repaint = true;
                return false;
            }
            other => panic!("swap chain acquisition failed: {other:?}"),
        };

        let texture = target.texture.clone();
        compose(
            Picture {
                raw: &self.raw,
                blit: &self.blit,
                view: &view,
                target: &texture,
                encoder: self.raw.create_command_encoder(&Default::default()),
                buffer: &mut self.buffer,
                present: || {
                    self.window.pre_present_notify();
                    self.queue.present(target);
                },
            },
            &mut self.game.hud,
        );
        self.repaint = false;
        true
    }

    fn key(&mut self, code: KeyCode, down: bool) {
        let now = self.now();
        if code == KeyCode::KeyP && down {
            self.game.shortcut(now);
            self.repaint = true;
        } else if self.surface.is_some() {
            self.game
                .input(DeviceEvent::Key(format!("{code:?}"), down), now);
        }
    }
}

struct App {
    host: Option<WindowHost>,
    smoke: Option<Smoke>,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.host.get_or_insert_with(|| WindowHost::open(events));
    }
    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(host) = self.host.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                assert!(self.smoke.is_none(), "window closed during smoke test");
                events.exit()
            }
            WindowEvent::RedrawRequested => host.repaint = true,
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } if !event.repeat && (!is_synthetic || !event.state.is_pressed()) => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    host.key(code, event.state.is_pressed());
                }
            }
            other if host.surface.is_some() => host.repaint |= host.game.mouse(other, host.now()),
            _ => {}
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(host) = self.host.as_mut() else {
            return;
        };
        // Pump platform callbacks here, even while the world is interrupted or hidden.
        let next = Instant::now() + Duration::from_nanos(PERIOD);
        let shown = host.turn();
        if let Some(check) = &mut self.smoke {
            check.step(host, shown, events);
        }
        events.set_control_flow(ControlFlow::WaitUntil(next));
    }
}

#[derive(Default)]
struct Smoke {
    frames: u32,
    resumed_at: u32,
    hidden: bool,
    callbacks: u32,
    tick: u64,
}

impl Smoke {
    fn press(host: &mut WindowHost) {
        if let Some(at) = Hud::BUTTON {
            host.game.pointer(at, PointerPhase::Down, host.now());
            host.game.pointer(at, PointerPhase::Up, host.now());
            host.repaint = true;
        } else {
            host.key(KeyCode::KeyP, true);
        }
    }

    fn step(&mut self, host: &mut WindowHost, shown: bool, events: &ActiveEventLoop) {
        assert!(
            host.start.elapsed() < Duration::from_secs(45),
            "window stalled after {} pictures",
            self.frames
        );
        if shown {
            self.frames += 1;
        }
        let tick = host.game.world.session().sim().unwrap().tick().0;
        if host.game.paused {
            assert_eq!(tick, self.tick);
            self.callbacks += 1;
            if self.callbacks == 10 {
                Self::press(host);
                assert!(!host.game.paused);
                self.resumed_at = self.frames;
            }
            return;
        }
        match self.frames {
            1 if shown && self.callbacks == 0 => {
                Self::press(host);
                assert!(host.game.paused);
                self.tick = tick;
            }
            n if shown && n == self.resumed_at + 1 => host.key(KeyCode::KeyD, true),
            n if shown && n == self.resumed_at + 11 => {
                assert!(tick > self.tick);
                assert!(speed(host) > 0.);
                host.window.set_minimized(true);
            }
            _ if host.surface.is_none() && host.window.is_minimized() == Some(true) => {
                self.hidden = true;
                host.window.set_minimized(false);
            }
            _ if self.hidden && shown && speed(host).abs() <= f32::EPSILON => {
                Self::press(host);
                assert!(host.game.paused);
                println!(
                    "{} presents, {} callbacks while paused, movement stopped after restore",
                    self.frames, self.callbacks
                );
                events.exit();
            }
            _ => {}
        }
    }
}

fn speed(host: &WindowHost) -> f32 {
    let mut speed = None;
    host.game
        .world
        .session()
        .sim()
        .unwrap()
        .world()
        .query::<&exact_game_greybox::Walker>()
        .for_each(|w| speed = Some(w.velocity.x));
    speed.unwrap()
}

fn main() {
    let mut app = App {
        host: None,
        smoke: std::env::args()
            .any(|arg| arg == "--smoke")
            .then(Smoke::default),
    };
    EventLoop::new().unwrap().run_app(&mut app).unwrap();
}
