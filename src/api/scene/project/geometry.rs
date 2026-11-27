//! CPU-side 3D project assets, shared by standalone and editor rendering.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use glam::DVec3;
use serde::Deserialize;

use super::{Entity, model::resolve_project_file};

pub mod gltf;

/// On-demand asset cache for one project root. Both assets and load errors are
/// cached until `clear`, so a caller can explicitly retry after edits/imports.
pub struct GeometryAssets {
    root: PathBuf,
    meshes: HashMap<String, Result<MeshGeometry, String>>,
    gltf: HashMap<String, Result<gltf::GltfAsset, String>>,
    materials: HashMap<String, Result<Material, String>>,
}

impl GeometryAssets {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            meshes: HashMap::new(),
            gltf: HashMap::new(),
            materials: HashMap::new(),
        }
    }

    pub fn clear(&mut self) {
        self.meshes.clear();
        self.gltf.clear();
        self.materials.clear();
    }

    pub fn mesh(&mut self, path: &str) -> Result<&MeshGeometry> {
        if gltf::is_path(path) && !self.meshes.contains_key(path) {
            let result = self
                .gltf(path)
                .and_then(mesh_from_gltf)
                .map_err(|error| format!("{error:#}"));
            self.meshes.insert(path.to_owned(), result);
        }
        cached_asset(&self.root, &mut self.meshes, path, load_mesh)
    }

    /// Resolve a glTF/GLB scene without losing material, texture or clip data.
    pub fn gltf(&mut self, path: &str) -> Result<&gltf::GltfAsset> {
        cached_asset(&self.root, &mut self.gltf, path, gltf::load)
    }

    pub fn material(&mut self, path: &str) -> Result<Material> {
        cached_asset(&self.root, &mut self.materials, path, load_material).copied()
    }

    /// Resolve `entity.properties["material"]` and multiply it by the entity RGBA.
    pub fn material_for(&mut self, entity: &Entity) -> Result<Material> {
        let material = if let Some(value) = entity.properties.get("material") {
            let path = value
                .as_str()
                .context("entity material must be a project-relative path string")?;
            self.material(path)?
        } else {
            Material::default()
        };
        Ok(material.tinted(entity.color))
    }
}

fn cached_asset<'a, T>(
    root: &Path,
    cache: &'a mut HashMap<String, Result<T, String>>,
    path: &str,
    load: fn(&Path, &str) -> Result<T>,
) -> Result<&'a T> {
    if !cache.contains_key(path) {
        cache.insert(
            path.to_owned(),
            load(root, path).map_err(|error| format!("{error:#}")),
        );
    }
    cache[path].as_ref().map_err(|error| anyhow!(error.clone()))
}

/// Flat shading parameters supported by the project renderer.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Material {
    #[serde(alias = "base_color")]
    pub color: [u8; 4],
    pub ambient: f32,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: [255; 4],
            ambient: 0.36,
        }
    }
}

impl Material {
    /// Multiply straight RGBA channels, including alpha, by an entity tint.
    pub fn tinted(mut self, tint: [u8; 4]) -> Self {
        self.color = std::array::from_fn(|i| {
            ((u16::from(self.color[i]) * u16::from(tint[i]) + 127) / 255) as u8
        });
        self
    }
}

/// Load project-relative `.vmat` or `.toml` text. Optional keys are `color`
/// (or `base_color`, four RGBA bytes) and `ambient` (a factor in 0..=1).
pub fn load_material(root: &Path, path: &str) -> Result<Material> {
    let load = || -> Result<Material> {
        let ext = Path::new(path).extension().and_then(|ext| ext.to_str());
        let extension = ["vmat", "toml"]
            .into_iter()
            .find(|expected| ext.is_some_and(|ext| ext.eq_ignore_ascii_case(expected)))
            .context("material must have a .vmat or .toml extension")?;
        let file = resolve_project_file(root, path, Some(extension))?;
        let material: Material = toml::from_str(&fs::read_to_string(file)?)?;
        ensure!(
            (0.0..=1.0).contains(&material.ambient),
            "ambient must be finite and in 0..=1"
        );
        Ok(material)
    };
    load().with_context(|| format!("loading material {path}"))
}

