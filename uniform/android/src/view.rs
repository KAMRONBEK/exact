//! One view: the scene it is given, and what is drawn of it.
use crate::{
    bitmap::Bitmap,
    colours,
    controls::{Controls, is_control},
    fields::Fields,
    first::{self, Ahead, First, Look, symbols},
    letters::{Drawn, Font, form},
    looks::Looks,
    pace::Due,
    screen::Screen,
    surface::{Gpu, Surface, ends},
};
use exact_gpu_device::Size;
use exact_gpu_vulkan::LayerMemory;
use exact_painted::{APART, Part, Read, movers};
use exact_scene::{Kind, Placed, Revision, Snapshot, flag};
use exact_uniform::{
    Again, Bytes, Card, Encoded, Face, Letter, LetterKey, Page, Picture, Pictures, Port, Pull,
    QuickMap, QuickSet, RasterKey, SPARE, Said, Scheme, Stand, Stood, Texts, Tiles, Vectors, Whole,
    Workers, again,
};
use exact_vector::shapes;
use std::{
    borrow::Cow,
    collections::HashMap,
    ffi::{CString, c_char, c_int},
    path::PathBuf,
    sync::{Arc, mpsc::Receiver},
};

/// The number of the page among what a view shows.
const PAGE: u32 = 0;
/// How many boxes can move at once.
const MOST: usize = 1000;
/// What the host shows with a view of its own beneath the canvas. It draws an app's canvas in its place.
const VIEWS: [u32; 3] = [
    Kind::Video as u32,
    Kind::WebView as u32,
    Kind::NativeView as u32,
];
/// How many surfaces keep their tiles when what they show ends, for when it comes back.
const ENDED: usize = 4;
/// After how many whole frames in a row the tiles are let go of, and after how many refreshes in tiles
/// the buffers of whole frames are.
const SETTLED: u32 = 60;

unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub fn log(text: &str) {
    let text = CString::new(text.replace('\0', " ")).unwrap();
    // SAFETY: Both strings end with a zero, and the log copies them.
    unsafe { __android_log_write(5, c"Exact".as_ptr(), text.as_ptr()) };
}

enum Kept {
    Bitmap(Bitmap),
    /// A PNG of this size.
    Png([u32; 2], Vec<u8>),
}

impl Encoded for Kept {
    fn is_read(&self) -> bool {
        matches!(self, Self::Bitmap(bitmap) if bitmap.is_read())
    }

    fn decode(&self) -> Picture {
        match self {
            Self::Bitmap(bitmap) => {
                let pixels = bitmap.lend().unwrap_or_else(|| bitmap.pixels().into());
                Picture::from_premultiplied(bitmap.size, pixels)
            }
            Self::Png(size, file) => Picture {
                size: *size,
                pixels: match png(file) {
                    Some(pixels) => pixels.into(),
                    None => Bytes::zeros((size[0] * size[1] * 4) as usize),
                },
            },
        }
    }
}

/// Rows of red, green, blue and alpha.
fn png(file: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(file));
    decoder.set_transformations(png::Transformations::ALPHA | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    match frame.color_type {
        png::ColorType::Rgba => Some(pixels),
        png::ColorType::GrayscaleAlpha => {
            let pairs = pixels.as_chunks::<2>().0.iter();
            Some(
                pairs
                    .flat_map(|&[grey, alpha]| [grey, grey, grey, alpha])
                    .collect(),
            )
        }
        _ => None,
    }
}

/// What the host does to a page as it shows it.
pub struct Acts {
    pub moves: Vec<Moved>,
    /// The scroller that is pulled past its end, and how much that adds to the scale of its content at
    /// its left and its top, or below 0 at its right and its bottom.
    pub pulled: Option<(u32, [f32; 2])>,
    /// The two pages that a finger which goes Back has, first the one beneath, and how they show.
    pub preview: Option<Cards>,
}

pub type Cards = [(u32, Card); 2];

/// A box that the host moves.
#[derive(Clone, Copy)]
pub struct Moved {
    pub node: u32,
    /// How far right and down, in device pixels.
    pub by: [i32; 2],
    /// Its colour now, as 0xRRGGBBAA. A press can change it.
    pub fill: u32,
    /// How opaque it is, of 255, in a whole frame.
    pub shown: u8,
}

pub struct View {
    scene: Snapshot,
    /// What a thread has read of this scene for the page, if no box in it moves.
    first: Option<Read>,
    /// What it has made for that.
    ahead: Option<Ahead>,
    /// The host's palette, if the app has a colour of it.
    palette: Option<colours::Words>,
    vectors: Vectors,
    /// The time on the host's clock, in seconds, and whether a drawing that changes is at its end at once.
    /// None in an app whose drawings have no transition.
    clock: Option<(f64, bool)>,
    /// Whether the last refresh showed a drawing on its way.
    moves: bool,
    pictures: Pictures,
    texts: Texts,
    workers: Workers<Kept>,
    /// The sources of the pictures that the host can give again, by their numbers.
    given: QuickMap<u32, String>,
    fields: Fields,
    controls: Controls,
    /// The engine's faces of Android's fonts, by their index, and those that were opened.
    faces: Vec<String>,
    fonts: QuickMap<u32, Option<Font>>,
    /// The app's own fonts by the names of their faces, and those that it does not have.
    own: HashMap<String, Option<Font>>,
    /// The letters whose fonts the host is to give.
    waits: Vec<LetterKey>,
    /// Whether the host draws every letter.
    by_host: bool,
    /// The letters that the host is to draw, and the one that it draws.
    wanted: Vec<LetterKey>,
    drawing: Option<LetterKey>,
    /// How far each scroller has scrolled, in CSS pixels.
    scrolled: QuickMap<u32, [f32; 2]>,
    gpu: Gpu,
    /// The page, by [`PAGE`], and each dialog, sheet or box that moves, by its node.
    surfaces: QuickMap<u32, Surface>,
    /// The surfaces of what ended, the latest last, each with the node it was for. Their pictures have at most `spare`
    /// pixels together.
    ended: Vec<(u32, Surface)>,
    spare: i64,
    /// The page and each dialog or sheet, with the boxes that the host moves in it.
    roots: QuickMap<u32, Vec<Moved>>,
    /// A page that is gone from the scene, and what moved in it. Whole frames show it in the place of one that does
    /// not show yet.
    left: Vec<Moved>,
    /// Whether a page fades in the last whole frame, whether one did over more than a colour, and what is drawn over it.
    fades: bool,
    mixes: bool,
    veil: Option<Surface>,
    /// The translucent boxes around those that move, for as long as they do. What fades together is one
    /// picture, so what moves in it needs one of its own too.
    faded: QuickSet<u32>,
    /// The canvases, videos, web pages and native views. The host draws each, or cuts a hole for it, in its
    /// place among what is drawn, as it moves a box in its place.
    views: QuickSet<u32>,
    looks: Looks,
    /// How many whole frames were drawn since the last refresh of the page in tiles, and the reverse.
    wholes: u32,
    tiled: u32,
    /// Where the page and the boxes in it are in the last whole frame, by their nodes, and the colour that
    /// is behind them. The next frame shows some of it again.
    stands: Vec<(u32, Stand)>,
    ground: [u8; 3],
    /// The scroller that it stretched.
    pulled: Option<u32>,
    /// What the last whole frame showed of a Back.
    preview: Option<Cards>,
    /// Whether the textures that have its pages are still right.
    same: bool,
    /// Whether the last whole frame waits for a picture.
    busy: bool,
    /// What the view has said that it does not draw.
    said: Said,
}

