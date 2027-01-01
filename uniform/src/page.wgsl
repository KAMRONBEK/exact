// Every value a fragment reads is flat or the pixel's own centre. Nothing is interpolated,
// because devices interpolate with different precision (LLP 1172.023.007 D3).
struct Frame {
    viewport: vec4f,
    // A group has two: what is added to each position in it (x and y) with the index here of the
    // rounded box that cuts it, or 0; and its clip (left, top, right, bottom, on the screen).
    // Such a box has four: its edges, the radii of its corners in x and in y, and the index of
    // the next one that cuts the group, or 0.
    places: array<vec4f, 1023>,
}
@group(0) @binding(0) var<uniform> frame: Frame;
// The part of a pixel that each kept glyph covers, or the pixels of one picture, premultiplied.
@group(0) @binding(1) var texels: texture_2d<f32>;
const NO_MASK = 0xffffffffu;
const PICTURE = 0xfffffffeu;
// What was drawn before into a texture as large as the target, at the same pixels.
const DRAWN = 0xfffffffdu;

struct Quad {
    // Edges are left, top, right, bottom; corners start at the top-left, clockwise.
    @location(0) outer: vec4f,
    @location(1) outer_x: vec4f,
    @location(2) outer_y: vec4f,
    @location(3) hole: vec4f,
    @location(4) hole_x: vec4f,
    @location(5) hole_y: vec4f,
    @location(6) colour: vec4f,
    // A glyph's texel for the first pixel, x in the low half and y in the high; or NO_MASK,
    // PICTURE or DRAWN. A picture to enlarge has the numbers of `enlarged` in hole_x and hole_y. A
    // gradient has the texel of its ramp's first entry, the line of its entries in hole_x and their
    // number in hole_y.x. A shadow has that of its first cell, the column and the row that repeat and
    // how often in outer_x, and in outer_y.x the pixels to a cell's side.
    // Of what has a mask, only a shadow has a hole. One inside its box has none, and has in hole_x
    // what the other has in outer_x, and in hole_y the pixels to a cell's side, where its first
    // cell is from the first pixel, and its mask's width with 4096 times the height.
    @location(7) mask: u32,
    @location(8) group: u32,
}

struct Fragment {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) outer: vec4f,
    @location(1) @interpolate(flat) outer_x: vec4f,
    @location(2) @interpolate(flat) outer_y: vec4f,
    @location(3) @interpolate(flat) hole: vec4f,
    @location(4) @interpolate(flat) hole_x: vec4f,
    @location(5) @interpolate(flat) hole_y: vec4f,
    @location(6) @interpolate(flat) clip: vec4f,
    @location(7) @interpolate(flat) colour: vec4f,
    @location(8) @interpolate(flat) mask: u32,
    // A pixel inside this box is all inside the quad and what cuts it, and beside no corner.
    @location(9) @interpolate(flat) inner: vec4f,
    @location(10) @interpolate(flat) round: u32,
}

// What is drawn of a quad, on the screen. `hull` has the pixels that it touches. `fs_core` draws
// a cross of them: whole pixels that are all inside the quad and what cuts it, in the rows between
// its corners and in the columns between them. `x` and `y` say where those start and end.
struct Span {
    outer: vec4f,
    clip: vec4f,
    round: u32,
    inner: vec4f,
    hull: vec4f,
    x: Stops,
    y: Stops,
}

// Of one axis, where the hull starts, the cross and its narrower part; and where the narrower part ends, the
// cross and the hull. Each is a whole number, so that no pixel's centre is near an edge of the triangles.
//
// They are not an array. An Adreno 620's driver keeps 2 MB for each pipeline whose shader picks from one, and
// the compiler of a PowerVR D-Series (a Pixel 10 Pro XL, driver 6794074) reads the wrong element where that
// of another array is the index.
struct Stops {
    starts: vec3f,
    ends: vec3f,
}

// One of the six, in that order.
fn stop(stops: Stops, at: u32) -> f32 {
    let three = select(stops.starts, stops.ends, at >= 3u);
    let nth = at % 3u;
    return select(select(three.x, three.y, nth == 1u), three.z, nth == 2u);
}

