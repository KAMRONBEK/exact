//! Generates fail-closed `EXKA` keyframe animation wire codecs and press-feedback flag
//! constants for Rust and Swift from `scene/tables/motion.json` (`LLP 1055` D5, `LLP 1063`,
//! `P11`, `P15`).
use serde_json::Value;
use std::fmt::Write;

struct MotionSpec {
    magic_bytes: [u8; 4],
    version: u8,
    max_anims: u8,
    max_stops: u8,
    max_direction: u8,
    max_fill_mode: u8,
    press_has_opacity: u32,
    press_opacity_absolute: u32,
    press_has_scale: u32,
    press_has_bg: u32,
    press_up_shift: u32,
    press_follows_controls: u32,
    anim_has_enter: u32,
    anim_has_exit: u32,
    anim_has_start: u32,
    entry_infinite: u8,
    transforms: u8,
    max_samples: usize,
    entry_paused: u8,
    timeline_version: u8,
    exit_address_flag: u8,
    axis_horizontal: u8,
    axis_drag: u8,
    axis_view: u8,
    range_count: usize,
    view_x: u32,
    view_y: u32,
    max_linear_stops: u8,
    max_steps: u16,
    prop_opacity: u8,
    prop_translate: u8,
    prop_scale: u8,
    prop_rotate: u8,
    prop_background: u8,
    prop_scale_y: u8,
    header_bytes: usize,
}

impl MotionSpec {
    fn prop_valid(&self) -> u8 {
        self.prop_opacity
            | self.prop_translate
            | self.prop_scale
            | self.prop_rotate
            | self.prop_background
            | self.prop_scale_y
    }
}

fn field_width(ty: &str) -> usize {
    match ty {
        "u8" => 1,
        "u8[4]" => 4,
        other => panic!("unknown motion header field type {other}"),
    }
}