impl View {
    /// Begins what [`Self::open`] waits for.
    pub fn prepare(cache: PathBuf) {
        Gpu::prepare(cache);
    }

    /// Opens a view that keeps its compiled shaders in a file, which only this app can write. What it gives besides is as
    /// [`Gpu::open`] says.
    pub fn open(cache: PathBuf) -> Result<(Self, Option<Receiver<()>>), String> {
        let (gpu, compiled) = Gpu::open(cache)?;
        let view = Self {
            scene: Snapshot::default(),
            first: None,
            ahead: None,
            palette: None,
            vectors: Vectors::default(),
            clock: None,
            moves: false,
            pictures: Pictures::default(),
            texts: Texts::default(),
            workers: Workers::start(|| ()),
            given: QuickMap::default(),
            fields: Fields::default(),
            controls: Controls::default(),
            faces: vec![],
            fonts: QuickMap::default(),
            own: HashMap::new(),
            waits: vec![],
            by_host: false,
            wanted: vec![],
            drawing: None,
            scrolled: QuickMap::default(),
            gpu,
            surfaces: QuickMap::default(),
            ended: vec![],
            spare: 0,
            roots: QuickMap::default(),
            left: vec![],
            fades: false,
            mixes: false,
            veil: None,
            faded: QuickSet::default(),
            views: QuickSet::default(),
            looks: Looks::default(),
            wholes: 0,
            tiled: 0,
            stands: vec![],
            ground: [0; 3],
            pulled: None,
            preview: None,
            same: false,
            busy: false,
            said: Said::default(),
        };
        Ok((view, compiled))
    }

    /// The face of a letter that waits for its font, which is in the app.
    pub fn face(&self) -> Option<&String> {
        let key = self.waits.first()?;
        self.faces.get(Face::of(key.face).platform()? as usize)
    }

    /// Tiles for a page that is not shown yet.
    pub fn tiles(&mut self) -> Tiles {
        self.gpu.surface().tiles
    }

    /// Gives a font of the app, by the name of its face: its file, its number in it and its axes. Without a
    /// number the host draws each letter of it.
    pub fn font(&mut self, face: String, file: Option<Vec<u8>>, index: Option<u32>, axes: &str) {
        self.by_host = index.is_none();
        let font = index.and_then(|index| {
            let font = file.map(|file| Font::of(Arc::new(file), index, axes));
            let font = font.unwrap_or_else(|| Err("the app has no such file".into()));
            font.map_err(|why| self.say(format!("the font {face}: {why}")))
                .ok()
        });
        self.own.insert(face, font);
        let waits = std::mem::take(&mut self.waits);
        self.letters(waits);
    }

    /// Takes the engine's faces from now on.
    pub fn faces(&mut self, faces: Vec<String>) {
        if !faces.starts_with(&self.faces) {
            self.fonts.clear();
            self.pictures.forget_letters();
            self.wanted.clear();
            self.waits.clear();
        }
        self.faces = faces;
    }

    /// Takes letters in Android's fonts and the app's.
    fn letters(&mut self, letters: Vec<LetterKey>) {
        for key in letters {
            if self.pictures.find_letter(&key).is_none() {
                self.letter(key);
            }
        }
    }

    fn letter(&mut self, key: LetterKey) {
        let face = Face::of(key.face).platform().expect("a face of Android");
        if !self.fonts.contains_key(&face) {
            let name = self.faces.get(face as usize);
            let font = match name.map(|name| (name, self.own.get(name))) {
                Some((_, Some(own))) => own.clone(),
                Some((name, None)) if Font::is_app(name) => return self.waits.push(key),
                Some((name, None)) => Font::open(name).map_err(|why| self.say(why)).ok(),
                None => {
                    self.say("a font without a name".into());
                    None
                }
            };
            self.fonts.insert(face, font);
        }
        let Some(Some(font)) = self.fonts.get(&face) else {
            if self.by_host {
                self.wanted.push(key);
                // Nothing, until the host gives it.
                self.pictures.letter(key, Letter::Form([].into()));
            }
            return;
        };
        let letter = match font.draw(key.glyph, f32::from_bits(key.size)) {
            Drawn::Form(form) => Letter::Form(form.into()),
            Drawn::Picture(file, size, edges) => {
                let number = self.pictures.insert(&format!("letter {key:?}"), size);
                self.workers.insert(number, Kept::Png(size, file));
                Letter::Picture(number, edges)
            }
            Drawn::Layers => {
                self.wanted.push(key);
                // Nothing, until the host gives it.
                Letter::Form([].into())
            }
        };
        self.pictures.letter(key, letter);
    }

    /// The glyph, the size in CSS pixels and the face of a letter that the host is to draw now.
    pub fn wanted(&mut self) -> Option<String> {
        self.drawing = self.wanted.pop();
        let key = self.drawing?;
        let face = Face::of(key.face).platform()?;
        let (size, name) = (f32::from_bits(key.size), self.faces.get(face as usize)?);
        Some(format!("{} {size} {name}", key.glyph))
    }

    /// Gives that letter: a picture of it, and its edges in CSS pixels right and down from the pen.
    pub fn draw(&mut self, bitmap: Bitmap, edges: [f32; 4]) {
        let Some(key) = self.drawing.take() else {
            return;
        };
        let source = format!("letter {key:?}");
        let number = self.pictures.insert(&source, bitmap.size);
        self.workers.insert(number, Kept::Bitmap(bitmap));
        self.pictures.letter(key, Letter::Picture(number, edges));
        self.again();
    }

    /// Gives the edges of that letter in the place of a picture.
    pub fn edges(&mut self, edges: &[f32]) {
        if let Some(key) = self.drawing.take() {
            self.pictures.letter(key, Letter::Form(form(edges).into()));
            self.again();
        }
    }

