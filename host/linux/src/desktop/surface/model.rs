//! A change of a model on its way to the game of a surface's library, and the game's answer.
use super::library::{Session, Text, Told};
use crate::world_models::Shown;

/// Fills a place of a game. Without a bundle it empties the place.
#[derive(Debug)]
pub struct Model {
    pub place: String,
    pub bundle: Option<Vec<u8>>,
    pub reply: Reply,
}

type Tell = Box<dyn FnOnce(Result<Shown, String>) + Send>;

/// Hears one answer. A surface that ends first answers by dropping it.
pub struct Reply(Option<Tell>);
impl Reply {
    pub fn new(tell: impl FnOnce(Result<Shown, String>) + Send + 'static) -> Self {
        Self(Some(Box::new(tell)))
    }
    pub fn tell(mut self, answer: Result<Shown, String>) {
        self.0.take().unwrap()(answer);
    }
}
impl Drop for Reply {
    fn drop(&mut self) {
        if let Some(tell) = self.0.take() {
            tell(Err("The game ended.".into()));
        }
    }
}
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

/// The changes that a surface's library has yet to answer.
#[derive(Default)]
pub(super) struct Waiting {
    last: u64,
    replies: Vec<(u64, Reply)>,
}
impl Waiting {
    pub fn pass(&mut self, session: &mut Session, model: Model) {
        self.last += 1;
        session.pass(self.last, Text::Place, model.place.as_bytes());
        match model.bundle {
            Some(bundle) => session.pass(self.last, Text::Model, &bundle),
            None => session.pass(self.last, Text::NoModel, &[]),
        }
        self.replies.push((self.last, model.reply));
    }

    pub fn hear(&mut self, mut take: impl FnMut(Told) -> Option<String>) -> Result<(), String> {
        while let Some(text) = take(Told::Model) {
            let (id, answer) =
                read(&text).ok_or("The surface's library answered a model in another form.")?;
            if let Some(at) = self.replies.iter().position(|(asked, _)| *asked == id) {
                self.replies.remove(at).1.tell(answer);
            }
        }
        Ok(())
    }
}

/// Reads `<request> loaded`, with ` <seconds> <bytes of the name> <name>` for each animation,
/// `<request> emptied` or `<request> failed <reason>`.
fn read(text: &str) -> Option<(u64, Result<Shown, String>)> {
    let (id, rest) = text.split_once(' ')?;
    let id = id.parse().ok()?;
    if let Some(why) = rest.strip_prefix("failed ") {
        return Some((id, Err(why.into())));
    }
    if rest == "emptied" {
        return Some((id, Ok(None)));
    }
    let (mut rest, mut clips) = (rest.strip_prefix("loaded")?, Vec::new());
    while let Some(clip) = rest.strip_prefix(' ') {
        let (seconds, clip) = clip.split_once(' ')?;
        let (len, clip) = clip.split_once(' ')?;
        let (name, left) = clip.split_at_checked(len.parse().ok()?)?;
        clips.push((name.into(), seconds.parse().ok()?));
        rest = left;
    }
    rest.is_empty().then_some((id, Ok(Some(clips))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn an_answer_keeps_the_names_of_its_animations() {
        let clips = vec![("Walk 1 2\nfast".to_owned(), 0.5), ("".into(), 2.0)];
        let text = "7 loaded 0.5 13 Walk 1 2\nfast 2 0 ";
        assert_eq!(read(text), Some((7, Ok(Some(clips)))));
        assert_eq!(read("7 loaded"), Some((7, Ok(Some(vec![])))));
        assert_eq!(read("8 emptied"), Some((8, Ok(None))));
        assert_eq!(read("9 failed no room"), Some((9, Err("no room".into()))));
        for other in ["", "7", "7 loaded 0.5 90 Walk", "7 loaded0.5", "x emptied"] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn a_surface_that_ends_answers_what_it_was_asked() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let model = || {
            let heard = heard.clone();
            super::super::Input::Model(Model {
                place: "stage".into(),
                bundle: None,
                reply: Reply::new(move |answer| heard.lock().unwrap().push(answer)),
            })
        };
        let inbox = super::super::Inbox::default();
        inbox.push(model());
        assert!(heard.lock().unwrap().is_empty());
        inbox.close();
        // A page can ask again before it hears of the end.
        inbox.push(model());
        let ended = Err("The game ended.".to_owned());
        assert_eq!(*heard.lock().unwrap(), [ended.clone(), ended]);
    }
}
