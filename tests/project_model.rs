#![cfg(feature = "project-runtime")]

use vagus::scene::vesf::{VesfDocument, VesfEntity, VesfKind};
use vagus::scene::project::{frame::world_transforms, Mode, Scene};

#[test]
fn vesf_and_snapshot_preserve_editor_state_and_reject_stale_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("main.vesf");
    let mut base = VesfDocument::new(VesfKind::Tilemap2D, 2, 1, 16).unwrap();
    base.tiles = vec![2, 0];
    base.hitboxes = vec![1, 0];
    base.entities.push(VesfEntity {
        name: "floor".into(), position: [0.; 3], size: [12., 3., 1.], color: [255; 4],
    });
    base.save(&path).unwrap();
    let mut scene = Scene::load(&path).unwrap();
    assert_eq!(scene.mode, Mode::D2);
    let floor = scene.entities[0].id;
    let player = scene.spawn("Player");
    scene.reparent(player, Some(floor)).unwrap();
    scene.entities[1].rotation[2] = 0.5;
    scene.entities[1].properties.insert("health".into(), 10.into());
    scene.save(&path).unwrap();
    let written = VesfDocument::load(&path).unwrap();
    assert_eq!(written.tiles, base.tiles);
    assert_eq!(written.hitboxes, base.hitboxes);
    assert_eq!(written.entities[1].name, "Player");
    assert_eq!(Scene::load(&path).unwrap(), scene);
    assert_eq!(Scene::from_snapshot(&scene.snapshot().unwrap()).unwrap(), scene);
    base.save(&path).unwrap();
    assert!(format!("{:#}", Scene::load(&path).unwrap_err()).contains("mismatch"));
}

#[test]
fn hierarchy_composes_local_poses_and_rejects_cycles_without_mutation() {
    let mut scene = Scene::new(Mode::D2);
    let leaf = scene.spawn("Leaf");
    let parent = scene.spawn("Parent");
    scene.entities[0].position = [2., 0., 1.];
    scene.entities[1].position = [10., 20., 2.];
    scene.entities[1].rotation[2] = std::f32::consts::FRAC_PI_2;
    scene.reparent(leaf, Some(parent)).unwrap();
    let pose = world_transforms(&scene).unwrap()[0];
    for (actual, expected) in pose.position.into_iter().zip([10., 22., 3.]) {
        assert!((actual - expected).abs() < 1e-5);
    }
    let before = scene.clone();
    assert!(scene.reparent(parent, Some(leaf)).is_err());
    assert!(scene.reparent(leaf, Some(999)).is_err());
    assert_eq!(scene, before);
    scene.remove(parent);
    assert!(scene.entities.is_empty());
    assert!(scene.spawn("New") > parent);
}
