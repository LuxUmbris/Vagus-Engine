//! glTF 2.0 triangle scenes, base-color materials, and CPU pose evaluation.
//!
//! Positions returned by a pose are in glTF scene space. Skinned positions use
//! scene-space joints and inverse-bind matrices; a project entity's world pose
//! is applied separately by the caller.

mod animation;
mod import;

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result, ensure};
use glam::{Mat4, Vec3};

use super::Entity;
use crate::texture::{Texture, TextureFilter};

use self::animation::{LocalTransform, Track};
pub use self::import::{external_dependencies, load};

/// Whether this project-relative asset path refers to glTF JSON or GLB.
pub fn is_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gltf") || ext.eq_ignore_ascii_case("glb"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AlphaMode {
    Opaque,
    Mask { cutoff: f32 },
    Blend,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapMode {
    ClampToEdge,
    Repeat,
    MirroredRepeat,
}

#[derive(Clone, Debug)]
pub struct GltfTexture {
    pub image: Texture,
    pub wrap_s: WrapMode,
    pub wrap_t: WrapMode,
    /// Magnification filter (or linear when the glTF sampler omits it).
    pub mag_filter: TextureFilter,
    /// Base-level minification filter. The project renderer has no mipmaps.
    pub min_filter: TextureFilter,
}

#[derive(Clone, Debug)]
pub struct GltfTextureBinding {
    /// Vertex TEXCOORD set referenced by this texture.
    pub tex_coord: u32,
    pub texture: GltfTexture,
}

/// glTF metallic/roughness material metadata. Color factors are linear, while
/// RGB bytes in the base-color image are encoded as sRGB.
#[derive(Clone, Debug)]
pub struct GltfMaterial {
    pub name: Option<String>,
    pub base_color_factor: [f32; 4],
    pub base_color_texture: Option<GltfTextureBinding>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub emissive_factor: [f32; 3],
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
}

#[derive(Clone, Debug)]
pub struct GltfPrimitive {
    vertices: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
    uv_sets: BTreeMap<u32, Vec<[f32; 2]>>,
    material: GltfMaterial,
    influences: Vec<InfluenceSet>,
}

impl GltfPrimitive {
    pub fn triangles(&self) -> &[[usize; 3]] {
        &self.triangles
    }

    /// glTF UVs, with the origin at the upper left of the source image.
    pub fn tex_coords(&self, set: u32) -> Option<&[[f32; 2]]> {
        self.uv_sets.get(&set).map(Vec::as_slice)
    }

    pub fn material(&self) -> &GltfMaterial {
        &self.material
    }
}

#[derive(Clone, Debug)]
struct InfluenceSet {
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
}

#[derive(Clone, Debug)]
struct Node {
    parent: Option<usize>,
    rest: LocalTransform,
    skin: Option<usize>,
}

#[derive(Clone, Debug)]
struct Skin {
    joints: Vec<usize>,
    inverse_bind: Vec<Mat4>,
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub name: Option<String>,
    /// Time of the last key across all channels, in seconds.
    pub duration: f32,
    tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipSample {
    pub clip: usize,
    pub time: f32,
    /// Loop with Euclidean remainder; otherwise clamp before/after the clip.
    pub looping: bool,
}

#[derive(Debug)]
pub struct GltfAsset {
    primitives: Vec<GltfPrimitive>,
    instances: Vec<(usize, usize)>, // (node, primitive)
    nodes: Vec<Node>,
    node_order: Vec<usize>,
    skins: Vec<Skin>,
    clips: Vec<Clip>,
    rest_bounds: (Vec3, Vec3),
}

impl GltfAsset {
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// The first clip with this name (names in glTF need not be unique).
    pub fn clip_index(&self, name: &str) -> Option<usize> {
        self.clips
            .iter()
            .position(|clip| clip.name.as_deref() == Some(name))
    }