#[derive(Clone, Debug)]
pub struct MeshGeometry {
    vertices: Vec<[f32; 3]>,
    faces: Vec<[usize; 3]>,
}

impl MeshGeometry {
    /// Iterate local triangles centered at the OBJ bounds, fitted to the entity's
    /// dimensions. Flat axes stay flat; apply the entity world pose separately.
    pub fn triangles(&self, size: [f32; 3]) -> impl Iterator<Item = [[f32; 3]; 3]> + '_ {
        self.faces.iter().map(move |face| {
            face.map(|index| {
                let p = self.vertices[index];
                std::array::from_fn(|axis| p[axis] * size[axis].abs())
            })
        })
    }
}

/// Load geometry from project-relative OBJ, glTF, or GLB. For glTF this is the
/// geometry-only rest pose; use [`gltf::load`] to retain materials and clips.
/// OBJ supports polygon faces and positive or relative indices into preceding records.
pub fn load_mesh(root: &Path, path: &str) -> Result<MeshGeometry> {
    if gltf::is_path(path) {
        return mesh_from_gltf(&gltf::load(root, path)?);
    }
    let file = resolve_project_file(root, path, Some("obj"))?;
    let source = fs::read_to_string(&file).with_context(|| format!("reading {path}"))?;
    parse_obj(&source).with_context(|| format!("loading mesh {path}"))
}

fn mesh_from_gltf(asset: &gltf::GltfAsset) -> Result<MeshGeometry> {
    let mut vertices = Vec::new();
    let mut faces = Vec::new();
    for part in asset.rest_pose()?.primitives() {
        let offset = vertices.len();
        vertices.extend(
            part.positions()?
                .into_iter()
                .map(|position| asset.fit_to_size(position, [1.; 3])),
        );
        faces.extend(
            part.primitive()
                .triangles()
                .iter()
                .map(|face| face.map(|index| offset + index)),
        );
    }
    Ok(MeshGeometry { vertices, faces })
}

fn parse_obj(source: &str) -> Result<MeshGeometry> {
    let mut positions = Vec::new();
    let mut faces = Vec::new();
    let mut uv_count = 0;
    let mut normal_count = 0;
    let mut polygon = Vec::new();
    for (line_no, line) in source.trim_start_matches('\u{feff}').lines().enumerate() {
        let mut words = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let result = match words.next() {
            Some("v") => obj_numbers(words, 3, 4).and_then(|[x, y, z, w]| {
                ensure!(w != 0., "vertex weight must not be zero");
                let point = DVec3::new(x, y, z) / w;
                ensure!(
                    point.is_finite() && point.as_vec3().is_finite(),
                    "vertex out of range"
                );
                positions.push(point);
                Ok(())
            }),
            Some("vt") => obj_numbers(words, 1, 3).map(|_| uv_count += 1),
            Some("vn") => obj_numbers(words, 3, 3).map(|_| normal_count += 1),
            Some("f") => {
                polygon.clear();
                words
                    .try_for_each(|word| {
                        polygon.push(obj_corner(word, positions.len(), uv_count, normal_count)?);
                        Ok(())
                    })
                    .and_then(|()| triangulate(&polygon, &positions, &mut faces))
            }
            Some("p" | "l" | "curv" | "curv2" | "surf") => {
                Err(anyhow::anyhow!("unsupported non-face geometry"))
            }
            _ => Ok(()),
        };
        result.with_context(|| format!("OBJ line {}", line_no + 1))?;
    }
    ensure!(!faces.is_empty(), "OBJ contains no faces");

    let mut min = DVec3::splat(f64::INFINITY);
    let mut max = DVec3::splat(f64::NEG_INFINITY);
    for index in faces.iter().flatten().copied() {
        min = min.min(positions[index]);
        max = max.max(positions[index]);
    }
    let center = (min + max) * 0.5;
    let extent = max - min;
    let vertices = positions
        .into_iter()
        .map(|p| {
            std::array::from_fn(|axis| {
                if extent[axis] > 0. {
                    ((p[axis] - center[axis]) / extent[axis]) as f32
                } else {
                    0.
                }
            })
        })
        .collect();
    Ok(MeshGeometry { vertices, faces })
}

