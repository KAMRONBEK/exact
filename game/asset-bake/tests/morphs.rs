//! Morph targets as the bake keeps them, judged against a mesh moved by hand.
use exact_game_asset::animation::AnimatedModel;
use exact_game_asset::morph::MorphModel;
#[cfg(debug_assertions)]
use exact_game_asset::Refused;
use exact_game_asset_bake::gltf;
use exact_game_core::math::Vec3;
use morph::{Face, Target};

use crate::models;
#[path = "models/morph.rs"]
mod morph;

fn floats(bytes: &[u8]) -> Vec3 {
    let f = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    Vec3::new(f(0), f(4), f(8))
}

/// The record's positions and normals at these weights.
fn drawn(m: MorphModel<'_>, weights: &[f32]) -> Vec<[Vec3; 2]> {
    let vertices = m.motion.geometry.vertices().as_chunks::<36>().0;
    (0u32..)
        .zip(vertices)
        .map(|(v, bytes)| {
            let mut out = [floats(bytes), floats(&bytes[12..])];
            for d in m.vertex(v).unwrap().map(|i| m.delta(i).unwrap()) {
                let weight = weights[usize::from(d.weight)];
                let [x, y, z] = d.position;
                out[0] += Vec3::new(x, y, z) * weight;
                let [x, y, z] = d.normal.map(|n| f32::from(n) / 32767.0 * 2.0);
                out[1] += Vec3::new(x, y, z) * weight;
            }
            [out[0], out[1].normalize_or_zero()]
        })
        .collect()
}

fn fault(glb: &[u8]) -> (&'static str, String) {
    let e = gltf::bake_at(glb, "face.glb", 1).err().expect("refused");
    assert!(!e.fix.is_empty() && e.message.contains("face.glb"));
    (e.id, e.message)
}

#[test]
fn dense_and_sparse_targets_move_vertices_as_by_hand() {
    let face = Face::small();
    let record = face.record();
    let m = MorphModel::read(&record).unwrap();
    // The sparse target holds one vertex of three, the dense one all.
    assert_eq!((record[5], m.weight_count(), m.delta_count()), (3, 2, 4));
    for weights in [[0.0; 2], [0.5, 0.0], [0.0, 0.5], [1.0, 0.0], [1.0; 2]] {
        let expected = face.moved(&weights).record();
        assert_eq!(expected[5], 2);
        let expected = AnimatedModel::read(&expected).unwrap();
        let expected = expected.geometry.vertices().as_chunks::<36>().0;
        for (at, by_hand) in drawn(m, &weights).iter().zip(expected) {
            assert!((at[0] - floats(by_hand)).length() < 1e-6, "{weights:?}");
            assert!((at[1] - floats(&by_hand[12..])).length() < 1e-4);
        }
    }
}

