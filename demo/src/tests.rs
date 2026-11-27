use super::*;
use vagus::{event::MouseButton, physics::hitbox::Hitbox};

fn move_pointer(scene: &mut DemoScene, position: Vec2) {
    scene
        .handle_event(
            Event::PointerMoved {
                x: position.x.round() as i32,
                y: position.y.round() as i32,
            },
            0.016,
        )
        .unwrap();
}

fn click_pointer(scene: &mut DemoScene, pressed: bool) {
    scene
        .handle_event(
            Event::Mouse {
                button: MouseButton::Left,
                pressed,
            },
            0.016,
        )
        .unwrap();
}

#[test]
fn fps_hud_shows_completed_frame_rate_and_keeps_it_until_the_next_sample() {
    let start = Instant::now();
    let mut hud = FpsHud::new(start).unwrap();
    assert_eq!(hud.text.runs[0].text, "FPS: --");

    assert_eq!(hud.record_frame(start + Duration::from_millis(200)), None);
    assert_eq!(hud.record_frame(start + Duration::from_millis(800)), None);
    assert_eq!(
        hud.record_frame(start + Duration::from_millis(1_500)),
        Some((2.0, 3))
    );
    assert_eq!(hud.text.runs[0].text, "FPS: 2.0");
    assert_eq!(hud.record_frame(start + Duration::from_millis(1_900)), None);
    assert_eq!(hud.text.runs[0].text, "FPS: 2.0");

    let layout = hud.text.layout(
        &hud.font,
        FpsHud::TEXT_BOUNDS,
        Align::Left,
        VerticalAlign::Middle,
        0,
    );
    assert_eq!(
        layout.glyphs.len(),
        hud.text.runs[0].text.replace(' ', "").len()
    );
    assert!(layout.width <= FpsHud::TEXT_BOUNDS.width);
}

#[test]
fn scene_contains_dynamic_polygons_a_circle_and_a_static_floor() {
    let scene = DemoScene::new(960, 640).unwrap();
    assert_eq!(scene.scene.objects().len(), 26);
    assert_eq!(scene.scene.physics_object(0).unwrap().mass, 0.0);

    for index in 1..scene.scene.objects().len() {
        let body = scene.scene.physics_object(index).unwrap();
        assert!(body.mass > 0.0);
        assert_eq!(body.angular_velocity, 0.0);
        assert!(matches!(
            body.hitbox,
            Hitbox2D::Rectangular(..) | Hitbox2D::Triangular(..) | Hitbox2D::Circle(..)
        ));
    }

    let circle = scene.scene.physics_object(5).unwrap();
    match &circle.hitbox {
        Hitbox2D::Circle(radius, _) => assert_eq!(*radius, 26.0),
        _ => panic!("scene circle has a non-circle hitbox"),
    }
    assert_eq!(circle.mass, 1.0);
}

#[test]
fn dynamic_circle_falls_and_rests_on_the_static_floor() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    let circle_index = 5;
    let initial_y = scene
        .scene
        .physics_object(circle_index)
        .unwrap()
        .position()
        .y;

    for _ in 0..720 {
        scene.update_physics(0.016).unwrap();
    }

    let circle = scene.scene.physics_object(circle_index).unwrap();
    let floor = scene.scene.physics_object(0).unwrap();
    let speed = circle.velocity.x.hypot(circle.velocity.y);
    assert!(circle.position().y > initial_y + 100.0);
    assert!(circle.hitbox.intersects(&floor.hitbox));
    assert!((circle.position().y - 560.0).abs() < 2.0);
    assert!(speed < 5.0, "circle still moves at {speed} px/s");
}

#[test]
fn dynamic_circle_collides_with_a_demo_static_polygon() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    scene
        .add_body(
            Hitbox2D::rectangular_at(
                vec2!(-40.0, -10.0),
                vec2!(40.0, -10.0),
                vec2!(40.0, 10.0),
                vec2!(-40.0, 10.0),
                vec2!(600.0, 220.0),
            ),
            0.0,
            0.0,
            vec2!(0.0, 0.0),
        )
        .unwrap();
    scene
        .add_body(
            Hitbox2D::circle(26.0, vec2!(600.0, 150.0)),
            1.0,
            0.0,
            vec2!(0.0, 0.0),
        )
        .unwrap();
    let platform_index = 6;
    let circle_index = 7;

    for _ in 0..120 {
        scene.update_physics(0.016).unwrap();
    }

    let platform = scene.scene.physics_object(platform_index).unwrap();
    let circle = scene.scene.physics_object(circle_index).unwrap();
    assert!(circle.hitbox.intersects(&platform.hitbox));
    assert!((circle.position().y - 184.0).abs() < 2.0);
    assert!(circle.velocity.y.abs() < 5.0);
}

