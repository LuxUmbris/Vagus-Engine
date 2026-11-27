use vagus::{
    math::{Vec2, Vec3, vec2},
    physics::{
        CollisionFilter, QueryFilter, TriggerPhase,
        hitbox::{Hitbox2D, Hitbox3D},
    },
    scene::default::{GameObject2D, GameObject3D, GameScene2D, GameScene3D},
};

#[test]
fn triggers_report_stable_handles_without_resolving_contacts() {
    let mut scene = GameScene2D::with_capacity(2).unwrap();
    let mut sensor = GameObject2D::default();
    let body = sensor.physics_object_mut();
    body.hitbox = Hitbox2D::circle(2.0, vec2!(0.0, 0.0));
    body.mass = 0.0;
    body.collision = CollisionFilter {
        layer: 1,
        mask: 2,
        sensor: true,
    };
    let sensor = scene.spawn(sensor).unwrap();
    let mut player = GameObject2D::default();
    let body = player.physics_object_mut();
    body.hitbox = Hitbox2D::circle(1.0, vec2!(1.0, 0.0));
    body.collision = CollisionFilter {
        layer: 2,
        mask: 1,
        sensor: false,
    };
    let player = scene.spawn(player).unwrap();
    assert_eq!(scene.step_physics(0.0, 0.4).unwrap(), 0);
    assert_eq!(
        scene.physics_object_by_handle(player).unwrap().position(),
        vec2!(1.0, 0.0)
    );
    let [enter]: [_; 1] = scene.take_trigger_events().try_into().unwrap();
    assert_eq!(
        (enter.sensor, enter.other, enter.phase),
        (sensor, player, TriggerPhase::Entered)
    );
    scene.step_physics(0.0, 0.4).unwrap();
    assert!(scene.take_trigger_events().is_empty());
    scene.despawn(player).unwrap();
    scene.step_physics(0.0, 0.4).unwrap();
    let [exit]: [_; 1] = scene.take_trigger_events().try_into().unwrap();
    assert_eq!(
        (exit.sensor, exit.other, exit.phase),
        (sensor, player, TriggerPhase::Exited)
    );
}

#[test]
fn query_filter_applies_to_shapes_and_nearest_rays_in_both_dimensions() {
    let mut scene = GameScene2D::with_capacity(2).unwrap();
    let mut obj = GameObject2D::default();
    obj.physics_object_mut().hitbox = Hitbox2D::circle(1.0, vec2!(2.0, 0.0));
    obj.physics_object_mut().collision.layer = 2;
    scene.spawn(obj).unwrap();
    let mut obj = GameObject2D::default();
    obj.physics_object_mut().hitbox = Hitbox2D::circle(1.0, vec2!(5.0, 0.0));
    let target = scene.spawn(obj).unwrap();
    let filter = QueryFilter {
        layers: 1,
        ..Default::default()
    };
    let hit = scene
        .raycast(vec2!(0.0, 0.0), vec2!(10.0, 0.0), filter)
        .unwrap();
    assert_eq!(hit.body, target);
    assert!((hit.fraction - 0.4).abs() < 1e-5);
    assert_eq!(
        scene.overlap_shape(&Hitbox2D::circle(10.0, vec2!(0.0, 0.0)), filter),
        [target]
    );

    let mut scene = GameScene3D::with_capacity(1).unwrap();
    let mut obj = GameObject3D::default();
    let p = |z| Vec3 { x: 0.0, y: 0.0, z };
    obj.physics_object_mut().hitbox = Hitbox3D::sphere(1.0, p(4.0));
    let target = scene.spawn(obj).unwrap();
    let hit = scene.raycast(p(0.0), p(6.0), filter).unwrap();
    assert_eq!(hit.body, target);
    assert!((hit.fraction - 0.5).abs() < 1e-5);
}

#[test]
fn mutually_excluded_solid_layers_do_not_resolve_overlap() {
    let mut scene = GameScene2D::with_capacity(2).unwrap();
    for (x, layer, mask) in [(0.0, 2, 1), (0.5, 4, 2)] {
        let mut obj = GameObject2D::default();
        obj.physics_object_mut().hitbox = Hitbox2D::circle(1.0, vec2!(x, 0.0));
        obj.physics_object_mut().collision = CollisionFilter {
            layer,
            mask,
            sensor: false,
        };
        scene.spawn(obj).unwrap();
    }
    assert_eq!(scene.step_physics(0.0, 0.4).unwrap(), 0);
    assert_eq!(scene.physics_object(1).unwrap().position(), vec2!(0.5, 0.0));
}
