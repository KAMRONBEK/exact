//! Media-specific validation; the schema still owns every prop declaration.
use crate::{err, expr, values::numeric_literal, LowerError, Lowerer};
use contract_syntax::{Attr, Expr, Node, Span};
use contract_types::{Scope, Ty};
use exact_kernel_style::PropId;
use exact_plan::{asm::Asm, BindingsRow};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Literal {
    Words(&'static [&'static str]),
    Controls,
    Offset,
    Fraction,
    Rate,
    Nonnegative,
}

pub(crate) fn literal(name: &str) -> Option<Literal> {
    Some(match name {
        "preload" => Literal::Words(&["", "none", "metadata", "auto"]),
        "crossorigin" => Literal::Words(&["", "anonymous", "use-credentials"]),
        "controlslist" => Literal::Controls,
        "volume" | "playbackVisibilityThreshold" => Literal::Fraction,
        "playbackRate" => Literal::Rate,
        "currentTime" | START | END | "preferredPeakBitRate" | "preferredForwardBufferDuration" => {
            Literal::Nonnegative
        }
        _ if SESSION_OFFSETS.contains(&name) => Literal::Offset,
        _ => return None,
    })
}

pub(crate) fn check(kind: Literal, name: &str, value: &Expr, span: Span) -> Result<(), LowerError> {
    if let Expr::Str(text, _) = value {
        if let Literal::Words(choices) = kind {
            if !choices.contains(&text.as_str()) {
                return err(
                    "lower-attr-value",
                    format!("invalid `{name}` value `{text}`"),
                    span,
                );
            }
        }
        if kind == Literal::Controls
            && text
                .split_whitespace()
                .any(|token| !["nodownload", "nofullscreen", "noremoteplayback"].contains(&token))
        {
            return err("lower-attr-value", "unknown controlslist token", span);
        }
    }
    if let Some(number) = numeric_literal(value) {
        let range = match kind {
            Literal::Offset if !(number.is_finite() && number > 0.0) => {
                return err(
                    "lower-attr-value",
                    format!("`{name}` is a number of seconds greater than 0"),
                    span,
                );
            }
            Literal::Fraction => Some(0.0..=1.0),
            Literal::Rate => Some(0.25..=4.0),
            Literal::Nonnegative => Some(0.0..=f64::MAX),
            _ => None,
        };
        if range.is_some_and(|range| !range.contains(&number)) {
            return err(
                "lower-attr-value",
                format!("`{name}` is outside its supported range"),
                span,
            );
        }
    }
    Ok(())
}

/// HTML's `<audio>` (LLP 1042 §8): the media node a `video` is, marked so
/// the web makes an `<audio>`; [`audio_rows`] gives it HTML's box.
pub(crate) const AUDIO: crate::tags::Tag = crate::tags::Tag {
    node_type: exact_kernel_style::NodeType::Video,
    fixed_styles: &[],
    fixed_props: &[(exact_kernel_style::PropId::SemanticTag, "audio")],
    positional: Some(exact_kernel_style::PropId::Src),
};

