use std::collections::BTreeSet;

use crate::{
    ecs::EcsRowHandle,
    math::{Vec2, Vec3},
};

use super::{
    PhysicsBody, bounds_overlap,
    hitbox::{Hitbox2D, Hitbox3D, hull_faces, vertices, vertices3},
};

/// Pair filtering is mutual: both masks must contain a bit set in the other body's layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionFilter {
    pub layer: u32,
    pub mask: u32,
    /// Sensors report overlap transitions but never apply collision response.
    pub sensor: bool,
}

impl Default for CollisionFilter {
    fn default() -> Self {
        Self {
            layer: 1,
            mask: u32::MAX,
            sensor: false,
        }
    }
}

impl CollisionFilter {
    pub fn accepts(self, other: Self) -> bool {
        self.mask & other.layer != 0 && other.mask & self.layer != 0
    }

    pub fn resolves(self, other: Self) -> bool {
        !self.sensor && !other.sensor && self.accepts(other)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter {
    pub layers: u32,
    pub include_sensors: bool,
    pub exclude: Option<EcsRowHandle>,
}

impl Default for QueryFilter {
    fn default() -> Self {
        Self {
            layers: u32::MAX,
            include_sensors: false,
            exclude: None,
        }
    }
}

impl QueryFilter {
    pub fn accepts(self, handle: EcsRowHandle, collider: CollisionFilter) -> bool {
        self.exclude != Some(handle)
            && self.layers & collider.layer != 0
            && (self.include_sensors || !collider.sensor)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit<V> {
    pub body: EcsRowHandle,
    /// Fraction along the segment, in [0, 1]. Starts inside a collider count as zero.
    pub fraction: f32,
    pub point: V,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerPhase {
    Entered,
    Exited,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerEvent {
    pub sensor: EcsRowHandle,
    pub other: EcsRowHandle,
    pub phase: TriggerPhase,
}

#[derive(Default)]
pub(super) struct TriggerTracker {
    active: BTreeSet<(EcsRowHandle, EcsRowHandle)>,
    events: Vec<TriggerEvent>,
}

impl TriggerTracker {
    pub fn take_events(&mut self) -> Vec<TriggerEvent> {
        std::mem::take(&mut self.events)
    }

    // Sample after resolution so events describe the final geometry at each substep.
    pub fn sample<T: PhysicsBody>(
        &mut self,
        bodies: &[T],
        handles: Option<&[EcsRowHandle]>,
        bounds: &[[(f64, f64); 3]],
    ) {
        let mut next = BTreeSet::new();
        if let Some(handles) = handles {
            for (i, body) in bodies.iter().enumerate() {
                let filter = body.collision_filter();
                if !filter.sensor {
                    continue;
                }
                for (j, other) in bodies.iter().enumerate() {
                    if i != j
                        && filter.accepts(other.collision_filter())
                        && bounds_overlap(bounds[i], bounds[j])
                        && body.overlaps_body(other)
                    {
                        next.insert((handles[i], handles[j]));
                    }
                }
            }
        }
        self.events.extend(
            self.active
                .difference(&next)
                .map(|&(sensor, other)| TriggerEvent {
                    sensor,
                    other,
                    phase: TriggerPhase::Exited,
                }),
        );
        self.events.extend(
            next.difference(&self.active)
                .map(|&(sensor, other)| TriggerEvent {
                    sensor,
                    other,
                    phase: TriggerPhase::Entered,
                }),
        );
        self.active = next;
    }
}

fn v2(p: Vec2) -> [f64; 2] {
    [p.x.into(), p.y.into()]
}
fn v3(p: Vec3) -> [f64; 3] {
    [p.x.into(), p.y.into(), p.z.into()]
}
fn sub<const N: usize>(a: [f64; N], b: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot<const N: usize>(a: [f64; N], b: [f64; N]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}

fn ball_hit<const N: usize>(
    origin: [f64; N],
    delta: [f64; N],
    center: [f64; N],
    radius: f32,
) -> Option<f64> {
    if !radius.is_finite() || radius < 0. || !center.iter().all(|v| v.is_finite()) {
        return None;
    }
    let away = sub(origin, center);
    let c = dot(away, away) - f64::from(radius).powi(2);
    if c <= 0. {
        return Some(0.);
    }
    let a = dot(delta, delta);
    let b = dot(away, delta);
    let discriminant = b * b - a * c;
    if a == 0. || b >= 0. || discriminant < 0. {
        return None;
    }
    let entry = c / (-b + discriminant.sqrt());
    (0.0..=1.0).contains(&entry).then_some(entry)
}

fn planes_hit<const N: usize>(
    origin: [f64; N],
    delta: [f64; N],
    center: [f64; N],
    planes: impl Iterator<Item = ([f64; N], [f64; N])>,
) -> Option<f64> {
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for (anchor, mut normal) in planes {
        if dot(normal, sub(center, anchor)) > 0. {
            normal = normal.map(|x| -x);
        }
        let side = dot(normal, sub(origin, anchor));
        let rate = dot(normal, delta);
        if rate == 0. {
            if side > 0. {
                return None;
            }
            continue;
        }
        let t = -side / rate;
        if rate < 0. {
            enter = enter.max(t);
        } else {
            exit = exit.min(t);
        }
        if enter > exit {
            return None;
        }
    }
    Some(enter)
}

fn center<const N: usize>(points: &[[f64; N]]) -> [f64; N] {
    std::array::from_fn(|i| points.iter().map(|p| p[i]).sum::<f64>() / points.len() as f64)
}

impl Hitbox2D {
    /// First hit along a finite world-space segment against this convex hitbox.
    pub fn ray_fraction(&self, from: Vec2, to: Vec2) -> Option<f32> {
        let from = v2(from);
        let to = v2(to);
        if !from.into_iter().chain(to).all(f64::is_finite) {
            return None;
        }
        let delta = sub(to, from);
        if let Self::Circle(radius, point) = self {
            return ball_hit(from, delta, v2(*point), *radius).map(|t| t as f32);
        }
        let points: Vec<_> = vertices(self)?.into_iter().map(v2).collect();
        let planes = points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .map(|(&a, &b)| {
                let [x, y] = sub(b, a);
                (a, [y, -x])
            });
        planes_hit(from, delta, center(&points), planes).map(|t| t as f32)
    }
}

impl Hitbox3D {
    /// First hit along a finite world-space segment against this convex hitbox.
    pub fn ray_fraction(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let from = v3(from);
        let to = v3(to);
        if !from.into_iter().chain(to).all(f64::is_finite) {
            return None;
        }
        let delta = sub(to, from);
        if let Self::Sphere(radius, point) = self {
            return ball_hit(from, delta, v3(*point), *radius).map(|t| t as f32);
        }
        let points = vertices3(self)?;
        let faces = hull_faces(&points)?;
        let points: Vec<_> = points.into_iter().map(v3).collect();
        let planes = faces.into_iter().map(|face| {
            let [a, b, c] = face.map(v3);
            let [x, y, z] = sub(b, a);
            let [u, v, w] = sub(c, a);
            (a, [y * w - z * v, z * u - x * w, x * v - y * u])
        });
        planes_hit(from, delta, center(&points), planes).map(|t| t as f32)
    }
}