fn parse_spec(table: &Value) -> MotionSpec {
    let magic_ascii = table["magic_ascii"].as_str().unwrap();
    assert_eq!(magic_ascii.len(), 4, "motion magic must be 4 ASCII bytes");
    let raw_bytes: Vec<u8> = table["magic_bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    assert_eq!(raw_bytes.as_slice(), magic_ascii.as_bytes());
    let magic_bytes: [u8; 4] = raw_bytes.try_into().unwrap();
    let header_bytes = table["header"]["bytes"].as_u64().unwrap() as usize;
    let sum: usize = table["header"]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| field_width(f[1].as_str().unwrap()))
        .sum();
    assert_eq!(sum, header_bytes);
    let easing_kinds: Vec<&str> =
        table["easing_kinds"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(
        easing_kinds,
        [
            "linear",
            "ease",
            "ease_in",
            "ease_out",
            "ease_in_out",
            "cubic_bezier",
            "piecewise_linear",
            "steps"
        ]
    );
    let timeline = table["timeline"].as_array().unwrap();
    assert_eq!(
        timeline.iter().map(|row| row[1].as_str().unwrap()).collect::<Vec<_>>(),
        [
            "u32",
            "u32",
            "u8",
            "u8",
            "f32",
            "f32",
            "u16",
            "u32[scope_count]",
            "view_source if axis_flags.view"
        ]
    );
    MotionSpec {
        magic_bytes,
        version: table["version"].as_u64().unwrap() as u8,
        max_anims: table["max_anims"].as_u64().unwrap() as u8,
        max_stops: table["max_stops"].as_u64().unwrap() as u8,
        max_direction: table["max_direction"].as_u64().unwrap() as u8,
        max_fill_mode: table["max_fill_mode"].as_u64().unwrap() as u8,
        press_has_opacity: table["press_flags"]["has_opacity"].as_u64().unwrap() as u32,
        press_opacity_absolute: table["press_flags"]["opacity_absolute"].as_u64().unwrap() as u32,
        press_has_scale: table["press_flags"]["has_scale"].as_u64().unwrap() as u32,
        press_has_bg: table["press_flags"]["has_bg"].as_u64().unwrap() as u32,
        press_up_shift: table["press_flags"]["up_shift"].as_u64().unwrap() as u32,
        press_follows_controls: table["press_flags"]["follows_controls"].as_u64().unwrap() as u32,
        anim_has_enter: table["anim_flags"]["has_enter"].as_u64().unwrap() as u32,
        anim_has_exit: table["anim_flags"]["has_exit"].as_u64().unwrap() as u32,
        anim_has_start: table["anim_flags"]["has_start"].as_u64().unwrap() as u32,
        entry_infinite: table["entry_flags"]["infinite"].as_u64().unwrap() as u8,
        transforms: table["entry_flags"]["transforms"].as_u64().unwrap() as u8,
        max_samples: table["max_transform_samples"].as_u64().unwrap() as usize,
        entry_paused: table["entry_flags"]["paused"].as_u64().unwrap() as u8,
        exit_address_flag: table["exit_address_flag"].as_u64().unwrap() as u8,
        timeline_version: table["timeline_version"].as_u64().unwrap() as u8,
        axis_horizontal: table["timeline_axis_flags"]["horizontal"].as_u64().unwrap() as u8,
        view_x: table["view_consumers"]["x"].as_u64().unwrap() as u32,
        view_y: table["view_consumers"]["y"].as_u64().unwrap() as u32,
        range_count: table["view_ranges"].as_array().unwrap().len(),
        axis_view: table["timeline_axis_flags"]["view"].as_u64().unwrap() as u8,
        axis_drag: table["timeline_axis_flags"]["drag"].as_u64().unwrap() as u8,
        max_steps: table["max_steps"].as_u64().unwrap().try_into().unwrap(),
        max_linear_stops: table["max_linear_stops"].as_u64().unwrap() as u8,
        prop_opacity: table["prop_mask"]["opacity"].as_u64().unwrap() as u8,
        prop_translate: table["prop_mask"]["translate"].as_u64().unwrap() as u8,
        prop_scale: table["prop_mask"]["scale"].as_u64().unwrap() as u8,
        prop_rotate: table["prop_mask"]["rotate"].as_u64().unwrap() as u8,
        prop_background: table["prop_mask"]["background"].as_u64().unwrap() as u8,
        prop_scale_y: table["prop_mask"]["scale_y"].as_u64().unwrap() as u8,
        header_bytes,
    }
}

pub(super) fn generate(table: &Value, lists: bool) -> (String, String, String) {
    let spec = parse_spec(table);
    let mut rust = generate_rust(&spec, lists);
    rust += "\npub mod hover_flag {\n";
    for (name, bits) in table["hover_flags"].as_object().unwrap() {
        writeln!(rust, "    pub const {}: u32 = {bits};", name.to_uppercase()).unwrap();
    }
    rust += "}\n";
    let mut views = generate_swift(&spec, true, lists);
    rust += "pub mod view_range {\n";
    views += "enum MotionViewRange {\n";
    let ranges = table["view_ranges"].as_array().unwrap();
    assert!(ranges.len() <= 8);
    for (code, range) in ranges.iter().enumerate() {
        let name = range.as_str().unwrap();
        writeln!(rust, "    pub const {}: u8 = {code};", name.to_uppercase()).unwrap();
        writeln!(views, "  static let {name}: UInt8 = {code}").unwrap();
    }
    rust += "}\n";
    views += "}\n";
    let mut basic = generate_swift(&spec, false, lists);
    // On a swipe both edges name the knee and both offsets are percentages.
    let knee = table["knee_range"].as_u64().unwrap() as usize;
    assert!((ranges.len()..8).contains(&knee));
    writeln!(rust, "pub const KNEE_RANGE: u8 = {knee};").unwrap();
    let mask = 3 | (knee << 2) | (knee << 5);
    writeln!(rust, "pub const KNEE_MASK: u8 = {mask};").unwrap();
    for swift in [&mut basic, &mut views] {
        writeln!(swift, "extension MotionTimeline {{ static let kneeMask: UInt8 = {mask} }}")
            .unwrap();
    }
    (rust, basic, views)
}

fn generate_rust(s: &MotionSpec, lists: bool) -> String {
    let list_cfg = if lists { "all()" } else { "exact_box_transforms" };
    let [m0, m1, m2, m3] = s.magic_bytes;
    let entry_valid = s.entry_infinite | s.entry_paused;
    let prop_valid = s.prop_valid();
    let mut out = String::new();
    writeln!(
        out,
        r#"// Generated from scene/tables/motion.json (LLP 1055 D5, LLP 1063, P11, P15). Do not edit directly.
use alloc::{{string::String, vec::Vec}};

pub mod press_flag {{
    pub const HAS_OPACITY: u32 = {press_has_opacity};
    pub const OPACITY_ABSOLUTE: u32 = {press_opacity_absolute};
    pub const HAS_SCALE: u32 = {press_has_scale};
    pub const HAS_BG: u32 = {press_has_bg};
    pub const UP_SHIFT: u32 = {press_up_shift};
    pub const FOLLOWS_CONTROLS: u32 = {press_follows_controls};
}}

pub mod anim_flag {{
    pub const HAS_ENTER: u32 = {anim_has_enter};
    pub const HAS_EXIT: u32 = {anim_has_exit};
    pub const HAS_START: u32 = {anim_has_start};
}}

/// Whether the scene can carry the EXKA payload.
pub const KEYFRAME_WIRE: bool = cfg!(exact_keyframe_wire);

pub const WIRE_MAGIC: [u8; 4] = [{m0}, {m1}, {m2}, {m3}];
pub const WIRE_VERSION: u8 = {ver};
pub const WIRE_HEADER_BYTES: usize = {header_bytes};
pub const MAX_ANIMS: usize = {max_anims};
pub const MAX_STOPS: usize = {max_stops};
pub const MAX_DIRECTION: u8 = {max_direction};
pub const MAX_FILL_MODE: u8 = {max_fill_mode};

pub const ENTRY_INFINITE: u8 = {entry_infinite};
pub const ENTRY_PAUSED: u8 = {entry_paused};
const EXIT_ADDRESS: u8 = {exit_address_flag};
pub const TIMELINE_VERSION: u8 = {timeline_version};
pub const AXIS_HORIZONTAL: u8 = {axis_horizontal};
pub const AXIS_VIEW: u8 = {axis_view};
pub const AXIS_DRAG: u8 = {axis_drag};
pub const MAX_STEPS: u16 = {max_steps};
/// Reserved consumer IDs keep the view axis independent of any named source on the same node.
pub const VIEW_Y: u32 = {view_y};
pub const VIEW_X: u32 = {view_x};
pub const MAX_LINEAR_STOPS: usize = {max_linear_stops};
const LIST_FLAG: u8 = if cfg!({list_cfg}) {{ {transforms} }} else {{ 0 }};
pub const ENTRY_VALID_MASK: u8 = {entry_valid} | LIST_FLAG;

pub const PROP_OPACITY: u8 = {prop_opacity};
pub const PROP_TRANSLATE: u8 = {prop_translate};
pub const PROP_SCALE: u8 = {prop_scale};
pub const PROP_ROTATE: u8 = {prop_rotate};
pub const PROP_BACKGROUND: u8 = {prop_background};
/// Follows `PROP_SCALE` when the height has a factor of its own.
pub const PROP_SCALE_Y: u8 = {prop_scale_y};
pub const PROP_VALID_MASK: u8 = {prop_valid};

#[derive(Clone, Debug, PartialEq)]
pub enum WireEasing {{
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    CubicBezier {{ x1: f32, y1: f32, x2: f32, y2: f32 }},
    /// Piecewise-linear `linear(...)` stops `(input, output)` with inputs sorted in `0..=1`.
    PiecewiseLinear(Vec<(f32, f32)>),
    Steps {{ count: u16, position: u8 }},
}}

#[derive(Clone, Debug, PartialEq)]
pub struct WireStop {{
    pub offset: f32,
    pub easing: Option<WireEasing>,
    pub opacity: Option<f32>,
    pub translate: Option<[f32; 4]>,
    /// Factors for the width and the height.
    pub scale: Option<[f32; 2]>,
    pub rotate: Option<f32>,
    pub background: Option<[u32; 2]>,
}}

#[derive(Clone, Debug, PartialEq)]
pub struct WireAnim {{
    pub name: String,
    pub duration_ms: f32,
    pub delay_ms: f32,
    pub iterations: f32,
    pub infinite: bool,
    pub paused: bool,
    pub direction: u8,
    pub fill_mode: u8,
    pub easing: WireEasing,
    #[cfg({list_cfg})]
    pub transforms: Vec<[f32; 7]>,
    #[cfg({list_cfg})]
    pub transform_stops: u32,
    pub stops: Vec<WireStop>,
}}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WireTimeline {{
    pub source: u32,
    pub consumer: u32,
    pub horizontal: bool,
    /// The source is the node's own translation under a gesture, not a scroll offset.
    pub drag: bool,
    #[cfg(exact_view_timelines)]
    pub view: Option<WireViewSource>,
    /// Low two bits select percentages. The next two triples name the ranges.
    pub percent_mask: u8,
    pub range: [f32; 2],
    pub scope: Vec<u32>,
}}

#[derive(Clone, Debug, PartialEq)]
pub struct WireViewSource {{
    pub name: u32,
    pub horizontal: bool,
    pub percent_mask: u8,
    pub inset: [f32; 2],
}}

impl WireTimeline {{
    fn view(&self) -> Option<&WireViewSource> {{
        #[cfg(exact_view_timelines)]
        {{ self.view.as_ref() }}
        #[cfg(not(exact_view_timelines))]
        {{ None }}
    }}

    fn validate(&self) -> Result<(), &'static str> {{
        if (self.percent_mask != KNEE_MASK && ((self.percent_mask >> 2 & 7) >= {range_count} || self.percent_mask >> 5 >= {range_count}))
            || self.view().is_some_and(|v| v.name == 0 || v.percent_mask > 3 || !v.inset.iter().all(|x| x.is_finite()))
            || !self.range.iter().all(|x| x.is_finite())
            || (self.view().is_none() && self.source == 0 && self.consumer == 0 && self.scope.is_empty())
            || (self.scope.len() > 1 && self.scope.contains(&0))
        {{
            return Err("invalid animation timeline");
        }}
        Ok(())
    }}
}}

fn validate_easing(e: &WireEasing) -> Result<(), &'static str> {{
    match e {{
        WireEasing::CubicBezier {{ x1, y1, x2, y2 }} => {{
            if !x1.is_finite() || !y1.is_finite() || !x2.is_finite() || !y2.is_finite() {{
                return Err("non-finite cubic-bezier control point");
            }}
            if !(0.0..=1.0).contains(x1) || !(0.0..=1.0).contains(x2) {{
                return Err("cubic-bezier x control point outside 0..=1");
            }}
        }}
        WireEasing::Steps {{ count, position }} => {{
            if !(1..=MAX_STEPS).contains(count) || *position > 3 || (*count == 1 && *position == 2) {{
                return Err("invalid step count or position");
            }}
        }}
        WireEasing::PiecewiseLinear(stops) => {{
            if !(2..=MAX_LINEAR_STOPS).contains(&stops.len()) {{
                return Err("invalid piecewise-linear stop count");
            }}
            let mut prev = 0.0f32;
            for &(input, output) in stops {{
                if !input.is_finite() || !output.is_finite() || !(0.0..=1.0).contains(&input) || input < prev {{
                    return Err("invalid piecewise-linear stop");
                }}
                prev = input;
            }}
        }}
        _ => {{}}
    }}
    Ok(())
}}