fn obj_numbers<'a>(
    words: impl Iterator<Item = &'a str>,
    min: usize,
    max: usize,
) -> Result<[f64; 4]> {
    let mut values = [0., 0., 0., 1.];
    let mut count = 0;
    for word in words {
        ensure!(count < max, "too many coordinates");
        let value = word
            .parse::<f32>()
            .with_context(|| format!("invalid number {word:?}"))?;
        ensure!(value.is_finite(), "coordinate must be finite");
        values[count] = f64::from(value);
        count += 1;
    }
    ensure!(count >= min, "too few coordinates");
    Ok(values)
}

fn obj_corner(word: &str, positions: usize, uvs: usize, normals: usize) -> Result<usize> {
    let mut indices = word.split('/');
    let position = obj_index(indices.next().unwrap_or_default(), positions)?;
    if let Some(uv) = indices.next() {
        if !uv.is_empty() {
            obj_index(uv, uvs)?;
        }
        if let Some(normal) = indices.next() {
            obj_index(normal, normals)?;
            ensure!(indices.next().is_none(), "invalid face corner {word:?}");
        } else {
            ensure!(!uv.is_empty(), "invalid face corner {word:?}");
        }
    }
    Ok(position)
}

fn obj_index(word: &str, count: usize) -> Result<usize> {
    let value = word
        .parse::<isize>()
        .with_context(|| format!("invalid index {word:?}"))?;
    let index = match value {
        1.. => Some(value as usize - 1),
        ..=-1 => count.checked_sub(value.unsigned_abs()),
        _ => None,
    };
    index
        .filter(|&i| i < count)
        .with_context(|| format!("index {value} out of range"))
}

fn triangulate(polygon: &[usize], positions: &[DVec3], faces: &mut Vec<[usize; 3]>) -> Result<()> {
    ensure!(polygon.len() >= 3, "face has fewer than three corners");
    let origin = positions[polygon[0]];
    let points = polygon
        .iter()
        .map(|&i| positions[i] - origin)
        .collect::<Vec<_>>();
    let normal: DVec3 = points.windows(2).map(|edge| edge[0].cross(edge[1])).sum();
    ensure!(normal != DVec3::ZERO, "degenerate face");
    if let [a, b, c] = *polygon {
        faces.push([a, b, c]);
        return Ok(());
    }
    let drop_axis = normal.abs().max_position();
    let winding = normal[drop_axis].signum();
    let turn = |a: usize, b: usize, c: usize| {
        (points[b] - points[a]).cross(points[c] - points[a])[drop_axis] * winding
    };
    let mut corners = (0..polygon.len()).collect::<Vec<_>>();
    while corners.len() > 3 {
        let n = corners.len();
        // Clip a convex ear containing no other corner, retaining OBJ winding.
        let ear = (1..=n).map(|i| i % n).find_map(|i| {
            let [a, b, c] = [corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]];
            (turn(a, b, c) > 0.
                && !corners.iter().copied().any(|p| {
                    p != a
                        && p != b
                        && p != c
                        && turn(a, b, p) >= 0.
                        && turn(b, c, p) >= 0.
                        && turn(c, a, p) >= 0.
                }))
            .then_some((i, [polygon[a], polygon[b], polygon[c]]))
        });
        let Some((i, face)) = ear else {
            bail!("cannot triangulate face")
        };
        faces.push(face);
        corners.remove(i);
    }
    let [a, b, c] = [corners[0], corners[1], corners[2]];
    ensure!(turn(a, b, c) > 0., "degenerate face");
    faces.push([polygon[a], polygon[b], polygon[c]]);
    Ok(())
}