#[test]
fn physics_controls_adjust_gravity_and_air_damping_and_can_reset() {
    let mut scene = DemoScene::new(960, 640).unwrap();
    assert_eq!(scene.gravity, DEFAULT_GRAVITY);
    assert_eq!(scene.air_damping, DEFAULT_AIR_DAMPING);

    assert!(scene.handle_action("gravity_down"));
    assert_eq!(scene.gravity, DEFAULT_GRAVITY - GRAVITY_STEP);
    assert!(scene.handle_action("damping_up"));
    assert_eq!(scene.air_damping, DEFAULT_AIR_DAMPING + AIR_DAMPING_STEP);
    assert!(scene.handle_action("reset"));
    assert_eq!(scene.gravity, DEFAULT_GRAVITY);
    assert_eq!(scene.air_damping, DEFAULT_AIR_DAMPING);
    assert!(!scene.handle_action("unbound"));
}

#[test]
fn gravity_control_changes_fall_acceleration() {
    let mut no_gravity = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    for _ in 0..9 {
        assert!(no_gravity.handle_action("gravity_down"));
    }
    let mut default_gravity = DemoScene::with_extra_bodies(960, 640, 0).unwrap();

    no_gravity.update_physics(0.1).unwrap();
    default_gravity.update_physics(0.1).unwrap();

    let stopped = no_gravity.scene.physics_object(1).unwrap().velocity.y;
    let falling = default_gravity.scene.physics_object(1).unwrap().velocity.y;
    assert_eq!(stopped, 0.0);
    assert!(
        falling > 1.0,
        "gravity did not accelerate the body: {falling}"
    );
}

#[test]
fn air_damping_reduces_linear_and_angular_velocity_by_elapsed_time() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    scene.gravity = 0.0;
    scene.air_damping = 0.5;
    assert!(scene.handle_action("damping_up"));
    let body = scene.scene.physics_object_mut(1).unwrap();
    body.velocity = vec2!(2.0, 0.0);
    body.angular_velocity = 2.0;

    scene.update_physics(1.0).unwrap();

    let body = scene.scene.physics_object(1).unwrap();
    let expected = 2.0 * (-scene.air_damping).exp();
    assert!((body.velocity.x - expected).abs() < 0.001);
    assert!((body.angular_velocity - expected).abs() < 0.001);
}

#[test]
fn tiles_fall_and_settle_flat_without_spurious_spin() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    let angle = |body: &PhysicsObject2D| match &body.hitbox {
        Hitbox2D::Rectangular(a, b, ..) | Hitbox2D::Triangular(a, b, ..) => {
            (b.y - a.y).atan2(b.x - a.x)
        }
        _ => 0.0,
    };
    let initial_angles: Vec<_> = (1..=4)
        .map(|index| angle(scene.scene.physics_object(index).unwrap()))
        .collect();
    for _ in 0..8 {
        scene.update_physics(0.016).unwrap();
    }

    for index in 1..=4 {
        assert_eq!(
            scene.scene.physics_object(index).unwrap().angular_velocity,
            0.0
        );
    }

    let mut peak_spin = 0.0_f32;
    for _ in 1..=720 {
        scene.update_physics(0.016).unwrap();
        for index in 1..=4 {
            peak_spin = peak_spin.max(
                scene
                    .scene
                    .physics_object(index)
                    .unwrap()
                    .angular_velocity
                    .abs(),
            );
        }
    }
    let floor = scene.scene.physics_object(0).unwrap();
    let expected_y = [556.0, 556.3, 552.0, 551.0];
    let expected_angle_delta = [0.0, -std::f32::consts::FRAC_PI_4, 0.0, 0.0];
    let final_spin = (1..=4)
        .map(|index| {
            scene
                .scene
                .physics_object(index)
                .unwrap()
                .angular_velocity
                .abs()
        })
        .fold(0.0_f32, f32::max);
    for index in 1..=4 {
        let body = scene.scene.physics_object(index).unwrap();
        let speed = body.velocity.x.hypot(body.velocity.y);
        let relative_angle = (angle(body) - initial_angles[index - 1] + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        assert!(
            body.hitbox.intersects(&floor.hitbox),
            "tile {index} missed the floor"
        );
        assert!(
            (body.position().y - expected_y[index - 1]).abs() < 2.0,
            "tile {index} settled at y={}, expected about {}",
            body.position().y,
            expected_y[index - 1]
        );
        assert!(speed < 5.0, "tile {index} still moves at {speed} px/s");
        assert!(
            body.angular_velocity.abs() < 0.25,
            "tile {index} still spins at {} rad/s",
            body.angular_velocity
        );
        assert!(
            (relative_angle - expected_angle_delta[index - 1]).abs() < 0.05,
            "tile {index} settled at angle delta {relative_angle} rad"
        );
    }

    assert!(peak_spin < 7.0, "peak spin was {peak_spin} rad/s");
    assert!(final_spin < 0.25, "spin after 11.5s was {final_spin} rad/s");
}

