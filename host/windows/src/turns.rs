//! The ways to deliver one input and show the frame that it makes.
use super::*;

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