    pub fn material<'a>(&self, primitive: &'a GltfPrimitive) -> &'a GltfMaterial {
        primitive.material()
    }

    pub fn texture<'a>(&self, binding: &'a GltfTextureBinding) -> &'a GltfTexture {
        &binding.texture
    }

    pub fn rest_pose(&self) -> Result<GltfPose<'_>> {
        self.pose(&self.rest_transforms())
    }

    pub fn sample_pose(&self, sample: ClipSample) -> Result<GltfPose<'_>> {
        self.pose(&self.sample_locals(sample)?)
    }

    /// Sample an authored project entity. `animation` and optional
    /// `animation_blend` are clip names or zero-based indices. Time defaults to
    /// `elapsed * animation_speed` (speed defaults to 1); `animation_time`
    /// overrides it in seconds. `animation_loop` defaults to true;
    /// `animation_blend_weight` defaults to 0.5 when blending.
    pub fn pose_for_entity(&self, entity: &Entity, elapsed: f32) -> Result<GltfPose<'_>> {
        let props = &entity.properties;
        let Some(primary) = props.get("animation") else {
            return self.rest_pose();
        };
        let resolve = |value: &serde_json::Value| {
            let index = if let Some(name) = value.as_str() {
                self.clip_index(name)
            } else {
                value
                    .as_u64()
                    .and_then(|i| usize::try_from(i).ok())
                    .filter(|&i| i < self.clips.len())
            };
            index.with_context(|| format!("unknown glTF animation clip {value}"))
        };
        let number = |key, fallback| -> Result<f32> {
            props.get(key).map_or(Ok(fallback), |value| {
                value
                    .as_f64()
                    .map(|n| n as f32)
                    .filter(|n| n.is_finite())
                    .with_context(|| format!("{key} must be a finite number"))
            })
        };
        let looping = props.get("animation_loop").map_or(Ok(true), |value| {
            value.as_bool().context("animation_loop must be boolean")
        })?;
        let time = number("animation_time", elapsed * number("animation_speed", 1.)?)?;
        let sample = |value| -> Result<ClipSample> {
            Ok(ClipSample {
                clip: resolve(value)?,
                time,
                looping,
            })
        };
        let from = sample(primary)?;
        if let Some(secondary) = props.get("animation_blend") {
            self.blend_poses(
                from,
                sample(secondary)?,
                number("animation_blend_weight", 0.5)?,
            )
        } else {
            self.sample_pose(from)
        }
    }

    /// Cross-fade two independently timed clips in local TRS space. Each
    /// missing channel uses its node's rest value. Weight is in `0..=1`.
    pub fn blend_poses(
        &self,
        from: ClipSample,
        to: ClipSample,
        weight: f32,
    ) -> Result<GltfPose<'_>> {
        ensure!(
            (0.0..=1.0).contains(&weight),
            "blend weight must be finite and in 0..=1"
        );
        let mut local = self.sample_locals(from)?;
        for (lhs, rhs) in local.iter_mut().zip(self.sample_locals(to)?) {
            *lhs = lhs.blend(rhs, weight);
        }
        self.pose(&local)
    }

    fn rest_transforms(&self) -> Vec<LocalTransform> {
        self.nodes.iter().map(|node| node.rest).collect()
    }

    fn sample_locals(&self, sample: ClipSample) -> Result<Vec<LocalTransform>> {
        let clip = self
            .clips
            .get(sample.clip)
            .with_context(|| format!("glTF clip {} out of range", sample.clip))?;
        ensure!(sample.time.is_finite(), "glTF clip time must be finite");
        let time = if sample.looping && clip.duration > 0.0 {
            sample.time.rem_euclid(clip.duration)
        } else {
            sample.time.clamp(0.0, clip.duration)
        };
        let mut local = self.rest_transforms();
        for track in &clip.tracks {
            track.apply(time, &mut local[track.node])?;
        }
        Ok(local)
    }

    fn pose(&self, local: &[LocalTransform]) -> Result<GltfPose<'_>> {
        let mut globals = vec![Mat4::IDENTITY; self.nodes.len()];
        for &i in &self.node_order {
            let local_matrix = local[i].matrix();
            globals[i] = self.nodes[i]
                .parent
                .map_or(local_matrix, |parent| globals[parent] * local_matrix);
            ensure!(
                globals[i].is_finite(),
                "glTF node {i} has a non-finite world transform"
            );
        }
        let palettes = self
            .skins
            .iter()
            .map(|skin| {
                skin.joints
                    .iter()
                    .zip(&skin.inverse_bind)
                    .map(|(&joint, &inverse_bind)| {
                        let matrix = globals[joint] * inverse_bind;
                        ensure!(
                            matrix.is_finite(),
                            "glTF joint {joint} has a non-finite skin matrix"
                        );
                        Ok(matrix)
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(GltfPose {
            asset: self,
            globals,
            palettes,
        })
    }

    /// Fit in the project's entity-size convention using **rest-pose** bounds.
    /// Using stable bounds preserves movement and scale throughout a clip.
    /// Leave originally flat axes in asset units so animation can leave that plane.
    pub fn fit_to_size(&self, position: [f32; 3], size: [f32; 3]) -> [f32; 3] {
        let (min, max) = self.rest_bounds;
        let extent = max.as_dvec3() - min.as_dvec3();
        let center = (min.as_dvec3() + max.as_dvec3()) * 0.5;
        let point = Vec3::from_array(position).as_dvec3() - center;
        std::array::from_fn(|axis| {
            if extent[axis] > 0.0 {
                (point[axis] / extent[axis] * f64::from(size[axis].abs())) as f32
            } else {
                point[axis] as f32
            }
        })
    }
}

#[derive(Debug)]
pub struct GltfPose<'a> {
    asset: &'a GltfAsset,
    globals: Vec<Mat4>,
    palettes: Vec<Vec<Mat4>>,
}

impl GltfPose<'_> {
    /// Mesh instances in the selected scene, retaining primitive/material boundaries.
    pub fn primitives(&self) -> impl Iterator<Item = PosedPrimitive<'_>> + '_ {
        self.asset
            .instances
            .iter()
            .map(|&(node, primitive)| PosedPrimitive {
                primitive: &self.asset.primitives[primitive],
                global: self.globals[node],
                palette: self.asset.nodes[node]
                    .skin
                    .map(|skin| self.palettes[skin].as_slice()),
            })
    }
}

#[derive(Debug)]
pub struct PosedPrimitive<'a> {
    primitive: &'a GltfPrimitive,
    global: Mat4,
    palette: Option<&'a [Mat4]>,
}

impl<'a> PosedPrimitive<'a> {
    pub fn primitive(&self) -> &'a GltfPrimitive {
        self.primitive
    }

    /// Returns scene-space positions indexed by the primitive's triangles and UVs.
    pub fn positions(&self) -> Result<Vec<[f32; 3]>> {
        self.primitive
            .vertices
            .iter()
            .enumerate()
            .map(|(i, &vertex)| {
                let position = if let Some(palette) = self.palette {
                    let mut sum = Vec3::ZERO;
                    for set in &self.primitive.influences {
                        for (joint, weight) in set.joints[i].into_iter().zip(set.weights[i]) {
                            if weight > 0.0 {
                                sum +=
                                    weight * palette[usize::from(joint)].transform_point3(vertex);
                            }
                        }
                    }
                    sum
                } else {
                    self.global.transform_point3(vertex)
                };
                ensure!(
                    position.is_finite(),
                    "glTF vertex {i} has a non-finite posed position"
                );
                Ok(position.to_array())
            })
            .collect()
    }
}
