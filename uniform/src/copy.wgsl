// Draws what a texture as large as the target has.
struct Copy {
    // The size of the target, and of `content`.
    screen: vec2f,
    // The left top of a scroller that is pulled past its end, and its size.
    corner: vec2f,
    size: vec2f,
    // How much is added to the scale of its content at the end that is pulled: the left or the top, or
    // the other one where it is below 0. Or by how many pixels the content has moved.
    by: vec2f,
    // The left, top, right and bottom of what is drawn.
    clip: vec4f,
}
@group(0) @binding(0) var<uniform> copy: Copy;
@group(0) @binding(1) var content: texture_2d<f32>;
@group(0) @binding(2) var linear: sampler;

@vertex
fn vs_copy(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let far = vec2<bool>((vertex & 1u) == 1u, vertex >= 2u);
    let at = select(copy.clip.xy, copy.clip.zw, far);
    return vec4f(at / copy.screen * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

// The content of a scroller, as Android 12 and later stretch it:
// https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android16-release/libs/hwui/effects/StretchEffect.cpp
@fragment
fn fs_stretch(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let by = abs(copy.by);
    let back = copy.by < vec2f(0.0);
    // Both are how far a place is from the end that is not pulled: on the screen, and in the content.
    let here = position.xy - copy.corner;
    let shown = select(copy.size - here, here, back);
    let scale = 1.0 + by * mix(vec2f(1.0), shown / copy.size, 0.7);
    let away = copy.size - copy.size / (1.0 + by) + shown / scale;
    let from_end = clamp(away, vec2f(0.5), copy.size - 0.5);
    let at = copy.corner + select(copy.size - from_end, from_end, back);
    return textureSampleLevel(content, linear, at / copy.screen, 0.0);
}

// The same pixels in another place. No filter takes part, so none changes, however often it is copied.
@fragment
fn fs_moved(@builtin(position) position: vec4f) -> @location(0) vec4f {
    return textureLoad(content, vec2i(position.xy) - vec2i(copy.by), 0);
}

// A page that moves with a finger that goes Back. The texture has it in its place.
struct Card {
    screen: vec2f,
    // It is made larger around a place in its box and then moved.
    pivot: vec2f,
    by: vec2f,
    scale: f32,
    // Of its corners, in pixels of the texture as all that follows.
    radius: f32,
    // The line along its edge: how wide, how white and how opaque.
    line: vec3f,
    opaque: f32,
    // Its left, top, right and bottom.
    edges: vec4f,
    // What of the screen it may show in.
    clip: vec4f,
    // The colour behind what the page draws, and 1 if that is around the page too.
    ground: vec4f,
    // How dark it all is.
    dim: f32,
    // 1 if it shows only where its own box is.
    inside: f32,
}
@group(0) @binding(0) var<uniform> card: Card;

@vertex
fn vs_preview(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let far = vec2<bool>((vertex & 1u) == 1u, vertex >= 2u);
    let inside = card.inside == 1.0;
    let first = select(card.clip.xy, max(card.clip.xy, card.edges.xy), inside);
    let last = select(card.clip.zw, min(card.clip.zw, card.edges.zw), inside);
    let at = select(first, max(first, last), far);
    return vec4f(at / card.screen * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_preview(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let pivot = card.edges.xy + card.pivot;
    let at = (position.xy - card.by - pivot) / card.scale + pivot;
    let drawn = textureSampleLevel(content, linear, at / card.screen, 0.0);
    // How far outside the card the pixel is, and below 0 inside it.
    let middle = (card.edges.xy + card.edges.zw) / 2.0;
    let out = abs(at - middle) - (card.edges.zw - middle) + card.radius;
    let outside = length(max(out, vec2f(0.0))) + min(max(out.x, out.y), 0.0) - card.radius;
    let covered = clamp(0.5 - outside * card.scale, 0.0, 1.0);
    let lined = clamp(0.5 + (outside + card.line.x) * card.scale, 0.0, 1.0) * card.line.z;
    let shown = mix(drawn.rgb + card.ground.rgb * (1.0 - drawn.a), vec3f(card.line.y), lined);
    let part = covered * card.opaque;
    let around = (1.0 - covered) * card.ground.a;
    return vec4f((shown * part + card.ground.rgb * around) * (1.0 - card.dim), part + around);
}
