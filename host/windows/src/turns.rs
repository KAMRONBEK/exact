//! The ways to deliver one input and show the frame that it makes.
use super::*;
use display::{frame::Grid, paint::Native};

/// The painter of a window without DirectWrite.
struct Bitmap {
    grid: Grid,
    #[cfg(feature = "dialog-blur")]
    blur: bool,
}

impl Native for Bitmap {
    #[cfg(feature = "dialog-blur")]
    fn blur_backdrop(&mut self, frame: &mut Frame, radius: f32) {
        crate::backdrop::blur(frame, radius, self.grid, self.blur);
    }

    fn grid(&self) -> Grid {
        self.grid
    }

    #[cfg(feature = "scales")]
    fn set_grid(&mut self, grid: Grid) {
        self.grid = grid;
    }

    #[cfg(feature = "scales")]
    fn trims_layers(&self) -> bool {
        true
    }
}

impl<C: Sources> Display<C> {
    pub fn dispatch(
        &mut self,
        input: Input,
        mut show: impl FnMut(Frame, (u32, u32)) -> Result<Frame, String>,
    ) -> Result<bool, String> {
        dispatch_frame::<false, false, _>(
            &mut self.host,
            input,
            &mut self.spare,
            None,
            None,
            Some(&mut self.view),
            |frame, batch, pixels, _| show(frame, pixels).map(|frame| (frame, batch)),
        )
    }

    #[cfg(windows)]
    pub fn composed_text(
        &mut self,
        message: Message,
        animation: Option<(&mut Animation<C>, Duration)>,
        show: impl FnMut(Frame, Vec<Quad>, (u32, u32), TextLayer) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        dispatch_frame::<true, true, _>(
            &mut self.host,
            input,
            &mut self.spare,
            Some(&mut self.batch),
            animation,
            Some(&mut self.view),
            show,
        )
    }

    /// Retain the hardware commands and the hit map for the same displayed frame.
    pub fn composed(
        &mut self,
        message: Message,
        animation: Option<(&mut Animation<C>, Duration)>,
        mut show: impl FnMut(Frame, Vec<Quad>, (u32, u32)) -> Result<(Frame, Vec<Quad>), String>,
    ) -> Result<bool, String> {
        let Some(input) = self.receive(message)? else {
            return Ok(true);
        };
        dispatch_frame::<true, false, _>(
            &mut self.host,
            input,
            &mut self.spare,
            Some(&mut self.batch),
            animation,
            Some(&mut self.view),
            |frame, batch, pixels, _| show(frame, batch, pixels),
        )
    }
}

pub fn dispatch(
    host: &mut Host,
    input: Input,
    show: impl FnMut(Frame) -> Result<Frame, String>,
) -> Result<bool, String> {
    dispatch_reusing(host, input, &mut Vec::new(), show)
}

/// Reuse at most one retired allocation per engine, up to eight MiB.
pub fn dispatch_reusing(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    mut show: impl FnMut(Frame) -> Result<Frame, String>,
) -> Result<bool, String> {
    dispatch_layers(host, input, spare, None, |frame, quads| {
        show(frame).map(|frame| (frame, quads))
    })
}

/// Retain the commands belonging to the displayed frame across expose events.
pub fn dispatch_layers(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    batch: Option<&mut Vec<Quad>>,
    mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    dispatch_frame::<false, false, _>(host, input, spare, batch, None, None, |frame, q, _, _| {
        show(frame, q)
    })
}

/// A hardware presenter clears its target before drawing a nonempty batch.
/// Only frames with no commands carry a pixel buffer.
pub fn dispatch_composed(
    host: &mut Host,
    input: Input,
    spare: &mut Vec<u32>,
    batch: &mut Vec<Quad>,
    animation: Option<(&mut Animation, Duration)>,
    mut show: impl FnMut(Frame, Vec<Quad>) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    dispatch_frame::<true, false, _>(
        host,
        input,
        spare,
        Some(batch),
        animation,
        None,
        |frame, q, _, _| show(frame, q),
    )
}

/// Where the primary button went down in the page, in client pixels. The editor of a field has a
/// [`Input::FieldDown`] already, and repeats only a press that it did not get.
#[cfg(feature = "forms")]
fn pressed(input: &Input) -> Option<(i32, i32)> {
    match *input {
        Input::Down(x, y) => Some((x, y)),
        #[cfg(feature = "pointers")]
        Input::MouseDown(x, y, _) => Some((x, y)),
        _ => None,
    }
}

pub(super) fn position<C: Sources>(
    host: &Host<C>,
    view: Option<&Viewport>,
    x: i32,
    y: i32,
) -> (f32, f32) {
    let Some(view) = view else {
        return (x as f32, y as f32);
    };
    #[cfg(all(windows, feature = "directwrite"))]
    if let Some(labels) = &view.labels {
        return labels.shown.logical(x, y);
    }
    // Invert the displayed stretch, including rounding at fractional DPI.
    let (width, height) = host
        .presented()
        .map_or(host.size(), |p| (p.frame.width, p.frame.height));
    (
        x as f32 * width as f32 / view.shown.0 as f32,
        y as f32 * height as f32 / view.shown.1 as f32,
    )
}

