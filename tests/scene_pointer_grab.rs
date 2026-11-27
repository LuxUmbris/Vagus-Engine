use vagus::{
    ecs::Ecs,
    event::{Event, MouseButton},
    math::{Vec2, vec2},
    physics::hitbox::Hitbox2D,
    scene::{
        PointerGrabConfig2D,
        default::{GameObject2D, GameScene2D},
    },
};

fn body(x: f32, mass: f64) -> GameObject2D {
    let mut object = GameObject2D::default();
    object.physics_object_mut().hitbox = Hitbox2D::circle(2.0, vec2!(x, 0.0));
    object.physics_object_mut().mass = mass;
    object
}

fn pointer(scene: &mut GameScene2D, x: i32) {
    scene
        .handle_pointer_event(&Event::PointerMoved { x, y: 0 }, 0.1)
        .unwrap();
}

fn button(scene: &mut GameScene2D, pressed: bool) -> bool {
    scene
        .handle_pointer_event(
            &Event::Mouse {
                button: MouseButton::Left,
                pressed,
            },
            0.1,
        )
        .unwrap()
}

#[test]
fn ecs_handles_follow_row_shifts_but_not_removal_and_reinsertion() {
    let mut ecs = Ecs::with_growable_capacity(1).unwrap();
    ecs.push(body(10.0, 1.0)).unwrap();
    ecs.enable_row_handles().unwrap();
    let first = ecs.row_handle(0).unwrap();
    ecs.insert(0, body(20.0, 2.0)).unwrap();
    ecs.push(body(30.0, 3.0)).unwrap();
    let last = ecs.row_handle(2).unwrap();
    assert_eq!(ecs.row_index(first), Some(1));
    ecs.swap_remove(0).unwrap();
    assert_eq!(ecs.row_index(last), Some(0));
    assert_eq!(ecs.row_index(first), Some(1));
    let removed = ecs.remove(1).unwrap();
    ecs.push(removed).unwrap();
    assert_eq!(ecs.row_index(first), None);
    assert_eq!(
        ecs.get_cloned(ecs.row_index(last).unwrap())
            .unwrap()
            .physics_object()
            .mass,
        3.0
    );

    let mut other = Ecs::with_capacity(2).unwrap();
    other.enable_row_handles().unwrap();
    other.append(&mut ecs).unwrap();
    assert_eq!(other.row_index(last), None);
    assert_eq!(ecs.row_index(last), None);
    let transferred = other.row_handle(0).unwrap();
    assert_eq!(other.row_index(transferred), Some(0));
    other.clear();
    other.push(body(40.0, 4.0)).unwrap();
    assert_eq!(other.row_index(transferred), None);
}

#[test]
fn grab_survives_physics_steps_and_removing_an_earlier_row() {
    let mut scene = GameScene2D::with_capacity(3).unwrap();
    scene
        .set_pointer_grab(Some(PointerGrabConfig2D {
            max_release_speed: 8.0,
            ..Default::default()
        }))
        .unwrap();
    for (x, mass) in [(0.0, 1.0), (10.0, 2.0), (30.0, 3.0)] {
        scene.objects_mut().push(body(x, mass)).unwrap();
    }
    let target = scene.objects().row_handle(1).unwrap();
    pointer(&mut scene, 10);
    assert!(button(&mut scene, true));
    assert_eq!(scene.grabbed_object(), Some(target));
    scene.physics_object_mut(1).unwrap().velocity = vec2!(12.0, 0.0);
    // Rejected steps must keep both row identities and the grabbed body's authored mass.
    scene.physics_object_mut(2).unwrap().velocity = vec2!(100_000.0, 0.0);
    assert!(scene.step_physics(1.0, 0.3).is_err());
    assert_eq!(scene.grabbed_object(), Some(target));
    assert_eq!(scene.physics_object_by_handle(target).unwrap().mass, 2.0);
    scene.physics_object_mut(2).unwrap().velocity = vec2!(0.0, 0.0);
    scene.step_physics(0.1, 0.3).unwrap();
    assert_eq!(
        scene.physics_object_by_handle(target).unwrap().position(),
        vec2!(10.0, 0.0)
    );
    scene.objects_mut().remove(0).unwrap();
    assert_eq!(scene.objects().row_index(target), Some(0));
    pointer(&mut scene, 14);
    assert!(button(&mut scene, false));
    let moved = scene.physics_object(0).unwrap();
    assert_eq!(moved.position(), vec2!(14.0, 0.0));
    assert_eq!(moved.mass, 2.0);
    assert_eq!(moved.velocity, vec2!(8.0, 0.0));
    assert_eq!(
        scene.physics_object(1).unwrap().position(),
        vec2!(30.0, 0.0)
    );
}

#[test]
fn deleting_the_grabbed_object_never_moves_or_releases_its_replacement() {
    let mut scene = GameScene2D::with_capacity(1).unwrap();
    scene
        .set_pointer_grab(Some(PointerGrabConfig2D::default()))
        .unwrap();
    scene.objects_mut().push(body(10.0, 2.0)).unwrap();
    pointer(&mut scene, 10);
    assert!(button(&mut scene, true));
    let target = scene.grabbed_object().unwrap();
    let removed = scene.objects_mut().remove(0).unwrap();
    assert_eq!(removed.physics_object().mass, 2.0);
    scene.objects_mut().push(body(10.0, 3.0)).unwrap();
    assert_eq!(scene.objects().row_index(target), None);
    assert_eq!(scene.grabbed_object(), None);
    pointer(&mut scene, 16);
    assert!(!button(&mut scene, false));
    let replacement = scene.physics_object(0).unwrap();
    assert_eq!(replacement.position(), vec2!(10.0, 0.0));
    assert_eq!(replacement.mass, 3.0);
    assert_eq!(replacement.velocity, vec2!(0.0, 0.0));
}

#[test]
fn pointer_grab_processes_events_in_order_and_cancels_without_throwing() {
    let mut scene = GameScene2D::with_capacity(2).unwrap();
    scene
        .set_pointer_grab(Some(PointerGrabConfig2D::default()))
        .unwrap();
    scene.objects_mut().push(body(10.0, 2.0)).unwrap();
    scene.objects_mut().push(body(50.0, 3.0)).unwrap();
    pointer(&mut scene, 10);
    assert!(button(&mut scene, true));
    pointer(&mut scene, 20);
    scene
        .handle_pointer_event(&Event::FocusChanged { focused: false }, 0.1)
        .unwrap();
    assert_eq!(scene.grabbed_object(), None);
    assert!(!button(&mut scene, true));
    let cancelled = scene.physics_object(0).unwrap();
    assert_eq!(cancelled.position(), vec2!(20.0, 0.0));
    assert_eq!(cancelled.mass, 2.0);
    assert_eq!(cancelled.velocity, Vec2 { x: 0.0, y: 0.0 });
    assert_eq!(
        scene.physics_object(1).unwrap().position(),
        vec2!(50.0, 0.0)
    );
}
