use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use vagus::scene::vesf::{VesfDocument, VesfEntity, VesfKind, VesfTileLayer};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[test]
fn vesf_round_trips_tilemaps_and_scene_entities() {
    let mut scene = VesfDocument::new(VesfKind::Tilemap2D, 2, 2, 16).unwrap();
    scene.tiles = vec![0, 1, 2, 3];
    scene.entities.push(VesfEntity {
        name: "player".into(),
        position: [1.0, -2.5, 0.0],
        size: [32.0, 48.0, 1.0],
        color: [255, 128, 64, 255],
    });

    let bytes = scene.encode().unwrap();
    let decoded = VesfDocument::decode(&bytes).unwrap();

    assert_eq!(decoded, scene);
}

#[test]
fn vesf_round_trips_tile_layers_hitboxes_and_custom_texture_paths() {
    let mut tilemap = VesfDocument::new(VesfKind::Tilemap2D, 2, 2, 16).unwrap();
    tilemap.tiles[0] = 1;
    tilemap.layers.push(VesfTileLayer {
        name: "Foreground".into(),
        visible: true,
        tiles: vec![0, 2, 0, 0],
    });
    tilemap.hitboxes[1] = 1;
    tilemap.tile_textures.resize(3, None);
    tilemap.tile_textures[1] = Some("assets/tiles/grass.png".into());
    tilemap.tile_textures[2] = Some("assets/tiles/stone.png".into());

    let decoded = VesfDocument::decode(&tilemap.encode().unwrap()).unwrap();

    assert_eq!(decoded, tilemap);
}

#[test]
fn vesf_reads_version_one_tilemaps_without_extended_tile_data() {
    let mut tilemap = VesfDocument::new(VesfKind::Tilemap2D, 2, 2, 16).unwrap();
    tilemap.tiles = vec![0, 1, 2, 3];
    let mut bytes = tilemap.encode().unwrap();
    bytes.truncate(28 + tilemap.tiles.len() * 2);
    bytes[4..6].copy_from_slice(&1u16.to_le_bytes());

    let decoded = VesfDocument::decode(&bytes).unwrap();

    assert_eq!(decoded.tiles, tilemap.tiles);
    assert!(decoded.layers.is_empty());
    assert_eq!(decoded.hitboxes, vec![0; 4]);
    assert!(decoded.tile_textures.is_empty());
}

#[test]
fn vesf_file_helpers_preserve_the_binary_document() {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vagus-scene-{}-{id}.vesf", std::process::id()));
    let scene = VesfDocument::new(VesfKind::Scene3D, 1280, 720, 32).unwrap();

    scene.save(&path).unwrap();
    assert_eq!(VesfDocument::load(&path).unwrap(), scene);
    fs::remove_file(path).unwrap();
}

#[test]
fn vesf_rejects_truncation_bad_headers_and_invalid_dimensions() {
    let scene = VesfDocument::new(VesfKind::Tilemap2D, 2, 2, 16).unwrap();
    let mut bytes = scene.encode().unwrap();
    bytes.pop();
    assert!(VesfDocument::decode(&bytes).is_err());

    assert!(VesfDocument::decode(b"not a vesf file").is_err());
    assert!(VesfDocument::new(VesfKind::Tilemap2D, 0, 2, 16).is_err());
    assert!(VesfDocument::new(VesfKind::Tilemap2D, u32::MAX, 2, 16).is_err());
}