/// HTML's `<audio>` (LLP 1042 §8): no picture, so no `poster`, inline-play
/// or visibility policy; a box only with `controls`. Chrome's controls are
/// 300×54 (the author's `width`/`height` win), and the UA's
/// `audio:not([controls]) { display: none !important }` is appended last,
/// so no authored `display` shows an audio without controls; a bound
/// `controls` binds `display` with it. `None` for any other tag.
pub(crate) fn audio_rows(
    tag: &str,
    attrs: &[Attr],
    span: Span,
) -> Result<Option<Vec<Attr>>, LowerError> {
    if tag != "audio" {
        return Ok(None);
    }
    if let Some(a) = attrs.iter().find(|a| {
        matches!(
            a.name.as_str(),
            "poster" | "playsinline" | "playbackVisibilityThreshold"
        )
    }) {
        return err(
            "lower-attr-tag",
            format!(
                "`{}` belongs to `video`: an `audio` shows no picture",
                a.name
            ),
            a.span,
        );
    }
    let attr = |name: &str, value: Expr| Attr {
        name: name.into(),
        value,
        span,
        written: crate::IMPLIED,
    };
    let sized = || {
        [
            attr("width", Expr::Number(300.0, span)),
            attr("height", Expr::Number(54.0, span)),
        ]
    };
    let shown = attrs
        .iter()
        .rev()
        .find(|a| a.name == "display")
        .map(|a| a.value.clone());
    let mut rows: Vec<Attr> = Vec::with_capacity(attrs.len() + 3);
    match attrs
        .iter()
        .rev()
        .find(|a| a.name == "controls")
        .map(|a| &a.value)
    {
        Some(Expr::Bool(true, _)) => {
            rows.extend(sized());
            rows.extend(attrs.iter().cloned());
        }
        None | Some(Expr::Bool(false, _)) => {
            rows.extend(attrs.iter().filter(|a| a.name != "display").cloned());
            rows.push(attr("display", Expr::Str("none".into(), span)));
        }
        Some(bound) => {
            rows.extend(sized());
            rows.extend(attrs.iter().filter(|a| a.name != "display").cloned());
            let on = shown.unwrap_or_else(|| Expr::Str("block".into(), span));
            let display = Expr::choice(bound.clone(), on, Expr::Str("none".into(), span), span);
            rows.push(attr("display", display));
        }
    }
    Ok(Some(rows))
}

/// HTML's `<source>`: one file of the `video` or `audio` that holds it, never a box.
pub(crate) const SOURCE: crate::tags::Tag = crate::tags::Tag {
    node_type: exact_kernel_style::NodeType::View,
    fixed_styles: &[(exact_kernel_style::StyleId::Display, "none")],
    fixed_props: &[(exact_kernel_style::PropId::SemanticTag, "source")],
    positional: Some(exact_kernel_style::PropId::Src),
};

/// Whether a node names one file of a player.
pub(crate) fn is_source(node: &Node) -> bool {
    matches!(node, Node::Element { tag, .. } if tag == "source")
}

const SOURCE_FORM: &str =
    "`source \"assets/clip.webm\" type=\"video/webm; codecs=vp9\"`, directly in the `video` or `audio`";

const STACKED_FORM: &str =
    "`source \"assets/clip.mp4\" type=\"video/mp4\" alpha=\"stacked\"`, directly in the `video`";

/// What a player with several files keeps of them on a host: its attributes and its children.
pub(crate) type Kept = (Vec<Attr>, Vec<Node>);

/// One `source`: its file, its format, and whether the frame holds its own mask.
struct File<'n> {
    node: &'n Node,
    address: &'n Expr,
    /// The `type`, or without one the ending of the file.
    format: String,
    stacked: Option<Span>,
}