fn validate_anim(a: &WireAnim) -> Result<(), &'static str> {{
    if u16::try_from(a.name.len()).is_err() {{
        return Err("animation name too long");
    }}
    if !a.duration_ms.is_finite() || a.duration_ms < 0.0 {{
        return Err("invalid animation duration");
    }}
    if !a.delay_ms.is_finite() {{
        return Err("non-finite animation delay");
    }}
    if !a.iterations.is_finite() || a.iterations < 0.0 {{
        return Err("invalid animation iterations");
    }}
    if a.direction > MAX_DIRECTION {{
        return Err("invalid animation direction");
    }}
    if a.fill_mode > MAX_FILL_MODE {{
        return Err("invalid animation fill mode");
    }}
    #[cfg({list_cfg})]
    if a.transform_stops.checked_shr(a.stops.len() as u32).unwrap_or(0) != 0
        || (a.transform_stops == 0) != a.transforms.is_empty()
    {{
        return Err("invalid transform stops");
    }}
    #[cfg({list_cfg})]
    if !a.transforms.is_empty() && (a.transforms.len() > {max_samples}
        || a.transforms[0][0] != 0. || a.transforms.last().unwrap()[0] != 1.
        || a.transforms.iter().flatten().any(|v| !v.is_finite())
        || a.transforms.windows(2).any(|pair| pair[0][0] >= pair[1][0])) {{
        return Err("invalid transform samples");
    }}
    validate_easing(&a.easing)?;
    if a.stops.len() > MAX_STOPS {{
        return Err("too many keyframe stops");
    }}
    let mut prev_offset = 0.0f32;
    for stop in &a.stops {{
        if !stop.offset.is_finite() || !(0.0..=1.0).contains(&stop.offset) {{
            return Err("invalid keyframe stop offset");
        }}
        if stop.offset < prev_offset {{
            return Err("keyframe stops are not monotonically ordered");
        }}
        prev_offset = stop.offset;
        if let Some(ref e) = stop.easing {{
            validate_easing(e)?;
        }}
        if let Some(op) = stop.opacity {{
            if !op.is_finite() || !(0.0..=1.0).contains(&op) {{
                return Err("invalid keyframe opacity");
            }}
        }}
        if let Some(tr) = stop.translate {{
            if !tr.iter().all(|v| v.is_finite()) {{
                return Err("non-finite keyframe translate");
            }}
        }}
        if let Some(sc) = stop.scale {{
            if !sc.iter().all(|v| v.is_finite()) {{
                return Err("non-finite keyframe scale");
            }}
        }}
        if let Some(rot) = stop.rotate {{
            if !rot.is_finite() {{
                return Err("non-finite keyframe rotate");
            }}
        }}
    }}
    Ok(())
}}

fn push_f32(out: &mut Vec<u8>, v: f32) {{
    out.extend_from_slice(&v.to_le_bytes());
}}

fn push_u32(out: &mut Vec<u8>, v: u32) {{
    out.extend_from_slice(&v.to_le_bytes());
}}

fn push_easing(out: &mut Vec<u8>, e: &WireEasing) {{
    match e {{
        WireEasing::Steps {{ count, position }} => {{
            out.push(7);
            out.extend_from_slice(&count.to_le_bytes());
            out.push(*position);
        }}
        WireEasing::Linear => out.push(0),
        WireEasing::Ease => out.push(1),
        WireEasing::EaseIn => out.push(2),
        WireEasing::EaseOut => out.push(3),
        WireEasing::EaseInOut => out.push(4),
        WireEasing::CubicBezier {{ x1, y1, x2, y2 }} => {{
            out.push(5);
            push_f32(out, *x1);
            push_f32(out, *y1);
            push_f32(out, *x2);
            push_f32(out, *y2);
        }}
        WireEasing::PiecewiseLinear(stops) => {{
            out.push(6);
            out.push(stops.len() as u8);
            for &(input, output) in stops {{
                push_f32(out, input);
                push_f32(out, output);
            }}
        }}
    }}
}}

