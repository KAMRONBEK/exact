//! File picker lowering (`input type="file"`, LLP 1069.002 D1).

use crate::{err, LowerError};
use contract_syntax::Expr;

pub(super) fn check_photo_location(
    tag: &str,
    attrs: &[contract_syntax::Attr],
) -> Result<(), LowerError> {
    let Some(location) = attrs
        .iter()
        .find(|a| a.name == "android.requestPhotoLocation")
    else {
        return Ok(());
    };
    let images = attrs.iter().any(|a| {
        a.name == "accept"
            && matches!(&a.value, Expr::Str(list, _) if accept_tokens(list) == ["image/*"])
    });
    if contract_syntax::input_control(tag, attrs) != Some("file")
        || !images
        || !matches!(location.value, Expr::Bool(..))
    {
        return err(
            "lower-picker-location",
            "Use `android.requestPhotoLocation=true` on `input type=\"file\" accept=\"image/*\"` or omit it for an ordinary pick",
            location.span,
        );
    }
    Ok(())
}

/// The sentence of `rules/DEFERRED.md` that bounds the picker (LLP 1069.002
/// D1), cited by each refusal.
pub const PICKER_ADMISSION: &str = "rules/DEFERRED.md admits an unrestricted file input (Charlie, 2026-10-11); `capture` stays refused and specific `accept` types are bounded to media or the app's `file_handlers`";

/// `input type="file"` (LLP 1069.002 D1): specific `accept` is a literal list of
/// `image/*`, `video/*`, `image/<subtype>`, `video/<subtype>`, or a MIME
/// type or extension the manifest's `file_handlers` declares (checked at
/// bake, where the manifest is read: `contract::picker`); `capture` is
/// refused, naming the camera's route. Missing, empty, and `*/*` accept
/// take any file.
pub(super) fn file_input(attrs: &[contract_syntax::Attr]) -> Result<(), LowerError> {
    if let Some(a) = attrs.iter().find(|a| a.name == "capture") {
        return err(
            "lower-picker-capture",
            format!("`capture` is not admitted on the picker; take a photo with an app native module behind the `device.camera` grant, as `apps/recorder` is for the microphone: {PICKER_ADMISSION}"),
            a.span,
        );
    }
    let Some(a) = attrs.iter().find(|a| a.name == "accept") else {
        return Ok(());
    };
    let Expr::Str(list, _) = &a.value else {
        return err(
            "lower-picker-accept",
            format!("`accept` is a literal, so the bake can bound it: {PICKER_ADMISSION}"),
            a.span,
        );
    };
    let tokens = accept_tokens(list);
    for t in tokens {
        let wild = t
            .split_once('/')
            .is_some_and(|(k, s)| s == "*" && k != "*" && k != "image" && k != "video");
        let ok = if t.starts_with('.') {
            exact_plan::drag_accept::is_valid_file_ending(&t)
        } else {
            t != "*" && !wild && t.contains('/')
        };
        if !ok {
            return err(
                "lower-picker-accept",
                format!("`accept` may not name `{t}`: {PICKER_ADMISSION}"),
                a.span,
            );
        }
    }
    Ok(())
}

/// `accept`'s comma-separated tokens, trimmed and lowercased, as HTML reads them.
pub fn accept_tokens(list: &str) -> Vec<String> {
    list.split(',')
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Whether an `accept` token is a media type every app may pick (LLP
/// 1069.002 D1): `image/*`, `video/*`, or one image or video subtype.
pub fn media_accept(token: &str) -> bool {
    token.split_once('/').is_some_and(|(kind, sub)| {
        matches!(kind, "image" | "video")
            && !sub.is_empty()
            && sub
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"*.+-_".contains(&b))
    })
}
