//! The coordinates of a still, in display-local CSS pixels and output pixels.
use super::{Failure, Json};

/// The selected source disappeared or the session never held it.
pub fn missing() -> Failure {
    (
        "NotFoundError",
        "capture source is no longer available".into(),
    )
}

/// The caller combined incompatible selectors or supplied an invalid rectangle.
pub fn invalid() -> Failure {
    (
        "TypeError",
        "choose a window or a display with an optional in-bounds rect".into(),
    )
}

/// Check combinations before enumerating or allocating a capture source.
pub fn validate(args: &Json) -> Result<(), Failure> {
    if (!args["window"].is_null() && !args["window"].is_string())
        || (!args["screen"].is_null() && !args["screen"].is_object())
        || (!args["rect"].is_null() && !args["rect"].is_object())
        || (!args["rect"].is_null() && args["screen"].is_null())
        || (!args["screen"].is_null() && !args["window"].is_null())
        || (!args["cursor"].is_null()
            && !matches!(args["cursor"].as_str(), Some("always" | "never")))
    {
        return Err(invalid());
    }
    let _ = point(&args["point"])?;
    Ok(())
}

/// Read an optional desktop CSS point `{ x, y }` for image-pixel click mapping.
pub fn point(point: &Json) -> Result<Option<[f64; 2]>, Failure> {
    if point.is_null() {
        return Ok(None);
    }
    if !point.is_object() {
        return Err(invalid());
    }
    let coord = |key: &str| {
        point[key]
            .as_f64()
            .filter(|v| v.is_finite())
            .ok_or_else(invalid)
    };
    Ok(Some([coord("x")?, coord("y")?]))
}

/// Validate that mapped image-pixel coordinates are finite.
pub fn finite_point([x, y]: [f64; 2]) -> Result<[f64; 2], Failure> {
    if x.is_finite() && y.is_finite() {
        Ok([x, y])
    } else {
        Err(invalid())
    }
}

/// Map a desktop CSS point `[px, py]` into physical image pixels for a
/// single-scale surface with CSS origin `[origin_x, origin_y]`, pixel ratio
/// `scale`, and pixel crop offset `[crop_x, crop_y]`. Rejects non-finite
/// overflow with `TypeError`.
pub fn map_point(
    [px, py]: [f64; 2],
    [origin_x, origin_y]: [f64; 2],
    scale: f64,
    [crop_x, crop_y]: [u32; 2],
) -> Result<[f64; 2], Failure> {
    finite_point([
        (px - origin_x) * scale - f64::from(crop_x),
        (py - origin_y) * scale - f64::from(crop_y),
    ])
}

/// A display description can survive a change to the taskbar or session viewport.
pub fn matches(screen: &Json, selected: &Json) -> bool {
    ["left", "top", "width", "height", "devicePixelRatio"]
        .iter()
        .all(|key| screen[key].as_f64() == selected[key].as_f64())
        && screen["label"] == selected["label"]
}

/// Read a DOMRect in CSS pixels.
pub fn css_rect(rect: &Json) -> Result<[f64; 4], Failure> {
    let number = |key: &str| rect[key].as_f64().ok_or_else(invalid);
    Ok([
        number("x")?,
        number("y")?,
        number("width")?,
        number("height")?,
    ])
}

/// The first pixel covered by each edge. The display list rounds CSS extents
/// up on Windows, so its far edge is clamped to the actual last pixel.
pub fn crop(screen: &Json, rect: &Json, width: u32, height: u32) -> Result<[u32; 4], Failure> {
    if rect.is_null() {
        return Ok([0, 0, width, height]);
    }
    let [x, y, w, h] = css_rect(rect)?;
    let sw = screen["width"].as_f64().ok_or_else(invalid)?;
    let sh = screen["height"].as_f64().ok_or_else(invalid)?;
    if !(x >= 0.
        && y >= 0.
        && w > 0.
        && h > 0.
        && x + w <= sw
        && y + h <= sh
        && width > 0
        && height > 0)
    {
        return Err(invalid());
    }
    let scale = screen["devicePixelRatio"].as_f64().ok_or_else(invalid)?;
    let left = ((x * scale).round() as u32).min(width - 1);
    let top = ((y * scale).round() as u32).min(height - 1);
    Ok([
        left,
        top,
        (((x + w) * scale).round() as u32).clamp(left + 1, width) - left,
        (((y + h) * scale).round() as u32).clamp(top + 1, height) - top,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::json;

    #[test]
    fn adjacent_css_regions_share_one_physical_edge() {
        let screen = json!({"width":20, "height":10, "devicePixelRatio":1.5});
        let region = |x| json!({"x":x, "y":0, "width":1, "height":1});
        let a = crop(&screen, &region(1), 30, 15).unwrap();
        let b = crop(&screen, &region(2), 30, 15).unwrap();
        assert_eq!(a[0] + a[2], b[0]);
        assert_eq!((a[2], b[2]), (1, 2));
    }

    #[test]
    fn validate_rejects_mistyped_selectors() {
        for bad in [
            json!({"window": 1}),
            json!({"window": {}}),
            json!({"screen": 1}),
            json!({"screen": "primary"}),
            json!({"screen": {}, "rect": 1}),
            json!({"cursor": 1}),
            json!({"point": 1}),
            json!({"point": {"x": 10}}),
            json!({"point": {"x": "10", "y": 20}}),
        ] {
            assert_eq!(validate(&bad).unwrap_err().0, "TypeError", "{bad}");
        }
        assert_eq!(
            point(&json!({"x": -12.5, "y": 34.25})).unwrap(),
            Some([-12.5, 34.25])
        );
        assert_eq!(point(&Json::Null).unwrap(), None);
        assert_eq!(
            map_point([1e306, 0.], [0., 0.], 2., [0, 0]).unwrap(),
            [2e306, 0.]
        );
        assert_eq!(
            map_point([1e308, 0.], [0., 0.], 2., [0, 0]).unwrap_err().0,
            "TypeError"
        );
        assert_eq!(
            map_point([-1e308, 0.], [0., 0.], 2., [0, 0]).unwrap_err().0,
            "TypeError"
        );
    }
}