fn push_anim(out: &mut Vec<u8>, a: &WireAnim) -> Result<(), &'static str> {{
    validate_anim(a)?;
    let name = a.name.as_bytes();
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(name);
    push_f32(out, a.duration_ms);
    push_f32(out, a.delay_ms);
    push_f32(out, if a.infinite {{ 0.0 }} else {{ a.iterations }});
    out.push(a.direction);
    out.push(a.fill_mode);
    let flags = (if a.infinite {{ ENTRY_INFINITE }} else {{ 0 }})
        | (if a.paused {{ ENTRY_PAUSED }} else {{ 0 }});
    #[cfg({list_cfg})]
    let flags = if a.transforms.is_empty() {{ flags }} else {{ flags | LIST_FLAG }};
    out.push(flags);
    push_easing(out, &a.easing);
    #[cfg({list_cfg})]
    if !a.transforms.is_empty() {{
        push_u32(out, a.transform_stops);
        out.push(a.transforms.len() as u8);
        for v in a.transforms.iter().flatten() {{ push_f32(out, *v); }}
    }}
    out.push(a.stops.len() as u8);
    for stop in &a.stops {{
        push_f32(out, stop.offset);
        match &stop.easing {{
            None => out.push(0),
            Some(e) => {{
                out.push(1);
                push_easing(out, e);
            }}
        }}
        let mut mask = 0u8;
        if stop.opacity.is_some() {{
            mask |= PROP_OPACITY;
        }}
        if stop.translate.is_some() {{
            mask |= PROP_TRANSLATE;
        }}
        if let Some([x, y]) = stop.scale {{
            mask |= PROP_SCALE;
            if x != y {{
                mask |= PROP_SCALE_Y;
            }}
        }}
        if stop.rotate.is_some() {{
            mask |= PROP_ROTATE;
        }}
        if stop.background.is_some() {{
            mask |= PROP_BACKGROUND;
        }}
        out.push(mask);
        if let Some(op) = stop.opacity {{
            push_f32(out, op);
        }}
        if let Some([tx, ty, tx_pct, ty_pct]) = stop.translate {{
            push_f32(out, tx);
            push_f32(out, ty);
            push_f32(out, tx_pct);
            push_f32(out, ty_pct);
        }}
        if let Some([x, y]) = stop.scale {{
            push_f32(out, x);
            if x != y {{
                push_f32(out, y);
            }}
        }}
        if let Some(rot) = stop.rotate {{
            push_f32(out, rot);
        }}
        if let Some([light, dark]) = stop.background {{
            push_u32(out, light);
            push_u32(out, dark);
        }}
    }}
    Ok(())
}}

pub fn encode_wire(enter: &[WireAnim], exit: &[WireAnim]) -> Result<Vec<u8>, &'static str> {{
    encode_motion(enter, exit, None)
}}

pub fn encode_motion(enter: &[WireAnim], exit: &[WireAnim], timeline: Option<&WireTimeline>) -> Result<Vec<u8>, &'static str> {{
    encode_addressed(enter, exit, timeline, None)
}}

fn encode_addressed(enter: &[WireAnim], exit: &[WireAnim], timeline: Option<&WireTimeline>, address: Option<&[u8]>) -> Result<Vec<u8>, &'static str> {{
    if enter.len() > MAX_ANIMS || exit.len() > MAX_ANIMS {{
        return Err("too many animations");
    }}
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&WIRE_MAGIC);
    out.push(if timeline.is_some() {{ TIMELINE_VERSION }} else {{ WIRE_VERSION }});
    out.push(enter.len() as u8);
    out.push(exit.len() as u8 | u8::from(address.is_some()) * EXIT_ADDRESS);
    if let Some(t) = timeline {{
        t.validate()?;
        push_u32(&mut out, t.source);
        push_u32(&mut out, t.consumer);
        out.push(u8::from(t.horizontal) * AXIS_HORIZONTAL | u8::from(t.drag) * AXIS_DRAG | u8::from(t.view().is_some()) * AXIS_VIEW);
        out.push(t.percent_mask);
        for edge in t.range {{ push_f32(&mut out, edge); }}
        let count = u16::try_from(t.scope.len()).map_err(|_| "too many timeline names")?;
        out.extend_from_slice(&count.to_le_bytes());
        for &id in &t.scope {{ push_u32(&mut out, id); }}
        if let Some(v) = t.view() {{
            push_u32(&mut out, v.name);
            out.push(u8::from(v.horizontal));
            out.push(v.percent_mask);
            for edge in v.inset {{ push_f32(&mut out, edge); }}
        }}
    }}
    for a in enter {{
        push_anim(&mut out, a)?;
    }}
    for a in exit {{
        push_anim(&mut out, a)?;
    }}
    if let Some(bytes) = address {{
        if exit.is_empty() || bytes.is_empty() {{ return Err("missing exit or address"); }}
        push_u32(&mut out, u32::try_from(bytes.len()).map_err(|_| "exit address too long")?);
        out.extend_from_slice(bytes);
    }}
    Ok(out)
}}

fn encode_base64(bytes: &[u8]) -> String {{
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {{
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {{ u32::from(chunk[1]) }} else {{ 0 }};
        let b2 = if chunk.len() > 2 {{ u32::from(chunk[2]) }} else {{ 0 }};
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {{ TABLE[((n >> 6) & 0x3f) as usize] as char }} else {{ '=' }});
        out.push(if chunk.len() > 2 {{ TABLE[(n & 0x3f) as usize] as char }} else {{ '=' }});
    }}
    out
}}

fn decode_base64(input: &str) -> Result<Vec<u8>, &'static str> {{
    let bytes = input.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {{
        return Err("invalid base64 motion wire length");
    }}
    let val = |b: u8| -> Option<u32> {{
        match b {{
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(b - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }}
    }};
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {{
        let last = idx + 1 == bytes.len() / 4;
        let a = val(chunk[0]).ok_or("invalid base64 char")?;
        let b = val(chunk[1]).ok_or("invalid base64 char")?;
        let c = if chunk[2] == b'=' {{
            if !last || chunk[3] != b'=' {{
                return Err("misplaced base64 padding");
            }}
            None
        }} else {{
            Some(val(chunk[2]).ok_or("invalid base64 char")?)
        }};
        let d = if chunk[3] == b'=' {{
            if !last {{
                return Err("misplaced base64 padding");
            }}
            None
        }} else {{
            Some(val(chunk[3]).ok_or("invalid base64 char")?)
        }};
        let n = (a << 18) | (b << 12) | (c.unwrap_or(0) << 6) | d.unwrap_or(0);
        out.push(((n >> 16) & 0xff) as u8);
        if c.is_some() {{
            out.push(((n >> 8) & 0xff) as u8);
        }}
        if d.is_some() {{
            out.push((n & 0xff) as u8);
        }}
    }}
    Ok(out)
}}

struct WireCursor<'a>(&'a [u8], usize);

