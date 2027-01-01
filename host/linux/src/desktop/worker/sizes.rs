//! Tells an element with a `resize` action the size of its content box, when the element first
//! shows and after each change. Tells a text with a `truncationchange` action whether it is cut in
//! the same way.
use super::{Action, Backend, Target};
use exact_core_engine::Cuts;

/// What the elements and the texts were told, in an app that asks. The plan is read once.
#[derive(Default)]
pub(in crate::desktop) struct Sizes {
    sizes: Option<Option<Box<exact_core_engine::Sizes>>>,
    cuts: Option<Option<Box<Cuts>>>,
}

impl Sizes {
    /// An action can change the scene. The elements after it are measured when the new frame is
    /// on screen.
    pub fn report(&mut self, host: &mut impl Backend, active: u64) -> Result<(), String> {
        self.report_sizes(host, active)?;
        self.report_cuts(host, active)
    }

    fn report_cuts(&mut self, host: &mut impl Backend, active: u64) -> Result<(), String> {
        let surface = host.surface();
        let plan = surface.engine.plan();
        let Some(cuts) = self.cuts.get_or_insert_with(|| Cuts::of(plan)) else {
            return Ok(());
        };
        if host.stale() {
            return Ok(());
        }
        for (text, cut) in cuts.due(surface.engine, surface.view.snapshot) {
            host.input(Action::Truncation(Target {
                visit: active,
                node: text.0,
                generation: text.1,
            }))?;
            cuts.tell(text, cut);
            if host.stale() {
                break;
            }
        }
        Ok(())
    }

    fn report_sizes(&mut self, host: &mut impl Backend, active: u64) -> Result<(), String> {
        let surface = host.surface();
        let plan = surface.engine.plan();
        let of = || exact_core_engine::Sizes::of(plan);
        let Some(sizes) = self.sizes.get_or_insert_with(of) else {
            return Ok(());
        };
        for element in sizes.due(surface.engine, surface.view.snapshot) {
            host.input(Action::Resize(Target {
                visit: active,
                node: element.0,
                generation: element.1,
            }))?;
            sizes.tell(host.surface().engine, element);
            if host.stale() {
                break;
            }
        }
        Ok(())
    }
}
