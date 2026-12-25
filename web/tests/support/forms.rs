/// Resolves every choice of a script template. The choices in `on` take their first form.
pub(crate) fn form(template: &str, on: &[&str]) -> String {
    let mut text = template.to_owned();
    // No choice starts after the last one, so the last one holds no other.
    while let Some((open, name)) = text.rmatch_indices("{*/").find_map(|(at, _)| {
        let open = text[..at].rfind("/*").unwrap();
        let name = &text[open + 2..at];
        (name != "}else").then(|| (open, name.to_owned()))
    }) {
        let (head, choice) = text.split_at(open);
        let (yes, choice) = choice.split_once("/*}else{*/").unwrap();
        let (no, tail) = choice.split_once(&format!("/*}}{name}*/")).unwrap();
        let yes = yes.split_once("{*/").unwrap().1;
        let body = if on.contains(&&*name) { yes } else { no };
        text = format!("{head}{body}{tail}");
    }
    text
}