impl<'a> WireCursor<'a> {{
    fn take(&mut self, n: usize) -> Result<&'a [u8], &'static str> {{
        let end = self.1.checked_add(n).ok_or("motion wire overflow")?;
        let slice = self.0.get(self.1..end).ok_or("truncated motion wire")?;
        self.1 = end;
        Ok(slice)
    }}
    fn u8(&mut self) -> Result<u8, &'static str> {{
        Ok(self.take(1)?[0])
    }}
    fn u16(&mut self) -> Result<u16, &'static str> {{
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }}
    fn u32(&mut self) -> Result<u32, &'static str> {{
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }}
    fn f32(&mut self) -> Result<f32, &'static str> {{
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }}
    fn easing(&mut self) -> Result<WireEasing, &'static str> {{
        let e = match self.u8()? {{
            0 => WireEasing::Linear,
            1 => WireEasing::Ease,
            2 => WireEasing::EaseIn,
            3 => WireEasing::EaseOut,
            4 => WireEasing::EaseInOut,
            5 => WireEasing::CubicBezier {{
                x1: self.f32()?,
                y1: self.f32()?,
                x2: self.f32()?,
                y2: self.f32()?,
            }},
            6 => {{
                let count = usize::from(self.u8()?);
                if !(2..=MAX_LINEAR_STOPS).contains(&count) {{
                    return Err("invalid piecewise-linear stop count");
                }}
                let mut stops = Vec::with_capacity(count);
                for _ in 0..count {{
                    stops.push((self.f32()?, self.f32()?));
                }}
                WireEasing::PiecewiseLinear(stops)
            }},
            7 => WireEasing::Steps {{ count: self.u16()?, position: self.u8()? }},
            _ => return Err("unknown easing kind"),
        }};
        validate_easing(&e)?;
        Ok(e)
    }}
    fn anim(&mut self) -> Result<WireAnim, &'static str> {{
        let nlen = usize::from(self.u16()?);
        let name = String::from(core::str::from_utf8(self.take(nlen)?).map_err(|_| "invalid animation name utf8")?);
        let duration_ms = self.f32()?;
        let delay_ms = self.f32()?;
        let iterations = self.f32()?;
        let direction = self.u8()?;
        let fill_mode = self.u8()?;
        let flags = self.u8()?;
        if flags & !ENTRY_VALID_MASK != 0 {{
            return Err("unknown animation entry flags");
        }}
        let easing = self.easing()?;
        #[cfg({list_cfg})]
        let transform_stops = if flags & LIST_FLAG != 0 {{ self.u32()? }} else {{ 0 }};
        #[cfg({list_cfg})]
        let mut transforms = Vec::new();
        #[cfg({list_cfg})]
        if flags & LIST_FLAG != 0 {{
            let count = self.u8()?;
            if !(2..={max_samples}).contains(&count) {{ return Err("invalid sample count"); }}
            for _ in 0..count {{
                let mut sample = [0.; 7];
                for v in &mut sample {{ *v = self.f32()?; }}
                transforms.push(sample);
            }}
        }}
        let stop_count = usize::from(self.u8()?);
        if stop_count > MAX_STOPS {{
            return Err("too many keyframe stops");
        }}
        let mut stops = Vec::with_capacity(stop_count);
        for _ in 0..stop_count {{
            let offset = self.f32()?;
            let stop_easing = match self.u8()? {{
                0 => None,
                1 => Some(self.easing()?),
                _ => return Err("invalid stop easing flag"),
            }};
            let mask = self.u8()?;
            if mask & !PROP_VALID_MASK != 0 {{
                return Err("unknown keyframe property mask");
            }}
            let opacity = if mask & PROP_OPACITY != 0 {{ Some(self.f32()?) }} else {{ None }};
            let translate = if mask & PROP_TRANSLATE != 0 {{
                Some([self.f32()?, self.f32()?, self.f32()?, self.f32()?])
            }} else {{
                None
            }};
            let scale = match (mask & PROP_SCALE != 0, mask & PROP_SCALE_Y != 0) {{
                (true, false) => Some([self.f32()?; 2]),
                (true, true) => Some([self.f32()?, self.f32()?]),
                (false, false) => None,
                (false, true) => return Err("second keyframe scale without a first"),
            }};
            let rotate = if mask & PROP_ROTATE != 0 {{ Some(self.f32()?) }} else {{ None }};
            let background = if mask & PROP_BACKGROUND != 0 {{
                Some([self.u32()?, self.u32()?])
            }} else {{
                None
            }};
            stops.push(WireStop {{
                offset,
                easing: stop_easing,
                opacity,
                translate,
                scale,
                rotate,
                background,
            }});
        }}
        let anim = WireAnim {{
            name,
            duration_ms,
            delay_ms,
            iterations,
            infinite: (flags & ENTRY_INFINITE) != 0,
            #[cfg({list_cfg})]
            transforms,
            #[cfg({list_cfg})]
            transform_stops,
            paused: (flags & ENTRY_PAUSED) != 0,
            direction,
            fill_mode,
            easing,
            stops,
        }};
        validate_anim(&anim)?;
        Ok(anim)
    }}
}}

pub fn encode_base64_wire(enter: &[WireAnim], exit: &[WireAnim]) -> Result<String, &'static str> {{
    Ok(encode_base64(&encode_wire(enter, exit)?))
}}

pub fn encode_base64_motion(enter: &[WireAnim], exit: &[WireAnim], timeline: Option<&WireTimeline>) -> Result<String, &'static str> {{
    Ok(encode_base64(&encode_motion(enter, exit, timeline)?))
}}

pub fn encode_base64_addressed(enter: &[WireAnim], exit: &[WireAnim], timeline: Option<&WireTimeline>, address: Option<&[u8]>) -> Result<String, &'static str> {{
    Ok(encode_base64(&encode_addressed(enter, exit, timeline, address)?))
}}

pub struct WireMotion {{
    pub exit_address: Option<Vec<u8>>,
    pub enter: Vec<WireAnim>,
    pub exit: Vec<WireAnim>,
    pub timeline: Option<WireTimeline>,
}}

pub fn decode_wire(bytes: &[u8]) -> Result<WireMotion, &'static str> {{
    if bytes.len() < WIRE_HEADER_BYTES {{
        return Err("truncated motion header");
    }}
    let mut c = WireCursor(bytes, 0);
    if c.take(4)? != WIRE_MAGIC {{
        return Err("invalid motion magic");
    }}
    let version = c.u8()?;
    if version != WIRE_VERSION && version != TIMELINE_VERSION {{
        return Err("unsupported motion version");
    }}
    let enter_count = usize::from(c.u8()?);
    let exits = c.u8()?;
    let exit_count = usize::from(exits & !EXIT_ADDRESS);
    if enter_count > MAX_ANIMS || exit_count > MAX_ANIMS {{
        return Err("too many animations");
    }}
    let timeline = if version == TIMELINE_VERSION {{
        let source = c.u32()?;
        let consumer = c.u32()?;
        let axis = c.u8()?;
        let view_bit = if cfg!(exact_view_timelines) {{ AXIS_VIEW }} else {{ 0 }};
        if axis & !(AXIS_HORIZONTAL | AXIS_DRAG | view_bit) != 0 {{
            return Err("invalid timeline axis");
        }}
        let (horizontal, drag) = (axis & AXIS_HORIZONTAL != 0, axis & AXIS_DRAG != 0);
        let percent_mask = c.u8()?;
        let range = [c.f32()?, c.f32()?];
        let count = usize::from(c.u16()?);
        let scope = (0..count).map(|_| c.u32()).collect::<Result<Vec<_>, _>>()?;
        #[cfg(exact_view_timelines)]
        let view = if axis & AXIS_VIEW != 0 {{
            let name = c.u32()?;
            let horizontal = match c.u8()? {{
                0 => false,
                1 => true,
                _ => return Err("invalid view axis"),
            }};
            Some(WireViewSource {{ name, horizontal, percent_mask: c.u8()?, inset: [c.f32()?, c.f32()?] }})
        }} else {{ None }};
        let timeline = WireTimeline {{
            #[cfg(exact_view_timelines)]
            view,
            source, consumer, horizontal, drag, percent_mask, range, scope,
        }};
        timeline.validate()?;
        Some(timeline)
    }} else {{ None }};
    let mut enter = Vec::with_capacity(enter_count);
    for _ in 0..enter_count {{
        enter.push(c.anim()?);
    }}
    let mut exit = Vec::with_capacity(exit_count);
    for _ in 0..exit_count {{
        exit.push(c.anim()?);
    }}
    let exit_address = if exits & EXIT_ADDRESS != 0 {{
        let len = c.u32()? as usize;
        if exit.is_empty() || len == 0 {{ return Err("missing exit or address"); }}
        Some(c.take(len)?.to_vec())
    }} else {{ None }};
    if c.1 != bytes.len() {{
        return Err("trailing bytes in motion wire");
    }}
    Ok(WireMotion {{ enter, exit, timeline, exit_address }})
}}