    /// Takes a revision, and the letters of its new lines that [`lent`] gives.
    pub fn apply(&mut self, revision: &Revision, first: Option<First>, letters: Vec<LetterKey>) {
        self.letters(letters);
        (self.first, self.ahead) = (None, None);
        let course = self.vectors.course.get_mut();
        let drawn: HashMap<_, _> = course
            .nodes()
            .map(|node| (node, element(&self.scene, node)))
            .collect();
        if let Some(first) = first {
            (self.scene, self.texts) = (first.scene, first.texts);
            (self.first, self.ahead) = (Some(first.page), first.ahead);
        } else if let Err(why) = self.texts.apply(&mut self.scene, revision) {
            self.scene = Snapshot::default();
            self.faded.clear();
            log(&format!(
                "The uniform renderer cannot read the scene: {why}"
            ));
        }
        course.retain(|node| drawn[&node] == element(&self.scene, node));
        let items = (0..self.scene.node_count()).filter_map(|at| self.scene.item_at(at));
        let canvas = cfg!(exact_app_canvas).then_some(Kind::Canvas as u32);
        let views = items.filter(|item| {
            canvas
                .iter()
                .chain(&VIEWS)
                .any(|kind| *kind == item.node.kind)
        });
        self.views = views.map(|item| item.node.node).collect();
        symbols(&self.scene, &mut self.vectors);
        self.changed();
    }

    /// Shows boxes where the host has them now, which can be between two layouts. The host gives each one
    /// again after a revision, and once more where the layout has it.
    pub fn place(&mut self, boxes: impl IntoIterator<Item = Placed>) {
        let mut moved = false;
        for placed in boxes {
            moved |= self.scene.place(placed);
        }
        if moved {
            (self.first, self.ahead) = (None, None);
            self.changed();
        }
    }

    /// Says before a refresh what time it is on the host's clock, in seconds, in an app whose drawings can
    /// have a transition. With `still`, one that changes is at its end at once.
    pub fn course(&mut self, now: f64, still: bool) {
        self.clock = Some((now, still));
    }

    /// Gives the palette that the platform's colours are from.
    pub fn colours(&mut self, palette: Option<colours::Words>) {
        self.palette = palette;
        self.again();
    }

    /// Gives the app's vector drawings, as the build encodes them for Android.
    pub fn drawings(&mut self, catalogue: &[u8]) {
        match shapes::Drawing::read_catalogue(catalogue) {
            Ok(drawings) => {
                for (site, drawing) in drawings {
                    self.vectors.insert(site, drawing);
                }
            }
            Err(why) => self.say(why.into()),
        }
        self.again();
    }

    /// Gives the picture that the scene names by `source`, a new one of it, or the same one again after
    /// it was let go of.
    pub fn picture(&mut self, source: &str, bitmap: Bitmap) {
        let mut given = self.given.iter();
        let before = given.find_map(|(number, of)| (of == source).then_some(*number));
        let same = before.filter(|number| {
            !self.workers.holds(*number) && self.pictures.size(source) == Some(bitmap.size)
        });
        let number = same.unwrap_or_else(|| {
            // A surface lowers its page again for one that it lacks.
            if before.is_some() {
                self.forget(source);
                self.again();
            }
            self.pictures.insert(source, bitmap.size)
        });
        self.given.insert(number, source.into());
        self.workers.insert(number, Kept::Bitmap(bitmap));
    }

    /// Takes what a pointer changes from now on.
    pub fn set_looks(&mut self, looks: Looks) {
        self.looks = looks;
        self.again();
    }

    /// Takes the nodes of all text fields in scrollers.
    pub fn set_fields(&mut self, nodes: &[u32]) {
        if self.fields.set(nodes, &mut self.pictures) {
            self.again();
        }
    }

    /// Whether the host is to draw a text field for whole frames.
    pub fn lacks_field(&self, node: u32) -> bool {
        self.fields.lacks(node, |surface, key| {
            let surface = self.surfaces.get(&surface);
            surface.is_some_and(|surface| surface.tiles.has(key))
        })
    }

    /// Takes a picture of a text field in a scroller, or of what is in a control.
    pub fn draw_field(&mut self, node: u32, bitmap: &Bitmap, moves: bool) {
        let (size, mut pixels) = (bitmap.size, bitmap.pixels());
        // A control that moves has other pixels in each whole frame, and nothing is lowered again for them.
        if moves {
            match self.controls.replace(node, size, pixels) {
                Ok(surface) => {
                    if let Some(Surface { tiles, .. }) = self.surfaces.get_mut(&surface) {
                        self.controls
                            .give(surface, |key, pixels| match tiles.has(&key) {
                                true => tiles.repaint(&key, pixels),
                                false => tiles.give(key, pixels),
                            });
                    }
                    return;
                }
                Err(back) => pixels = back,
            }
        }
        let pictures = &mut self.pictures;
        if match self.controls.holds(node) {
            true => self.controls.draw(node, size, pixels, pictures),
            false => self.fields.draw(node, size, pixels, pictures),
        } {
            self.again();
        }
    }

    /// Gives the nodes of the controls that show and that the host is to draw. Then the page is to be drawn
    /// once more.
    pub fn wanted_controls(&mut self) -> Vec<u32> {
        self.controls.take_wanted()
    }

    /// Lets go of what only the next scroll could use, once nothing was drawn for a while. Says whether
    /// a whole frame is on the screen, so that the host's window shows nothing.
    pub fn rest(&mut self) -> bool {
        match self.wholes {
            0 => self.gpu.end_ring(),
            _ => {
                self.drop_tiles();
                self.gpu.rest_ring();
            }
        }
        // Once the host has drawn a page, it also goes on with what Back does.
        self.gpu.calm(self.wholes == 0 || !self.gpu.has_window());
        if self.pulled.is_some() {
            // The next frame draws again what this one stretched, as that is gone.
            self.stands.clear();
        }
        self.workers.age();
        self.leave();
        let surfaces = self.surfaces.values_mut();
        let ended = self.ended.iter_mut().map(|(_, surface)| surface);
        surfaces.chain(ended).for_each(|it| self.gpu.rest(it));
        self.wholes > 0 && self.gpu.is_shown()
    }

    /// Lets go of a picture that all was made of that is wanted, and gives its source, so that the host
    /// can too. After the last one it gives none, and those that were made since are for the next time.
    pub fn let_go(&mut self) -> Option<&String> {
        let given = &self.given;
        let Some(number) = self.workers.let_go(|number| given.contains_key(number)) else {
            self.workers.age();
            return None;
        };
        self.given.get(&number)
    }

    /// Lets go of a picture that the host has no room for. Whether no thread reads its pixels.
    pub fn drop(&mut self, source: &str) -> bool {
        let given = self.given.iter().find(|(_, of)| *of == source);
        given.is_none_or(|(&number, _)| self.workers.release(number))
    }