// How far from each corner its curve goes along a side. A negative radius is that of a continuous
// corner, whose curve is longer than its circle.
fn reaches(radii: vec4f) -> vec4f {
    return max(radii, radii * -1.5);
}

// `edges` without the rows that rounded corners are in.
fn between_corners(edges: vec4f, ry: vec4f) -> vec4f {
    let y = reaches(ry);
    return edges + vec4f(0.0, max(y.x, y.y), 0.0, -max(y.z, y.w));
}

// The corners at either end reach in by `corners`.
fn stops(box: vec2f, corners: vec2f, limit: vec2f, hull: vec2f) -> Stops {
    let start = clamp(ceil(max(box.x, limit.x)), hull.x, hull.y);
    let end = clamp(floor(min(box.y, limit.y)), start, hull.y);
    let narrow = clamp(ceil(box.x + corners.x), start, end);
    let narrow_end = clamp(floor(box.y - corners.y), narrow, end);
    return Stops(vec3f(hull.x, start, narrow), vec3f(narrow_end, end, hull.y));
}

fn span(quad: Quad) -> Span {
    let place = frame.places[quad.group * 2u];
    var out: Span;
    out.clip = frame.places[quad.group * 2u + 1u];
    out.outer = quad.outer + place.xyxy;
    out.round = u32(place.z);
    let start = floor(max(max(out.outer.xy, out.clip.xy), vec2f(0.0)));
    out.hull = vec4f(start, max(ceil(min(min(out.outer.zw, out.clip.zw), frame.viewport.xy)), start));
    var limit = out.clip;
    for (var at = out.round; at != 0u; at = u32(frame.places[at + 3u].x)) {
        let round = between_corners(frame.places[at], frame.places[at + 2u]);
        limit = vec4f(max(limit.xy, round.xy), min(limit.zw, round.zw));
    }
    let inner = between_corners(out.outer, quad.outer_y);
    out.inner = vec4f(max(inner.xy, limit.xy), min(inner.zw, limit.zw));
    let nothing = vec4f(0.0);
    var box = out.outer;
    var rx = quad.outer_x;
    var ry = quad.outer_y;
    if any(quad.hole.zw > quad.hole.xy) {
        // A border has no inside, and nothing shows in its hole or in a shadow's.
        out.inner = vec4f(0.0, 0.0, -1.0, -1.0);
        box = quad.hole + place.xyxy;
        rx = quad.hole_x;
        ry = quad.hole_y;
        limit = out.hull;
    } else if quad.mask == DRAWN || any(quad.hole != nothing) || any(quad.hole_x != nothing)
        || any(quad.hole_y != nothing) {
        // Only `fs_main` draws it.
        limit = out.hull.xyxy;
    }
    rx = reaches(rx);
    ry = reaches(ry);
    out.x = stops(box.xz, max(rx.xy, rx.wz), limit.xz, out.hull.xz);
    out.y = stops(box.yw, max(ry.xw, ry.yz), limit.yw, out.hull.yw);
    return out;
}

