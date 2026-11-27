use vagus::essential::collections::StableVec;
use vagus::math::Vec2;
use vagus::physics::PhysicsObject2D;
use vagus::physics::hitbox::{Hitbox, Hitbox2D};

fn point(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

fn square(center: Vec2) -> Hitbox2D {
    Hitbox2D::rectangular_at(
        point(-1.0, -1.0),
        point(1.0, -1.0),
        point(1.0, 1.0),
        point(-1.0, 1.0),
        center,
    )
}

#[test]
fn sat_keeps_first_axis_on_equal_translation_and_skips_degenerate_edges() {
    let rect = square(point(0.0, 0.0));
    let polygon = Hitbox2D::polygon(StableVec::from([
        point(-1.0, -1.0),
        point(-1.0, -1.0),
        point(1.0, -1.0),
        point(1.0, 1.0),
        point(-1.0, 1.0),
    ]));
    assert_eq!(rect.separation(&polygon), point(0.0, -2.0));
    assert_eq!(polygon.separation(&rect), point(0.0, -2.0));

    let collapsed = Hitbox2D::triangular(point(0.0, 0.0), point(0.0, 0.0), point(0.0, 0.0));
    assert!(!collapsed.intersects(&collapsed));
    assert_eq!(collapsed.separation(&collapsed), point(0.0, 0.0));
}

#[test]
fn zero_separation_resolves_touching_rectangles_but_not_disjoint_ones() {
    let moving = |y| PhysicsObject2D::new(square(point(0.0, y)), 1.0, 1.0, 0.0, point(0.0, 3.0));
    let floor = PhysicsObject2D::new(square(point(0.0, 2.0)), 0.0, 1.0, 0.0, point(0.0, 0.0));
    let mut touching = moving(0.0);
    let mut disjoint = moving(-0.125);
    let mut floor_after = floor.clone();
    for body in [&touching, &disjoint] {
        assert_eq!(body.hitbox.separation(&floor.hitbox), point(0.0, 0.0));
    }
    assert!(touching.resolve_collision(&mut floor_after, 0.0));
    assert_eq!(touching.position(), point(0.0, 0.0));
    assert_eq!(touching.velocity, point(0.0, -3.0));
    assert_eq!(floor_after, floor);
    let original = disjoint.clone();
    assert!(!disjoint.resolve_collision(&mut floor_after, 0.0));
    assert_eq!(disjoint, original);
    assert_eq!(floor_after, floor);
}
