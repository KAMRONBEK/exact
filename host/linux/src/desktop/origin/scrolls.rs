//! The commands of a page that scroll.
use super::*;

/// Whether a command scrolls a list to the row with a key.
pub fn keyed(name: &str, args: &[Value]) -> bool {
    name == "scrollIntoView" && args.len() == 7
}

impl Display {
    /// Hand the scroll commands of the last turns to the window, which owns the offsets.
    pub(super) fn scroll(
        &mut self,
        engine: &exact_core_engine::CoreEngine,
        commands: Vec<(String, Vec<Value>)>,
    ) {
        let inert = |node| {
            self.nav.covered(&self.scene, node)
                || self.nav.inert(&self.scene, &self.companion, node)
                || self.menus.hidden(&self.scene, &self.companion, node)
        };
        for (name, args) in commands {
            let aim = if keyed(&name, &args) {
                reveal::row_aim(engine, &args).map(|(list, aim)| (list, Aimed::ScrollWithin(aim)))
            } else if name == "scrollIntoView" {
                let id = args.first().and_then(Value::as_str);
                let node = id.and_then(|id| reveal::named(&self.companion, id, inert));
                node.map(|node| (node, Aimed::Reveal(Align::read(&args[1..]))))
            } else {
                reveal::scroll_by(&args).and_then(|(id, delta)| {
                    let (companion, scene) = (&self.companion, &self.scene);
                    let node = reveal::scroller_in_front(engine, companion, scene, &id, inert)?;
                    Some((node, Aimed::ScrollBy(delta)))
                })
            };
            self.dirty |= aim.is_some();
            self.aim.extend(aim);
        }
    }
}
