use anyhow::{Context, Result, bail, ensure};
use glam::{Quat, Vec3};
use crate::{
    math::{Vec2 as V2, Vec3 as V3},
    physics::{PhysicsBody, PhysicsObject2D, PhysicsObject3D, PhysicsWorld, PhysicsWorld2D, PhysicsWorld3D, hitbox::{Hitbox2D, Hitbox3D}},
    scene::vesf::VesfKind,
};

use super::{Entity, Mode, Scene, frame::{WorldTransform, world_transforms_indexed}, model::Hierarchy};

#[derive(Default)]
pub(crate) struct Simulation {
    world_2d: Option<PhysicsWorld2D>,
    world_3d: Option<PhysicsWorld3D>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Motion { Static, Dynamic, Free }

impl Simulation {
    pub fn step(&mut self, scene: &mut Scene, hierarchy: &Hierarchy, dt: f32) -> Result<()> {
        let poses = world_transforms_indexed(scene, hierarchy)?;
        let mut motion = Vec::with_capacity(scene.entities.len());
        let mut updates = vec![None; scene.entities.len()];
        for (index, entity) in scene.entities.iter().enumerate() {
            let kind = match entity.properties.get("body").and_then(|value| value.as_str()) {
                Some("static") => Motion::Static,
                Some("dynamic") => Motion::Dynamic,
                Some("none") => Motion::Free,
                _ if entity.gravity => Motion::Dynamic,
                _ => Motion::Free,
            };
            motion.push(kind);
            ensure!(entity.velocity.iter().chain(&entity.size).all(|n| n.is_finite()), "entity {} has a non-finite size or velocity", entity.id);
            if kind == Motion::Free {
                let velocity = velocity(entity, scene.mode, dt);
                updates[index] = Some((velocity * dt, velocity));
            }
        }
        // Skip constructing static geometry when there is no dynamic body to collide with it.
        if motion.contains(&Motion::Dynamic) {
            match scene.mode {
                Mode::D2 => {
                    let tiles = tile_colliders(scene)?;
                    let mut rows = Vec::with_capacity(scene.entities.len() + tiles.len());
                    let mut mapping = Vec::new();
                    for (index, (&kind, entity)) in motion.iter().zip(&scene.entities).enumerate() {
                        if kind == Motion::Free { continue; }
                        rows.push(body_2d(entity, poses[index], kind, dt)?);
                        if kind == Motion::Dynamic { mapping.push((rows.len() - 1, index)); }
                    }
                    rows.extend(tiles);
                    let world = populate(&mut self.world_2d, rows)?;
                    world.step(dt, 0.5).context("stepping 2D physics")?;
                    for (row, index) in mapping {
                        let body = world.get_cloned(row).context("2D body disappeared")?;
                        let [x, y, _] = poses[index].position;
                        let vz = scene.entities[index].velocity[2];
                        let p = body.position();
                        updates[index] = Some((Vec3::new(p.x - x, p.y - y, vz * dt), Vec3::new(body.velocity.x, body.velocity.y, vz)));
                    }
                }
                Mode::D3 => {
                    let mut rows = Vec::with_capacity(scene.entities.len());
                    let mut mapping = Vec::new();
                    for (index, (&kind, entity)) in motion.iter().zip(&scene.entities).enumerate() {
                        if kind == Motion::Free { continue; }
                        rows.push(body_3d(entity, poses[index], kind, dt)?);
                        if kind == Motion::Dynamic { mapping.push((rows.len() - 1, index)); }
                    }
                    let world = populate(&mut self.world_3d, rows)?;
                    world.step(dt, 0.5).context("stepping 3D physics")?;
                    for (row, index) in mapping {
                        let body = world.get_cloned(row).context("3D body disappeared")?;
                        let p = body.position();
                        let v = body.velocity;
                        updates[index] = Some((Vec3::new(p.x, p.y, p.z) - Vec3::from(poses[index].position), Vec3::new(v.x, v.y, v.z)));
                    }
                }
            }
        }
        let mut new_positions = Vec::with_capacity(updates.len());
        for (index, update) in updates.into_iter().enumerate() {
            let Some((mut delta, velocity)) = update else { new_positions.push(None); continue; };
            if let Some(parent) = hierarchy.parents[index] {
                delta = Quat::from_array(poses[parent].rotation).conjugate() * delta;
            }
            let position = Vec3::from(scene.entities[index].position) + delta;
            ensure!(position.is_finite() && velocity.is_finite(), "entity {} physics motion is not representable", scene.entities[index].id);
            new_positions.push(Some((position, velocity)));
        }
        for (entity, update) in scene.entities.iter_mut().zip(new_positions) {
            if let Some((position, velocity)) = update {
                entity.position = position.to_array();
                entity.velocity = velocity.to_array();
            }
        }
        Ok(())
    }
}

fn populate<T: PhysicsBody>(backing: &mut Option<PhysicsWorld<T>>, rows: Vec<T>) -> Result<&mut PhysicsWorld<T>> {
    if backing.is_none() { *backing = Some(PhysicsWorld::with_growable_capacity(rows.len().max(16))?); }
    let world = backing.as_mut().unwrap();
    while world.len() > rows.len() { world.remove(world.len() - 1); }
    for (index, body) in rows.into_iter().enumerate() {
        if index < world.len() {
            if world.try_replace(index, body).is_err() { bail!("replacing engine physics row {index}"); }
        } else {
            world.add(body)?;
        }
    }
    Ok(world)
}

fn velocity(entity: &Entity, mode: Mode, dt: f32) -> Vec3 {
    let mut value = Vec3::from(entity.velocity);
    if entity.gravity {
        value.y += match mode { Mode::D2 | Mode::D3 => -9.81 } * dt;
    }
    value
}

fn body_2d(entity: &Entity, pose: WorldTransform, motion: Motion, dt: f32) -> Result<PhysicsObject2D> {
    let [x, y, _] = pose.position;
    let [w, h, _] = entity.size.map(f32::abs);
    ensure!(w > 0. && h > 0., "entity {} collider must have positive X and Y extents", entity.id);
    let center = V2 { x, y };
    let mut hitbox = rectangle(center, w, h);
    hitbox.rotate_by(2. * pose.rotation[2].atan2(pose.rotation[3]));
    let dynamic = motion == Motion::Dynamic;
    let velocity = if dynamic { velocity(entity, Mode::D2, dt) } else { Vec3::ZERO };
    ensure!(velocity.is_finite(), "entity {} physics velocity is not representable", entity.id);
    Ok(PhysicsObject2D::new(hitbox, if dynamic { 1. } else { 0. }, 0., 0., V2 { x: velocity.x, y: velocity.y }))
}

fn rectangle(origin: V2, width: f32, height: f32) -> Hitbox2D {
    let (x, y) = (width * 0.5, height * 0.5);
    Hitbox2D::rectangular_at(V2 { x: -x, y: -y }, V2 { x, y: -y }, V2 { x, y }, V2 { x: -x, y }, origin)
}

fn body_3d(entity: &Entity, pose: WorldTransform, motion: Motion, dt: f32) -> Result<PhysicsObject3D> {
    let [x, y, z] = entity.size.map(|v| v.abs() * 0.5);
    ensure!(x > 0. && y > 0. && z > 0., "entity {} collider must have positive extents", entity.id);
    let rotation = Quat::from_array(pose.rotation);
    let [a,b,c,d,e,f,g,h] = [
        [-x,-y,-z], [x,-y,-z], [x,y,-z], [-x,y,-z],
        [-x,-y,z], [x,-y,z], [x,y,z], [-x,y,z],
    ].map(|coords| v3(rotation * Vec3::from(coords)));
    let hitbox = Hitbox3D::quad_at(a,b,c,d,e,f,g,h,v3(Vec3::from(pose.position)));
    let dynamic = motion == Motion::Dynamic;
    let velocity = if dynamic { velocity(entity, Mode::D3, dt) } else { Vec3::ZERO };
    ensure!(velocity.is_finite(), "entity {} physics velocity is not representable", entity.id);
    Ok(PhysicsObject3D::new(hitbox, if dynamic { 1. } else { 0. }, 0., 0., v3(velocity)))
}

fn v3(v: Vec3) -> V3 { V3 { x: v.x, y: v.y, z: v.z } }

fn tile_colliders(scene: &Scene) -> Result<Vec<PhysicsObject2D>> {
    if scene.kind != VesfKind::Tilemap2D { return Ok(Vec::new()); }
    let (width, height) = (scene.width as usize, scene.height as usize);
    ensure!(width > 0 && width.checked_mul(height) == Some(scene.hitboxes.len()), "invalid tile hitbox grid");
    let size = scene.tile_size as f32;
    let mut colliders = Vec::new();
    for (y, row) in scene.hitboxes.chunks_exact(width).enumerate() {
        let mut x = 0;
        while x < width {
            if row[x] == 0 { x += 1; continue; }
            let start = x;
            while x < width && row[x] != 0 { x += 1; }
            ensure!(colliders.len() < 4096, "tile hitboxes exceed the 4096 contiguous horizontal span limit");
            let w = (x - start) as f32 * size;
            let origin = V2 { x: start as f32 * size + w * 0.5, y: -(y as f32 + 0.5) * size };
            colliders.push(PhysicsObject2D::new(rectangle(origin, w, size), 0., 0., 0., V2 { x: 0., y: 0. }));
        }
    }
    Ok(colliders)
}
