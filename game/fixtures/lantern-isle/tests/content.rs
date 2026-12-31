use exact_game_lantern_isle::{Authored, LanternIsle, Level};
#[path = "../build/records.rs"]
mod bake;

#[test]
fn the_level_and_crate_are_the_current_scene_and_model_bakes() {
    let (art, level) = bake::records::<LanternIsle>();
    assert_eq!(
        level,
        include_bytes!(concat!(env!("OUT_DIR"), "/island.level")).as_slice()
    );
    let record = exact_game_asset::model::ModelRecord::read(&art).unwrap();
    let [vertices, indices, parts, materials, nodes, textures] = record.counts();
    let packed = include_bytes!(concat!(env!("OUT_DIR"), "/crate.vertices"));
    assert_eq!(packed.len(), vertices as usize * 16);
    for (vertex, source) in packed.as_chunks::<16>().0.iter().zip(
        record
            .vertices()
            .as_chunks::<{ exact_game_asset::model::VERTEX }>()
            .0,
    ) {
        assert_eq!(&vertex[..12], &source[..12]);
        assert_eq!(&vertex[12..], &source[24..28]);
    }
    assert_eq!(
        include_bytes!(concat!(env!("OUT_DIR"), "/crate.indices")).as_slice(),
        record.indices()
    );
    assert!(vertices > 0 && indices > 0);
    assert_eq!([parts, materials, nodes, textures], [1, 1, 1, 0]);
    assert_eq!(record.part(0).unwrap().bounds, [[-0.5; 3], [0.5; 3]]);
}
