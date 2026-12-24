use super::*;

pub(super) fn optional_headers(source: &Value, out: &std::path::Path) {
    let mut arms = String::new();
    let pairs = [(true, false), (false, true), (true, true)];
    let native = (1..8).map(|bits| ((bits & 1 != 0, bits & 2 != 0, bits & 4 != 0), (false, false)));
    let standalone = pairs.map(|pair| ((false, false, false), pair));
    for ((audio, hatches, decorations), (shortcuts, advisory)) in native.chain(standalone) {
        let native = audio || hatches || decorations;
        let mut base = source.clone();
        select_standalone(&mut base, |name| {
            (shortcuts && name == "shortcuts") || (advisory && name == "advisory")
        });
        if !decorations {
            omit(&mut base, &["tables", "records"], "field_decorations");
        }
        if !audio {
            omit(&mut base, &["tables"], "audio");
        }
        if !hatches {
            omit(&mut base, &["tables"], "hatches");
        }
        for mask in 0..16 {
            let [vectors, extra, tier2, images] = [1, 2, 4, 8].map(|bit| mask & bit != 0);
            let runtime = Runtime {
                admission: native && extra,
                native,
                typography: native || extra,
                images,
                vectors,
                tier2_text: tier2,
            };
            let mut selected = runtime.catalogue(&base);
            runtime.filter(&mut selected);
            // Like the regular image headers, preserve the image schema for
            // plain text and the core schema for Tier 2 without typography.
            let table = if images && !runtime.typography {
                if tier2 {
                    selected["version"] = selected["core_version"].clone();
                }
                selected
            } else {
                runtime.reader_table(selected)
            };
            let key = if native {
                format!(
                    "Native({audio},{hatches},{decorations},{extra},{vectors},{images},{tier2})"
                )
            } else {
                format!("Standalone({shortcuts},{advisory},{extra},{vectors},{images},{tier2})")
            };
            let suffix = format!("-opt-{}", key.replace([',', '(', ')'], "-"));
            generate(&table, &suffix);
            w!(arms, "{key} => scene_header_pair!({suffix:?}),\n");
        }
    }
    fs::write(
        out.join("optional_headers.rs"),
        format!("match selection {{ {arms} _ => unreachable!() }}"),
    )
    .unwrap();
}