/// Without normals each corner has a vertex of its own, and a target has flat
/// normals of its own whatever its NORMAL says.
#[test]
fn targets_of_a_primitive_without_normals_get_flat_ones() {
    let mut face = Face::small();
    // A second triangle shares an edge, so the file's rows are not the vertices.
    face.positions.push(Vec3::new(1.0, 1.0, 0.5));
    face.normals.push(Vec3::Z);
    face.wrist.push(1.0);
    face.indices.extend([2, 1, 3]);
    for target in &mut face.targets {
        target.positions.push(Vec3::new(0.0, 0.5, -0.75));
        target.normals.push(Vec3::ZERO);
    }
    let record = |face: &Face| {
        let (json, bin) = models::split(&face.glb());
        let bare = json.replacen(r#","NORMAL":1"#, "", 1);
        assert_ne!(bare, json);
        let baked = gltf::bake_at(&models::glb(&bare, bin), "face.glb", 1);
        baked.unwrap().record
    };
    let morphed = record(&face);
    let m = MorphModel::read(&morphed).unwrap();
    assert_eq!(m.motion.geometry.counts()[0], 6);
    for weights in [[0.0; 2], [1.0, 0.0], [0.0, 1.0]] {
        let expected = record(&face.moved(&weights));
        let expected = AnimatedModel::read(&expected).unwrap();
        let expected = expected.geometry.vertices().as_chunks::<36>().0;
        for (at, by_hand) in drawn(m, &weights).iter().zip(expected) {
            assert!((at[0] - floats(by_hand)).length() < 1e-6, "{weights:?}");
            assert!((at[1] - floats(&by_hand[12..])).length() < 1e-4);
        }
    }
}

#[test]
fn names_and_defaults_come_from_the_file() {
    let read = |face: &Face, edit: fn(String) -> String| {
        let (json, bin) = models::split(&face.glb());
        let record = gltf::bake_at(&models::glb(&edit(json), bin), "face.glb", 1)
            .unwrap()
            .record;
        let m = MorphModel::read(&record).unwrap();
        (0..m.weight_count())
            .map(|i| m.weight(i).unwrap())
            .map(|w| (w.name.to_string(), w.default, w.node))
            .collect::<Vec<_>>()
    };
    let rows = |a: (&str, f32), b: (&str, f32)| vec![(a.0.into(), a.1, 2), (b.0.into(), b.1, 2)];
    let mut face = Face::small();
    assert_eq!(read(&face, |j| j), rows(("smile", 0.0), ("blink", 0.0)));
    face.mesh_weights = vec![0.25, 0.5];
    assert_eq!(read(&face, |j| j), rows(("smile", 0.25), ("blink", 0.5)));
    face.node_weights = vec![1.0, 0.0];
    assert_eq!(read(&face, |j| j), rows(("smile", 1.0), ("blink", 0.0)));
    let unnamed = |j: String| j.replace("targetNames", "other");
    assert_eq!(read(&face, unnamed), rows(("0", 1.0), ("1", 0.0)));
}

#[test]
fn a_clip_keeps_each_targets_keys() {
    for (interpolation, keys) in [
        ("LINEAR", vec![0.0, 0.25, 1.0, 0.75]),
        ("STEP", vec![0.0, 0.25, 1.0, 0.75]),
        // For each key the incoming tangents, the values and the outgoing ones.
        (
            "CUBICSPLINE",
            vec![9.0, 9.0, 0.0, 0.25, 2.0, 3.0, 4.0, 5.0, 1.0, 0.75, 9.0, 9.0],
        ),
    ] {
        let face = Face {
            keys,
            interpolation,
            ..Face::small()
        };
        let record = face.record();
        let m = MorphModel::read(&record).unwrap();
        for (weight, [from, to]) in [(0, [0.0, 1.0]), (1, [0.25, 0.75])] {
            let keys: Vec<_> = m.keys(0, weight).collect();
            assert_eq!(keys.iter().map(|k| k.tick).collect::<Vec<_>>(), [0, 1]);
            assert_eq!([keys[0].value[0], keys[1].value[0]], [from, to]);
            let tangents = [keys[0].out[0], keys[0].into[0]];
            let cubic = [2.0 + weight as f32, 4.0 + weight as f32];
            assert_eq!(
                tangents,
                if interpolation == "CUBICSPLINE" {
                    cubic
                } else {
                    [0.0; 2]
                }
            );
        }
        // The turn of the shoulder is beside them.
        assert_eq!(m.motion.clip(0).unwrap().curve(0, 1).unwrap().len(), 2);
    }
}

#[test]
fn a_still_vertex_costs_nothing_whatever_the_accessor() {
    let mut face = Face::small();
    face.targets[0].positions = vec![Vec3::new(1e-7, 0.0, 0.0), Vec3::ZERO, Vec3::Z];
    face.targets[0].normals = vec![Vec3::ZERO; 3];
    let record = face.record();
    let m = MorphModel::read(&record).unwrap();
    assert_eq!(m.delta_count(), 2);
    assert!(m.vertex(0).unwrap().is_empty() && m.vertex(2).unwrap() == (0..2));
}

#[test]
fn a_model_without_targets_keeps_its_record() {
    let plain = Face::small().moved(&[0.0; 2]);
    assert_eq!(plain.record()[5], 2);
    let (json, bin) = models::split(&models::triangle("", ""));
    let rigid = gltf::bake(&models::glb(&json, bin), "triangle.glb").unwrap();
    assert_eq!(rigid.record[5], 1);
}

#[test]
fn targets_over_a_limit_or_malformed_are_refused_by_name() {
    let edited = |from: &str, to: &str| {
        let mut face = Face::small();
        face.mesh_weights = vec![0.0, 0.0];
        let (json, bin) = models::split(&face.glb());
        assert!(json.contains(from), "{from}");
        fault(&models::glb(&json.replacen(from, to, 1), bin))
    };
    for (from, to, says) in [
        (r#""smile","blink""#, r#""smile""#, "targetNames"),
        (r#""smile","blink""#, r#""blink","blink""#, "\"blink\""),
        (r#""weights":[0,0]"#, r#""weights":[0]"#, "default weights"),
        (
            r#""targets":[{"POSITION":"#,
            r#""targets":[{"COLOR_0":0,"POSITION":"#,
            "COLOR_0",
        ),
        (
            r#""targets":[{"POSITION":"#,
            r#""targets":[{"POSITION":2,"other":"#,
            "targets[0]: POSITION",
        ),
        (
            r#""targets":["#,
            r#""targets":[42,"#,
            "targets[0]: expected an object",
        ),
    ] {
        let (code, message) = edited(from, to);
        assert_eq!(code, "A-model-morph", "{message}");
        assert!(
            message.contains(says) && message.contains("meshes[0]"),
            "{message}"
        );
    }
    let mut turned = Face::small();
    turned.targets[1].normals[2] = Vec3::new(0.0, 2.5, 0.0);
    let (code, message) = fault(&turned.glb());
    assert!(code == "A-model-morph" && message.contains("targets[1]: vertices[2]"));
    let many = |count| Face {
        targets: (0..count)
            .map(|t| Target {
                name: Box::leak(format!("t{t}").into_boxed_str()),
                positions: vec![Vec3::X; 3],
                normals: vec![Vec3::ZERO; 3],
                sparse: false,
            })
            .collect(),
        ..Face::small()
    };
    many(1024).record();
    let (code, message) = fault(&many(1025).glb());
    assert!(code == "A-model-morph-limit" && message.contains("1,024"));
    // A channel for the weights of a node without targets.
    let mut keyed = Face::small().moved(&[0.0; 2]);
    keyed.keys = vec![0.0, 1.0];
    assert_eq!(fault(&keyed.glb()).0, "A-model-target");
    let short = Face {
        keys: vec![0.0, 1.0],
        ..Face::small()
    };
    assert_eq!(fault(&short.glb()).0, "A-model-keys");
}

/// A small file can ask for more than a record holds, because targets may share
/// an accessor. The bake stops at the first target past the limit.
#[test]
fn targets_past_the_record_limit_are_refused_at_the_target() {
    let mut face = Face::head(1);
    let count = face.positions.len();
    face.targets[0] = Target {
        name: "wide",
        positions: vec![Vec3::X; count],
        normals: vec![Vec3::ZERO; count],
        sparse: false,
    };
    let (json, bin) = models::split(&face.glb());
    let from = json.find(r#""targets":["#).unwrap() + 11;
    let end = from + json[from..].find(']').unwrap();
    let shared = vec![&json[from..end]; 1024].join(",");
    let json = format!("{}{shared}{}", &json[..from], &json[end..]);
    let json = json.replace("targetNames", "other");
    let (code, message) = fault(&models::glb(&json, bin));
    // 15,000 deltas of 20 bytes for each target, beside the model's own bytes.
    assert_eq!(code, "A-model-morph-limit", "{message}");
    assert!(
        message.contains("targets[443]") && message.contains("128 MiB"),
        "{message}"
    );
}

#[test]
fn a_mesh_the_scene_does_not_draw_adds_no_targets() {
    let (json, bin) = models::split(&models::triangle("", ""));
    let unused = r#""meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":3,"targets":[{"POSITION":1}]}]},"#;
    let with = json
        .replace(r#""meshes":["#, unused)
        .replace(r#""mesh":0"#, r#""mesh":1"#);
    let bake = |json: &str| {
        let glb = models::glb(json, bin.clone());
        gltf::bake(&glb, "triangle.glb").unwrap().record
    };
    let record = bake(&with);
    assert_eq!(record[5], 1);
    assert!(record == bake(&with.replace(r#","targets":[{"POSITION":1}]"#, "")));
}

#[test]
fn a_head_with_52_sparse_targets_stays_small() {
    let head = Face::head(52);
    assert_eq!(head.positions.len(), 15_000);
    let record = head.record();
    let plain = head.moved(&[0.0; 52]).record().len();
    let m = MorphModel::read(&record).unwrap();
    let share = f64::from(m.delta_count()) / (52.0 * 15_000.0);
    let targets = record.len() - plain;
    println!(
        "{} vertices, {} deltas ({:.1} %), model {plain} bytes, targets {targets} bytes",
        head.positions.len(),
        m.delta_count(),
        share * 100.0
    );
    assert!((0.05..0.2).contains(&share), "{share}");
    // Dense deltas would take 24 bytes for each vertex of each target.
    assert!(targets < 52 * 15_000 * 24 / 5, "{targets}");
}

#[test]
#[cfg(debug_assertions)]
fn a_damaged_record_is_refused() {
    let face = Face {
        keys: vec![0.0, 0.25, 1.0, 0.75],
        ..Face::small()
    };
    let record = face.record();
    for end in (0..record.len()).step_by(7) {
        assert!(MorphModel::read(&record[..end]).is_err(), "{end}");
    }
    let inner = 40 + u32::from_le_bytes(record[8..12].try_into().unwrap()) as usize;
    let (offsets, deltas) = (inner + 32, inner + 32 + 16);
    let curves = deltas + 4 * 20;
    for (at, value, code) in [
        (5, 2, Refused::Version),
        (32, 1, Refused::Field),
        (inner, 9, Refused::Index),
        (inner + 15, 0x7f, Refused::Field),
        (offsets, 1, Refused::Order),
        (deltas + 18, 2, Refused::Index),
        (deltas + 3, 0x7f, Refused::Field),
        (curves, 1, Refused::Order),
        (curves + 16 + 4, 3, Refused::Field),
        (curves + 16, 1, Refused::Order),
    ] {
        let mut damaged = record.clone();
        damaged[at] = value;
        if at == inner + 15 || at == deltas + 3 {
            damaged[at - 1] = 0x80;
        }
        assert_eq!(MorphModel::read(&damaged).unwrap_err(), code, "{at}");
    }
    // A curve's end past a 32-bit `usize`, which panicked in a web build.
    let mut damaged = record.clone();
    damaged[curves + 12..curves + 16].fill(0xff);
    assert_eq!(MorphModel::read(&damaged).unwrap_err(), Refused::Order);
}

#[test]
fn runtime_conversion_keeps_morph_records_and_budgets_weight_channels() {
    use exact_game_glb::{catalogue, convert, Budget};

    let face = Face {
        keys: vec![0.0, 0.25, 1.0, 0.75],
        ..Face::small()
    };
    let bytes = face.glb();
    let converted = convert(&bytes, "face.glb", 1, &Budget::default()).unwrap();
    assert_eq!(converted.model, face.record());
    let model = MorphModel::read(&converted.model).unwrap();
    let entries = catalogue(None, std::slice::from_ref(&converted)).unwrap();
    let row = exact_game_asset::Catalogue::read(&entries)
        .unwrap()
        .entry(0)
        .unwrap();
    assert_eq!(row.origin, [model.weight_count(), model.words()]);

    let budget = Budget {
        animation_bytes: 400,
        ..Budget::default()
    };
    let fault = convert(&bytes, "face.glb", 1, &budget).unwrap_err();
    assert!(fault.message.contains("channels[1]") && fault.message.contains("animation_bytes"));
}

#[test]
fn targets_alone_require_version_three_and_a_geometry_budget() {
    use exact_game_glb::{convert, Budget};

    let (json, bin) = models::split(&models::triangle("", ""));
    let json = json.replace(
        r#""indices":3"#,
        r#""indices":3,"targets":[{"POSITION":1}]"#,
    );
    let bytes = models::glb(&json, bin);
    let converted = convert(&bytes, "triangle.glb", 1, &Budget::default()).unwrap();
    let model = MorphModel::read(&converted.model).unwrap();
    assert_eq!(model.weight_count(), 1);
    let budget = Budget {
        geometry_bytes: converted.model.len() as u64 - 1,
        ..Budget::default()
    };
    let fault = convert(&bytes, "triangle.glb", 1, &budget).unwrap_err();
    assert!(fault.message.contains("geometry_bytes"));
}