/// Whether the row names a timeline, read from its header alone.
pub fn names_timeline(wire: &str) -> bool {{
    let header = wire.get(..8).and_then(|text| decode_base64(text).ok());
    header.is_some_and(|bytes| bytes.get(4) == Some(&TIMELINE_VERSION))
}}

pub fn decode_base64_wire(wire: &str) -> Result<WireMotion, &'static str> {{
    decode_wire(&decode_base64(wire)?)
}}"#,
        ver = s.version,
        header_bytes = s.header_bytes,
        max_anims = s.max_anims,
        max_stops = s.max_stops,
        max_direction = s.max_direction,
        max_fill_mode = s.max_fill_mode,
        press_has_opacity = s.press_has_opacity,
        press_opacity_absolute = s.press_opacity_absolute,
        press_has_scale = s.press_has_scale,
        press_has_bg = s.press_has_bg,
        press_up_shift = s.press_up_shift,
        press_follows_controls = s.press_follows_controls,
        anim_has_enter = s.anim_has_enter,
        anim_has_exit = s.anim_has_exit,
        anim_has_start = s.anim_has_start,
        entry_infinite = s.entry_infinite,
        transforms = s.transforms,
        max_samples = s.max_samples,
        entry_paused = s.entry_paused,
        exit_address_flag = s.exit_address_flag,
        timeline_version = s.timeline_version,
        axis_horizontal = s.axis_horizontal,
        axis_drag = s.axis_drag,
        axis_view = s.axis_view,
        range_count = s.range_count,
        view_x = s.view_x,
        view_y = s.view_y,
        max_linear_stops = s.max_linear_stops,
        max_steps = s.max_steps,
        entry_valid = entry_valid,
        prop_opacity = s.prop_opacity,
        prop_translate = s.prop_translate,
        prop_scale = s.prop_scale,
        prop_rotate = s.prop_rotate,
        prop_background = s.prop_background,
        prop_scale_y = s.prop_scale_y,
        prop_valid = prop_valid,
    )
    .unwrap();
    out
}

