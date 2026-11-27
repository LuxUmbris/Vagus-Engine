#![cfg(feature = "project-runtime")]

use vagus::scene::project::{Mode, ProjectConfig, Scene, frame::{active_camera, world_transforms}, run};
use vagus::scene::{project::{EntityKind, frame::{CameraLens, GameCamera}}, vesf::VesfKind};

#[test]
fn standalone_checks_project_scene_before_creating_a_window() {
    let dir = tempfile::tempdir().unwrap();
    ProjectConfig { name: "Mismatch".into(), mode: Mode::D3, scene: "main.vesf".into(), pixel_art: true }.save(dir.path()).unwrap();
    Scene::new(Mode::D2).save(&dir.path().join("main.vesf")).unwrap();
    let error = run(dir.path(), |_, _| unreachable!()).unwrap_err();
    assert!(format!("{error:#}").contains("scene mode"));
}

#[test]
fn active_camera_uses_the_first_effectively_visible_world_pose() {
    let mut scene = Scene::new(Mode::D3);
    let first = scene.spawn("Hidden Camera");
    let second = scene.spawn("Visible Camera");
    let parent = scene.spawn("Transform");
    scene.reparent(first, Some(parent)).unwrap();
    scene.entities[0].kind = vagus::scene::project::EntityKind::Camera;
    scene.entities[1].kind = vagus::scene::project::EntityKind::Camera;
    scene.entities[1].position = [0., 1., -4.];
    scene.entities[0].properties.insert("vertical_fov".into(), 20.into());
    scene.entities[1].properties.insert("vertical_fov".into(), 85.into());
    scene.entities[2].visible = false;
    let poses = world_transforms(&scene).unwrap();
    assert_eq!(active_camera(&scene, &poses).unwrap().position, [0., 1., -4.]);
    assert_eq!(scene.entities[1].id, second);
    assert_eq!(GameCamera::from_scene(&scene, &poses).lens(), CameraLens::Perspective { vertical_fov: 85. });
}

#[test]
fn perspective_lens_survives_scene_round_trip_and_projects_at_authored_fov() {
    let mut scene = Scene::new(Mode::D3);
    let id = scene.spawn("Camera");
    let entity = scene.entity_mut(id).unwrap();
    entity.kind = EntityKind::Camera;
    entity.position = [12., 3., -4.];
    entity.rotation[1] = std::f32::consts::FRAC_PI_2;
    entity.properties.insert("vertical_fov".into(), 90.into());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("camera.vesf");
    scene.save(&path).unwrap();
    let mut scene = Scene::load(&path).unwrap();
    let camera = GameCamera::from_scene(&scene, &world_transforms(&scene).unwrap());
    assert_eq!(camera.lens(), CameraLens::Perspective { vertical_fov: 90. });

    let projection = camera.projection([800., 400.]).unwrap();
    let ([x, y], depth) = projection.project([14., 4., -5.]).unwrap();
    assert!((x - 500.).abs() < 0.001 && (y - 100.).abs() < 0.001);
    assert!((depth - 2.).abs() < 0.001);
    assert!(projection.project([11., 3., -4.]).is_none());
    assert!(projection.project([1_013., 3., -4.]).is_none());

    // Axis-aligned basis permits exact comparison of the native camera's lens and clip distances.
    scene.entity_mut(id).unwrap().rotation = [0.; 3];
    let camera = GameCamera::from_scene(&scene, &world_transforms(&scene).unwrap());
    let expected = vagus::rtx::Camera::new([12., 3., -4.], [12., 3., -3.], [0., 1., 0.], 90., 0.05, 1_000.).unwrap();
    assert_eq!(camera.perspective_camera().unwrap(), Some(expected));
}

#[test]
fn orthographic_tilemap_fit_can_be_overridden_by_the_visible_camera() {
    let mut scene = Scene::new(Mode::D2);
    scene.kind = VesfKind::Tilemap2D;
    scene.width = 12;
    scene.height = 6;
    scene.tile_size = 2;
    let viewport = [320., 240.];
    let camera = GameCamera::from_scene(&scene, &[]);
    assert_eq!(camera.pixels_per_unit(viewport), Some(320. / 24.));
    assert_eq!(camera.projection(viewport).unwrap().project([12., -6., 0.]), Some(([160., 120.], 0.)));

    let id = scene.spawn("Camera");
    let entity = scene.entity_mut(id).unwrap();
    entity.kind = EntityKind::Camera;
    entity.position = [2., 5., 0.];
    entity.properties.insert("ortho_height".into(), 20.into());
    let camera = GameCamera::from_scene(&scene, &world_transforms(&scene).unwrap());
    assert_eq!(camera.lens(), CameraLens::Orthographic { height: Some(20.) });
    assert_eq!(camera.projection(viewport).unwrap().project([3., 9., 0.]), Some(([172., 72.], 0.)));
    assert_eq!(camera.pixels_per_unit([320., 400.]), Some(20.));
    assert_eq!(camera.pixels_per_unit([0., 240.]), None);
}

#[test]
fn invalid_camera_properties_fall_back_to_the_mode_default() {
    let mut scene = Scene::new(Mode::D3);
    let id = scene.spawn("Invalid lens");
    let entity = scene.entity_mut(id).unwrap();
    entity.kind = EntityKind::Camera;
    entity.properties.insert("vertical_fov".into(), 180.into());
    let camera = GameCamera::from_scene(&scene, &world_transforms(&scene).unwrap());
    assert_eq!(camera.lens(), CameraLens::Perspective { vertical_fov: 57. });

    scene.mode = Mode::D2;
    scene.entity_mut(id).unwrap().properties.insert("ortho_height".into(), "invalid".into());
    let camera = GameCamera::from_scene(&scene, &world_transforms(&scene).unwrap());
    assert_eq!(camera.lens(), CameraLens::Orthographic { height: None });
    assert_eq!(camera.pixels_per_unit([320., 240.]), Some(24.));
}