    /// Gives the source of a picture that is wanted again.
    pub fn missing(&mut self) -> Option<&String> {
        let number = self.workers.missing()?;
        self.given.get(&number)
    }

    /// Forgets a picture that the scene names no more.
    pub fn forget(&mut self, source: &str) {
        if let Some(number) = self.pictures.remove(source) {
            self.workers.remove(number);
            self.given.remove(&number);
            self.end_pictures(&[number]);
        }
    }

    /// Frees the textures of pictures that nothing names any longer. Without this they would stay until
    /// there is no room for others.
    fn end_pictures(&mut self, numbers: &[u32]) {
        let mut frame = ends(std::iter::empty());
        let ended = self.ended.iter_mut().map(|(_, surface)| surface);
        let left = |node: &u32| self.left.iter().any(|part| part.node == *node);
        let surfaces = self.surfaces.iter_mut();
        let surfaces = surfaces.filter_map(|(node, it)| (!left(node)).then_some(it));
        for surface in surfaces.chain(ended) {
            for number in numbers {
                surface.tiles.end_picture(*number, &mut frame);
            }
        }
        if !frame.commands.is_empty() {
            self.gpu.give(frame, vec![]);
        }
    }

    pub fn scroll(&mut self, node: u32, to: [f32; 2]) {
        self.scrolled.insert(node, to);
    }

    /// Whether [`Self::missing`] gives a picture now, and whether [`Self::gone`] gives textures.
    /// The last says whether [`Self::wanted_controls`] does.
    pub fn asks(&self) -> [bool; 3] {
        [
            self.workers.misses(),
            self.gpu.has_gone(),
            self.controls.wants(),
        ]
    }

    /// Ends the pictures of the text fields and controls that are gone or look different.
    fn end_drawn(&mut self) {
        let mut ended = self.fields.take_ended();
        if !self.controls.is_empty() {
            let stays = |node| self.scene.item(node).is_some();
            ended.extend(self.controls.end(stays, &mut self.pictures));
        }
        if !ended.is_empty() {
            self.end_pictures(&ended);
        }
    }

    /// Shows the page for 0, or the dialog or sheet `top`, over `ground` or over what is behind it.
    /// `moves` has the boxes in it that the host moves now, or may move soon. Whether to call this
    /// again for the next refresh, though nothing else changes.
    pub fn refresh(
        &mut self,
        top: u32,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: Option<[u8; 3]>,
        moves: Vec<Moved>,
    ) -> bool {
        // The host can show its view before the first scene.
        if self.scene.header.revision == 0 {
            return false;
        }
        self.moves = false;
        if self.roots.insert(top, moves).is_none() {
            self.begin(top);
            self.changed();
        }
        if top == PAGE {
            self.left.clear();
            self.spare = SPARE * i64::from(size.width) * i64::from(size.height);
            (self.tiled, self.wholes) = (self.tiled + 1, 0);
            if self.tiled == SETTLED {
                self.gpu.end_ring();
            }
        }
        self.end_drawn();
        self.controls.was_asked();
        self.split();
        self.take();
        let by = match self.scene.window_frame(top) {
            Some((x, y, ..)) if top != PAGE => [-x, -y],
            _ => [0.; 2],
        };
        let look = Look {
            scheme,
            scale,
            by,
            fill: None,
            fields: false,
            face: false,
        };
        loop {
            let busy = self.show(top, [0; 2], size, ground, look);
            // Drawing can find a translucent box around one that moves.
            if !self.split() {
                return busy || self.moves || !self.wanted.is_empty();
            }
        }
    }

    /// Takes the window beneath the host's view, or none when that is gone.
    pub fn window(&mut self, screen: Option<Screen>) {
        self.gpu.window(screen);
    }

    /// Draws all that the page shows as one frame of the window beneath the host's view, and gives what
    /// [`Self::refresh`] does. None, and it draws nothing, when a box on the screen is not among those
    /// that the host moves: then only the host can show it. With `waits` the window system has the
    /// frame when this returns.
    pub fn whole(
        &mut self,
        size: Size,
        scale: f32,
        scheme: Scheme,
        ground: [u8; 3],
        acts: Acts,
        due: Due,
    ) -> Option<bool> {
        if self.scene.header.revision == 0 || !self.gpu.has_window() {
            return None;
        }
        if due.from != 0 && self.gpu.is_behind() {
            return Some(true);
        }
        self.moves = false;
        let fades = acts.moves.iter().any(|it| 0 < it.shown && it.shown < 255);
        if fades && self.mixes {
            return None;
        }
        let left = self.left.first().map(|left| left.node);
        if !acts.moves.iter().any(|moved| Some(moved.node) == left) {
            self.left.clear();
        }
        self.spare = SPARE * i64::from(size.width) * i64::from(size.height);
        if self.roots.insert(PAGE, acts.moves).is_none() {
            self.begin(PAGE);
            self.changed();
        }
        self.end_drawn();
        self.split();
        self.take();
        let look = Look {
            scheme,
            scale,
            by: [0.; 2],
            fill: None,
            fields: !self.fields.is_empty(),
            face: false,
        };
        let screen = [0, 0, size.width as i32, size.height as i32];
        // A page that changed is made in the memory of the frame.
        let page = self.surfaces.get_mut(&PAGE).expect("the page's surface");
        self.gpu.reuse(page);
        let mut stands = vec![];
        loop {
            stands.clear();
            if !self.ready(size, PAGE, [0; 2], screen, look, &mut stands) {
                return None;
            }
            // Lowering can find a translucent box around one that moves.
            if !self.split() {
                break;
            }
        }
        if self.controls.waits() {
            return Some(true);
        }
        let port = acts
            .pulled
            .and_then(|(node, _)| self.port(node, PAGE, [0; 2], screen, scale));
        if port.is_some_and(|port| port.round.is_some() || acts.preview.is_some()) {
            return None;
        }
        let pull = port
            .zip(acts.pulled)
            .map(|(port, (_, by))| self.pull(&port, by, scale));
        // Nothing of a page that fades is as it was.
        let fades = fades || !self.left.is_empty();
        let changes = std::mem::replace(&mut self.fades, fades) || fades;
        let last = self.gpu.last(size);
        let last = last.filter(|_| self.ground == ground && !changes);
        let copy = last.and_then(|from| Some((self.copies(size, &stands)?, from)));
        let before = std::mem::replace(&mut self.pulled, pull.map(|pull| pull.node));
        let previewed = std::mem::replace(&mut self.preview, acts.preview).is_some();
        let swiped = previewed || acts.preview.is_some();
        self.same = previewed && !self.busy && copy.is_some_and(|(again, _)| again.is_all(size));
        (self.stands, self.ground) = (stands, ground);
        let page = self.surfaces.get_mut(&PAGE).expect("the page's surface");
        let mut whole = Whole::new(size, ground, &mut page.tiles);
        match (pull, copy) {
            (Some(pull), copy) => {
                let same = copy.is_some_and(|(again, _)| again.is_all(size));
                let again = same && before == Some(pull.node);
                whole.stretch(Pull { again, ..pull });
            }
            // Nothing in a frame that is stretched is where it is in the next, nor in one of a Back.
            (None, Some((again, from))) if before.is_none() && !swiped => whole.copy(again, from),
            _ => {}
        }
        if acts.preview.is_none() {
            self.gpu.copier.end_pages(whole.frame());
        }
        let busy = self.add(&mut whole, PAGE, [0; 2], screen, look, false);
        self.busy = busy;
        self.gpu.show(whole, size, due);
        (self.wholes, self.tiled) = (self.wholes + 1, 0);
        if self.wholes == SETTLED {
            self.drop_tiles();
        }
        Some(busy || self.moves || !self.wanted.is_empty())
    }

