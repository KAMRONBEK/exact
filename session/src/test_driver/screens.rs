//! One capture reply for the hostless driver and the private Windows desktop.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Display {
    image: String,
    left: i32,
    top: i32,
    width: Option<u32>,
    height: Option<u32>,
    primary: bool,
    scale: f64,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
enum Answer {
    One {
        image: String,
    },
    Desktop {
        displays: Vec<Display>,
        pointer_x: i32,
        pointer_y: i32,
    },
}

pub(crate) fn prepare(root: &Path, body: &str, stage: Option<&Path>) -> Result<Value, String> {
    let answer = serde_json::from_str(body).map_err(|_| r#"Give captureScreens {"image":"display.png"} or displays with image, left, top, scale and primary, plus pointerX and pointerY in desktop pixels."#)?;
    let (mut displays, pointer) = match answer {
        Answer::One { image } => (
            vec![Display {
                image,
                left: 0,
                top: 0,
                width: None,
                height: None,
                primary: true,
                scale: 1.,
            }],
            None,
        ),
        Answer::Desktop {
            displays,
            pointer_x,
            pointer_y,
        } => (displays, Some((pointer_x, pointer_y))),
    };
    if displays.iter().filter(|d| d.primary).count() != 1 {
        return Err("Mark exactly one display as primary.".into());
    }
    displays.sort_by_key(|d| (!d.primary, d.left, d.top));
    if (displays[0].left, displays[0].top) != (0, 0) {
        return Err("Place the primary display at (0, 0).".into());
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let mut bounds = [0; 4];
    let mut rows: Vec<([i32; 4], f64)> = Vec::new();
    let mut stills = Vec::new();
    let mut inside = false;
    for (i, d) in displays.iter().enumerate() {
        if d.scale <= 0. {
            return Err(format!("Use a positive scale for {:?}.", d.image));
        }
        let path = super::fixture(&root, &d.image)
            .ok_or_else(|| format!("Put {:?} beside the test file.", d.image))?;
        let (w, h) = prepare_display(&path, stage.map(|dir| dir.join(format!("{i}.png"))))
            .map_err(|e| format!("{}: {e}", d.image))?;
        if d.width.is_some_and(|n| n != w) || d.height.is_some_and(|n| n != h) {
            return Err(format!("Use the PNG size {w} by {h} for {:?}.", d.image));
        }
        let (x, y) = (d.left, d.top);
        let (r, b) = (x.saturating_add(w as i32), y.saturating_add(h as i32));
        let [l, t, right, bottom] = bounds;
        bounds = [l.min(x), t.min(y), right.max(r), bottom.max(b)];
        let [l, t, right, bottom] = bounds;
        if right.abs_diff(l) > 16384 || bottom.abs_diff(t) > 16384 {
            return Err("Keep the desktop within 16384 pixels per side.".into());
        }
        if rows
            .iter()
            .any(|&([left, top, right, bottom], _)| x < right && left < r && y < bottom && top < b)
        {
            return Err(format!("Move {:?} so displays do not overlap.", d.image));
        }
        inside |= pointer.is_some_and(|(px, py)| (x..r).contains(&px) && (y..b).contains(&py));
        rows.push(([x, y, r, b], d.scale));
        stills.push(json!({
            "image": format!("app:/data/modules/screen-capture/1-{i}.png"),
            "left": x, "top": y, "width": w, "height": h,
            "primary": d.primary, "scale": d.scale
        }));
    }
    let [left, top, right, bottom] = bounds;
    let (width, height) = (right - left, bottom - top);
    let (px, py) = match pointer {
        Some((x, y)) if inside => (f64::from(x), f64::from(y)),
        Some(_) => return Err("Put the pointer inside a display.".into()),
        None => (f64::from(width) / 2., f64::from(height) / 2.),
    };
    if let Some(dir) = stage {
        let desktop = ([left, top, width, height], [px, py], rows);
        fs::write(dir.join("screens.json"), json!(desktop).to_string())
            .map_err(|e| e.to_string())?;
    }
    Ok(json!({
        "left": left, "top": top, "width": width, "height": height,
        "pointerX": px, "pointerY": py, "displays": stills
    }))
}

fn prepare_display(path: &Path, out: Option<std::path::PathBuf>) -> io::Result<(u32, u32)> {
    use std::io::Read;
    let mut bytes = Vec::new();
    const LIMIT: u64 = 32 * 1024 * 1024;
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("Use a display PNG up to 32 MiB."));
    }
    let invalid = |e: png::DecodingError| {
        io::Error::other(format!("Use a display PNG for {} ({e}).", path.display()))
    };
    let mut reader = png::Decoder::new(io::Cursor::new(&bytes))
        .read_info()
        .map_err(invalid)?;
    // Match the Windows picture loader and its WIC decoder.
    let (width, height) = reader.info().size();
    if width > 8192 || height > 8192 || width * height > 1 << 24 {
        return Err(io::Error::other(
            "Use a display PNG up to 8192 pixels per side and 16,777,216 pixels in total.",
        ));
    }
    let size = reader
        .output_buffer_size()
        .filter(|n| *n <= 128 * 1024 * 1024)
        .ok_or_else(|| io::Error::other("Use a smaller display PNG."))?;
    reader.next_frame(&mut vec![0; size]).map_err(invalid)?;
    if let Some(path) = out {
        fs::write(path, bytes)?;
    }
    Ok((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_file_is_decoded_before_launch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.png");
        fs::write(&path, [0; 24]).unwrap();
        assert!(prepare_display(&path, Some(dir.path().join("display.png"))).is_err());
        let display = dir.path().join("display.png");
        assert!(!display.exists());
        let mut bytes = Vec::new();
        png::Encoder::new(&mut bytes, 2, 1)
            .write_header()
            .unwrap()
            .write_image_data(&[17, 94])
            .unwrap();
        fs::write(&path, &bytes).unwrap();
        prepare_display(&path, Some(dir.path().join("display.png"))).unwrap();
        assert_eq!(fs::read(display).unwrap(), bytes);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(33 << 20)
            .unwrap();
        assert!(prepare_display(&path, Some(dir.path().join("display.png"))).is_err());
    }

    #[test]
    fn display_fits_the_windows_picture_decoder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wide.png");
        png::Encoder::new(fs::File::create(&path).unwrap(), 8193, 1)
            .write_header()
            .unwrap()
            .write_image_data(&[0; 8193])
            .unwrap();
        assert!(prepare_display(&path, Some(dir.path().join("display.png"))).is_err());
    }

    #[test]
    fn only_one_primary_and_a_pointer_on_a_display() {
        let dir = tempfile::tempdir().unwrap();
        png::Encoder::new(
            fs::File::create(dir.path().join("still.png")).unwrap(),
            2,
            1,
        )
        .write_header()
        .unwrap()
        .write_image_data(&[1, 2])
        .unwrap();
        let primary = json!({"image":"still.png","left":0,"top":0,"scale":1,"primary":true});
        let left =
            json!({"image":"still.png","left":-3,"top":0,"width":2,"scale":1.5,"primary":false});
        let body = json!({"displays":[primary,left],"pointerX":-2,"pointerY":0});
        let reply = |v: &Value| prepare(dir.path(), &v.to_string(), None);
        let snapshot = reply(&body).unwrap();
        assert_eq!(snapshot["width"], 5);
        assert_eq!(snapshot["displays"][1]["scale"], 1.5);
        let single = reply(&json!({"image":"still.png"})).unwrap();
        assert_eq!(single["pointerY"], 0.5);
        for (path, value, why) in [
            ("/displays/0/primary", json!(false), "exactly one"),
            ("/displays/1/primary", json!(true), "exactly one"),
            ("/displays/0/top", json!(1), "(0, 0)"),
            ("/displays/1/left", json!(-1), "overlap"),
            ("/displays/1/left", json!(i32::MIN), "desktop"),
            ("/displays/1/width", json!(3), "PNG size"),
            ("/displays/1/scale", json!(0), "positive"),
            ("/displays/1/image", json!("../still.png"), "beside"),
            ("/pointerX", json!(-1), "inside"),
            ("/pointerY", json!(1), "inside"),
        ] {
            let mut bad = body.clone();
            *bad.pointer_mut(path).unwrap() = value;
            let error = reply(&bad).unwrap_err();
            assert!(error.contains(why), "{path}: {error}");
        }
    }
}
