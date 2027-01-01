#![allow(dead_code)]

pub fn glb(json: &str, mut bin: Vec<u8>) -> Vec<u8> {
    let mut json = json.as_bytes().to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let mut bytes = b"glTF".to_vec();
    bytes.extend(2u32.to_le_bytes());
    bytes.extend((28u32 + json.len() as u32 + bin.len() as u32).to_le_bytes());
    bytes.extend((json.len() as u32).to_le_bytes());
    bytes.extend(b"JSON");
    bytes.extend(json);
    bytes.extend((bin.len() as u32).to_le_bytes());
    bytes.extend(b"BIN\0");
    bytes.extend(bin);
    bytes
}

pub fn triangle(extra: &str, node: &str) -> Vec<u8> {
    let mut bin = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for f in p {
            bin.extend(f.to_le_bytes());
        }
    }
    for _ in 0..3 {
        for f in [0.0f32, 0.0, 1.0] {
            bin.extend(f.to_le_bytes());
        }
    }
    bin.extend([255; 12]);
    for i in 0u16..3 {
        bin.extend(i.to_le_bytes());
    }
    glb(
        &format!(
            r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":90}}],
        "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},
        {{"buffer":0,"byteOffset":36,"byteLength":36}},
        {{"buffer":0,"byteOffset":72,"byteLength":12}},
        {{"buffer":0,"byteOffset":84,"byteLength":6}}],
        "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},
        {{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"}},
        {{"bufferView":2,"componentType":5121,"normalized":true,"count":3,"type":"VEC4"}},
        {{"bufferView":3,"componentType":5123,"count":3,"type":"SCALAR"}}],
        "meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"COLOR_0":2}},"indices":3,"material":0}}]}}],
        "materials":[{{}}],"nodes":[{{"mesh":0{node}}}],"scenes":[{{"nodes":[0]}}],"scene":0{extra}}}"#
        ),
        bin,
    )
}

pub fn split(bytes: &[u8]) -> (String, Vec<u8>) {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    (
        String::from_utf8(bytes[20..20 + n].to_vec()).unwrap(),
        bytes[28 + n..].to_vec(),
    )
}

pub fn float_colours() -> Vec<u8> {
    let (json, bin) = split(&triangle("", ""));
    let json = json
        .replace("\"byteLength\":90", "\"byteLength\":114")
        .replace("\"byteLength\":12", "\"byteLength\":36")
        .replace("\"byteOffset\":84", "\"byteOffset\":108")
        .replace(
            "\"componentType\":5121,\"normalized\":true,\"count\":3,\"type\":\"VEC4\"",
            "\"componentType\":5126,\"count\":3,\"type\":\"VEC3\"",
        );
    let mut out = bin[..72].to_vec();
    for _ in 0..3 {
        for c in [-0.25f32, 1.5, 0.5] {
            out.extend(c.to_le_bytes());
        }
    }
    out.extend(&bin[84..90]);
    glb(&json, out)
}

pub fn changed_json(from: &str, to: &str) -> Vec<u8> {
    let (json, bin) = split(&triangle("", ""));
    assert!(json.contains(from));
    glb(&json.replace(from, to), bin)
}

pub fn textured(uri: &str, coordinates: bool) -> Vec<u8> {
    let extra = format!(r#", "images":[{{"uri":"{uri}"}}],"textures":[{{"source":0}}]"#);
    let (json, mut bin) = split(&triangle(&extra, ""));
    let mut json = json.replace(
        "\"materials\":[{}]",
        r#""materials":[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]"#,
    );
    if coordinates {
        json = json.replace("\"byteLength\":90", "\"byteLength\":116")
            .replace("\"byteLength\":6}]", "\"byteLength\":6},{\"buffer\":0,\"byteOffset\":92,\"byteLength\":24}]")
            .replace("\"type\":\"SCALAR\"}]", "\"type\":\"SCALAR\"},{\"bufferView\":4,\"componentType\":5126,\"count\":3,\"type\":\"VEC2\"}]")
            .replace("\"COLOR_0\":2", "\"COLOR_0\":2,\"TEXCOORD_0\":4");
        for uv in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
            bin.extend(uv.to_le_bytes());
        }
    }
    glb(&json, bin)
}

