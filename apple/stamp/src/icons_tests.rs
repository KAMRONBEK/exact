use super::*;
use resvg::tiny_skia::Color;
use serde_json::json;

fn opaque(size: u32) -> Pixmap {
    let mut image = Pixmap::new(size, size).unwrap();
    image.fill(Color::BLACK);
    image
}

fn assert_primary_rejected(primary: Option<Pixmap>) {
    let app = tempfile::tempdir().unwrap();
    opaque(1024).save_png(app.path().join("alt.png")).unwrap();
    let mut manifest = json!({"alternate_icons":[{"name":"Alt","icons":[{"src":"alt.png"}]}]});
    if let Some(image) = primary {
        image.save_png(app.path().join("primary.png")).unwrap();
        manifest["icons"] = json!([{"src":"primary.png","sizes":"1024x1024"}]);
    }
    let Err(error) = catalog(app.path(), &manifest, false) else {
        panic!("accepted alternate icons without a usable primary icon");
    };
    assert!(
        error.contains("opaque 1024x1024 PNG") && error.contains("AppIcon"),
        "{error}"
    );
}

#[test]
fn seeded_missing_primary_icon() {
    assert_primary_rejected(None);
}

#[test]
fn seeded_transparent_primary_icon() {
    assert_primary_rejected(Some(Pixmap::new(1024, 1024).unwrap()));
}

fn assert_rejected(image: Pixmap, mut icon: Value) {
    let app = tempfile::tempdir().unwrap();
    image.save_png(app.path().join("alt.png")).unwrap();
    icon["src"] = "alt.png".into();
    let manifest = json!({"alternate_icons":[{"name":"Alt","icons":[icon]}]});
    let Err(error) = catalog(app.path(), &manifest, true) else {
        panic!("invalid alternate icon was selected");
    };
    assert!(
        error.contains("opaque 1024x1024 PNG") && error.contains("Alt"),
        "{error}"
    );
}

#[test]
fn seeded_one_translucent_pixel() {
    let mut image = opaque(1024);
    *image.data_mut().last_mut().unwrap() = 254;
    assert_rejected(image, json!({}));
}

#[test]
fn seeded_dimensions_disagree_with_sizes() {
    assert_rejected(opaque(48), json!({"sizes":"1024x1024"}));
}

#[test]
fn seeded_non_png_type() {
    assert_rejected(opaque(1024), json!({"type":"image/jpeg"}));
}

#[test]
fn seeded_monochrome_among_purposes() {
    assert_rejected(opaque(1024), json!({"purpose":"any monochrome"}));
}

#[test]
fn seeded_names_differ_only_in_case() {
    let app = tempfile::tempdir().unwrap();
    opaque(1024).save_png(app.path().join("alt.png")).unwrap();
    let set = |name: &str| json!({"name":name,"icons":[{"src":"alt.png"}]});
    let manifest = json!({"alternate_icons":[set("Alt"),set("alt")]});
    let Err(error) = catalog(app.path(), &manifest, true) else {
        panic!("duplicate name was accepted");
    };
    assert!(error.contains("unique alternate_icons"), "{error}");
}

#[test]
fn an_icns_file_holds_one_centred_picture_of_1024_pixels() {
    let mut wide = Pixmap::new(64, 32).unwrap();
    wide.fill(Color::BLACK);
    let file = icns(&wide.encode_png().unwrap()).unwrap();
    let length = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!((&file[..4], length(4)), (&b"icns"[..], file.len()));
    assert_eq!((&file[8..12], length(12)), (&b"ic10"[..], file.len() - 8));
    let picture = Pixmap::decode_png(&file[16..]).unwrap();
    assert_eq!((picture.width(), picture.height()), (1024, 1024));
    let alpha = |y| picture.pixel(512, y).unwrap().alpha();
    assert_eq!([alpha(100), alpha(512), alpha(924)], [0, 255, 0]);
    assert!(icns(b"text").unwrap_err().contains("app.json icons"));
}

fn launch_sides(manifest: Value) -> Option<[String; 2]> {
    let set = launch_colour(&manifest)?;
    assert_eq!(set["colors"][1]["appearances"][0]["value"], "dark");
    assert_eq!(set["colors"][0]["appearances"], json!([]));
    Some([0, 1].map(|side| {
        let parts = &set["colors"][side]["color"]["components"];
        ["red", "green", "blue", "alpha"]
            .map(|part| parts[part].as_str().unwrap().trim_start_matches("0x"))
            .concat()
    }))
}

#[test]
fn a_launch_colour_fills_the_schemes_the_manifest_names() {
    let sides = |light: &str, dark: &str| Some([light.to_owned(), dark.to_owned()]);
    let night = json!({"background_color":"#104020"});
    for (manifest, expected) in [
        (
            json!({"background_color":"#1a1040"}),
            sides("1A1040FF", "000000FF"),
        ),
        (
            json!({"background_color":"#1a4"}),
            sides("11AA44FF", "000000FF"),
        ),
        (
            json!({"background_color":"#1a104080"}),
            sides("1A104080", "000000FF"),
        ),
        (
            json!({"color_scheme_dark":night}),
            sides("FFFFFFFF", "104020FF"),
        ),
        (
            json!({"background_color":"#1a1040","color_scheme_dark":night}),
            sides("1A1040FF", "104020FF"),
        ),
        (
            json!({"background_color":"#1a1040","userInterfaceStyle":"dark"}),
            sides("1A1040FF", "1A1040FF"),
        ),
        (
            json!({"background_color":"#1a1040","color_scheme_dark":night,"userInterfaceStyle":"dark"}),
            sides("104020FF", "104020FF"),
        ),
        (
            json!({"background_color":"#1a1040","color_scheme_dark":night,"userInterfaceStyle":"light"}),
            sides("1A1040FF", "1A1040FF"),
        ),
    ] {
        assert_eq!(launch_sides(manifest.clone()), expected, "{manifest}");
    }
}

#[test]
fn a_launch_colour_ios_already_draws_adds_nothing() {
    let black = json!({"background_color":"#000"});
    for manifest in [
        json!({}),
        json!({"background_color":"#FFFFFF"}),
        json!({"background_color":"#ffffffff","color_scheme_dark":black}),
        json!({"background_color":"#fff","userInterfaceStyle":"light"}),
        json!({"background_color":"#000000","userInterfaceStyle":"dark"}),
        json!({"color_scheme_dark":{"theme_color":"#123456"}}),
    ] {
        assert_eq!(launch_colour(&manifest), None, "{manifest}");
    }
}
