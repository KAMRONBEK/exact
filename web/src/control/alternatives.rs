pub(crate) fn select_template(mut rest: &str, choice: &str, selected: bool) -> String {
    let start = format!("/*{choice}{{*/");
    let end = format!("/*}}{choice}*/");
    let mut out = String::with_capacity(rest.len());
    // contains can rule out the long suffix after the last marker with a vectorized search.
    while rest.contains(&start) {
        let (head, tail) = rest.split_once(&start).unwrap();
        out.push_str(head);
        let (yes, tail) = tail.split_once("/*}else{*/").expect("route alternative");
        let (no, tail) = tail.split_once(&end).expect("route alternative end");
        out.push_str(if selected { yes } else { no });
        rest = tail;
    }
    out + rest
}
