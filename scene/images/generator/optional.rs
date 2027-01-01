use super::*;

pub(super) fn optional_headers(source: &Value, out: &std::path::Path) {
    let mut arms = String::new();
    let pairs = [(true, false), (false, true), (true, true)];
    let native =
        (1..8).map(|bits| (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, false, false, false));
    let standalone = pairs.map(|(keys, hints)| (false, false, false, keys, hints, false));
    let collections = (0..4).map(|bits| (bits & 1 != 0, false, bits & 2 != 0, false, false, true));
    for (audio, hatches, decorations, shortcuts, advisory, sets) in
        native.chain(standalone).chain(collections)
    {
        let native = sets || audio || hatches || decorations;
        let mut base = source.clone();
        select_standalone(&mut base, |name| {
            (shortcuts && name == "shortcuts") || (advisory && name == "advisory")
        });
        if !sets {
            omit(&mut base, &["tables"], "access_sets");
        }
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
            let key = if sets {
                format!("Collections({audio},{decorations},{extra},{vectors},{images},{tier2})")
            } else if native {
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

/// Whether this build carries `--cfg exact_<feature>`.
pub(super) fn named(feature: &str) -> bool {
    std::env::var_os(format!("CARGO_CFG_EXACT_{}", feature.to_uppercase())).is_some()
}

/// A build that names its features keeps the sparse tables of these without the colour roles.
pub(super) fn keeps(row: &Value) -> bool {
    if row["name"] == "ComboReference" {
        return named("mac_combobox") || named("choice_keys");
    }
    if row["name"] == "SliderLimits" {
        return named("slider_limits");
    }
    if row["name"] == "ListRotor" {
        return named("list_rotors");
    }
    if row["name"] == "KeyboardContext" {
        return named("keyboard_context");
    }
    if row["name"] == "Suggestion" {
        return named("suggestions");
    }
    [
        "text_language",
        "scroll_clip",
        "hover_look",
        "focus_look",
        "scroll_zoom",
        "text_size_limit",
        "text_line_ink",
        "inset_clip",
        "backdrop_colour",
        "platform_paint",
        "shared_labels",
        "route_motion",
        "glass_unions",
        "box_edges",
        "mac_meter",
        "image_fade",
    ]
    .iter()
    .any(|f| row["feature"] == *f && named(f))
}

#[cfg(test)]
pub(crate) fn selected_android(mut source: Value, runtime: &Runtime) -> Value {
    select_geometry(&mut source, cfg!(exact_geometry_observers));
    let mut selected = runtime.catalogue(&source);
    omit(&mut selected, &["tables"], "audio");
    #[cfg(not(exact_inset_clip))]
    omit(&mut selected, &["tables"], "inset_clip");
    omit(&mut selected, &["tables"], "mac_combobox");
    omit(&mut selected, &["tables"], "focus_look");
    omit(&mut selected, &["tables"], "backdrop_colour");
    omit(&mut selected, &["tables"], "platform_paint");
    omit(&mut selected, &["tables"], "shared_labels");
    omit(&mut selected, &["tables"], "route_motion");
    omit(&mut selected, &["tables"], "glass_unions");
    #[cfg(not(exact_box_edges))]
    omit(&mut selected, &["tables"], "box_edges");
    omit(&mut selected, &["tables", "records"], "field_decorations");
    #[cfg(not(exact_access_sets))]
    omit(&mut selected, &["tables"], "access_sets");
    omit(&mut selected, &["tables"], "hatches");
    runtime.filter(&mut selected);
    #[cfg(all(target_os = "android", not(exact_sdui)))]
    omit(&mut selected, &["tables"], "sdui");
    #[cfg(all(target_os = "android", not(exact_text_language)))]
    omit(&mut selected, &["tables"], "text_language");
    #[cfg(all(target_os = "android", not(exact_scroll_clip)))]
    omit(&mut selected, &["tables"], "scroll_clip");
    #[cfg(all(target_os = "android", not(exact_hover_look)))]
    omit(&mut selected, &["tables"], "hover_look");
    #[cfg(all(target_os = "android", not(exact_scroll_zoom)))]
    omit(&mut selected, &["tables"], "scroll_zoom");
    #[cfg(all(target_os = "android", not(exact_text_size_limit)))]
    omit(&mut selected, &["tables"], "text_size_limit");
    #[cfg(all(target_os = "android", not(exact_text_line_ink)))]
    omit(&mut selected, &["tables"], "text_line_ink");
    #[cfg(all(target_os = "android", not(exact_image_fade)))]
    omit(&mut selected, &["tables"], "image_fade");
    #[cfg(target_os = "android")]
    omit(&mut selected, &["tables"], "mac_meter");
    runtime.reader_table(selected)
}
