//! World-space scene transforms shared by edit and play views.
use anyhow::{Result, ensure};
use glam::{EulerRot, Quat, Vec2, Vec3};

use crate::api::{rtx::Camera, scene::vesf::VesfKind};

use super::{Entity, EntityKind, Mode, Scene, model::Hierarchy};

const GAME_NEAR: f32 = 0.05;
const GAME_FAR: f32 = 1_000.0;

/// First effectively visible camera and its world pose, if the scene has one.
pub fn active_camera(scene: &Scene, poses: &[WorldTransform]) -> Option<WorldTransform> {
    active_camera_entity(scene, poses).map(|(_, pose)| pose)
}

fn active_camera_entity<'a>(scene: &'a Scene, poses: &[WorldTransform]) -> Option<(&'a Entity, WorldTransform)> {
    scene.entities.iter().zip(poses).find_map(|(entity, pose)|
        (entity.kind == EntityKind::Camera && pose.visible).then_some((entity, *pose)))
}

/// Authored lens settings. Absent or invalid properties leave legacy framing intact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraLens {
    Orthographic { height: Option<f32> },
    Perspective { vertical_fov: f32 },
}

impl CameraLens {
    pub const HEIGHT_KEY: &str = "ortho_height";
    pub const FOV_KEY: &str = "vertical_fov";
    pub const HEIGHT_RANGE: std::ops::RangeInclusive<f32> = 0.01..=1_000_000.0;
    pub const FOV_RANGE: std::ops::RangeInclusive<f32> = 1.0..=179.0;
    pub const DEFAULT_FOV: f32 = 57.0;
    pub const DEFAULT_HEIGHT: f32 = 10.0;

    /// Decode the lens stored in the camera's scene properties.
    pub fn from_entity(mode: Mode, camera: Option<&Entity>) -> Self {
        let value = |key, range: std::ops::RangeInclusive<f32>| {
            let value = camera?.properties.get(key)?.as_f64()?;
            (f64::from(*range.start())..=f64::from(*range.end())).contains(&value).then_some(value as f32)
        };
        match mode {
            Mode::D2 => Self::Orthographic { height: value(Self::HEIGHT_KEY, Self::HEIGHT_RANGE) },
            Mode::D3 => Self::Perspective { vertical_fov: value(Self::FOV_KEY, Self::FOV_RANGE).unwrap_or(Self::DEFAULT_FOV) },
        }
    }
}

/// Shared camera selection and lens for Play and the standalone runner.
#[derive(Clone, Copy, Debug)]
pub struct GameCamera {
    pose: WorldTransform,
    lens: CameraLens,
    tilemap_size: Option<Vec2>,
}

impl GameCamera {
    /// Poses must be in scene row order, as returned by [`world_transforms`].
    pub fn from_scene(scene: &Scene, poses: &[WorldTransform]) -> Self {
        let tilemap_size = (scene.mode == Mode::D2 && scene.kind == VesfKind::Tilemap2D
            && scene.width > 0 && scene.height > 0 && scene.tile_size > 0)
            .then(|| Vec2::new(scene.width as f32, scene.height as f32) * scene.tile_size as f32);
        let authored = active_camera_entity(scene, poses);
        let lens = CameraLens::from_entity(scene.mode, authored.map(|(entity, _)| entity));
        let pose = authored.map(|(_, pose)| pose).unwrap_or_else(|| WorldTransform {
            position: match scene.mode {
                Mode::D2 => tilemap_size.map_or([0.; 3], |size| [size.x * 0.5, -size.y * 0.5, 0.]),
                Mode::D3 => [0., 0., -10.],
            },
            rotation: Quat::IDENTITY.to_array(),
            visible: true,
        });
        Self { pose, lens, tilemap_size }
    }

    pub fn pose(&self) -> WorldTransform { self.pose }
    pub fn lens(&self) -> CameraLens { self.lens }