/// What made a mouse message. Windows
/// [signs](https://learn.microsoft.com/windows/win32/tablet/system-events-and-mouse-messages) the
/// ones that it makes from a pen or a finger in their extra information.
#[cfg(any(windows, test))]
pub(crate) fn pointer(extra: u32) -> crate::PointerType {
    match (extra & 0xffff_ff00 == 0xff51_5700, extra & 0x80 != 0) {
        (false, _) => crate::PointerType::Mouse,
        (true, true) => crate::PointerType::Touch,
        (true, false) => crate::PointerType::Pen,
    }
}

/// Hit the painted cell, but report the position within it to event handlers.
pub(super) fn pointer_positions<C: Sources>(
    host: &Host<C>,
    view: Option<&Viewport>,
    x: i32,
    y: i32,
) -> ((f32, f32), (f32, f32)) {
    let hit = position(host, view, x, y);
    #[cfg(all(windows, feature = "directwrite"))]
    if let Some(labels) = view.and_then(|v| v.labels.as_ref()) {
        let (sx, sy) = labels.shown.scale();
        return (hit, (x as f32 / sx, y as f32 / sy));
    }
    (hit, hit)
}

/// Where the primary button went down, and whether the pointer has dragged since. The window
/// keeps this, because the engine reads only the newest of several moves.
#[cfg(all(feature = "pointers", any(windows, test)))]
#[derive(Default)]
pub(crate) struct Press {
    at: (i32, i32),
    pub(crate) dragged: bool,
    pace: display::host::Pace,
    /// The time of the press. Windows counts milliseconds and starts again after 49 days.
    since: u32,
}

#[cfg(all(feature = "pointers", any(windows, test)))]
impl Press {
    pub(crate) fn new(at: (i32, i32), time: u32) -> Self {
        let mut press = Self {
            at,
            since: time,
            ..Self::default()
        };
        press.sample(at, time);
        press
    }

    fn sample(&mut self, (x, y): (i32, i32), time: u32) -> f64 {
        let seconds = f64::from(time.wrapping_sub(self.since)) / 1000.;
        let place = display::host::Place::new(x.into(), y.into());
        self.pace.push(seconds, place);
        seconds
    }

    /// The speed of a release in layout pixels a second, from every move that the window saw. A
    /// pointer that rested for a tenth of a second has none.
    pub(crate) fn speed(&mut self, at: (i32, i32), dpi: u32, time: u32) -> [f32; 2] {
        let now = self.sample(at, time);
        let speed = self.pace.estimate(now);
        [speed.x, speed.y].map(|v| (v * 96. / f64::from(dpi)) as f32)
    }

    /// Follow the pointer in a page of this DPI while the button is down.
    pub(crate) fn travel(
        &mut self,
        (x, y): (i32, i32),
        dpi: u32,
        flags: usize,
        time: u32,
    ) -> crate::Button {
        self.sample((x, y), time);
        let (across, down) = ((x - self.at.0) as f32, (y - self.at.1) as f32);
        self.dragged |= across.hypot(down) * 96. > display::host::DRAG * dpi as f32;
        match self.dragged {
            true => crate::Button::Dragged,
            false => crate::Button::Down,
        }
        .with_buttons(other_buttons(flags))
    }
}

/// WM_MOUSEMOVE puts Shift and Control between the right and middle buttons.
#[cfg(all(feature = "pointers", any(windows, test)))]
pub(super) fn other_buttons(flags: usize) -> u8 {
    (flags & 2 | (flags & 0x70) >> 2) as u8
}

#[cfg(feature = "pointers")]
#[test]
fn hover_buttons_exclude_modifiers() {
    assert_eq!(other_buttons(0x0d), 0);
    assert_eq!(other_buttons(0x72), 30);
}

#[cfg(feature = "pointers")]
#[test]
fn hover_drag_first_seen_on_release_keeps_other_buttons() {
    let mut press = Press::default();
    assert_eq!(
        press.travel((10, 0), 96, 0x12, 0),
        crate::Button::Chord {
            buttons: 7,
            dragged: true
        }
    );
}

#[cfg(feature = "pointers")]
#[test]
fn the_speed_of_a_release_is_that_of_a_browser() {
    // A steady 5 pixels each 8 ms, and the numbers of `dragVelocity` for a pointer that slows.
    let steady: Vec<_> = (0..=20).map(|n| (n * 8, 5 * n as i32)).collect();
    let slows = vec![(0, 0), (10, 30), (20, 50), (30, 60), (40, 64)];
    let rests = vec![(0, 0), (16, 40), (120, 40)];
    let at_once = vec![(0, 0), (0, 40)];
    for (moves, expected) in [(steady, 625.), (slows, 1500.), (rests, 0.), (at_once, 0.)] {
        for (dpi, scale) in [(96, 1), (192, 2)] {
            // The count of milliseconds can pass its end during a press.
            let start = u32::MAX - 20;
            let mut press = Press::new((7, 9), start);
            let at = |x: i32| (7 + x * scale, 9 - x * scale);
            let (&(end, last), moves) = moves.split_last().unwrap();
            for &(time, x) in moves {
                press.travel(at(x), dpi, 0, start.wrapping_add(time));
            }
            // The window follows a release as a move, and then asks for its speed.
            press.travel(at(last), dpi, 0, start.wrapping_add(end));
            let [x, y] = press.speed(at(last), dpi, start.wrapping_add(end));
            assert!((x - expected).abs() < 0.1 && x == -y, "{x} {y} {expected}");
        }
    }
}