/// The files of a player. A browser takes the first that it can play when the player appears, and
/// reads no later `source`, so they are fixed children. An app plays one address, which this gives:
/// that of the first file whose format the host knows. Only Android joins a stacked frame, and it
/// takes that file first, because no other shows it a clear background.
pub(crate) fn sources(
    (tag, parent): (&str, Option<&str>),
    has_src: bool,
    attrs: &[Attr],
    children: &[Node],
    host: Option<&str>,
    span: Span,
) -> Result<Option<Kept>, LowerError> {
    let refuse = |message: String, at| err("lower-media-source", message, at);
    if tag == "source" && !matches!(parent, Some("video" | "audio")) {
        return refuse(format!("Write {SOURCE_FORM}."), span);
    }
    if !matches!(tag, "video" | "audio") {
        return Ok(None);
    }
    if let Some(a) = attrs.iter().find(|a| a.name == "alpha") {
        return refuse(
            format!("`alpha` describes one file. Write {STACKED_FORM}."),
            a.span,
        );
    }
    let Some(first) = Node::walk(children).find(|node| is_source(node)) else {
        return Ok(None);
    };
    if let Some(other) = children.iter().find(|child| !is_source(child)) {
        return refuse(
            format!("Write each `source` directly in the `{tag}`, which holds nothing else. To play other files, change the `src` of a `source`, or write one `{tag}` in each arm of an `if`."),
            other.span(),
        );
    }
    if has_src {
        return refuse(
            format!("A `{tag}` with a `src` plays no `source`. Remove one of the two."),
            first.span(),
        );
    }
    let files = children
        .iter()
        .map(|node| check_source(tag, node))
        .collect::<Result<Vec<_>, _>>()?;
    let host = match host {
        None | Some("web") => {
            let plain = files.iter().filter(|file| file.stacked.is_none());
            let plain: Vec<_> = plain.map(|file| file.node.clone()).collect();
            if plain.len() == files.len() {
                return Ok(None);
            }
            if !plain.is_empty() {
                return Ok(Some((attrs.to_vec(), plain)));
            }
            if host.is_some() {
                return refuse(
                    "Only Android plays a stacked file. Add a `source` with VP9 with alpha for Chromium and Firefox, and one with HEVC with alpha for Safari.".into(),
                    first.span(),
                );
            }
            // A portable plan with stacked files only is for the one host that plays them.
            "android"
        }
        Some(host) => host,
    };
    let unplayed: &[&str] = match host {
        "ios" | "macos" => &["webm", "ogg", "ogv", "oga"],
        "android" if tag == "audio" => &["webm", "quicktime", "mov"],
        "android" => &["webm", "ogg", "ogv", "quicktime", "mov"],
        _ => {
            return refuse(
                format!("`source` works on the web, iOS, macOS and Android. For {host}, give the `{tag}` one `src`. An app for both puts the `{tag}` in a component and loads that file `by platform`."),
                first.span(),
            );
        }
    };
    let joins = host == "android";
    let first_of = |stacked| {
        files.iter().find(|file| {
            file.stacked.is_some() == stacked
                && !unplayed.iter().any(|word| file.format.contains(word))
        })
    };
    let Some(file) = (joins.then(|| first_of(true)).flatten()).or_else(|| first_of(false)) else {
        let played = match tag {
            "audio" => "MP3 or MPEG-4 file",
            _ if joins => "MPEG-4 file. For a clear background, stack the picture and its mask in that file and add `alpha=\"stacked\"`",
            _ => "MPEG-4 or QuickTime file",
        };
        return refuse(
            format!("{host} plays none of these files. Add a `source` with an {played}."),
            first.span(),
        );
    };
    let row = |name: &str, value, span| Attr {
        name: name.into(),
        value,
        span,
        written: true,
    };
    let mut attrs = attrs.to_vec();
    attrs.push(row("src", file.address.clone(), file.address.span()));
    if let Some(at) = file.stacked {
        let drawn = |a: &&Attr| a.name == "controls" && !matches!(a.value, Expr::Bool(false, _));
        if let Some(controls) = attrs.iter().find(drawn) {
            return refuse(
                "Android draws a stacked video in the page, where the player's own controls cannot appear. Remove `controls` and draw buttons that set `paused` and `muted`.".into(),
                controls.span,
            );
        }
        attrs.push(row("alpha", Expr::Str("stacked".into(), at), at));
    }
    Ok(Some((attrs, Vec::new())))
}

