//! A post the writer gives back is answered at once with a refusal for its capability: the
//! add's named status fails and the next add commits. The seed is a post that is dropped
//! with no answer, as when the session dropped a post given back: the next add's edit is
//! never released, so it is not there after a relaunch.

use super::*;
use exact_partition_writer::Refused;

/// The counted writer, which gives back the first edit posted to it as a stopped writer
/// does, or, when `swallow`, takes it and never answers.
struct GivesBack {
    counting: Counting,
    gave: Cell<bool>,
    swallow: bool,
}

impl Door for GivesBack {
    fn post(
        &self,
        work: Posted<CollectionCapability>,
    ) -> Result<(), Box<NotPosted<CollectionCapability>>> {
        let Posted::Origin(item) = &work else {
            unreachable!("an origin's work");
        };
        if !matches!(item.op, CollectionOp::Edit(_)) || self.gave.replace(true) {
            return Door::post(&self.counting, work);
        }
        match self.swallow {
            true => Ok(()),
            false => Err(Box::new(NotPosted {
                why: Refused::Ended,
                work,
            })),
        }
    }
    fn pumped(&self) {
        Door::pumped(&self.counting)
    }
    fn close(&self) -> Result<usize, exact_partition_writer::Refused> {
        Door::close(&self.counting)
    }
}

/// The fixture with its add named and the add's failure shown.
fn named() -> tempfile::TempDir {
    shape::edited_fixture(&[
        (
            "    write notes.add(Note(title=draft))\n",
            "    write added = notes.add(Note(title=draft))\n",
        ),
        (
            "      button \"Add note\" press=add testId=\"add\"\n",
            "      button \"Add note\" press=add testId=\"add\"\n      if failed(added)\n        text \"Add failed\"\n",
        ),
    ])
}

#[test]
fn a_returned_post_fails_its_edit_and_releases_the_next_one() {
    // Swallowing the first post leaves the next edit waiting forever.
    for (swallow, failed, saved) in [(false, true, vec!["next"]), (true, false, vec![])] {
        let app = named();
        let data = tempfile::tempdir().unwrap();
        let path = data.path().canonicalize().unwrap();
        let mut first = launched_at(app.path(), &path, gives_back(swallow)).unwrap();
        first.add("given back");
        first.settle();
        let screen = first.engine.screen().unwrap();
        assert_eq!(screen.iter().any(|text| text == "Add failed"), failed);
        first.add("next");
        first.settle();
        // The swallowed post will never get an answer.
        first.engine.outstanding = 0;
        drop(first);
        let second = launched_at(app.path(), &path, Counting).unwrap();
        assert_eq!(second.titles(), saved, "swallow={swallow}");
    }
}

fn gives_back(swallow: bool) -> impl FnOnce(Worker<CollectionCapability>, Shared) -> GivesBack {
    move |worker, count| GivesBack {
        counting: Counting(worker, count),
        gave: Cell::new(false),
        swallow,
    }
}

/// Two presses queued on add, drained by one synchronous question: the door gives back the
/// first edit, and delivering its refusal releases the second inside the same posting pass.
/// The pass posts it too, so an end right after the question commits it and the next
/// launch shows it. Nothing else wakes the session: no post is outstanding.
#[test]
fn a_refusal_that_releases_the_next_edit_is_posted_in_the_same_pass() {
    let app = named();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    let mut first = launched_at(app.path(), &path, gives_back(false)).unwrap();
    first.typed("twice");
    let node = first.node("add");
    for _ in 0..2 {
        let press = Event::Press { node: node.clone() };
        assert_eq!(first.engine.post(press), Verdict::Queued);
    }
    let find = Question::Find {
        test_id: "draft".into(),
    };
    assert!(first.engine.sync(find).is_ok(), "one question drains both");
    drop(first);
    let second = launched_at(app.path(), &path, Counting).unwrap();
    let titles: Vec<String> = second.titles();
    assert_eq!(titles, ["twice"], "the second add committed");
}