#[test]
fn dragging_moves_a_polygon_and_drop_restores_its_physics() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    let index = 1;
    let body = scene.scene.physics_object(index).unwrap();
    let initial_position = body.position();
    let initial_mass = body.mass;

    move_pointer(&mut scene, initial_position);
    click_pointer(&mut scene, true);
    assert!(scene.scene.grabbed_object().is_some());
    move_pointer(&mut scene, initial_position + vec2!(40.0, 24.0));
    scene.update_physics(0.016).unwrap();
    let dragged = scene.scene.physics_object(index).unwrap();
    let expected_position = initial_position + Vec2 { x: 40.0, y: 24.0 };
    assert!((dragged.position().x - expected_position.x).abs() < 0.001);
    assert!((dragged.position().y - expected_position.y).abs() < 0.001);
    assert_eq!(dragged.mass, initial_mass);
    assert_eq!(dragged.velocity, vec2!(0.0, 0.0));

    click_pointer(&mut scene, false);
    assert!(scene.scene.grabbed_object().is_none());
    let dropped = scene.scene.physics_object(index).unwrap();
    assert_eq!(dropped.mass, initial_mass);
    assert!(dropped.velocity.x > 0.0);
    assert!(dropped.velocity.y > 0.0);
}

#[test]
fn dragging_cannot_push_a_polygon_through_the_static_floor() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    let index = 1;
    let initial_position = scene.scene.physics_object(index).unwrap().position();
    let floor = scene.scene.physics_object(0).unwrap().position();

    move_pointer(&mut scene, initial_position);
    click_pointer(&mut scene, true);
    assert!(scene.scene.grabbed_object().is_some());
    move_pointer(&mut scene, vec2!(initial_position.x, 700.0));

    let dragged = scene.scene.physics_object(index).unwrap();
    assert!(dragged.position().y + 30.0 <= floor.y - 14.0 + 0.01);
}

#[test]
fn dragging_cannot_cross_a_static_wall() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    scene
        .add_body(
            Hitbox2D::rectangular_at(
                Vec2 { x: -6.0, y: -120.0 },
                Vec2 { x: 6.0, y: -120.0 },
                Vec2 { x: 6.0, y: 120.0 },
                Vec2 { x: -6.0, y: 120.0 },
                Vec2 { x: 320.0, y: 120.0 },
            ),
            0.0,
            0.5,
            Vec2 { x: 0.0, y: 0.0 },
        )
        .unwrap();
    let index = 1;
    let initial_position = scene.scene.physics_object(index).unwrap().position();
    let wall = scene.scene.physics_object(6).unwrap().position();

    move_pointer(&mut scene, initial_position);
    click_pointer(&mut scene, true);
    assert!(scene.scene.grabbed_object().is_some());
    move_pointer(&mut scene, vec2!(500.0, initial_position.y));

    let dragged = scene.scene.physics_object(index).unwrap();
    assert!(dragged.position().x + 38.0 <= wall.x - 6.0 + 0.01);
}

#[test]
fn free_polygons_accelerate_under_gravity() {
    let mut scene = DemoScene::with_extra_bodies(960, 640, 0).unwrap();
    let before = scene.scene.physics_object(1).unwrap().clone();

    scene.update_physics(0.016).unwrap();

    let after = scene.scene.physics_object(1).unwrap();
    assert!(after.velocity.y > before.velocity.y);
    assert!(after.position().y > before.position().y);
}