pub(super) fn dispatch_frame<const HARDWARE: bool, const COLLECT: bool, C: Sources>(
    host: &mut Host<C>,
    input: Input,
    spare: &mut Vec<u32>,
    mut batch: Option<&mut Vec<Quad>>,
    mut animation: Option<(&mut Animation<C>, Duration)>,
    mut view: Option<&mut Viewport>,
    mut show: impl FnMut(Frame, Vec<Quad>, (u32, u32), TextLayer) -> Result<(Frame, Vec<Quad>), String>,
) -> Result<bool, String> {
    if (C::DATA || !C::NAMES.is_empty() || cfg!(any(feature = "loopback", feature = "reads")))
        && !matches!(input, Input::Close)
    {
        host.settle()?;
    }
    let revision = animation
        .as_ref()
        .and_then(|(a, _)| a.projected)
        .and_then(|_| host.presentation_offsets().map(|p| p.0));
    if let Some((a, _)) = animation.as_mut() {
        if a.projected != revision {
            a.next = Some(Duration::ZERO);
        }
    }
    #[cfg(feature = "pull-refresh")]
    let input = crate::pull::pulled(host, view.as_deref(), input)?;
    #[cfg(feature = "surfaces")]
    let input = if let Some(v) = view.as_deref_mut() {
        v.surfaces.drain(host, std::io::stderr())?;
        let grid = display::frame::Grid::new(host.size(), v.shown);
        let consumed = v.surfaces.input(host, input, |x, y| grid.logical(x, y));
        if consumed {
            Input::Tick
        } else {
            input
        }
    } else {
        input
    };
    let expose = matches!(input, Input::Expose);
    // A slider that reports each value can resize a window that fits its content.
    #[cfg(feature = "slider")]
    if matches!(input, Input::Size(..) | Input::Resize(..))
        && !(cfg!(feature = "pointers") && host.view().slider.is_some())
    {
        host.pointer_leave();
    }
    #[cfg(feature = "motion")]
    let press = matches!(input, Input::Down(..) | Input::Up(..) | Input::MouseUp(..));
    #[cfg(all(feature = "motion", feature = "pointers"))]
    let press = press || matches!(input, Input::MouseDown(..));
    #[cfg(feature = "motion")]
    swap_seen(host, view.as_deref_mut(), press);
    #[cfg(feature = "forms")]
    if let (Some(at), Some(_)) = (pressed(&input), &view) {
        let (x, y) = position(host, view.as_deref(), at.0, at.1);
        if let Some(v) = view.as_deref_mut() {
            v.forms.press(host.field_at(x, y), at);
        }
    }
    match input {
        Input::Size(w, h) | Input::Resize((w, h), _) if w == 0 || h == 0 => (),
        Input::Size(w, h) | Input::Resize((w, h), _) => {
            let pixels = (w, h);
            let size = if let Input::Resize(_, dpi) = input {
                layout(pixels, dpi)?
            } else {
                pixels
            };
            if view.is_none() && size != pixels {
                return Err("scaled input needs a window viewport".into());
            }
            #[cfg(feature = "follow-end")]
            host.scroll_scale(pixels.1 as f32 / size.1 as f32);
            #[cfg(feature = "artwork")]
            host.artwork_scale(display::frame::Grid::new(size, pixels).scale());
            #[cfg(feature = "provider-images")]
            if size == host.size() && view.as_ref().is_some_and(|v| v.pixels != pixels) {
                host.remeasure_pictures();
            }
            if size != host.size() {
                host.resize(size)?;
            }
            if let Some(v) = view.as_mut() {
                v.pixels = pixels;
                #[cfg(all(windows, feature = "uniform"))]
                if let (Some(labels), Input::Resize(_, dpi)) = (&mut v.labels, input) {
                    if let Some(uniform) = &mut labels.uniform {
                        uniform.scale = dpi as f32 / 96.;
                    }
                }
            }
        }
        Input::Down(px, py) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_down(x, y)?;
        }
        #[cfg(feature = "slider")]
        Input::Drag(px) => host.drag_slider(position(host, view.as_deref(), px, 0).0),
        #[cfg(feature = "shell")]
        Input::Move(px, py) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.pointer_move(x, y)?;
        }
        #[cfg(feature = "shell")]
        Input::Leave => host.pointer_exit()?,
        #[cfg(feature = "shell")]
        Input::Pan(px, py, dx) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.wheel_turn(x, y, display::bars::Axis::Across, dx)?;
        }
        Input::Up(px, py) | Input::MouseUp(px, py, _) => {
            let (hit, at) = pointer_positions(host, view.as_deref(), px, py);
            let held = match input {
                Input::MouseUp(_, _, keys) => Some(keys),
                _ => None,
            };
            host.pointer_release(hit, at, held)?;
        }
        #[cfg(feature = "app-windows")]
        Input::Middle(down, up) => {
            let [down, up] =
                [down, up].map(|(x, y)| pointer_positions(host, view.as_deref(), x, y).0);
            host.middle_click(down, up)?;
        }
        Input::Context(at, held, pointer) => {
            let at = at.map(|(x, y)| pointer_positions(host, view.as_deref(), x, y));
            host.context_menu(at.map(Into::into), held, pointer)?;
        }
        #[cfg(feature = "pointers")]
        Input::MouseDown(px, py, held) => {
            let (hit, at) = pointer_positions(host, view.as_deref(), px, py);
            host.pointer_down_with(hit, at, held)?;
        }
        #[cfg(feature = "pointers")]
        Input::FieldDown(px, py, held) => {
            let (hit, at) = pointer_positions(host, view.as_deref(), px, py);
            host.field_down_with(hit, at, held)?;
        }
        #[cfg(feature = "pointers")]
        Input::MouseMove(px, py, held, button) => {
            let (hit, at) = pointer_positions(host, view.as_deref(), px, py);
            host.pointer_move_with(hit, at, held, button)?;
        }
        #[cfg(feature = "pointers")]
        Input::Lift(px, py, held) => {
            let (hit, at) = pointer_positions(host, view.as_deref(), px, py);
            host.pointer_lift(hit, at, held)?;
        }
        #[cfg(feature = "pointers")]
        Input::Cancel => host.pointer_cancel()?,
        #[cfg(not(feature = "pointers"))]
        Input::Cancel => host.pointer_leave(),
        Input::Wheel(px, py, dy) => {
            let (x, y) = position(host, view.as_deref(), px, py);
            host.wheel(x, y, dy)?;
        }
        #[cfg(feature = "fields")]
        input @ (Input::FieldFocus(_) | Input::FieldTab(_)) => {
            if let Some(field) = view
                .as_ref()
                .and_then(|v| v.entries.iter().flatten().next())
            {
                field.route(host, input)?;
            }
        }
        // A focused field receives text from its native store, including
        // space and backspace. Let Tab move through the shared focus order.
        #[cfg(feature = "fields")]
        Input::Stroke(key, _, _)
            if key != "Tab"
                && C::INPUTS != 0
                && view.as_ref().is_some_and(|v| {
                    v.entries.iter().flatten().any(|entry| entry.focused(host))
                }) => {}
        Input::Stroke(key, held, repeat) => {
            if host.stroke(key, held, repeat)? != display::After::Stay {
                return Ok(false);
            }
            #[cfg(feature = "surfaces")]
            if let ("Tab", Some(v)) = (key, view.as_deref()) {
                v.surfaces.skip_ended(host, held.shift);
            }
        }
        #[cfg(feature = "forms")]
        Input::Left(key, held, repeat) => {
            if host.stroke_offered(key, held, repeat)? != display::After::Stay {
                return Ok(false);
            }
        }
        #[cfg(feature = "forms")]
        Input::Release(code, key, held) => {
            let mut text = [0; 4];
            let name = key.as_ref().map_or("", |key| key.text(&mut text));
            if host.release_key(code.into(), name, held)? != display::After::Stay {
                return Ok(false);
            }
        }
        #[cfg(feature = "forms")]
        Input::KeysLeft => host.forget_keys(),
        #[cfg(feature = "tray")]
        Input::Typed(key, held, repeat) => {
            let after = host.stroke(key.encode_utf8(&mut [0; 4]), held, repeat)?;
            if after != display::After::Stay {
                return Ok(false);
            }
        }
        #[cfg(feature = "before-unload")]
        Input::Close if !host.request_close()? => (),
        Input::Close => return Ok(false),
        #[cfg(feature = "custom-sidebar")]
        Input::SidebarWidth(width) => {
            host.set_custom_sidebar(Some(display::paint::SidebarHost {
                width,
                height: 0,
                separated: false,
            }))?;
        }
        #[cfg(feature = "surfaces")]
        Input::Physical(..) | Input::Pointing(..) | Input::BlurCanvas => (),
        #[cfg(feature = "dialog-blur")]
        Input::EffectsChanged => (),
        #[cfg(all(feature = "pointers", feature = "copy-text"))]
        Input::ClearSelection => (),
        Input::Expose | Input::Tick => (),
        #[cfg(feature = "pull-refresh")]
        Input::Pull(..) => unreachable!("it has become a turn"),
    }
    #[cfg(feature = "motion")]
    swap_seen(host, view.as_deref_mut(), press);
    #[cfg(any(feature = "before-unload", feature = "resident"))]
    if host.take_close() {
        return Ok(false);
    }
    let mut due = animation
        .as_ref()
        .is_some_and(|(a, now)| a.next.is_some_and(|t| t <= *now));
    #[cfg(feature = "semantics")]
    if let Some(v) = &view {
        v.follow_readers(host);
    }
    let dest = view.as_ref().map_or(host.size(), |v| v.pixels);
    let resized = view.as_ref().is_some_and(|v| v.shown != dest);
    #[cfg(all(windows, feature = "directwrite"))]
    let native = view.as_ref().is_some_and(|v| v.labels.is_some());
    #[cfg(not(all(windows, feature = "directwrite")))]
    let native = false;
    #[cfg(feature = "dialog-blur")]
    if matches!(input, Input::EffectsChanged) && host.palette().contrast().is_none() {
        let view = host.view();
        due |= host
            .dialog_openings()
            .filter_map(|(id, _)| host.dialog_node(id))
            .filter_map(|node| view.companion.node(node)?.dataset.as_deref())
            .any(|dataset| {
                exact_core_plan::backdrops::backdrop(view.plan, dataset)
                    .is_some_and(|b| b.blur > 0.)
            });
    }
    #[cfg(all(
        windows,
        feature = "directwrite",
        feature = "pointers",
        feature = "copy-text"
    ))]
    if let Some(labels) = view.as_deref_mut().and_then(|v| v.labels.as_mut()) {
        due |= labels.select(host, input)?;
    }
    due |= native && resized;
    #[cfg(all(windows, feature = "uniform"))]
    if let Some(labels) = view.as_ref().and_then(|v| v.labels.as_ref()) {
        due |= labels
            .uniform
            .as_ref()
            .is_some_and(|uniform| uniform.is_lost());
    }
    due |= !COLLECT && view.as_ref().is_some_and(|v| !v.text.is_empty());
    if (expose || resized) && !host.stale() && !due {
        if let Some(previous) = host.presented() {
            show(
                previous.frame.clone(),
                batch.as_deref().cloned().unwrap_or_default(),
                dest,
                view.as_ref().map(|v| v.text.clone()).unwrap_or_default(),
            )?;
            if let Some(v) = view.as_mut() {
                v.publish(false, false, false);
                #[cfg(feature = "button-access")]
                v.publish_buttons(host, &previous.controls);
                #[cfg(feature = "semantics")]
                v.publish_tree(host, &previous.places);
            }
        }
    }
    // Acknowledging a frame can release a queued revision. Show that one
    // before sleeping for the next input, too.
    #[cfg(feature = "shell")]
    let mut still = false;
    #[cfg(not(feature = "shell"))]
    let still = true;
    #[cfg(feature = "motion")]
    let (mut timed, mut finished) = (true, false);
    // An action can cut the text that reports to it and show it again without end. The window
    // still has to hear its next input.
    let mut reports = 0..8;
    // An action can also reopen a panel without end while its source is out of view.
    #[cfg(feature = "tray")]
    let mut closings = 0..8;
    loop {
        host.leave_closed();
        // An action of the last frame can open a menu beside a box that nobody presses.
        #[cfg(all(feature = "semantics", feature = "tray"))]
        if let Some(v) = &view {
            v.follow_readers(host);
        }
        #[cfg(feature = "forms")]
        if C::FORMS {
            if let Some(v) = view.as_deref_mut() {
                v.forms.follow(host)?;
            }
        }
        #[cfg(feature = "motion")]
        if let Some(v) = view.as_deref_mut() {
            if let Some(motion) = &mut v.motion {
                #[cfg(all(windows, feature = "uniform"))]
                let uniform = v.labels.as_mut().and_then(|labels| labels.uniform.as_mut());
                #[cfg(all(windows, feature = "uniform"))]
                let stated = uniform.map(|uniform| uniform.stated(host));
                #[cfg(not(all(windows, feature = "uniform")))]
                let stated = None;
                motion.turn(stated.unwrap_or_else(|| crate::motion::pressed(host)));
                // A page that draws for longer than a frame must still hear its input.
                let timed = std::mem::take(&mut timed);
                due |= motion.follow(host, Grid::new(host.size(), dest).scale(), timed)?;
            }
        }
        #[cfg(feature = "shell")]
        if !host.stale() && !due && !still {
            // Content can move under a pointer that does not. Look once for
            // each input, so a hover that moves it away cannot repeat.
            still = true;
            host.settle_hover()?;
            #[cfg(all(windows, feature = "uniform"))]
            if let Some(labels) = view.as_ref().and_then(|v| v.labels.as_ref()) {
                let uniform = labels.uniform.as_ref();
                due = uniform.is_some_and(|uniform| uniform.turns(host));
            }
            continue;
        }
        if !host.stale() && !due && reports.next().is_some() {
            #[cfg(feature = "shell")]
            if host.report_rests()? {
                continue;
            }
            if host.report_cuts()? {
                continue;
            }
            #[cfg(feature = "forms")]
            if host.report_sizes()? {
                continue;
            }
        }
        if !host.stale() && !due {
            debug_assert!(still);
            #[cfg(feature = "motion")]
            if let Some(motion) = view.as_deref_mut().and_then(|v| v.motion.as_mut()) {
                if motion.finish(host, std::mem::replace(&mut finished, true))? {
                    continue;
                }
            }
            break;
        }
        due = false;
        // The most pixels to keep for the next frame, enough for a window of 5120 by 2880.
        const LIMIT: usize = 16 * 1024 * 1024;
        let (width, height) = if native { dest } else { host.size() };
        let count = width as usize * height as usize;
        let limit = LIMIT.min(count.saturating_mul(2));
        let mut pixels = std::mem::take(spare);
        if pixels.capacity() > limit {
            pixels = Vec::new();
        } else if pixels.capacity() != 0 && pixels.capacity() < count && count <= LIMIT {
            pixels = Vec::with_capacity(count.next_power_of_two());
        }
        // Keep the displayed commands available until the presenter accepts
        // their replacement, even when a resize switches to a CPU upload.
        let mut commands = if let Some((a, _)) = animation.as_mut() {
            std::mem::take(&mut a.pending)
        } else if let Some(v) = view.as_mut() {
            std::mem::take(&mut v.pending)
        } else {
            Vec::new()
        };
        let mut next = None;
        let effects = if let Some((a, now)) = animation.as_mut() {
            a.effects.clear();
            let effects = if let Some(sample) = &mut a.sample {
                next = sample(host, *now, &mut a.effects)?;
                if next.is_some_and(|t| t <= *now) {
                    return Err("request an animation deadline after the sample time".into());
                }
                Effects::Indexed(&a.effects)
            } else {
                let (_, rows) = host.presentation_offsets().unwrap_or_default();
                Effects::rows(rows, &mut a.effects)
            };
            Some(effects)
        } else {
            None
        };
        #[cfg(feature = "scales")]
        let scales = view.as_ref().is_some_and(|v| v.scales);
        #[cfg(feature = "motion")]
        let motion = view.as_deref_mut().and_then(|v| v.motion.take());
        let effect = |id| {
            #[cfg(feature = "motion")]
            if let Some(motion) = &motion {
                return motion.effect(id);
            }
            #[allow(unused_mut)]
            let mut effect = effects.as_ref().map_or_else(Effect::default, |e| e.get(id));
            #[cfg(feature = "scales")]
            if scales {
                effect.pose = host.pose(id);
            }
            effect
        };
        #[cfg(feature = "motion")]
        let player = motion.as_ref().map(|m| &m.motion);
        #[cfg(not(feature = "motion"))]
        let player = None;
        let plain = effects.is_none() && player.is_none();
        #[cfg(feature = "scales")]
        let plain = plain && !scales;
        #[cfg(feature = "dialog-blur")]
        let blur = host.dialog_openings().next().is_some();
        #[cfg(all(windows, feature = "dialog-blur"))]
        let blur = blur && view.as_ref().is_some_and(|v| v.targets.look.blur.enabled());
        #[cfg(feature = "dialog-blur")]
        let plain = plain && !blur;
        let (mut painted, text) = match view.as_deref_mut() {
            #[cfg(all(windows, feature = "directwrite"))]
            Some(Viewport {
                labels: Some(labels),
                #[cfg(feature = "forms")]
                forms,
                ..
            }) => {
                commands.clear();
                labels.begin(Grid::new(host.size(), dest), host.palette());
                #[cfg(feature = "dialog-blur")]
                {
                    labels.blur = blur;
                }
                labels.records = !COLLECT;
                let restores = !COLLECT && count >= crate::labels::ground::LEAST;
                #[cfg(all(windows, feature = "uniform"))]
                let restores = restores && labels.uniform.is_none();
                #[cfg(all(windows, feature = "uniform"))]
                if let Some(uniform) = &mut labels.uniform {
                    uniform.begin(host);
                }
                let spare = restores.then(|| std::mem::take(&mut pixels));
                labels.ground.begin(spare);
                #[cfg(feature = "forms")]
                forms.paint_fields(host, &mut labels.fields);
                let paint =
                    |pixels, labels: &mut crate::labels::Labels, commands: &mut Vec<Quad>| {
                        #[cfg(feature = "uniform")]
                        if plain && labels.composes() {
                            return host.stage_composed_rows::<HARDWARE>(pixels, labels, commands);
                        }
                        host.stage_presented_layers::<HARDWARE>(
                            pixels,
                            labels,
                            Some(commands),
                            &effect,
                            player,
                        )
                    };
                let mut painted = paint(pixels, labels, &mut commands);
                labels.ground.end(&mut painted.frame);
                #[cfg(all(windows, feature = "uniform"))]
                if let Some(uniform) = &mut labels.uniform {
                    let changes = crate::uniform::Changes {
                        effect: (!plain).then_some(&effect),
                        rests: motion.as_ref().is_none_or(|motion| motion.rests()),
                    };
                    uniform.show(host, host.palette(), &mut painted.frame, dest, &changes)?;
                }
                let pending = std::mem::take(&mut labels.pending);
                labels.check()?;
                (
                    painted,
                    TextLayer {
                        labels: (!pending.is_empty()).then(|| pending.into()),
                    },
                )
            }
            _ if !plain => (
                host.stage_presented_layers::<HARDWARE>(
                    pixels,
                    &mut Bitmap {
                        grid: Grid::ONE,
                        #[cfg(feature = "dialog-blur")]
                        blur,
                    },
                    batch.is_some().then_some(&mut commands),
                    effect,
                    player,
                ),
                TextLayer::default(),
            ),
            _ => (
                host.stage_static_layers::<HARDWARE>(
                    pixels,
                    batch.is_some().then_some(&mut commands),
                ),
                TextLayer::default(),
            ),
        };
        #[cfg(feature = "motion")]
        if let Some(v) = view.as_deref_mut() {
            v.motion = motion;
        }
        #[cfg(feature = "fields")]
        if let Some(v) = view.as_deref_mut() {
            field::follow(v, host, &painted.controls)?;
        }
        #[cfg(feature = "fields")]
        let mounted = |node| {
            view.as_ref().is_some_and(|v| {
                v.entries
                    .iter()
                    .flatten()
                    .any(|entry| entry.matches(host, node))
            })
        };
        #[cfg(feature = "paired-fields")]
        if C::INPUTS == 2 {
            let mut areas = painted
                .controls
                .iter()
                .filter(|control| mounted(control.node))
                .map(|control| control.rect.intersect(control.clip));
            if let (Some(first), Some(second)) = (areas.next(), areas.next()) {
                if !first.intersect(second).is_empty() {
                    return Err("place native inputs in separate rectangles".into());
                }
            }
        }
        if !painted.has_only_readonly_rows()
            && painted.controls.iter().any(|control| {
                #[cfg(feature = "fields")]
                if mounted(control.node) || field::hidden(host.snapshot(), control.node) {
                    return false;
                }
                #[cfg(feature = "forms")]
                if C::FORMS {
                    return false;
                }
                host.snapshot()
                    .item(control.node)
                    .is_some_and(|item| item.node.flags & exact_scene::flag::EDITABLE != 0)
            })
        {
            return Err(
                "this Windows trial has no text services yet; use a page without fields".into(),
            );
        }
        let (frame, quads) = show(painted.frame, commands, dest, text.clone())?;
        painted.frame = frame;
        #[cfg(feature = "motion")]
        let (mut glided, mut replaced) = (false, false);
        #[cfg(feature = "motion")]
        let mut poses = view
            .as_ref()
            .and_then(|v| v.motion.as_ref()?.target_poses());
        #[cfg(feature = "motion")]
        let changed_pose = poses.as_mut().is_some_and(|p| host.swap_target_poses(p));
        if let Some(v) = view.as_mut() {
            let revision = host.snapshot().header.revision;
            // Focus ink alone must not cancel a button-up already in the queue.
            let moved = host.presented().is_none_or(|old| {
                let moved = old.controls != painted.controls || old.scrollers != painted.scrollers;
                #[cfg(feature = "pointers")]
                let moved = moved || {
                    let hears =
                        |(p, _): &&(display::paint::Control, usize)| host.takes_pointer(p.node);
                    old.pointers
                        .iter()
                        .filter(hears)
                        .ne(painted.pointers.iter().filter(hears))
                };
                #[cfg(all(feature = "scales", feature = "pointers"))]
                let receives = |node| host.takes_pointer(node);
                #[cfg(all(feature = "scales", not(feature = "pointers")))]
                let receives = |_| true;
                #[cfg(feature = "scales")]
                let moved = moved || (scales && !old.same_target_poses(&painted, receives));
                // The person sees where the motion is, and presses it there.
                #[cfg(feature = "motion")]
                {
                    glided = (moved || changed_pose)
                        && v.motion.is_some()
                        && glides(v, revision, old, &painted, receives);
                }
                #[cfg(feature = "motion")]
                let moved = moved && !glided;
                moved
            });
            let changed = moved || v.revision != revision;
            #[cfg(feature = "shell")]
            let moved = {
                // Another element can take a node's number and its place.
                let scene = host.snapshot();
                let live = painted.controls.iter();
                #[cfg(feature = "pointers")]
                let live = live.chain(
                    painted
                        .pointers
                        .iter()
                        .map(|(p, _)| p)
                        .filter(|p| host.takes_pointer(p.node)),
                );
                let live = live
                    .map(|c| scene.item(c.node).map_or(0, |i| i.node.generation))
                    .collect();
                std::mem::replace(&mut v.generations, live) != v.generations || moved
            };
            #[cfg(feature = "motion")]
            {
                replaced = moved;
            }
            // Rows can move under the cursor while the list itself stays put.
            let same_port = std::mem::take(&mut v.sampled)
                && host.presented().is_some_and(|old| {
                    let ([a], [b]) = (&old.scrollers[..], &painted.scrollers[..]) else {
                        return false;
                    };
                    a.node == b.node
                        && a.port == b.port
                        && a.content == b.content
                        && a.offset != b.offset
                });
            #[cfg(all(windows, feature = "directwrite"))]
            if let Some(labels) = &mut v.labels {
                labels.shown = labels.grid;
            }
            v.text = text;
            v.publish(changed, moved, same_port);
            #[cfg(feature = "pull-refresh")]
            v.publish_pulls(host, &painted);
            #[cfg(feature = "button-access")]
            v.publish_buttons(host, &painted.controls);
            v.revision = revision;
            #[cfg(feature = "semantics")]
            v.publish_tree(host, &painted.places);
        }
        if let Some(current) = batch.as_deref_mut() {
            let previous = std::mem::replace(current, quads);
            if let Some((a, _)) = animation.as_mut() {
                a.pending = previous;
                a.next = next;
            } else if let Some(v) = view.as_mut() {
                v.pending = previous;
            }
        }
        #[cfg(not(feature = "motion"))]
        let retired = host.present_recycling(painted)?;
        #[cfg(feature = "motion")]
        let retired = {
            let mut old = host.present_replacing(painted)?;
            let pixels = old
                .as_mut()
                .map(|old| std::mem::take(&mut old.frame.pixels));
            if let Some(v) = view.as_deref_mut() {
                if let Some(motion) = &mut v.motion {
                    let last = v.targets.frame.fetch_add(1, Ordering::Release);
                    if replaced {
                        motion.forget();
                    } else if let Some(old) = old.filter(|_| glided) {
                        motion.keep(last, old, poses);
                    }
                }
            }
            pixels.unwrap_or_default()
        };
        #[cfg(feature = "tray")]
        if !closings.is_empty() && host.settle_panel() {
            closings.next();
            host.settle()?;
        }
        #[cfg(all(windows, feature = "directwrite"))]
        if let Some(labels) = view.as_mut().and_then(|v| v.labels.as_mut()) {
            labels.ground.presented();
        }
        if retired.capacity() <= limit {
            *spare = retired;
        }
    }
    #[cfg(feature = "surfaces")]
    if let Some(v) = view.as_deref_mut() {
        // An action can change just a canvas argument, without making a new frame.
        let pixels = if native { dest } else { host.size() };
        v.surfaces.sync(host, pixels, dest)?;
        v.surfaces.post(host);
        #[cfg(feature = "canvas-capture")]
        v.surfaces.capture(host);
    }
    if let Some((a, _)) = animation {
        a.projected = revision;
    }
    Ok(true)
}