    /// Logical pixels per world unit (orthographic) or focal length in logical pixels (perspective).
    pub fn pixels_per_unit(&self, [width, height]: [f32; 2]) -> Option<f32> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. { return None; }
        let scale = match self.lens {
            CameraLens::Orthographic { height: Some(units) } => height / units,
            CameraLens::Orthographic { height: None } => self.tilemap_size.map_or(height / CameraLens::DEFAULT_HEIGHT, |size| {
                (width / size.x).min(height / size.y)
            }),
            CameraLens::Perspective { vertical_fov } => height * 0.5 / (vertical_fov.to_radians() * 0.5).tan(),
        };
        (scale.is_finite() && scale > 0.).then_some(scale)
    }

    /// Build once per frame to reuse transforms and focal length across vertices.
    pub fn projection(&self, viewport: [f32; 2]) -> Option<GameProjection> {
        Some(GameProjection {
            center: Vec2::from_array(viewport) * 0.5,
            scale: self.pixels_per_unit(viewport)?,
            eye: Vec3::from_array(self.pose.position),
            view: Quat::from_array(self.pose.rotation).conjugate(),
            perspective: matches!(self.lens, CameraLens::Perspective { .. }),
        })
    }

    /// Native 3D projection using the same lens as the editor preview.
    pub fn perspective_camera(&self) -> Result<Option<Camera>, String> {
        let CameraLens::Perspective { vertical_fov } = self.lens else { return Ok(None); };
        let origin = Vec3::from(self.pose.position);
        let rotation = Quat::from_array(self.pose.rotation);
        Camera::new(self.pose.position, (origin + rotation * Vec3::Z).to_array(),
            (rotation * Vec3::Y).to_array(), vertical_fov, GAME_NEAR, GAME_FAR).map(Some)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GameProjection {
    center: Vec2,
    scale: f32,
    eye: Vec3,
    view: Quat,
    perspective: bool,
}

impl GameProjection {
    /// Returns viewport-local pixels (origin top-left) and camera-space depth.
    /// Side edges are left to the renderer; points outside the perspective depth range are rejected.
    pub fn project(&self, point: [f32; 3]) -> Option<([f32; 2], f32)> {
        let p = self.view * (Vec3::from(point) - self.eye);
        let scale = if self.perspective {
            if !(GAME_NEAR..=GAME_FAR).contains(&p.z) { return None; }
            self.scale / p.z
        } else { self.scale };
        let screen = self.center + Vec2::new(p.x, -p.y) * scale;
        (screen.is_finite() && p.z.is_finite()).then_some((screen.to_array(), p.z))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldTransform {
    pub position: [f32; 3],
    /// Quaternion in XYZW order.
    pub rotation: [f32; 4],
    /// Includes inherited visibility.
    pub visible: bool,
}

impl WorldTransform {
    pub fn transform_point(&self, local: [f32; 3]) -> [f32; 3] {
        (Vec3::from(self.position) + Quat::from_array(self.rotation) * Vec3::from(local)).to_array()
    }
}

/// Returns poses in `Scene::entities` order, regardless of parent/child row order.
pub fn world_transforms(scene: &Scene) -> Result<Vec<WorldTransform>> {
    world_transforms_indexed(scene, &scene.hierarchy()?)
}

pub(crate) fn world_transforms_indexed(scene: &Scene, hierarchy: &Hierarchy) -> Result<Vec<WorldTransform>> {
    let mut result = vec![WorldTransform { position: [0.; 3], rotation: Quat::IDENTITY.to_array(), visible: true }; scene.entities.len()];
    for &index in &hierarchy.order {
        let entity = &scene.entities[index];
        ensure!(entity.position.iter().chain(&entity.rotation).all(|v| v.is_finite()), "entity {} has a non-finite pose", entity.id);
        let rotation = match scene.mode {
            Mode::D2 => Quat::from_rotation_z(entity.rotation[2]),
            Mode::D3 => Quat::from_euler(EulerRot::XYZEx, entity.rotation[0], entity.rotation[1], entity.rotation[2]),
        };
        let mut world = WorldTransform { position: entity.position, rotation: rotation.to_array(), visible: entity.visible };
        if let Some(parent) = hierarchy.parents[index] {
            let parent = result[parent];
            world.position = parent.transform_point(world.position);
            world.rotation = (Quat::from_array(parent.rotation) * rotation).normalize().to_array();
            world.visible &= parent.visible;
        }
        ensure!(world.position.iter().all(|v| v.is_finite()), "entity {} world position is not representable", entity.id);
        result[index] = world;
    }
    Ok(result)
}