pub fn hostile() -> Vec<(&'static str, Vec<u8>)> {
    let mut truncated = triangle("", "");
    truncated.pop();
    let (json, mut bin) = split(&triangle("", ""));
    bin[84..86].copy_from_slice(&3u16.to_le_bytes());
    let mut cases = vec![
        ("truncated chunk", truncated),
        ("index past vertices", glb(&json, bin)),
        ("count lies", changed_json("\"count\":3", "\"count\":4")),
        (
            "count exceeds address space",
            changed_json("\"count\":3", "\"count\":4294967295"),
        ),
        (
            "accessor past view",
            changed_json("\"bufferView\":0", "\"bufferView\":0,\"byteOffset\":4"),
        ),
        (
            "buffer view past chunk",
            changed_json("\"byteOffset\":84", "\"byteOffset\":4294967295"),
        ),
        (
            "required extension",
            triangle(",\"extensionsRequired\":[\"required_test\"]", ""),
        ),
        ("cycle", triangle("", ",\"children\":[0]")),
        ("zero scale", triangle("", ",\"scale\":[0,1,1]")),
        ("non-unit rotation", triangle("", ",\"rotation\":[0,0,0,0]")),
        ("duplicate field", triangle(",\"scene\":0", "")),
        (
            "joint past unsupported skeleton",
            triangle(",\"skins\":[{\"joints\":[99]}]", ",\"skin\":0"),
        ),
        (
            "weights without a supported skin",
            changed_json("\"COLOR_0\":2", "\"COLOR_0\":2,\"WEIGHTS_0\":2"),
        ),
        (
            "material past table",
            changed_json("\"material\":0", "\"material\":1"),
        ),
        (
            "picture past table",
            changed_json(
                "\"materials\":[{}]",
                "\"materials\":[{\"normalTexture\":{\"index\":0}}]",
            ),
        ),
    ];
    cases.extend(unsupported_filters());
    cases
}

pub fn unsupported_filters() -> Vec<(&'static str, Vec<u8>)> {
    let (json, bin) = split(&textured("paint.png", true));
    [
        ("nearest magnification", 9728, 9987),
        ("no mips", 9729, 9729),
        ("nearest mip", 9729, 9985),
    ]
    .into_iter()
    .map(|(name, mag, min)| {
        let json = json
            .replace("\"source\":0", "\"source\":0,\"sampler\":0")
            .replace(
                "\"textures\":",
                &format!(
                    "\"samplers\":[{{\"magFilter\":{mag},\"minFilter\":{min}}}],\"textures\":"
                ),
            );
        (name, glb(&json, bin.clone()))
    })
    .collect()
}

pub fn verdicts() -> u64 {
    let mut bytes = Vec::new();
    for (name, input) in hostile() {
        bytes.extend(name.as_bytes());
        let e = exact_game_asset_bake::gltf::bake(&input, "triangle.glb")
            .err()
            .expect("hostile input refused");
        bytes.extend(e.id.as_bytes());
    }
    for input in [triangle("", ""), float_colours()] {
        let b = exact_game_asset_bake::gltf::bake(&input, "triangle.glb").unwrap();
        bytes.extend(b.record);
    }
    exact_game_core::data::fnv1a(&bytes)
}

/// Give the triangle one translation per clip, with lengths in seconds.
pub fn moving_triangle(clips: &[(&str, f32)]) -> Vec<u8> {
    let (json, mut bin) = split(&triangle("", ""));
    let mut views = String::new();
    let mut accessors = String::new();
    let mut animations = Vec::new();
    for (i, (name, seconds)) in clips.iter().enumerate() {
        let input = 4 + i * 2;
        let output = input + 1;
        for (kind, values) in [
            ("SCALAR", &[0., *seconds][..]),
            ("VEC3", &[0., 0., 0., 1., 0., 0.][..]),
        ] {
            let offset = bin.len();
            bin.extend(values.iter().flat_map(|n| n.to_le_bytes()));
            views.push_str(&format!(
                r#",{{"buffer":0,"byteOffset":{offset},"byteLength":{}}}"#,
                bin.len() - offset
            ));
            let view = if kind == "SCALAR" { input } else { output };
            accessors.push_str(&format!(
                r#",{{"bufferView":{view},"componentType":5126,"count":2,"type":"{kind}"}}"#
            ));
        }
        animations.push(format!(r#"{{"name":"{name}","samplers":[{{"input":{input},"output":{output}}}],"channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}]}}"#));
    }
    let json = json
        .replace(
            "\"byteLength\":90",
            &format!("\"byteLength\":{}", bin.len()),
        )
        .replace("\"byteLength\":6}]", &format!("\"byteLength\":6}}{views}]"))
        .replace(
            "\"type\":\"SCALAR\"}]",
            &format!("\"type\":\"SCALAR\"}}{accessors}]"),
        )
        .replace(
            "\"scene\":0",
            &format!("\"scene\":0,\"animations\":[{}]", animations.join(",")),
        );
    glb(&json, bin)
}

pub const THREE: &[(&str, f32)] = &[("Left", 0.5), ("Look up ↑", 1.25), ("Right", 2.)];
