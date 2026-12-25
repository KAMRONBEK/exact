//! The iOS checker and catalog compiler select the same app-local PNGs.
use crate::fs_confined::{join_confined, read_no_follow};
use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// The launch screen's colour in the asset catalogue.
pub const LAUNCH_COLOUR: &str = "LaunchBackground";

/// The colour set for the launch screen, or `None` where the app asks for what iOS draws.
///
/// `background_color` alone leaves the dark launch screen to iOS unless the app is always dark.
/// An app that names a white page for the web still opens on black on a dark phone.
pub fn launch_colour(manifest: &Value) -> Option<Value> {
    let page = manifest["background_color"].as_str();
    let dark = manifest["color_scheme_dark"]["background_color"].as_str();
    let (sides, system) = match manifest["userInterfaceStyle"].as_str() {
        Some("light") => ([page; 2], ["#fff"; 2]),
        Some("dark") => ([dark.or(page); 2], ["#000"; 2]),
        _ => ([page, dark], ["#fff", "#000"]),
    };
    let [light, dark] = [0, 1].map(|i| rgba(sides[i].unwrap_or(system[i])));
    if [&light, &dark] == system.map(rgba).each_ref() {
        return None;
    }
    let entry = |hex: &str, appearances: Value| {
        let part = |at: usize| format!("0x{}", &hex[at..at + 2]);
        json!({"idiom":"universal", "appearances":appearances, "color":{"color-space":"srgb",
            "components":{"red":part(0), "green":part(2), "blue":part(4), "alpha":part(6)}}})
    };
    let night = json!([{"appearance":"luminosity", "value":"dark"}]);
    Some(
        json!({"colors":[entry(&light, json!([])), entry(&dark, night)],
        "info":{"author":"xcode", "version":1}}),
    )
}

/// Spell out `#RGB`, `#RRGGBB` or `#RRGGBBAA`, the forms the manifest schema admits.
fn rgba(colour: &str) -> String {
    let repeat = if colour.len() == 4 { 2 } else { 1 };
    let digits = colour[1..]
        .chars()
        .flat_map(|digit| std::iter::repeat_n(digit, repeat));
    let hex = digits.chain("ff".chars()).take(8).collect::<String>();
    hex.to_ascii_uppercase()
}

pub fn has_alternates(manifest: &Value) -> bool {
    manifest["alternate_icons"]
        .as_array()
        .is_some_and(|sets| !sets.is_empty())
}

pub fn catalog<'a>(
    app: &Path,
    manifest: &'a Value,
    archive: bool,
) -> Result<Vec<(&'a str, Vec<u8>)>, String> {
    let alternate = has_alternates(manifest);
    let sets = manifest["alternate_icons"].as_array().into_iter().flatten();
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    'sets: for (name, set) in std::iter::once(("AppIcon", manifest))
        .chain(sets.map(|set| (set["name"].as_str().unwrap_or_default(), set)))
    {
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(format!("Choose a unique alternate_icons name instead of {name:?}. AppIcon is reserved and case is ignored."));
        }
        // Reserve the primary name even when Xcode supplies its image from --icon.
        if archive && name == "AppIcon" {
            continue;
        }
        for icon in set["icons"].as_array().into_iter().flatten() {
            let src = icon["src"].as_str().unwrap_or_default();
            if !src.to_ascii_lowercase().ends_with(".png")
                || !(icon["sizes"] == "1024x1024" || alternate && icon.get("sizes").is_none())
            {
                continue;
            }
            if alternate
                && (icon.get("type").is_some() && icon["type"] != "image/png"
                    || icon["purpose"]
                        .as_str()
                        .is_some_and(|p| p.split_whitespace().any(|v| v == "monochrome")))
            {
                continue;
            }
            let bytes = join_confined(app, src)
                .and_then(|path| read_no_follow(&path))
                .map_err(|e| format!("Cannot read {name} icon {src:?}. {e}"))?;
            if !alternate || opaque_icon(&bytes) {
                result.push((name, bytes));
                continue 'sets;
            }
        }
        if alternate {
            return Err(format!(
                "For alternate_icons, supply an opaque 1024x1024 PNG in the icons list for {name}."
            ));
        }
    }
    Ok(result)
}

/// Draw `png` as the 1024 pixel picture of an `.icns` file. macOS scales it for each use.
pub fn icns(png: &[u8]) -> Result<Vec<u8>, String> {
    const SIDE: u32 = 1024;
    let source = Pixmap::decode_png(png).map_err(|e| format!("app.json icons: {e}"))?;
    let (width, height) = (source.width() as f32, source.height() as f32);
    let scale = SIDE as f32 / width.max(height);
    let inset = |side: f32| (SIDE as f32 - side * scale) / 2.0;
    let place = Transform::from_row(scale, 0.0, 0.0, scale, inset(width), inset(height));
    let paint = PixmapPaint {
        quality: FilterQuality::Bicubic,
        ..PixmapPaint::default()
    };
    let mut icon = Pixmap::new(SIDE, SIDE).ok_or("invalid icon size")?;
    icon.draw_pixmap(0, 0, source.as_ref(), &paint, place, None);
    let picture = icon.encode_png().map_err(|e| e.to_string())?;
    let length = |header: usize| ((picture.len() + header) as u32).to_be_bytes();
    let mut file = [*b"icns", length(16), *b"ic10", length(8)].concat();
    file.extend(picture);
    Ok(file)
}

fn opaque_icon(bytes: &[u8]) -> bool {
    // Bound the decoded surface using the PNG header before allocating it.
    let size = [1024u32.to_be_bytes(); 2];
    bytes.get(16..24) == Some(size.as_flattened())
        && Pixmap::decode_png(bytes)
            .is_ok_and(|p| p.pixels().iter().all(|pixel| pixel.alpha() == 255))
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