fn generate_swift(s: &MotionSpec, views: bool, lists: bool) -> String {
    let stub = if lists {
        ""
    } else {
        r#"
struct MotionList: Equatable {
  init() {}
  init<T>(_ row: T, centre: CGPoint = .zero) {}
  init(samples: [[Float]], progress: Double) {}
  init(sample: [Float]) {}
  var active: Bool { false }
  func applying<T>(to base: T, replacing list: MotionList) -> T { base }
}
"#
    };
    let (field, read, arg) = if lists {
        (
            "let transforms: [[Float]]\n  let transformStops: UInt32",
            format!(
                r#"
      var transformStops: UInt32 = 0
      var transforms: [[Float]] = []
      if flags & {} != 0 {{
        guard let mask = u32(), mask != 0,
          let count = u8(), count >= 2, count <= {} else {{ return nil }}
        transformStops = mask
        for _ in 0..<count {{
          var sample: [Float] = []
          for _ in 0..<7 {{
            guard let v = f32(), v.isFinite else {{ return nil }}
            sample.append(v)
          }}
          guard sample[0] > (transforms.last?[0] ?? -1) else {{ return nil }}
          transforms.append(sample)
        }}
        guard transforms.first?[0] == 0, transforms.last?[0] == 1 else {{ return nil }}
      }}"#,
                s.transforms, s.max_samples
            ),
            "transforms: transforms, transformStops: transformStops,",
        )
    } else {
        ("var transforms: [[Float]] { [] }\n  var transformStops: UInt32 { 0 }", String::new(), "")
    };
    let (view_field, view_argument, decode_view) = if views {
        (
            "let view: MotionViewSource?",
            "view: view, ",
            r#"      var view: MotionViewSource?
      if axis & axisView != 0 {
        guard let name = cursor.u32(), name != 0, let x = cursor.u8(), x <= 1,
          let units = cursor.u8(), units <= 3, let a = cursor.f32(), a.isFinite,
          let b = cursor.f32(), b.isFinite else { return nil }
        view = MotionViewSource(name: name, horizontal: x == 1, percentMask: units, start: a, end: b)
      }
"#,
        )
    } else {
        ("var view: MotionViewSource? { nil }", "", "")
    };
    let [m0, m1, m2, m3] = s.magic_bytes;
    let entry_valid = s.entry_infinite | s.entry_paused | if lists { s.transforms } else { 0 };
    let prop_valid = s.prop_valid();
    let mut out = String::new();
    writeln!(
        out,
        r#"// Generated from scene/tables/motion.json (LLP 1055 D5, LLP 1063, P11, P15). Do not edit directly.
import Foundation

enum MotionPressFlag {{
  static let hasOpacity: UInt32 = {press_has_opacity}
  static let opacityAbsolute: UInt32 = {press_opacity_absolute}
  static let hasScale: UInt32 = {press_has_scale}
  static let hasBg: UInt32 = {press_has_bg}
  static let upShift: UInt32 = {press_up_shift}
  static let followsControls: UInt32 = {press_follows_controls}
}}

enum MotionAnimFlag {{
  static let hasEnter: UInt32 = {anim_has_enter}
  static let hasExit: UInt32 = {anim_has_exit}
  static let hasStart: UInt32 = {anim_has_start}
}}

enum MotionEasingSpec: Equatable {{
  case linear
  case ease
  case easeIn
  case easeOut
  case easeInOut
  case cubicBezier(Float, Float, Float, Float)
  case piecewiseLinear([MotionLinearStop])
  case steps(Int, UInt8)
}}

struct MotionLinearStop: Equatable {{
  let input: Float
  let output: Float
}}

struct MotionStopSpec: Equatable {{
  let offset: Float
  let easing: MotionEasingSpec?
  let opacity: Float?
  let translate: (Float, Float, Float, Float)?
  /// Factors for the width and the height.
  let scale: SIMD2<Float>?
  let rotate: Float?
  let background: (UInt32, UInt32)?

  static func == (lhs: MotionStopSpec, rhs: MotionStopSpec) -> Bool {{
    lhs.offset == rhs.offset
      && lhs.easing == rhs.easing
      && lhs.opacity == rhs.opacity
      && lhs.translate?.0 == rhs.translate?.0
      && lhs.translate?.1 == rhs.translate?.1
      && lhs.translate?.2 == rhs.translate?.2
      && lhs.translate?.3 == rhs.translate?.3
      && lhs.scale == rhs.scale
      && lhs.rotate == rhs.rotate
      && lhs.background?.0 == rhs.background?.0
      && lhs.background?.1 == rhs.background?.1
  }}
}}

{stub}
struct MotionAnimSpec: Equatable {{
  let name: String
  let durationMs: Float
  let delayMs: Float
  let iterations: Float
  let infinite: Bool
  let paused: Bool
  let direction: UInt8
  let fillMode: UInt8
  let easing: MotionEasingSpec
  {field}
  var stops: [MotionStopSpec]
}}

struct MotionViewSource {{
  let name: UInt32
  let horizontal: Bool
  let percentMask: UInt8
  let start, end: Float
}}

struct MotionTimeline {{
  {view_field}
  let source, consumer: UInt32
  let horizontal, drag: Bool
  let percentMask: UInt8
  let start, end: Float
  let scope: [UInt32]
}}

enum MotionWire {{
  static let magic: [UInt8] = [{m0}, {m1}, {m2}, {m3}]
  static let version: UInt8 = {ver}
  static let headerBytes: Int = {header_bytes}
  static let maxAnims: Int = {max_anims}
  static let maxStops: Int = {max_stops}
  static let maxDirection: UInt8 = {max_direction}
  static let maxFillMode: UInt8 = {max_fill_mode}
  static let entryInfinite: UInt8 = {entry_infinite}
  static let entryPaused: UInt8 = {entry_paused}
  static let exitAddressFlag: UInt8 = {exit_address_flag}
  static let timelineVersion: UInt8 = {timeline_version}
  static let axisHorizontal: UInt8 = {axis_horizontal}
  static let axisView: UInt8 = {axis_view}
  static let axisDrag: UInt8 = {axis_drag}
  static let viewY: UInt32 = {view_y}
  static let viewX: UInt32 = {view_x}
  static let entryValidMask: UInt8 = {entry_valid}
  static let propOpacity: UInt8 = {prop_opacity}
  static let propTranslate: UInt8 = {prop_translate}
  static let propScale: UInt8 = {prop_scale}
  static let propRotate: UInt8 = {prop_rotate}
  static let propBackground: UInt8 = {prop_background}
  static let propScaleY: UInt8 = {prop_scale_y}
  static let propValidMask: UInt8 = {prop_valid}

  private struct Cursor {{
    let bytes: [UInt8]
    var pos: Int = 0

    mutating func take(_ n: Int) -> ArraySlice<UInt8>? {{
      guard n >= 0, n <= bytes.count - pos else {{ return nil }}
      let slice = bytes[pos..<(pos + n)]
      pos += n
      return slice
    }}

    mutating func u8() -> UInt8? {{
      guard let s = take(1) else {{ return nil }}
      return s[s.startIndex]
    }}

    mutating func u16() -> UInt16? {{
      guard let s = take(2) else {{ return nil }}
      let i = s.startIndex
      return UInt16(s[i]) | (UInt16(s[i + 1]) << 8)
    }}

    mutating func u32() -> UInt32? {{
      guard let s = take(4) else {{ return nil }}
      let i = s.startIndex
      return UInt32(s[i])
        | (UInt32(s[i + 1]) << 8)
        | (UInt32(s[i + 2]) << 16)
        | (UInt32(s[i + 3]) << 24)
    }}

    mutating func f32() -> Float? {{
      u32().map {{ Float(bitPattern: $0) }}
    }}

    mutating func easing() -> MotionEasingSpec? {{
      guard let kind = u8() else {{ return nil }}
      switch kind {{
      case 0: return .linear
      case 1: return .ease
      case 2: return .easeIn
      case 3: return .easeOut
      case 4: return .easeInOut
      case 5:
        guard let x1 = f32(), let y1 = f32(), let x2 = f32(), let y2 = f32(),
          x1.isFinite, y1.isFinite, x2.isFinite, y2.isFinite,
          x1 >= 0, x1 <= 1, x2 >= 0, x2 <= 1
        else {{ return nil }}
        return .cubicBezier(x1, y1, x2, y2)
      case 6:
        guard let count = u8(), count >= 2, count <= {max_linear_stops} else {{ return nil }}
        var stops: [MotionLinearStop] = []
        stops.reserveCapacity(Int(count))
        var prev: Float = 0
        for _ in 0..<Int(count) {{
          guard let inp = f32(), let outp = f32(), inp.isFinite, outp.isFinite,
            inp >= 0, inp <= 1, inp >= prev
          else {{ return nil }}
          prev = inp
          stops.append(MotionLinearStop(input: inp, output: outp))
        }}
        return .piecewiseLinear(stops)
      case 7:
        guard let count = u16(), count >= 1, count <= {max_steps},
          let position = u8(), position < 4, count > 1 || position != 2
        else {{ return nil }}
        return .steps(Int(count), position)
      default: return nil
      }}
    }}

    mutating func anim() -> MotionAnimSpec? {{
      guard let nlen = u16(), let nameBytes = take(Int(nlen)),
        let name = String(bytes: nameBytes, encoding: .utf8),
        let durationMs = f32(), durationMs.isFinite, durationMs >= 0,
        let delayMs = f32(), delayMs.isFinite,
        let iterations = f32(), iterations.isFinite, iterations >= 0,
        let direction = u8(), direction <= MotionWire.maxDirection,
        let fillMode = u8(), fillMode <= MotionWire.maxFillMode,
        let flags = u8(), (flags & ~MotionWire.entryValidMask) == 0,
        let easing = easing()
      else {{ return nil }}
      {read}
      guard let stopCount = u8(), Int(stopCount) <= MotionWire.maxStops else {{ return nil }}
      var stops: [MotionStopSpec] = []
      stops.reserveCapacity(Int(stopCount))
      var prevOffset: Float = 0
      for _ in 0..<Int(stopCount) {{
        guard let offset = f32(), offset.isFinite, offset >= 0, offset <= 1, offset >= prevOffset,
          let hasEasing = u8()
        else {{ return nil }}
        prevOffset = offset
        let stopEasing: MotionEasingSpec?
        if hasEasing == 0 {{
          stopEasing = nil
        }} else if hasEasing == 1 {{
          guard let e = self.easing() else {{ return nil }}
          stopEasing = e
        }} else {{
          return nil
        }}
        guard let mask = u8(), (mask & ~MotionWire.propValidMask) == 0 else {{ return nil }}
        var opacity: Float? = nil
        var translate: (Float, Float, Float, Float)? = nil
        var scale: SIMD2<Float>? = nil
        var rotate: Float? = nil
        var background: (UInt32, UInt32)? = nil
        if mask & MotionWire.propOpacity != 0 {{
          guard let v = f32(), v.isFinite, v >= 0, v <= 1 else {{ return nil }}
          opacity = v
        }}
        if mask & MotionWire.propTranslate != 0 {{
          guard let tx = f32(), let ty = f32(), let txp = f32(), let typ = f32(),
            tx.isFinite, ty.isFinite, txp.isFinite, typ.isFinite
          else {{ return nil }}
          translate = (tx, ty, txp, typ)
        }}
        if mask & MotionWire.propScale != 0 {{
          guard let x = f32(), let y = mask & MotionWire.propScaleY != 0 ? f32() : x,
            x.isFinite, y.isFinite
          else {{ return nil }}
          scale = [x, y]
        }} else if mask & MotionWire.propScaleY != 0 {{
          return nil
        }}
        if mask & MotionWire.propRotate != 0 {{
          guard let v = f32(), v.isFinite else {{ return nil }}
          rotate = v
        }}
        if mask & MotionWire.propBackground != 0 {{
          guard let l = u32(), let d = u32() else {{ return nil }}
          background = (l, d)
        }}
        stops.append(
          MotionStopSpec(
            offset: offset,
            easing: stopEasing,
            opacity: opacity,
            translate: translate,
            scale: scale,
            rotate: rotate,
            background: background
          )
        )
      }}
      {valid_list}
      return MotionAnimSpec(
        name: name,
        durationMs: durationMs,
        delayMs: delayMs,
        iterations: iterations,
        infinite: (flags & MotionWire.entryInfinite) != 0,
        paused: (flags & MotionWire.entryPaused) != 0,
        direction: direction,
        fillMode: fillMode,
        easing: easing,
        {arg}
        stops: stops
      )
    }}
  }}

  static func decode(_ wire: String) -> (enter: [MotionAnimSpec], exit: [MotionAnimSpec], timeline: MotionTimeline?, exitAddress: [UInt8]?)? {{
    guard !wire.isEmpty, let data = Data(base64Encoded: wire) else {{ return nil }}
    return decodeBytes([UInt8](data))
  }}

  static func decodeBytes(_ bytes: [UInt8]) -> (enter: [MotionAnimSpec], exit: [MotionAnimSpec], timeline: MotionTimeline?, exitAddress: [UInt8]?)? {{
    guard bytes.count >= headerBytes else {{ return nil }}
    var cursor = Cursor(bytes: bytes)
    guard let m = cursor.take(4), Array(m) == magic,
      let v = cursor.u8(), v == version || v == timelineVersion,
      let enterCount = cursor.u8(), Int(enterCount) <= maxAnims,
      let exits = cursor.u8(), Int(exits & ~exitAddressFlag) <= maxAnims
    else {{ return nil }}
    let exitCount = exits & ~exitAddressFlag
    var timeline: MotionTimeline?
    if v == timelineVersion {{
      guard let source = cursor.u32(), let consumer = cursor.u32(),
        let axis = cursor.u8(), (axis & ~(axisHorizontal | axisDrag | axisView)) == 0,
        let mask = cursor.u8(),
        mask == MotionTimeline.kneeMask || ((mask >> 2 & 7) < {range_count} && mask >> 5 < {range_count}),
        let start = cursor.f32(), start.isFinite, let end = cursor.f32(), end.isFinite,
        let count = cursor.u16(), source != 0 || consumer != 0 || count > 0 || axis & axisView != 0
      else {{ return nil }}
      var scope: [UInt32] = []
      for _ in 0..<count {{
        guard let id = cursor.u32(), id != 0 || count == 1 else {{ return nil }}
        scope.append(id)
      }}
{decode_view}      timeline = MotionTimeline({view_argument}source: source, consumer: consumer,
        horizontal: axis & axisHorizontal != 0, drag: axis & axisDrag != 0,
        percentMask: mask, start: start, end: end, scope: scope)
    }}
    var enter: [MotionAnimSpec] = []
    enter.reserveCapacity(Int(enterCount))
    for _ in 0..<Int(enterCount) {{
      guard let a = cursor.anim() else {{ return nil }}
      enter.append(a)
    }}
    var exit: [MotionAnimSpec] = []
    exit.reserveCapacity(Int(exitCount))
    for _ in 0..<Int(exitCount) {{
      guard let a = cursor.anim() else {{ return nil }}
      exit.append(a)
    }}
    var address: [UInt8]?
    if exits & exitAddressFlag != 0 {{
      guard !exit.isEmpty, let count = cursor.u32(), count > 0,
        let bytes = cursor.take(Int(count)) else {{ return nil }}
      address = Array(bytes)
    }}
    guard cursor.pos == cursor.bytes.count else {{ return nil }}
    return (enter, exit, timeline, address)
  }}
}}"#,
        ver = s.version,
        header_bytes = s.header_bytes,
        max_anims = s.max_anims,
        max_stops = s.max_stops,
        max_direction = s.max_direction,
        max_fill_mode = s.max_fill_mode,
        press_has_opacity = s.press_has_opacity,
        press_opacity_absolute = s.press_opacity_absolute,
        press_has_scale = s.press_has_scale,
        press_has_bg = s.press_has_bg,
        press_up_shift = s.press_up_shift,
        press_follows_controls = s.press_follows_controls,
        anim_has_enter = s.anim_has_enter,
        anim_has_exit = s.anim_has_exit,
        anim_has_start = s.anim_has_start,
        entry_infinite = s.entry_infinite,
        entry_paused = s.entry_paused,
        exit_address_flag = s.exit_address_flag,
        timeline_version = s.timeline_version,
        axis_horizontal = s.axis_horizontal,
        axis_drag = s.axis_drag,
        axis_view = if views { s.axis_view } else { 0 },
        range_count = s.range_count,
        view_x = s.view_x,
        view_y = s.view_y,
        max_linear_stops = s.max_linear_stops,
        max_steps = s.max_steps,
        entry_valid = entry_valid,
        prop_opacity = s.prop_opacity,
        prop_translate = s.prop_translate,
        prop_scale = s.prop_scale,
        prop_rotate = s.prop_rotate,
        prop_background = s.prop_background,
        prop_scale_y = s.prop_scale_y,
        prop_valid = prop_valid,
        valid_list = if lists { "guard transformStops >> stops.count == 0 else { return nil }" } else { "" },
    )
    .unwrap();
    out
}