#[cfg(feature = "motion")]
fn swap_seen<C: Sources>(host: &mut Host<C>, view: Option<&mut Viewport>, press: bool) {
    if let Some(player) = view.filter(|_| press).and_then(|v| v.motion.as_mut()) {
        player.swap_seen(host);
    }
}

/// Whether only motion moved the targets from one frame to the next.
#[cfg(feature = "motion")]
fn glides(
    view: &Viewport,
    revision: u64,
    old: &display::Painted,
    new: &display::Painted,
    _receives: impl Fn(u32) -> bool,
) -> bool {
    let nodes = |painted: &display::Painted| {
        let controls = painted.controls.iter().map(|c| c.node);
        #[cfg(feature = "pointers")]
        let controls = controls.chain(
            painted
                .pointers
                .iter()
                .map(|(c, _)| c.node)
                .filter(|&node| _receives(node)),
        );
        controls.collect::<Vec<_>>()
    };
    view.revision == revision && old.scrollers == new.scrollers && nodes(old) == nodes(new)
}

#[cfg(all(test, feature = "dialog-blur"))]
#[test]
fn bitmap_blur_uses_the_grid_of_the_frame() {
    let mut page = Frame::new(64, 16, 0xffffffff);
    for row in page.pixels.chunks_exact_mut(64) {
        row[..32].fill(0xff000000);
    }
    let mut scaled = page.clone();
    let bitmap = |grid| Bitmap { grid, blur: true };
    bitmap(Grid::new((32, 8), (64, 16))).blur_backdrop(&mut scaled, 4.);
    bitmap(Grid::ONE).blur_backdrop(&mut page, 8.);
    assert_ne!(page.pixel(26, 8), Some(0xff000000));
    assert_eq!(scaled.pixels, page.pixels);
}

#[cfg(any(windows, test))]
pub(super) fn with_locks(held: Held, caps: u8, num: u8, scroll: u8) -> Held {
    let toggle = |state: u8, flag| if state & 1 != 0 { flag } else { 0 };
    let locks = toggle(caps, exact_core_plan::CAPS_LOCK)
        | toggle(num, exact_core_plan::NUM_LOCK)
        | toggle(scroll, exact_core_plan::POINTER_SCROLL_LOCK);
    Held { locks, ..held }
}

#[test]
fn a_lock_uses_the_toggle_bit_even_while_the_key_is_down() {
    let shift = Held {
        shift: true,
        ..Held::NONE
    };
    let down = 0x80;
    let locks = with_locks(shift, down | 1, down, down);
    assert!(locks.shift);
    assert_eq!(locks.locks, exact_core_plan::CAPS_LOCK);
    assert_eq!(
        with_locks(shift, 0, 1, down | 1).locks,
        exact_core_plan::NUM_LOCK | exact_core_plan::POINTER_SCROLL_LOCK
    );
}
