//! The colours of a page that the scheme of its window does not decide alone: those of the platform, and
//! those of a node that has a scheme of its own.
use exact_painted::{Drawing, Figure, Roles};
#[cfg(exact_scene_admission)]
use exact_scene::ColourScope;
use exact_scene::{Paint, Snapshot};
use std::cell::Cell;

/// What of a node a colour is for. The high contrast of a system replaces all of them but the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Ground,
    Edge,
    Ink,
    Tint,
    /// The line under or through some words. None is then the colour of their letters.
    Line,
    /// What only the app can mean, such as a shadow or a part of an `svg`.
    Own,
}

/// What a host says of the colours of its nodes.
#[derive(Clone, Copy)]
pub struct Colours<'a> {
    /// The light and the dark form of a colour of a node, which are the same where only one can show. It is
    /// the platform's with this number in the scene, or the app's own one for 0. None is a colour that the
    /// platform does not have.
    pub of: &'a dyn Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]>,
    /// Whether the app's own colours can be others than the page's scheme says.
    pub all: bool,
}

impl Default for Colours<'_> {
    fn default() -> Self {
        Self {
            of: &|_, _, _, _| None,
            all: false,
        }
    }
}

/// [`Colours::of`] and [`Colours::all`] for a scene that itself says which parts have a scheme of their
/// own. `role` gives the light and the dark form of a colour of the platform's for a node, by its number.
pub fn in_scene<'a>(
    scene: &'a Snapshot,
    role: impl Fn(u32, u32) -> Option<[u32; 2]> + 'a,
) -> (
    impl Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]> + 'a,
    bool,
) {
    let last = Cell::new((0, None));
    let of = move |node, _, number, own| {
        let pair = if number == 0 {
            own
        } else {
            role(node, number)?
        };
        if last.get().0 != node {
            last.set((node, dark(scene, node)));
        }
        let dark = last.get().1;
        Some(dark.map_or(pair, |dark| [pair[usize::from(dark)]; 2]))
    };
    (of, schemes(scene))
}

/// Whether a part of the scene has a scheme of its own.
#[cfg(exact_scene_admission)]
fn schemes(scene: &Snapshot) -> bool {
    let mut rows = scene.rows::<ColourScope>().values();
    rows.any(|(row, _)| own(row).is_some())
}

#[cfg(not(exact_scene_admission))]
fn schemes(_: &Snapshot) -> bool {
    false
}

/// Whether the nearest scheme around a node, or its own, is the dark one. None is the window's.
#[cfg(exact_scene_admission)]
fn dark(scene: &Snapshot, node: u32) -> Option<bool> {
    let mut around = std::iter::successors(Some(node), |&node| scene.parent(node));
    around.find_map(|node| own(&scene.row::<ColourScope>(node)?.0))
}

#[cfg(not(exact_scene_admission))]
fn dark(_: &Snapshot, _: u32) -> Option<bool> {
    None
}

/// `ScopeScheme` has these numbers. The other bits are not of the scheme.
#[cfg(exact_scene_admission)]
fn own(row: &ColourScope) -> Option<bool> {
    match row.scheme & 3 {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

impl Colours<'_> {
    /// The two forms of a colour, as [`Self::of`] has them.
    pub fn pair(
        &self,
        node: u32,
        of: Use,
        role: u32,
        own: [u32; 2],
    ) -> Result<[u32; 2], &'static str> {
        if role == 0 && !self.all {
            return Ok(own);
        }
        (self.of)(node, of, role, own).ok_or("a colour that the platform does not have")
    }

    /// The drawing with the app's own colours alone, if it has others.
    pub(crate) fn shown(&self, drawing: &Drawing) -> Result<Option<Drawing>, &'static str> {
        let roles = drawing.roles;
        let decor = drawing.decor.as_deref();
        let inks = decor.map_or(&[][..], |decor| &decor.inks);
        let runs = decor.map_or(&[][..], |decor| &decor.runs);
        let mut all_roles = runs.iter().map(|run| run.roles).chain([roles]);
        if !self.all
            && all_roles.all(|roles| roles == Default::default())
            && inks.iter().all(|ink| ink.role == 0)
        {
            return Ok(None);
        }
        let mut drawing = drawing.clone();
        let node = drawing.node;
        let pair = |of, role: u8, own| self.pair(node, of, role.into(), own);
        if let Some(paint) = &mut drawing.paint {
            self.paint(node, paint, &roles)?;
        }
        for run in drawing.decor.iter_mut().flat_map(|decor| &mut decor.runs) {
            self.paint(run.node, &mut run.paint, &run.roles)?;
        }
        for ink in drawing.decor.iter_mut().flat_map(|decor| &mut decor.inks) {
            ink.colour = self.pair(ink.node, Use::Ink, ink.role.into(), ink.colour)?;
        }
        if let Some(decor) = drawing.decor.as_mut().filter(|_| self.all) {
            for shadow in &mut decor.shadows {
                shadow.colours = pair(Use::Own, 0, shadow.colours)?;
            }
            if let Some(cast) = &mut decor.text {
                cast.colours = pair(Use::Own, 0, cast.colours)?;
            }
            if let Some(stroke) = &mut decor.stroke {
                stroke.colours = pair(Use::Own, 0, stroke.colours)?;
            }
            for ink in &mut decor.lines {
                let of = |own: [u32; 2]| (self.of)(ink.node, Use::Line, 0, own);
                [ink.under, ink.through] = [ink.under, ink.through].map(|own| own.and_then(of));
            }
            for gradient in &mut decor.gradients {
                let [light, dark] = &mut gradient.stops;
                for ((_, light), (_, dark)) in light.iter_mut().zip(dark) {
                    put([light, dark], |own| pair(Use::Own, 0, own))?;
                }
            }
        }
        if drawing.glyphs.is_some() {
            let own = drawing.colour.unwrap_or(crate::lower::INK);
            drawing.colour = Some(pair(Use::Ink, roles.text, own)?);
        }
        if let Some(Figure::Picture(picture)) = drawing.figure.as_deref_mut()
            && let Some(tint) = &mut picture.tint
        {
            *tint = pair(Use::Tint, roles.tint, *tint)?;
        }
        Ok(Some(drawing))
    }

    /// The colours of a background and a border.
    fn paint(&self, node: u32, paint: &mut Paint, roles: &Roles) -> Result<(), &'static str> {
        let pair = |of, role: u8, own| self.pair(node, of, role.into(), own);
        let ground = [&mut paint.background_light, &mut paint.background_dark];
        put(ground, |own| pair(Use::Ground, roles.background, own))?;
        let edges = [
            [&mut paint.top_light, &mut paint.top_dark],
            [&mut paint.right_light, &mut paint.right_dark],
            [&mut paint.bottom_light, &mut paint.bottom_dark],
            [&mut paint.left_light, &mut paint.left_dark],
        ];
        for (edge, role) in edges.into_iter().zip(roles.borders) {
            put(edge, |own| pair(Use::Edge, role, own))?;
        }
        Ok(())
    }
}

fn put(
    at: [&mut u32; 2],
    of: impl Fn([u32; 2]) -> Result<[u32; 2], &'static str>,
) -> Result<(), &'static str> {
    let [light, dark] = at;
    [*light, *dark] = of([*light, *dark])?;
    Ok(())
}

#[cfg(test)]
#[path = "colours_tests.rs"]
mod tests;