fn on_screen(pixel: vec2f) -> vec4f {
    return vec4f(pixel / frame.viewport.xy * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

fn exact(quad: Quad, span: Span, position: vec4f) -> Fragment {
    let offset = frame.places[quad.group * 2u].xyxy;
    var out: Fragment;
    out.position = position;
    out.outer = span.outer;
    out.outer_x = quad.outer_x;
    out.outer_y = quad.outer_y;
    out.hole = quad.hole + offset;
    out.hole_x = quad.hole_x;
    out.hole_y = quad.hole_y;
    out.clip = span.clip;
    out.colour = quad.colour;
    out.mask = quad.mask;
    out.round = span.round;
    out.inner = span.inner;
    return out;
}

// All of a quad for `fs_main`.
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, quad: Quad) -> Fragment {
    let span = span(quad);
    let far = vec2<bool>((vertex & 1u) == 1u, vertex >= 2u);
    return exact(quad, span, on_screen(select(span.hull.xy, span.hull.zw, far)));
}

// One of 24 digits, from the left.
fn digit(digits: vec3<u32>, at: u32) -> u32 {
    let eight = select(select(digits.x, digits.y, at >= 8u), digits.z, at >= 16u);
    return (eight >> (28u - 4u * (at % 8u))) & 15u;
}

// The hull without the cross, for `fs_box` and `fs_main`. The cross is that of the hole if there is
// one. The 26 vertices make a strip around it: each pair is a point of the hull's edge and one of
// the cross's.
@vertex
fn vs_edge(@builtin(vertex_index) vertex: u32, quad: Quad) -> Fragment {
    let span = span(quad);
    let at = vertex % 24u;
    let x = digit(vec3<u32>(0x22335354u, 0x54533322u, 0x02010102u), at);
    let y = digit(vec3<u32>(0x01010222u, 0x33535454u, 0x53332202u), at);
    return exact(quad, span, on_screen(vec2f(stop(span.x, x), stop(span.y, y))));
}

struct Core {
    @builtin(position) position: vec4f,
    // What a box shows, premultiplied; or a glyph's colour in steps of 1/255.
    @location(0) @interpolate(flat) colour: vec4f,
    // What to add to a pixel for its texel.
    @location(1) @interpolate(flat) texel: vec2<i32>,
    @location(2) @interpolate(flat) mask: u32,
}

// The cross, for `fs_core`: four vertices for its rows, which are all of a quad with no corner, and
// ten for what its columns have below them and above.
@vertex
fn vs_core(@builtin(vertex_index) vertex: u32, quad: Quad) -> Core {
    let span = span(quad);
    let x = digit(vec3<u32>(0x14142323u, 0x32232300u, 0x00000000u), vertex);
    let y = digit(vec3<u32>(0x22333344u, 0x41112200u, 0x00000000u), vertex);
    var out: Core;
    out.position = on_screen(vec2f(stop(span.x, x), stop(span.y, y)));
    out.mask = quad.mask;
    out.texel = -vec2<i32>(floor(span.outer.xy));
    out.colour = floor(quad.colour * 255.0 + 0.5);
    if quad.mask == NO_MASK {
        out.colour = shade(vec4<u32>(vec3<u32>(out.colour.rgb), 255u), u32(out.colour.a));
    } else if quad.mask != PICTURE {
        out.texel += vec2<i32>(vec2<u32>(quad.mask & 0xffffu, quad.mask >> 16u));
    }
    return out;
}

// Whole steps of 1/255, multiplied in integers. A blend of whole steps is a multiple of 1/255 of a
// step, and 255 is odd, so no device has a tie to round its own way.
fn shade(ink: vec4<u32>, alpha: u32) -> vec4f {
    return vec4f(per_255(ink * alpha)) / 255.0;
}

// `product / 255`, rounded, for a product of two numbers of steps. GPUs have no instruction that divides whole
// numbers.
fn per_255(product: vec4<u32>) -> vec4<u32> {
    let more = product + 128u;
    return (more + (more >> vec4<u32>(8u))) >> vec4<u32>(8u);
}

// The same as `fs_main` where that is all inside, in much less of a GPU's time.
@fragment
fn fs_core(in: Core) -> @location(0) vec4f {
    if in.mask == NO_MASK { return in.colour; }
    let texel = textureLoad(texels, vec2<i32>(in.position.xy) + in.texel, 0);
    if in.mask == PICTURE { return texel; }
    let covered = u32(texel.r * 255.0 + 0.5);
    let alpha = per_255(vec4<u32>(covered * u32(in.colour.a))).x;
    return shade(vec4<u32>(vec3<u32>(in.colour.rgb), 255u), alpha);
}

// The part of the pixel around `centre` inside the box: exact, as its sides are axis-aligned.
fn box_coverage(centre: vec2f, box: vec4f) -> f32 {
    let inside = min(centre + 0.5, box.zw) - max(centre - 0.5, box.xy);
    let part = clamp(inside, vec2f(0.0), vec2f(1.0));
    return part.x * part.y;
}

// How much of its radius a circle stands in at four places, each `reach` past its centre toward its end.
fn circle(reach: vec4f, radius: f32) -> vec4f {
    let part = clamp(reach / radius, vec4f(0.0), vec4f(1.0));
    return 1.0 - sqrt(1.0 - part * part);
}

// How much further Core Animation's continuous corners stand in than their circles at height `y`: at most 1.7 %
// of their radius, and within 0.2 % of it. First the left side, whose corners are the first and the last, and
// then the right one. Less of it is left on a side shorter than three radii, and none on one of two.
fn further(y: f32, box: vec4f, rx: vec4f, ry: vec4f, radius: vec4f) -> vec2f {
    let past = (abs(ry) + vec4f(box.yy - y, y - box.ww)) / radius;
    let at = clamp((0.55 - past) / 1.05, vec4f(0.0), vec4f(1.0));
    let rest = 1.0 - at;
    let whole = clamp((box.w - box.y) / radius - 2.0, vec4f(0.0), vec4f(1.0));
    let by = 0.4756 * at * at * rest * rest * rest * whole * max(-rx, vec4f(0.0));
    return max(by.xy, by.wz);
}

// The covered part of the pixel by Gauss's four-point rule over y. Each sample's extent in x
// is exact for a circle, and what a continuous corner adds changes evenly in the pixel. It is accurate where a
// side's inset changes slowly with y: a side nearer upright than level. A loop over the four would be an array
// for an Adreno 620's driver, as in `Stops`.
fn strips(centre: vec2f, box: vec4f, rx: vec4f, ry: vec4f) -> f32 {
    let top = max(centre.y - 0.5, box.y);
    let height = max(min(centre.y + 0.5, box.w) - top, 0.0);
    // A corner that has no radius along this side has no curve.
    let round = ry != vec4f(0.0);
    let radius = select(vec4f(1.0), abs(ry), round);
    let wide = select(vec4f(0.0), abs(rx), round);
    let first = further(top, box, rx, ry, radius);
    let more = further(top + height, box, rx, ry, radius) - first;

    let part = vec4f(0.069431844, 0.330009478, 0.669990522, 0.930568156);
    let y = top + height * part;
    let left = box.x + first.x + more.x * part + max(
        wide.x * circle(box.y + abs(ry.x) - y, radius.x), wide.w * circle(y - box.w + abs(ry.w), radius.w));
    let right = box.z - first.y - more.y * part - max(
        wide.y * circle(box.y + abs(ry.y) - y, radius.y), wide.z * circle(y - box.w + abs(ry.z), radius.z));
    let inside = clamp(
        min(vec4f(centre.x + 0.5), right) - max(vec4f(centre.x - 0.5), left), vec4f(0.0), vec4f(1.0));
    let area = inside * vec4f(0.173927423, 0.326072577, 0.326072577, 0.173927423);
    return (area.x + area.y + area.z + area.w) * height;
}

// The cell of a mask for one at `cell` when some are repeated: the column and the row that are, and
// how often, are in `stretch`.
fn stretched(cell: vec2<u32>, stretch: vec4<u32>) -> vec2<u32> {
    // The cells after those that repeat, and those are the last of them.
    let after = max(cell, stretch.zw) - stretch.zw;
    return min(cell, max(stretch.xy, after));
}

fn coverage(centre: vec2f, box: vec4f, rx: vec4f, ry: vec4f) -> f32 {
    // From each corner's centre of curvature toward the corner, to the pixel's far side.
    let wide = abs(rx);
    let high = abs(ry);
    let x = vec4f(box.x + wide.x - centre.x, centre.x - box.z + wide.y,
                  centre.x - box.z + wide.z, box.x + wide.w - centre.x) + 0.5;
    let y = vec4f(box.y + high.x - centre.y, box.y + high.y - centre.y,
                  centre.y - box.w + high.z, centre.y - box.w + high.w) + 0.5;
    // A continuous corner's curve starts half a radius before its circle.
    let near = (x > min(rx * 0.5, vec4f(0.0))) & (y > min(ry * 0.5, vec4f(0.0)))
        & (rx != vec4f(0.0)) & (ry != vec4f(0.0));
    if !any(near) { return box_coverage(centre, box); }
    // The curve's normal, from the gradient of its ellipse: strips cross the side it faces.
    let across = select(vec4f(1.0), rx, near);
    let along = select(vec4f(1.0), ry, near);
    let slope_x = dot(select(vec4f(0.0), x / (across * across), near), vec4f(1.0));
    let slope_y = dot(select(vec4f(0.0), y / (along * along), near), vec4f(1.0));
    let level = slope_x < slope_y;
    return strips(
        select(centre, centre.yx, level),
        select(box, box.yxwz, level),
        select(rx, ry.xwzy, level),
        select(ry, rx.xwzy, level),
    );
}

// `part` of a quad's pixel, less what its edges and its hole leave out if they count, and then what
// the clips around it do. It is one loop so that `coverage` is in the shader once: some GPUs work
// out every branch of a shader, taken or not.
fn left_of(in: Fragment, part: f32, edges: bool, hole: bool) -> f32 {
    let centre = in.position.xy;
    var covered = 1.0;
    var left = part;
    var at = 0u;
    // 0 is for the edges, 1 for the hole and 2 for the clips.
    var step = select(select(2u, 1u, hole), 0u, edges);
    if step == 2u {
        left *= box_coverage(centre, in.clip);
        at = in.round;
    }
    while step < 2u || at != 0u {
        var box = in.outer;
        var rx = in.outer_x;
        var ry = in.outer_y;
        if step == 1u {
            box = in.hole;
            rx = in.hole_x;
            ry = in.hole_y;
        } else if step == 2u {
            box = frame.places[at];
            rx = frame.places[at + 1u];
            ry = frame.places[at + 2u];
        }
        let here = coverage(centre, box, rx, ry);
        if step == 2u {
            left *= here;
            at = u32(frame.places[at + 3u].x);
            continue;
        }
        covered = select(covered - here, here, step == 0u);
        step = select(2u, 1u, step == 0u && hole);
        if step == 2u {
            left = left * max(covered, 0.0) * box_coverage(centre, in.clip);
            at = in.round;
        }
    }
    return left;
}

// The bias keeps the common coverages, such as a half, off a tie.
fn shade_part(ink: vec4<u32>, part: f32) -> vec4f {
    return shade(ink, u32(part * 255.0 + 0.501953125));
}

fn texel_steps(texel: vec2<u32>) -> vec4<u32> {
    return vec4<u32>(textureLoad(texels, texel, 0) * 255.0 + 0.5);
}

// A pixel of a picture that is smaller than its box, premultiplied: the mean of the two nearest on each
// axis, in whole numbers. Places in the picture are in parts of 1 << 20, from the pixel before its first.
// `start` has that of the box's first pixel, the whole pixels in x and y and the parts in z and w. `next`
// has how far the next one is in x and y, and the picture's size.
fn enlarged(pixel: vec2<u32>, start: vec4<u32>, next: vec4<u32>) -> vec4<u32> {
    let place = (start.xy << vec2<u32>(20u)) + start.zw + pixel * next.xy;
    let second = place >> vec2<u32>(20u);
    let a = max(second, vec2<u32>(1u)) - 1u;
    let b = min(second, next.zw - 1u);
    let part = (place >> vec2<u32>(9u)) & vec2<u32>(2047u);
    let rest = 2048u - part;
    let above = texel_steps(a) * rest.x + texel_steps(vec2<u32>(b.x, a.y)) * part.x;
    let below = texel_steps(vec2<u32>(a.x, b.y)) * rest.x + texel_steps(b) * part.x;
    return (above * rest.y + below * part.y + (1u << 21u)) >> vec4<u32>(22u);
}

fn colour_steps(colour: vec4f) -> vec4<u32> {
    return vec4<u32>(vec3<u32>(colour.rgb * 255.0 + 0.5), 255u);
}

fn has_hole(in: Fragment) -> bool {
    return all(in.hole.zw > in.hole.xy);
}

fn is_inside(in: Fragment) -> bool {
    let centre = in.position.xy;
    return all(centre - 0.5 >= in.inner.xy) && all(centre + 0.5 <= in.inner.zw);
}

// The same as `fs_main` for boxes, and for pictures that have their box's pixels. Some GPUs work out every
// branch of a shader, taken or not, and these are most of what `fs_core` leaves.
//
// It should not grow. An Adreno 620 took an eighth longer for every frame once about 50 more instructions of
// SPIR-V were in it, also when no pixel reached them.
@fragment
fn fs_box(in: Fragment) -> @location(0) vec4f {
    let centre = in.position.xy;
    var ink = colour_steps(in.colour);
    var part = in.colour.a;
    if in.mask == PICTURE {
        ink = texel_steps(vec2<u32>(centre - floor(in.outer.xy)));
        part = 1.0;
    }
    if !is_inside(in) { part = left_of(in, part, true, has_hole(in)); }
    return shade_part(ink, part);
}

@fragment
fn fs_main(in: Fragment) -> @location(0) vec4f {
    let centre = in.position.xy;
    let first = vec2<u32>(centre - floor(in.outer.xy));
    if in.mask == DRAWN {
        // Its clips have cut it already.
        return shade(texel_steps(vec2<u32>(centre)), u32(in.colour.a * 255.0 + 0.5));
    }
    let inside = is_inside(in);
    let mask = vec2<u32>(in.mask & 0xffffu, in.mask >> 16u);
    let masked = in.mask != NO_MASK && in.mask != PICTURE;
    let shadow = masked && in.hole.z > in.hole.x;
    let inset = masked && !shadow && in.hole_y.w > 0.0;
    let gradient = masked && !shadow && !inset && in.hole_y.x > 0.0;
    var texel = first;
    var stretch = vec4<u32>(0u);
    if shadow {
        stretch = vec4<u32>(in.outer_x);
        texel = first / u32(in.outer_y.x);
    } else if inset {
        stretch = vec4<u32>(in.hole_x);
        let packed = u32(in.hole_y.w);
        let last = vec2<u32>(packed % 4096u, packed / 4096u) + stretch.zw - 1u;
        let at = max(vec2<i32>(first) - vec2<i32>(in.hole_y.yz), vec2<i32>(0));
        texel = min(vec2<u32>(at) / u32(in.hole_y.x), last);
    } else if gradient {
        let line = vec4<i32>(in.hole_x);
        let at = vec2<i32>(first);
        let entry = ((line.x * at.x + line.y * at.y + line.w) >> 16u) + line.z;
        texel = vec2<u32>(u32(clamp(entry, 0, i32(in.hole_y.x) - 1)), 0u);
    }
    if shadow || inset { texel = stretched(texel, stretch); }
    if masked { texel += mask; }
    // Premultiplied, in steps of 1/255.
    var ink = colour_steps(in.colour);
    var part = in.colour.a;
    if in.mask != NO_MASK {
        let loaded = texel_steps(texel);
        if in.mask == PICTURE {
            ink = loaded;
            if in.hole_y.x > 0.0 { ink = enlarged(first, vec4<u32>(in.hole_x), vec4<u32>(in.hole_y)); }
            part = 1.0;
        } else if gradient {
            ink = vec4<u32>(
                loaded.r,
                texel_steps(texel + vec2<u32>(0u, 1u)).r,
                texel_steps(texel + vec2<u32>(0u, 2u)).r,
                texel_steps(texel + vec2<u32>(0u, 3u)).r,
            );
            part = 1.0;
        } else {
            let covered = select(loaded.r, 255u - loaded.r, inset);
            part = f32(per_255(vec4<u32>(covered * u32(in.colour.a * 255.0 + 0.5))).x) / 255.0;
        }
    }
    if !inside {
        // Where they do not count, something else is in their place.
        let edges = !masked || inset || gradient;
        part = left_of(in, part, edges, shadow || (in.mask == NO_MASK && has_hole(in)));
    }
    return shade_part(ink, part);
}