fn check_source<'n>(tag: &str, node: &'n Node) -> Result<File<'n>, LowerError> {
    let refuse = |message: String, at| err("lower-media-source", message, at);
    let Node::Element {
        positional,
        attrs,
        children,
        span,
        ..
    } = node
    else {
        unreachable!("a source is an element")
    };
    if let Some(a) = attrs.iter().find(|a| {
        !matches!(a.name.as_str(), "src" | "type" | "alpha" | "id" | "testId")
            && !a.name.starts_with("data-")
    }) {
        return refuse(
            format!(
                "`source` takes no `{}`. It names a file: {SOURCE_FORM}.",
                a.name
            ),
            a.span,
        );
    }
    let named = |name| attrs.iter().find(|a| a.name == name);
    let src = attrs.iter().filter(|a| a.name == "src").map(|a| &a.value);
    let mut addresses = positional.iter().chain(src);
    let Some(address) = addresses.next() else {
        return refuse(format!("`source` needs its file: {SOURCE_FORM}."), *span);
    };
    if let Some(second) = addresses.next() {
        return refuse(
            format!("Write one `source` for each file: {SOURCE_FORM}."),
            second.span(),
        );
    }
    if let Some(child) = children.first() {
        return refuse(
            format!("`source` names a file and holds nothing: {SOURCE_FORM}."),
            child.span(),
        );
    }
    let kind = match named("type").map(|a| &a.value) {
        Some(Expr::Str(kind, at)) if !kind.contains('/') => {
            return refuse(
                format!("`{kind}` is no MIME type. Write {SOURCE_FORM}."),
                *at,
            )
        }
        Some(Expr::Str(kind, _)) => kind.as_str(),
        None => match address {
            Expr::Str(path, _) => path.rsplit('.').next().unwrap_or_default(),
            _ => "",
        },
        Some(other) => {
            return refuse(
                format!("Write the `type` of a `source` as text, as in {SOURCE_FORM}. Only its address can change."),
                other.span(),
            )
        }
    };
    let stacked = match named("alpha") {
        Some(a) if tag == "audio" => {
            return refuse("An `audio` shows no picture. Remove `alpha`.".into(), a.span)
        }
        Some(Attr { value: Expr::Str(word, at), .. }) if word == "stacked" => Some(*at),
        Some(a) => {
            return refuse(
                format!("`alpha` takes \"stacked\": the lower half of each frame is the mask of the upper half. Write {STACKED_FORM}. A file with a clear background of its own needs no `alpha`."),
                a.span,
            )
        }
        None => None,
    };
    Ok(File {
        node,
        address,
        format: kind.to_ascii_lowercase(),
        stacked,
    })
}

/// The media session's actions, by `setActionHandler`'s names (LLP 1098 D2).
pub const SESSION_ACTIONS: [&str; 6] = [
    "seekbackward",
    "seekforward",
    "seekto",
    "previoustrack",
    "nexttrack",
    "stop",
];

/// The seconds each seek moves when the platform gives none (LLP 1098 D2).
const SESSION_OFFSETS: [&str; 2] = ["seekbackwardOffset", "seekforwardOffset"];

/// `MediaMetadata`'s fields and the kernel props they lower to (LLP 1098 D1).
const METADATA: [(&str, PropId); 4] = [
    ("title", PropId::MediaTitle),
    ("artist", PropId::MediaArtist),
    ("album", PropId::MediaAlbum),
    ("artwork", PropId::MediaArtwork),
];

pub(crate) const VIDEO_POLICY: &str = "audiovisualBackgroundPlaybackPolicy";

pub(crate) fn check_video_policy(tag: &str, a: &Attr) -> Result<(), LowerError> {
    if tag != "video" {
        return err(
            "lower-attr-tag",
            format!("Use {VIDEO_POLICY} only on video"),
            a.span,
        );
    }
    let mut choices = Vec::new();
    crate::values::string_leaves(&a.value, &mut choices);
    for (word, at) in choices {
        if !matches!(word, "automatic" | "pauses" | "continuesIfPossible") {
            let accepted =
                crate::vocab::accepts(PropId::AudiovisualBackgroundPlaybackPolicy).unwrap();
            return err(
                "lower-attr-value",
                format!("Set {VIDEO_POLICY} to {accepted}."),
                at,
            );
        }
    }
    Ok(())
}

pub(crate) const START: &str = "startTime";
pub(crate) const END: &str = "endTime";