    /// What of the last whole frame is shown again by one that has the surfaces at `stands`.
    fn copies(&self, size: Size, stands: &[(u32, Stand)]) -> Option<Again> {
        fn find(stands: &[(u32, Stand)], node: u32) -> Option<&Stand> {
            let mut stands = stands.iter();
            stands.find_map(|(it, stand)| (*it == node).then_some(stand))
        }
        let pages = stands.iter().filter_map(|(node, now)| {
            let page = &self.surfaces.get(node)?.tiles;
            let was = find(&self.stands, *node);
            Some(Stood { page, now, was })
        });
        let gone = self.stands.iter();
        let gone = gone.filter(|(node, _)| find(stands, *node).is_none());
        let gone: Vec<&Stand> = gone.map(|(_, stand)| stand).collect();
        again(size, &pages.collect::<Vec<_>>(), &gone)
    }

    /// Makes a surface that is moved by `at`, and those in it, ready to be drawn, and adds where they are
    /// to `stands`. Whether a whole frame can show what is in `clip` of them.
    fn ready(
        &mut self,
        size: Size,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        look: Look,
        stands: &mut Vec<(u32, Stand)>,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return true;
        };
        self.update(node, &mut surface, look, size, at);
        self.fields.give(node, to(&mut surface));
        let scrolled = self.scrolled(look.scale);
        let shows = node == PAGE || meets(surface.extent, at, clip);
        if shows && !self.controls.is_empty() {
            let wanted = surface.tiles.wanted(size, at, clip, &scrolled);
            wanted.iter().for_each(|key| {
                self.controls.want(key);
            });
        }
        let places = shows.then(|| surface.tiles.places(at, clip, &scrolled));
        if self.moved(node).is_some_and(|moved| moved.shown == 0) {
            let wanted = surface.tiles.wanted(size, at, clip, &scrolled);
            self.ask(&mut surface, wanted);
        } else if shows {
            let stand = surface.tiles.stand(size, at, clip, &scrolled);
            stands.push((node, stand));
        }
        self.surfaces.insert(node, surface);
        places.into_iter().flatten().all(|place| {
            if place.clip[0] >= place.clip[2] || place.clip[1] >= place.clip[3] {
                return true;
            }
            let moved = self.moved(place.node);
            let by = moved.map_or([0; 2], |moved| moved.by);
            let at = [0, 1].map(|i| place.offset[i] + by[i]);
            let fill = moved.map(|moved| moved.fill);
            let face = true;
            let look = Look { fill, face, ..look };
            if moved.is_some() && place.round.is_none() {
                return self.ready(size, place.node, at, place.clip, look, stands);
            }
            let Some(mut surface) = self.surfaces.remove(&place.node) else {
                return true;
            };
            self.update(place.node, &mut surface, look, size, at);
            // A turn or a scale can take it as far as its own size beyond its edges.
            let [left, top, right, bottom] = surface.extent;
            let (width, height) = (right - left, bottom - top);
            let around = [left - width, top - height, right + width, bottom + height];
            self.surfaces.insert(place.node, surface);
            !meets(around, at, place.clip)
        })
    }

    /// Adds what is in `clip` of a surface that is moved by `at` to a frame, and what is in it, which a
    /// scroller that is stretched may hold. Whether a picture is still to come.
    fn add(
        &mut self,
        whole: &mut Whole,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        look: Look,
        holds: bool,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return false;
        };
        let scrolled = self.scrolled(look.scale);
        let places = surface.tiles.places(at, clip, &scrolled);
        let (mut spans, wanted) = surface.tiles.whole(whole, at, clip, &scrolled);
        self.ask(&mut surface, wanted);
        let mut busy = !surface.asked.is_empty();
        let count = places.len();
        for (over, place) in places.into_iter().enumerate() {
            surface.tiles.draw(whole, &mut spans, over);
            whole.hold(holds || spans.holds(over));
            let Some(moved) = self.shows(place.node) else {
                continue;
            };
            let Moved {
                node, by, shown, ..
            } = moved;
            let at = [0, 1].map(|i| place.offset[i] + by[i]);
            let extent = self.surfaces.get(&node).map(|it| it.extent);
            let fill = Some(moved.fill);
            let look = Look { fill, ..look };
            if let Some(cards) = self.preview
                && let Some(page) = cards.iter().position(|it| it.0 == node)
            {
                busy |= self.show_card(whole, &cards, page, at, place.clip, look);
            } else if shown > 0 && extent.is_some_and(|extent| meets(extent, at, place.clip)) {
                // Before the page is drawn, which can give the whole frame its own colour.
                let veil = (shown < 255).then(|| Page::veil(whole, place.clip, 255 - shown));
                self.mixes |= veil.is_some() && !whole.is_plain(place.clip);
                let holds = holds || spans.holds(over);
                busy |= self.add(whole, node, at, place.clip, look, holds);
                if let Some(veil) = veil {
                    self.veil(whole, &veil, place.clip);
                }
            }
            whole.hold(holds);
        }
        surface.tiles.draw(whole, &mut spans, count);
        self.surfaces.insert(node, surface);
        busy
    }

    /// Shows a page of [`Self::preview`], drawn again if anything in the frame changed, and over the one beneath
    /// what the other was if that has left the scene. Whether a picture is still to come.
    fn show_card(
        &mut self,
        whole: &mut Whole,
        cards: &Cards,
        page: usize,
        at: [i32; 2],
        clip: [i32; 4],
        look: Look,
    ) -> bool {
        let (node, card) = &cards[page];
        let mut busy = false;
        if !self.same || !self.gpu.copier.has_page(page) {
            let size = whole.size();
            let mut own = Whole::clear(size, std::mem::take(whole.frame()));
            let (x, y, width, height) = self.scene.window_frame(*node).unwrap_or_default();
            let edges = [x, y, x + width, y + height].map(|edge| (edge * look.scale).round());
            let edges = std::array::from_fn(|i| edges[i] + at[i % 2] as f32);
            let target = self.gpu.copier.page(own.frame(), page, size, edges);
            busy = self.add(&mut own, *node, at, clip, look, false);
            *whole.frame() = own.end(target);
        }
        // The one beneath moves and is dark only in its own box, and so does one that has left.
        let copier = &self.gpu.copier;
        copier.show_page(whole, page, card, clip, page == 0);
        let (above, card) = &cards[1];
        if page == 0 && self.moved(*above).is_none() {
            copier.show_page(whole, 1, card, clip, true);
        }
        busy
    }

    /// Draws what is behind a page over it again, as if the page were less opaque.
    fn veil(&mut self, whole: &mut Whole, page: &Page, clip: [i32; 4]) {
        let mut veil = self.veil.take().unwrap_or_else(|| self.gpu.surface());
        veil.tiles.show(page).expect("a page of one box");
        let (mut spans, _) = veil.tiles.whole(whole, [0; 2], clip, |_| [0; 2]);
        veil.tiles.draw(whole, &mut spans, 0);
        self.veil = Some(veil);
    }

    /// Keeps what shows a page that is about to leave the scene, for as long as whole frames name it among what moves.
    /// Whether they can show it.
    pub fn keep(&mut self, node: u32) -> bool {
        if self.mixes || !self.stands.iter().any(|(it, _)| *it == node) {
            return false;
        }
        let around = |at| std::iter::successors(Some(at), |at| self.scene.parent(*at));
        let inner = |it: &&u32| **it != node && around(**it).any(|it| it == node);
        let parts = self.surfaces.keys().filter(inner);
        let parts = std::iter::once(&node).chain(parts);
        self.left = parts.filter_map(|it| self.moved(*it)).collect();
        true
    }

    /// Where a scroller shows that is in a surface which is moved by `at` and shows in `clip`, or in one
    /// in that.
    fn port(
        &self,
        scroller: u32,
        node: u32,
        at: [i32; 2],
        clip: [i32; 4],
        scale: f32,
    ) -> Option<Port> {
        let tiles = &self.surfaces.get(&node)?.tiles;
        let scrolled = self.scrolled(scale);
        let port = tiles.port(scroller, at, clip, &scrolled);
        port.or_else(|| {
            let mut places = tiles.places(at, clip, &scrolled).into_iter();
            places.find_map(|place| {
                let by = self.moved(place.node)?.by;
                let at = [0, 1].map(|i| place.offset[i] + by[i]);
                self.port(scroller, place.node, at, place.clip, scale)
            })
        })
    }

    fn pull(&self, port: &Port, by: [f32; 2], scale: f32) -> Pull {
        let (x, y, width, height) = self.scene.window_frame(port.node).unwrap_or_default();
        let corner = [0, 1].map(|i| ([x, y][i] * scale).round() + port.offset[i] as f32);
        let size = [width, height].map(|side| (side * scale).round());
        let clip = std::array::from_fn(|i| match i {
            0 | 1 => port.clip[i].max(corner[i] as i32),
            _ => port.clip[i].min((corner[i - 2] + size[i - 2]) as i32),
        });
        Pull {
            node: port.node,
            corner,
            size,
            by,
            clip,
            again: false,
        }
    }

    /// What shows in the place of a box that the host moves: that, or the page that was there before. One fades away
    /// before the other comes.
    fn shows(&self, node: u32) -> Option<Moved> {
        let moved = self.moved(node)?;
        let left = self.left.first().filter(|_| moved.shown == 0);
        left.map_or(Some(moved), |left| self.moved(left.node))
    }

    fn moved(&self, node: u32) -> Option<Moved> {
        let mut moves = self.roots.values().flatten().chain(&self.left);
        moves.find(|moved| moved.node == node).copied()
    }

    /// Lets go of the tiles of the page and of the boxes in it, but not of a dialog's.
    fn drop_tiles(&mut self) {
        let mut nodes = vec![PAGE];
        while let Some(node) = nodes.pop() {
            if let Some(surface) = self.surfaces.get_mut(&node) {
                nodes.extend(surface.tiles.apart());
                self.gpu.drop_tiles(surface);
            }
        }
        for (_, surface) in &mut self.ended {
            self.gpu.clear(surface);
        }
    }

    /// Draws a box as the scene has it now, though the host may be about to take it away. Then
    /// [`Self::shown`] has it until the next refresh. Whether [`Self::wanted_controls`] gives some of those in
    /// it, for which this is to be called once more.
    pub fn still(&mut self, node: u32, size: Size) -> bool {
        let looks = self.surfaces.values().find_map(|surface| surface.lowered);
        let (Some(look), Some((x, y, ..))) = (looks, self.scene.window_frame(node)) else {
            return false;
        };
        let has = self.surfaces.contains_key(&node);
        if has && !self.controls.was_asked() {
            return false;
        }
        if !has {
            self.begin(node);
        }
        let at = [x + look.by[0], y + look.by[1]].map(|at| -(at * look.scale) as i32);
        let look = Look {
            fill: None,
            face: false,
            ..look
        };
        // The pictures in it are at most this far away.
        for _ in 0..30 {
            self.take();
            if !self.show(node, at, size, None, look) || self.controls.wants() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.controls.wants()
    }

    /// Takes the pictures that the workers have made.
    fn take(&mut self) {
        let surfaces = &mut self.surfaces;
        self.workers.give(usize::MAX, |key, pixels| {
            let asked = surfaces.values_mut();
            let mut asked = asked.filter_map(|it| it.asked.remove(&key).then_some(&mut it.tiles));
            let Some(first) = asked.next() else { return };
            asked.for_each(|tiles| tiles.give(key, pixels.clone()));
            first.give(key, pixels);
        });
    }

    /// Gives a surface of its own to each box that moves, and to no other. Whether that changed any.
    fn split(&mut self) -> bool {
        let hosts = self.roots.values().flatten().map(|moved| moved.node);
        let mut parts: QuickSet<u32> = movers(&self.scene)
            .chain(hosts)
            .chain(self.views.iter().copied())
            .collect();
        let around =
            |part| std::iter::successors(self.scene.parent(part), |at| self.scene.parent(*at));
        self.faded.retain(|faded| {
            parts
                .iter()
                .any(|part| around(*part).any(|at| at == *faded))
        });
        parts.extend(&self.faded);
        parts.retain(|node| {
            !self.roots.contains_key(node) && self.scene.window_frame(*node).is_some()
        });
        if parts.len() > MOST {
            self.say(format!("more than {MOST} boxes that move"));
            parts = parts.into_iter().take(MOST).collect();
        }
        parts.extend(self.left.iter().map(|part| part.node));
        let shown = |node: &&u32| !self.roots.contains_key(node);
        let shown: QuickSet<u32> = self.surfaces.keys().filter(shown).copied().collect();
        if shown == parts {
            return false;
        }
        shown.difference(&parts).for_each(|node| self.finish(*node));
        parts.difference(&shown).for_each(|node| self.begin(*node));
        self.changed();
        true
    }

    fn begin(&mut self, node: u32) {
        let same = self.ended.iter().position(|(was, _)| *was == node);
        let gone = |(was, _): &(u32, Surface)| self.scene.item(*was).is_none();
        let at = same
            .or_else(|| self.ended.iter().position(gone))
            .or((self.ended.len() > ENDED).then_some(0));
        let mut surface = match at {
            Some(at) => self.ended.remove(at).1,
            None => self.gpu.surface(),
        };
        surface.changed = true;
        self.surfaces.insert(node, surface);
    }

    fn finish(&mut self, node: u32) {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return;
        };
        // A worker can finish while this surface is absent. Its next draw asks again for what it needs.
        surface.asked.clear();
        self.ended.push((node, surface));
        if let Some(at) = self.ended.len().checked_sub(ENDED + 1) {
            self.gpu.clear(&mut self.ended[at].1);
        }
        self.leave();
    }

    /// Lets go of the tiles of what left the scene, and of the pictures of all that ended that are too many. The latest
    /// keeps its own first. What left does not come back, but the next page is often the one before, which shows the
    /// same pictures, and [`Self::begin`] gives it that surface.
    fn leave(&mut self) {
        let mut frame = ends(std::iter::empty());
        let (mut spare, mut left) = (self.spare, self.spare / SPARE);
        for (node, surface) in self.ended.iter_mut().rev() {
            let room = if self.scene.item(*node).is_some() {
                &mut spare
            } else {
                self.gpu.clear(surface);
                &mut left
            };
            *room -= surface.tiles.keep(*room, &mut frame);
        }
        if !frame.commands.is_empty() {
            self.gpu.give(frame, vec![]);
        }
    }

    /// Draws what a surface shows, and the boxes in it that move. `at` is how far it is moved, in
    /// device pixels, but for turns and scales.
    fn show(
        &mut self,
        node: u32,
        at: [i32; 2],
        size: Size,
        ground: Option<[u8; 3]>,
        look: Look,
    ) -> bool {
        let Some(mut surface) = self.surfaces.remove(&node) else {
            return false;
        };
        self.update(node, &mut surface, look, size, at);
        let scrolled = self.scrolled(look.scale);
        let mut busy = false;
        let root = self.roots.contains_key(&node);
        if root || reaches(surface.extent, at, size) {
            // The surface of a dialog can have been that of a box that moved, which looks elsewhere.
            let corner = if root {
                [0; 2]
            } else {
                window(surface.extent, at, size)
            };
            surface.tiles.look_at(corner);
            let (wanted, more) = surface.draw(&mut self.gpu, size, ground, scrolled);
            self.ask(&mut surface, wanted);
            busy = more || !surface.asked.is_empty();
        } else {
            surface.skip();
        }
        let parts = surface.parts.clone();
        self.surfaces.insert(node, surface);
        for part in parts {
            let moved = self.moved(part.node);
            let by = moved.map_or([0; 2], |moved| moved.by);
            let fill = moved.map(|moved| moved.fill);
            let at = std::array::from_fn(|i| at[i] + part.offset[i] + by[i]);
            busy |= self.show(part.node, at, size, None, Look { fill, ..look });
        }
        busy
    }

    /// How far each scroller has moved its content, in device pixels.
    fn scrolled(&self, scale: f32) -> impl Fn(u32) -> [i32; 2] + use<> {
        let by = |by: &f32| -(by * scale).round() as i32;
        let all = self.scrolled.iter();
        let all: QuickMap<u32, [i32; 2]> =
            all.map(|(node, [x, y])| (*node, [by(x), by(y)])).collect();
        move |node| all.get(&node).copied().unwrap_or_default()
    }

    /// Asks for pictures. The host gives again what is missing, and has this drawn then.
    fn ask(&mut self, surface: &mut Surface, wanted: Vec<RasterKey>) {
        // The host draws a field when it shows.
        let wanted = wanted
            .into_iter()
            .filter(|key| self.fields.of(key).is_none() && !self.controls.want(key));
        let wanted: Vec<RasterKey> = wanted.collect();
        let there = wanted.iter().filter(|key| self.workers.has(key));
        surface.asked.extend(there);
        self.workers.ask(wanted);
    }

    /// Reads and lowers a surface again if the scene or its look has changed.
    fn update(&mut self, node: u32, surface: &mut Surface, look: Look, size: Size, at: [i32; 2]) {
        if surface.changed {
            let others = self.surfaces.keys().copied().filter(|&other| other != PAGE);
            let others: Vec<_> = others.collect();
            let part = Part {
                top: (node != PAGE).then_some(node),
                apart: &others,
                ..Part::default()
            };
            let whole = node == PAGE && others.is_empty();
            let first = self.first.take().filter(|_| whole);
            match first.map_or_else(|| first::read(&mut self.texts, &self.scene, part), Ok) {
                Ok(read) => surface.read = Some(read),
                Err(why) => self.say(why),
            }
            (surface.changed, surface.lowered) = (false, None);
            let ahead = self.ahead.take();
            if let Some(ahead) = ahead.filter(|it| {
                whole
                    && self.looks.all().is_empty()
                    && !self.looks.contrast
                    && (it.look, it.palette) == (look, self.palette)
            }) {
                (surface.tiles, surface.lowered) = (ahead.tiles, Some(look));
                surface.extent = surface.tiles.extent();
            }
        }
        let own = || {
            let mut display = surface.read.as_ref()?.display.iter();
            display.find(|drawing| drawing.node == node)
        };
        let face = look.face && own().is_some_and(is_control);
        let look = Look { face, ..look };
        let scrolled = |node: u32| {
            let by = self.scrolled.get(&node).copied().unwrap_or_default();
            by.map(|by| -(by * look.scale).round() as i32)
        };
        let is_past = surface.moved.is_some() && surface.moved != self.clock.map(|(now, _)| now);
        if is_past
            || surface.lowered != Some(look)
            || surface.tiles.lacks(size, at, &self.pictures, scrolled)
        {
            self.lower(node, surface, look);
        }
        self.moves |= surface.moved.is_some();
        self.controls.give(node, to(surface));
    }

    fn lower(&mut self, node: u32, surface: &mut Surface, look: Look) {
        surface.lowered = Some(look);
        let Some(read) = &surface.read else {
            return;
        };
        let mut clippers = read.clippers.clone();
        for clipper in &mut clippers {
            clipper.clip.0 += look.by[0];
            clipper.clip.1 += look.by[1];
        }
        for drawing in &read.display {
            if drawing.unread == Some(APART) {
                let around = drawing.faded.as_deref();
                let faded = std::iter::successors(around, |faded| faded.around.as_deref());
                self.faded.extend(faded.map(|faded| faded.node));
            }
        }
        let mut display = Cow::Borrowed(&read.display);
        if look.fields
            && display
                .iter()
                .any(|drawing| self.fields.holds(drawing.node))
        {
            let display = display.to_mut().iter_mut();
            self.fields.show(display, look.scale, &mut self.pictures);
        }
        let has_controls = display.iter().any(is_control);
        if has_controls {
            let at = (look.scale, look.by);
            let filled = colours::picker(&self.scene, self.palette.as_ref());
            let hosts = Some(node).filter(|_| !look.face);
            self.controls
                .show(display.to_mut(), hosts, at, filled, &mut self.pictures);
        }
        let (pictures, vectors) = (&self.pictures, &self.vectors);
        if let Some(fill) = look.fill {
            let own = display.to_mut().iter_mut().filter(|it| it.node == node);
            for drawing in own {
                let paint = drawing.paint.get_or_insert_default();
                (paint.background_light, paint.background_dark) = (fill, fill);
            }
        }
        let given = (self.palette.as_ref(), &self.looks);
        if let Some((now, still)) = self.clock {
            vectors.course.borrow_mut().seek(now, still);
        }
        let (page, refused) =
            look.lower(&self.scene, given, &display, &clippers, pictures, vectors);
        let moves = vectors.course.borrow().moves();
        surface.moved = self.clock.map(|(now, _)| now).filter(|_| moves);
        refused.into_iter().for_each(|why| self.say(why));
        if look.fields {
            self.fields.place(node, &page.images);
        }
        if has_controls {
            self.controls.place(node, &page.images);
        }
        if let Err(why) = surface.tiles.show(&page) {
            self.say(why);
        }
        surface.extent = surface.tiles.extent();
        let apart = read.display.iter().filter(|it| it.unread == Some(APART));
        for (x, y, width, height) in apart.filter_map(|it| self.scene.window_frame(it.node)) {
            let [left, top] = [x + look.by[0], y + look.by[1]];
            let edges = [left, top, left + width, top + height].map(|edge| edge * look.scale);
            surface.extent = around(surface.extent, edges);
        }
    }

    /// What the last refresh shows of the page for 0, of a dialog, or of a box that moves in one, as
    /// [`Surface::shown`] writes it.
    pub fn shown(&self, node: u32) -> Vec<i32> {
        let surface = self.surfaces.get(&node);
        let Some((surface, look)) = surface.and_then(|it| Some((it, it.lowered?))) else {
            return vec![0; 4];
        };
        let corner = |node| {
            let (x, y, ..) = self.scene.window_frame(node).unwrap_or_default();
            [(x + look.by[0]) * look.scale, (y + look.by[1]) * look.scale]
        };
        let scrolls = |node| {
            let item = self.scene.item(node);
            item.is_some_and(|item| item.node.flags & flag::SCROLLS != 0)
        };
        surface.shown(node, corner, scrolls)
    }

    /// The textures that are gone, as [`Gpu::gone`] gives them.
    pub fn gone(&mut self) -> Vec<i32> {
        self.gpu.gone()
    }

    /// The memory of a tile's texture.
    pub fn tile(&self, texture: u32) -> Option<LayerMemory> {
        self.gpu.drawn.get(&texture).cloned()
    }

    /// Forgets the page or a dialog, whose view is gone.
    pub fn end(&mut self, top: u32) {
        self.roots.remove(&top);
        self.finish(top);
        self.changed();
    }

    /// Reads the scene again for what is shown at its next refresh.
    fn changed(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.changed = true;
        }
    }

    /// Lowers what is shown again at its next refresh.
    fn again(&mut self) {
        for surface in self.surfaces.values_mut() {
            surface.lowered = None;
        }
    }

    fn say(&mut self, why: String) {
        if self.said.is_new(&why) {
            log(&format!("The uniform renderer leaves this out: {why}"));
        }
    }
}

