//! A native caption occupies the part of the button left by its symbol (LLP 1258.003).
use super::*;
use display::paint::Run;

impl Labels {
    pub(super) fn caption_metrics(
        &self,
        view: &View<'_>,
        node: u32,
        text: &str,
        space: WhiteSpace,
        width: f32,
    ) -> Result<Metrics> {
        let facts = view
            .companion
            .node(node)
            .and_then(|m| m.paragraph)
            .unwrap_or_default();
        let style = Style {
            face: Face::of(view, node),
            space,
            rtl: facts.rtl.unwrap_or(false),
            clamp: 0,
            balance: false,
            break_words: false,
            height: facts.line_height.filter(|&h| h > 0.),
        };
        let runs = style.single(text, language(view, node));
        Ok(self.measure.layout(&runs, &style, (width, 1e6))?.1)
    }

    pub(super) fn button(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        mut label: Label<'_>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> Result<()> {
        let face = view.companion.caption(label.id);
        if !view
            .snapshot
            .item(label.id)
            .is_some_and(|item| Kind::of(item.node.kind) == Some(Kind::Button))
        {
            return self.draw(view, frame, label, None, batch);
        }
        let mut texts = view.captions(label.id);
        let Some((first, title)) = texts.next() else {
            return self.draw(view, frame, label, None, batch);
        };
        label.face = first;
        let title_style = view.companion.caption(first);
        let wraps = title_style.wrap.or(face.wrap).unwrap_or(true);
        let single = title_style.clamp.or(face.clamp).unwrap_or(false);
        label.white_space = if single || !wraps {
            WhiteSpace::Nowrap
        } else {
            WhiteSpace::Normal
        };
        let inset = 12.min((label.rect.w - 1).max(0) / 2);
        label.rect = label.rect.inset([0, inset, 0, inset]);
        label.width = label.rect.w.max(1) as u32;
        // What the lines of one caption look like, if the font and the letters do not say it.
        let lined = |node, text: &str| -> Vec<Run> {
            let run = label.runs.iter().find(|run| run.node == node);
            let run = run.map(|run| run.moved(node, 0..text.len()));
            run.into_iter().collect()
        };
        let second = texts.next();
        if let Some((node, subtitle)) = second.filter(|_| face.column && texts.next().is_none()) {
            let lines = [(first, title), (node, subtitle)];
            let mut heights = [0; 2];
            for ((node, text), height) in lines.into_iter().zip(&mut heights) {
                *height = self
                    .caption_metrics(view, node, text, label.white_space, label.width as f32)?
                    .height as i32;
            }
            label.rect.y += (label.rect.h - heights[0] - heights[1] - 1) / 2;
            for ((face, text), height) in lines.into_iter().zip(heights) {
                label.rect.h = height;
                let runs = lined(face, text);
                let line = Label {
                    face,
                    text,
                    runs: &runs,
                    ..label
                };
                self.draw_caption(view, frame, line, batch)?;
                label.rect.y += height + 1;
            }
            return Ok(());
        }
        let (text, runs) = if second.is_none() {
            (title, lined(first, title))
        } else {
            let runs = label.runs.iter();
            let runs = runs.map(|run| run.moved(first, run.bytes.clone()));
            (label.text, runs.collect())
        };
        let runs = &runs;
        self.draw_caption(
            view,
            frame,
            Label {
                text,
                runs,
                ..label
            },
            batch,
        )
    }

    fn draw_caption(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> Result<()> {
        let nested = (!label.runs.is_empty()).then(|| Runs::joined(view, label));
        self.draw(view, frame, label, nested, batch)
    }
}
