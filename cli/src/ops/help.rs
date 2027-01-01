use exact_diag::{Applicability, Fix};
use exact_op::{Outcome, Request};
use serde_json::json;

pub(super) fn step(verb: &str, title: &str) -> Fix {
    // `help` takes one word, so a verb of two would need quotes.
    if verb.contains(' ') {
        let words = ["exact"].into_iter().chain(verb.split(' '));
        return Fix::command(title, Applicability::None, words.chain(["--help"]));
    }
    Fix::command(title, Applicability::None, ["exact", "help", verb])
}

pub fn run(request: &Request) -> Outcome {
    super::operations::describe(request, |op| {
        let text = op.map_or_else(crate::help::top, crate::help::verb);
        Outcome::new(json!({ "verb": request.target, "text": text }), text)
    })
}