/// Gives a surface the pixels of pictures that it does not have.
fn to(surface: &mut Surface) -> impl FnMut(RasterKey, Bytes) {
    |key, pixels| {
        if !surface.tiles.has(&key) {
            surface.tiles.give(key, pixels);
        }
    }
}

/// The edges, in whole pixels, around those of what a surface shows and of a box in it that moves.
fn around(extent: [i32; 4], [left, top, right, bottom]: [f32; 4]) -> [i32; 4] {
    let edges = [left.floor(), top.floor(), right.ceil(), bottom.ceil()].map(|edge| edge as i32);
    match extent[0] < extent[2] && extent[1] < extent[3] {
        true => std::array::from_fn(|i| match i {
            0 | 1 => extent[i].min(edges[i]),
            _ => extent[i].max(edges[i]),
        }),
        false => edges,
    }
}

/// Which element has an id, which a new one can take over.
fn element(scene: &Snapshot, node: u32) -> Option<u32> {
    scene.item(node).map(|item| item.node.generation)
}

/// Whether a box that is moved by `at` has a pixel in `clip`.
fn meets(extent: [i32; 4], at: [i32; 2], clip: [i32; 4]) -> bool {
    (0..2).all(|i| extent[i] + at[i] < clip[i + 2] && extent[i + 2] + at[i] > clip[i])
}

/// Whether a box that is moved is on the screen or less than one from it. A turn or a scale can take
/// it as far as its own size beyond its edges.
fn reaches(extent: [i32; 4], at: [i32; 2], size: Size) -> bool {
    let sides = [size.width, size.height].map(|side| side as i32);
    (0..2).all(|i| {
        let (from, to) = (extent[i] + at[i], extent[i + 2] + at[i]);
        let long = to - from;
        long > 0 && to + long > -sides[i] && from - long < 2 * sides[i]
    })
}

/// The left top of the screen in a surface that is moved, or of what the surface shows where that is
/// nearer.
fn window(extent: [i32; 4], at: [i32; 2], size: Size) -> [i32; 2] {
    let sides = [size.width, size.height].map(|side| side as i32);
    std::array::from_fn(|i| (-at[i]).clamp(extent[i], extent[i].max(extent[i + 2] - sides[i])))
}