/// The part of a media file to play.
pub(crate) fn check_part(tag: &str, attrs: &[Attr]) -> Result<(), LowerError> {
    let last = |name: &str| attrs.iter().rev().find(|a| a.name == name);
    let Some(part) = last(START).or(last(END)) else {
        return Ok(());
    };
    if !matches!(tag, "video" | "audio") {
        return err(
            "lower-attr-tag",
            format!("`{}` belongs to `video` or `audio`, not `{tag}`", part.name),
            part.span,
        );
    }
    if let Some(a) = last("controls").filter(|a| !matches!(a.value, Expr::Bool(false, _))) {
        return err(
            "lower-attr-value",
            format!("A `{tag}` with `{START}` or `{END}` takes no `controls`, which show the whole file. Give the app its own buttons."),
            a.span,
        );
    }
    let number = |name| last(name).and_then(|a| numeric_literal(&a.value));
    if let (start, Some(end)) = (number(START).unwrap_or(0.0), number(END)) {
        if end <= start {
            return err(
                "lower-attr-value",
                format!("`{END}` is a time after `{START}`"),
                last(END).unwrap().span,
            );
        }
    }
    Ok(())
}

/// @ref LLP 1098 D1, D2 — the media session belongs to HTML's media
/// element: `metadata=` only on `audio` and `video`, and an action or an
/// offset only on one that claims the session with it.
pub(crate) fn check_session(tag: &str, attrs: &[Attr]) -> Result<(), LowerError> {
    if let Some(a) = attrs.iter().find(|a| a.name == VIDEO_POLICY) {
        check_video_policy(tag, a)?;
    }
    let media = matches!(tag, "audio" | "video");
    let claims = attrs.iter().any(|a| a.name == "metadata");
    if let Some(a) = attrs
        .iter()
        .find(|a| a.name == "metadata")
        .filter(|_| !media)
    {
        return err(
            "lower-attr-tag",
            format!("`metadata` belongs to `audio` or `video`, not `{tag}`: it claims the media session for a player"),
            a.span,
        );
    }
    let session = |a: &&Attr| {
        SESSION_ACTIONS.contains(&a.name.as_str()) || SESSION_OFFSETS.contains(&a.name.as_str())
    };
    match attrs.iter().find(session) {
        Some(a) if !media => err(
            "lower-attr-tag",
            format!(
                "`{}` belongs to an `audio` or `video`'s media session, not `{tag}`",
                a.name
            ),
            a.span,
        ),
        Some(a) if !claims => err(
            "lower-media-session",
            format!(
                "`{}=` belongs to a media session: give this `{tag}` a `metadata=`",
                a.name
            ),
            a.span,
        ),
        _ => Ok(()),
    }
}

impl Lowerer<'_> {
    /// @ref LLP 1098 D1 — `metadata=MediaMetadata(…)`: a binding a field,
    /// as `head`'s `title` binds `headTitle`. A literal record binds each
    /// field's own expression, so a field reads only what it names; any
    /// other `MediaMetadata` value is read a field at a time.
    pub(crate) fn media_metadata(
        &mut self,
        a: &Attr,
        scope: &Scope,
        locals: u16,
        bindings: &mut Vec<BindingsRow>,
    ) -> Result<(), LowerError> {
        let ty = expr::compile(self, &mut Asm::new(), &a.value, scope, &mut { locals })?;
        if ty != Ty::Record("MediaMetadata".into()) {
            return err(
                "lower-attr-type",
                format!("`metadata` takes a `MediaMetadata(title=…, artist=…, album=…, artwork=…)`, given `{ty}`"),
                a.span,
            );
        }
        let literal = match &a.value {
            Expr::Call(name, args, _)
                if name == "MediaMetadata" && contract_types::records::base(args).is_none() =>
            {
                Some(args)
            }
            _ => None,
        };
        for (field, prop) in METADATA {
            let named = literal.and_then(|args| {
                args.iter().find_map(|arg| match arg {
                    Expr::NamedArg(n, value, _) if n == field => Some(value.as_ref().clone()),
                    _ => None,
                })
            });
            let value = named
                .unwrap_or_else(|| Expr::Member(Box::new(a.value.clone()), field.into(), a.span));
            let (code, _) = self.typed_code(&value, scope, locals)?;
            bindings.push(crate::prop_row(prop, code, a.written));
        }
        Ok(())
    }
}
