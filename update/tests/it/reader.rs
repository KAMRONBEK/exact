//! A selected generation's assets as a reader that opens files by path
//! reads them: under the set's directory, all checked before it boots, or
//! one at a time as a checked copy of its own.
//!
//! @ref LLP 1030.006 D1 / LLP 1067.001 D5

use crate::support::*;
use exact_update::Check;

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
)]
fn a_generation_is_checked_whole_under_its_directory() {
    let temp = Temp::new("reader-assets");
    let bundle = Bundle::new(4, b"plan four")
        .asset("assets/tone.wav", b"a tone")
        .asset("assets/page.html", b"a page");
    let mut origin = Origin::of(&bundle);
    let mut store = open(&temp);
    let Ok(Check::Staged { entry, .. }) = origin.check(&mut store) else {
        panic!("the head should have staged");
    };
    drop(store); // The preceding launch releases its exclusive store ownership.
    let mut launch = open(&temp);
    let prepared = launch.prepare_selected().unwrap().unwrap();
    let dir = temp.path().join("entries").join(&entry).join("assets");
    assert_eq!(prepared.assets.root(), dir);
    assert_eq!(
        std::fs::read(dir.join("assets/page.html")).unwrap(),
        b"a page"
    );
    prepared.assets.verify().unwrap();

    // A file nothing has resolved yet is checked too.
    std::fs::write(dir.join("assets/page.html"), b"b page").unwrap();
    let refusal = prepared.assets.verify().unwrap_err();
    assert!(refusal.contains("hashes to"), "unexpected: {refusal}");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "Windows durable store is not qualified (LLP 1026 D11a)"
)]
fn a_copy_is_checked_against_its_card_and_caches_nothing() {
    let temp = Temp::new("selected-asset-copy");
    let bundle = Bundle::new(4, b"plan four")
        .asset("assets/mark.png", b"a mark")
        .asset("assets/thumb.png", b"a thumb");
    let mut origin = Origin::of(&bundle);
    let mut store = open(&temp);
    let Ok(Check::Staged { entry, .. }) = origin.check(&mut store) else {
        panic!("the head should have staged");
    };
    drop(store); // The preceding launch releases its exclusive store ownership.
    let mut launch = open(&temp);
    let prepared = launch.prepare_selected().unwrap().unwrap();
    let copy = prepared.assets.copier();
    let spool = temp.path().join("spool");
    std::fs::create_dir(&spool).unwrap();
    let copied = spool.join(&entry).join("assets/mark.png");
    assert_eq!(copy("assets/mark.png", &spool), Ok(Some(copied.clone())));
    assert_eq!(std::fs::read(&copied).unwrap(), b"a mark");
    // Only a name the roster lists is answered, whatever lies beside a copy or folds to its name.
    std::fs::write(copied.with_file_name("stray.png"), b"stray").unwrap();
    for unlisted in [
        "assets/stray.png",
        "assets/MARK.png",
        "assets\\mark.png",
        "assets/../assets/mark.png",
    ] {
        assert_eq!(copy(unlisted, &spool), Ok(None), "{unlisted}");
    }
    // A listed name answers the copier's own copy: never a file written at its place before
    // its first lookup, nor its copy once rewritten.
    let thumb = copied.with_file_name("thumb.png");
    std::fs::write(&thumb, b"written").unwrap();
    assert_eq!(copy("assets/thumb.png", &spool), Ok(Some(thumb.clone())));
    assert_eq!(std::fs::read(&thumb).unwrap(), b"a thumb");
    std::fs::write(&copied, b"rewritten").unwrap();
    assert_eq!(copy("assets/mark.png", &spool), Ok(Some(copied.clone())));
    assert_eq!(std::fs::read(&copied).unwrap(), b"a mark");

    // An unchanged copy is answered again without reading the entry, and the copier kept no
    // bytes: the resolve after it reads the changed file.
    let asset = temp
        .path()
        .join("entries")
        .join(&entry)
        .join("assets/assets/mark.png");
    std::fs::write(&asset, b"b mark").unwrap();
    assert_eq!(copy("assets/mark.png", &spool), Ok(Some(copied.clone())));
    let refusal = prepared.assets.resolve("assets/mark.png").unwrap_err();
    assert!(refusal.contains("hashes to"), "unexpected: {refusal}");
    let elsewhere = temp.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    let why = copy("assets/mark.png", &elsewhere).unwrap_err();
    assert!(why.contains("signed card"), "unexpected: {why}");
    let whole = elsewhere.join(&entry).join("assets/mark.png");
    assert_eq!(
        std::fs::read_dir(whole.parent().unwrap()).unwrap().count(),
        0,
        "bytes that fail their card are not copied"
    );
    // Nor does a failed copy keep its refusal, as `resolve` does: once the file is whole, it copies.
    std::fs::write(&asset, b"a mark").unwrap();
    assert_eq!(copy("assets/mark.png", &elsewhere), Ok(Some(whole.clone())));
    assert_eq!(std::fs::read(&whole).unwrap(), b"a mark");
    assert_eq!(
        prepared.assets.resolve("assets/mark.png").unwrap_err(),
        refusal
    );
    // A directory removed under the copier stays removed: the copy fails.
    std::fs::remove_dir_all(&elsewhere).unwrap();
    assert!(copy("assets/thumb.png", &elsewhere).is_err());
    assert!(!elsewhere.exists());
}
