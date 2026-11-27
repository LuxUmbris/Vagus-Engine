#![cfg(feature = "python")]

use vagus::scene::project::{Mode, Runtime, Scene};

#[test]
fn python_updates_a_private_scene_and_reports_a_source_line_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("move.py"), r#"
count = 0
def start(entity):
    entity.properties['started'] = True
def update(entity, dt):
    global count
    count += 1
    entity.position[0] += count * dt
"#).unwrap();
    std::fs::write(dir.path().join("bad.py"), "def update(entity, dt):
    entity.position[0] = 900
    raise ValueError('bad tick')
").unwrap();
    let mut scene = Scene::new(Mode::D2);
    let moving = scene.spawn("moving");
    let broken = scene.spawn("broken");
    scene.entity_mut(moving).unwrap().script = Some("move.py".into());
    scene.entity_mut(broken).unwrap().script = Some("bad.py".into());
    let mut runtime = Runtime::new(Scene::from_snapshot(&scene.snapshot().unwrap()).unwrap(), dir.path().into());
    let errors = runtime.step(0.125);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].path.ends_with("bad.py"));
    assert!(errors[0].message.contains("bad tick"));
    assert_eq!(errors[0].line, Some(3));
    assert!(runtime.step(0.125).is_empty());
    let entity = runtime.scene.entity(moving).unwrap();
    assert_eq!(entity.position[0], 0.375);
    assert_eq!(entity.properties["started"], true);
    assert_eq!(runtime.scene.entity(broken).unwrap().position[0], 0.);
    assert_eq!(scene.entity(moving).unwrap().position[0], 0.);
}

#[test]
fn engine_physics_stops_a_falling_body_at_a_static_floor_in_both_modes() {
    for mode in [Mode::D2, Mode::D3] {
        let mut scene = Scene::new(mode);
        scene.spawn("Floor");
        scene.spawn("Player");
        let sign = -1.;
        scene.entities[0].position[1] = sign * 10.;
        scene.entities[0].size = [20., 2., 20.];
        scene.entities[0].properties.insert("body".into(), "static".into());
        scene.entities[1].size = [2.; 3];
        scene.entities[1].gravity = true;
        let mut runtime = Runtime::new(scene, ".".into());
        for _ in 0..240 {
            let errors = runtime.step(1. / 60.);
            assert!(errors.is_empty(), "{errors:?}");
        }
        let player = &runtime.scene.entities[1];
        assert!((player.position[1] - sign * 8.).abs() < 0.05, "{mode:?}: {player:?}");
        assert!(player.velocity[1].abs() < 0.1);
        assert_eq!(runtime.scene.entities[0].position[1], sign * 10.);
    }
}
