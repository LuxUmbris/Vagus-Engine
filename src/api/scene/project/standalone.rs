use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use crate::{
    math::Vec2 as V2,
    render::{Color, Renderer, RgbaColor},
    rtx::{Scene as RenderScene, Triangle},
    scene::vesf::VesfKind,
    texture::{GpuTexture, Texture, TextureDevice, TextureFilter},
    window::{Window, WindowCfg},
};
use anyhow::{Context, Result, ensure};
use glam::{Vec2, Vec3};

use super::{
    Entity, EntityKind, Mode, ProjectConfig, Runtime, Scene,
    frame::{GameCamera, WorldTransform, world_transforms},
    geometry::{GeometryAssets, Material, gltf::{self, AlphaMode, GltfAsset, GltfTexture}},
    model::resolve_project_file,
};

const STEP: f32 = 1. / 60.;
const CLEAR: Color = Color(22, 26, 34);

/// Load a project and run its Rust system and shared runtime against a native window.
/// Call this on the main thread. Projects are trusted: Python is not sandboxed.
pub fn run(root: &Path, system: fn(&mut Scene, f32)) -> Result<()> {
    let root = root
        .canonicalize()
        .with_context(|| format!("opening project {}", root.display()))?;
    let config = ProjectConfig::load(&root)?;
    let path = resolve_project_file(&root, &config.scene, Some("vesf"))?;
    let mut runtime = Runtime::new(Scene::load(&path)?, root.clone());
    ensure!(
        runtime.scene.mode == config.mode,
        "project mode does not match its scene mode"
    );
    let mut window = engine(Window::create_window(&config.name, 960, 540))
        .context("creating native game window")?;
    engine(window.wait_until_configured(WindowCfg::default()))
        .context("configuring native game window")?;
    let mut renderer =
        engine(Renderer::new(&mut window)).context("creating native game renderer")?;
    let audio = super::SceneAudio::start(&root, &runtime.scene)?;
    let mut game = GameRender::new(&root, config.pixel_art);
    let mut last = Instant::now();
    let mut accumulator = 0.;
    // `Frame` is stateless: resize uses the current framebuffer dimensions.
    while renderer.window_mut().is_open() {
        let window = renderer.window_mut();
        engine(window.poll_events()).context("polling native game events")?;
        if !window.is_open() {
            break;
        }
        let (width, height) = window.framebuffer_size;
        if let Some(audio) = &audio {
            while let Some(error) = audio.try_recv() {
                eprintln!("{}: {}", error.path.display(), error.message);
            }
        }
        let now = Instant::now();
        accumulator += (now - last).as_secs_f32().min(0.1);
        last = now;
        while accumulator >= STEP {
            accumulator -= STEP;
            system(&mut runtime.scene, STEP);
            for error in runtime.step(STEP) {
                if let Some(line) = error.line {
                    eprintln!("{}:{line}: {}", error.path.display(), error.message);
                } else {
                    eprintln!("{}: {}", error.path.display(), error.message);
                }
            }
        }
        if width == 0 || height == 0 {
            thread::sleep(Duration::from_millis(16));
            continue;
        }
        game.present_at(&mut renderer, &runtime.scene, runtime.elapsed())?;
        // Some backends can present immediately despite requesting paced presentation.
        if let Some(remaining) = Duration::from_millis(4).checked_sub(now.elapsed()) {
            thread::sleep(remaining);
        }
    }
    Ok(())
}

/// Draws project game frames into a window or an offscreen Vulkan target. Keep one instance
/// per project and renderer: cached textures belong to that renderer's device.
pub struct GameRender {
    root: PathBuf,
    textures: Textures,
    geometry: GeometryAssets,
    asset_warnings: HashSet<String>,
    shader_sources: [Option<String>; 2],
    shaders: Option<super::live_shader::LiveShaders>,
}

impl GameRender {
    pub fn new(root: impl Into<PathBuf>, pixel_art: bool) -> Self {
        let root = root.into();
        Self {
            textures: Textures::new(pixel_art),
            geometry: GeometryAssets::new(&root),
            root,
            asset_warnings: HashSet::new(),
            shader_sources: [None, None],
            shaders: None,
        }
    }

    pub fn set_pixel_art(&mut self, pixel_art: bool) {
        let filter = if pixel_art {
            TextureFilter::Nearest
        } else {
            TextureFilter::Linear
        };
        if self.textures.filter != filter {
            self.textures = Textures::new(pixel_art);
        }
    }

    pub fn invalidate_assets(&mut self) {
        self.textures.entries.clear();
        self.textures.gltf.clear();
        self.geometry.clear();
        self.asset_warnings.clear();
    }

    /// True while a watcher can deliver asynchronous shader updates.
    pub fn watches_shaders(&self) -> bool {
        self.shaders.is_some()
    }

    fn queue(&mut self, renderer: &mut Renderer<'_>, scene: &Scene, elapsed: f32) -> Result<usize> {
        let poses = world_transforms(scene)?;
        let sources = super::live_shader::shader_sources(scene, &poses);
        if sources
            != self
                .shader_sources
                .each_ref()
                .map(|source| source.as_deref())
        {
            let shaders = super::live_shader::LiveShaders::start(&self.root, sources)?;
            if self.shaders.is_some() {
                engine(renderer.reset_graphics_shaders())?;
            }
            self.shader_sources = sources.map(|source| source.map(str::to_owned));
            self.shaders = shaders;
        }
        if let Some(shaders) = &self.shaders {
            shaders.apply(renderer);
        }
        let (width, height) = renderer.framebuffer_size();
        renderer.clear(CLEAR);
        match scene.mode {
            Mode::D2 => draw_2d(
                renderer,
                scene,
                &poses,
                [width, height],
                &self.root,
                &mut self.textures,
            ),
            Mode::D3 => draw_3d(
                renderer,
                scene,
                &poses,
                &self.root,
                &mut self.textures,
                &mut self.geometry,
                &mut self.asset_warnings,
                elapsed,
            ),
        }
    }

    /// Queues and presents the game frame. Returns the number of submitted scene primitives.
    pub fn present(&mut self, renderer: &mut Renderer<'_>, scene: &Scene) -> Result<usize> {
        self.present_at(renderer, scene, 0.)
    }

    /// Presents a frame at the supplied simulation time in seconds.
    pub fn present_at(&mut self, renderer: &mut Renderer<'_>, scene: &Scene, elapsed: f32) -> Result<usize> {
        let count = self.queue(renderer, scene, elapsed)?;
        engine(renderer.present_gpu(CLEAR)).context("presenting native game frame")?;
        Ok(count)
    }

    /// Runs the same game draw path and reads back tightly packed, top-down RGBA pixels.
    pub fn readback(
        &mut self,
        renderer: &mut Renderer<'_>,
        scene: &Scene,
    ) -> Result<(usize, Vec<[u8; 4]>)> {
        self.readback_at(renderer, scene, 0.)
    }

    /// Reads the same frame standalone would draw at this simulation time.
    pub fn readback_at(&mut self, renderer: &mut Renderer<'_>, scene: &Scene, elapsed: f32) -> Result<(usize, Vec<[u8; 4]>)> {
        let count = self.queue(renderer, scene, elapsed)?;
        let pixels =
            engine(renderer.present_gpu_readback(CLEAR)).context("reading Vulkan game frame")?;
        Ok((count, pixels))
    }
}

fn draw_2d(
    renderer: &mut Renderer<'_>,
    scene: &Scene,
    poses: &[WorldTransform],
    [width, height]: [u32; 2],
    root: &Path,
    textures: &mut Textures,
) -> Result<usize> {
    let Some(projection) =
        GameCamera::from_scene(scene, poses).projection([width as f32, height as f32])
    else {
        return Ok(0);
    };
    let mut count = 0;
    let tiled = scene.kind == VesfKind::Tilemap2D;
    let tile_size = scene.tile_size as f32;
    let project = |points: [[f32; 3]; 4]| -> Option<[Vec2; 4]> {
        let [a, b, c, d] =
            points.map(|point| projection.project(point).map(|(p, _)| Vec2::from_array(p)));
        Some([a?, b?, c?, d?])
    };
    if tiled && scene.width > 0 {
        let layers = std::iter::once(scene.tiles.as_slice()).chain(
            scene
                .layers
                .iter()
                .filter(|layer| layer.visible)
                .map(|layer| layer.tiles.as_slice()),
        );
        for layer in layers {
            for (index, &id) in layer.iter().enumerate() {
                if id == 0 {
                    continue;
                }
                let col = index % scene.width as usize;
                let row = index / scene.width as usize;
                let (x, y) = (col as f32 * tile_size, -(row as f32) * tile_size);
                let Some(quad) = project([
                    [x, y, 0.],
                    [x + tile_size, y, 0.],
                    [x + tile_size, y - tile_size, 0.],
                    [x, y - tile_size, 0.],
                ]) else {
                    continue;
                };
                let texture = scene
                    .tile_textures
                    .get(id as usize)
                    .and_then(Option::as_deref);
                let [r, g, b] = tile_color(id);
                count += draw_quad(
                    renderer,
                    textures,
                    root,
                    quad,
                    [r, g, b, 255],
                    texture,
                    [255; 4],
                    [width, height],
                )?;
            }
        }
    }
    let mut sprites = scene
        .entities
        .iter()
        .zip(poses)
        .filter(|(entity, pose)| {
            entity.kind == EntityKind::Sprite && pose.visible && entity.color[3] > 0
        })
        .collect::<Vec<_>>();
    sprites.sort_by(|(_, a), (_, b)| b.position[2].total_cmp(&a.position[2]));
    for (entity, pose) in sprites {
        // Keep signed dimensions: texture coordinates stay attached to the local corners.
        let [w, h, _] = entity.size.map(|v| v * 0.5);
        if w == 0. || h == 0. {
            continue;
        }
        let Some(quad) = project(
            [[-w, h, 0.], [w, h, 0.], [w, -h, 0.], [-w, -h, 0.]]
                .map(|local| pose.transform_point(local)),
        ) else {
            continue;
        };
        count += draw_quad(
            renderer,
            textures,
            root,
            quad,
            entity.color,
            entity.asset.as_deref(),
            entity.color,
            [width, height],
        )?;
    }
    Ok(count)
}

fn draw_quad(
    renderer: &mut Renderer<'_>,
    textures: &mut Textures,
    root: &Path,
    quad: [Vec2; 4],
    color: [u8; 4],
    texture: Option<&str>,
    tint: [u8; 4],
    [width, height]: [u32; 2],
) -> Result<usize> {
    let [p, q, r2, s] = quad;
    let min = p.min(q).min(r2).min(s);
    let max = p.max(q).max(r2).max(s);
    if !min.is_finite()
        || !max.is_finite()
        || max.x <= 0.
        || max.y <= 0.
        || min.x >= width as f32
        || min.y >= height as f32
    {
        return Ok(0);
    }
    let gpu = texture
        .and_then(|path| textures.get(root, path, || engine(renderer.texture_device())))
        .map(|(texture, _)| texture);
    let [r, g, b, a] = if gpu.is_some() { tint } else { color };
    engine(renderer.draw_quad_gpu(gpu, quad.map(v2), RgbaColor(r, g, b, a)))?;
    Ok(1)
}

fn draw_3d(
    renderer: &mut Renderer<'_>,
    scene: &Scene,
    poses: &[WorldTransform],
    root: &Path,
    textures: &mut Textures,
    assets: &mut GeometryAssets,
    asset_warnings: &mut HashSet<String>,
    elapsed: f32,
) -> Result<usize> {
    let Some(camera) = engine(GameCamera::from_scene(scene, poses).perspective_camera())? else {
        return Ok(0);
    };
    let (width, height) = renderer.framebuffer_size();
    let projection = engine(camera.projection(width, height))?;
    let mut count = 0;
    let light = scene
        .entities
        .iter()
        .zip(poses)
        .find(|(entity, pose)| pose.visible && entity.kind == EntityKind::Light)
        .map(|(_, pose)| Vec3::from(pose.position));
    for (entity, pose) in scene.entities.iter().zip(poses) {
        if !pose.visible
            || entity.color[3] == 0
            || !matches!(entity.kind, EntityKind::Mesh | EntityKind::Sprite)
        {
            continue;
        }
        let material = asset_or_warn(assets.material_for(entity), asset_warnings)
            .unwrap_or_else(|| Material::default().tinted(entity.color));
        let [r, g, b, a] = material.color;
        if a == 0 {
            continue;
        }
        let sprite = entity.kind == EntityKind::Sprite;
        let default_light = Vec3::new(-0.5, 0.8, -0.55).normalize();
        let direction = light
            .map(|position| position - Vec3::from(pose.position))
            .and_then(Vec3::try_normalize)
            .unwrap_or(default_light);
        if !sprite && let Some(path) = entity.asset.as_deref().filter(|path| gltf::is_path(path)) {
            if let Some(asset) = asset_or_warn(assets.gltf(path), asset_warnings) {
                let result = draw_gltf(renderer, &projection, textures, path, asset, entity, pose, material, direction, elapsed);
                count += asset_or_warn(result.with_context(|| format!("drawing {path}")), asset_warnings).unwrap_or(0);
            }
            continue;
        }
        let mesh = if !sprite {
            entity
                .asset
                .as_deref()
                .and_then(|path| asset_or_warn(assets.mesh(path), asset_warnings))
        } else {
            None
        };
        let triangles = if let Some(mesh) = mesh {
            mesh.triangles(entity.size)
                .map(|local| engine(Triangle::new(local.map(|p| pose.transform_point(p)))))
                .collect::<Result<Vec<_>>>()?
        } else {
            primitive_triangles(entity.size, sprite, pose)?
        };
        if triangles.is_empty() {
            continue;
        }
        let geometry = engine(RenderScene::new(triangles))?;
        let sampled = if sprite {
            entity.asset.as_deref()
        } else {
            None
        }
        .and_then(|path| textures.get(root, path, || engine(renderer.texture_device())))
        .map(|(texture, opaque)| (texture, *opaque));
        count += engine(renderer.draw_project_geometry(
            &geometry,
            &projection,
            sampled,
            RgbaColor(r, g, b, a),
            direction.to_array(),
            material.ambient,
        ))?;
    }
    renderer.sort_project_geometry();
    Ok(count)
}

fn draw_gltf(
    renderer: &mut Renderer<'_>,
    projection: &crate::rtx::CameraProjection,
    textures: &mut Textures,
    path: &str,
    asset: &GltfAsset,
    entity: &Entity,
    world: &WorldTransform,
    tint: Material,
    light: Vec3,
    elapsed: f32,
) -> Result<usize> {
    let pose = asset.pose_for_entity(entity, elapsed)?;
    let mut count = 0;
    for (index, part) in pose.primitives().enumerate() {
        let primitive = part.primitive();
        let material = primitive.material();
        let positions: Vec<_> = part.positions()?.into_iter()
            .map(|p| world.transform_point(asset.fit_to_size(p, entity.size)))
            .collect();
        let binding = material.base_color_texture.as_ref();
        let uvs = binding.and_then(|binding| primitive.tex_coords(binding.tex_coord));
        let mut triangles = Vec::with_capacity(primitive.triangles().len());
        for face in primitive.triangles() {
            let p = face.map(|i| positions[i]);
            let uv = uvs.map_or([[0.; 2]; 3], |uvs| face.map(|i| uvs[i]));
            triangles.push(engine(Triangle::new_with_uvs(p, uv))?);
        }
        if triangles.is_empty() { continue; }
        let geometry = engine(RenderScene::new(triangles))?;
        let [r,g,b,mut a] = std::array::from_fn(|i| {
            (f32::from(tint.color[i]) * material.base_color_factor[i]).round() as u8
        });
        match material.alpha_mode {
            AlphaMode::Opaque => a = tint.color[3],
            AlphaMode::Mask { cutoff } => {
                if binding.is_none() && material.base_color_factor[3] < cutoff { continue; }
                a = tint.color[3];
            }
            AlphaMode::Blend => {}
        }
        let sampled = binding.map(|binding| {
            textures.imported(path, index, &binding.texture, material.alpha_mode, material.base_color_factor[3], renderer)
        }).transpose()?.map(|(texture, opaque)| (texture, *opaque));
        count += engine(renderer.draw_project_geometry(&geometry, projection, sampled, RgbaColor(r,g,b,a), light.to_array(), tint.ambient))?;
    }
    Ok(count)
}

fn primitive_triangles(
    size: [f32; 3],
    sprite: bool,
    pose: &WorldTransform,
) -> Result<Vec<Triangle>> {
    if sprite {
        let [w, h, _] = size.map(|v| v * 0.5);
        if w == 0. || h == 0. {
            return Ok(Vec::new());
        }
        let vertices =
            [[-w, h, 0.], [w, h, 0.], [w, -h, 0.], [-w, -h, 0.]].map(|p| pose.transform_point(p));
        let uvs = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        return [[0, 1, 2], [0, 2, 3]]
            .into_iter()
            .map(|mut face| {
                // Keep the lit face normal when a single signed dimension reverses winding.
                if w.is_sign_negative() != h.is_sign_negative() {
                    face.swap(1, 2);
                }
                engine(Triangle::new_with_uvs(
                    face.map(|index| vertices[index]),
                    face.map(|index| uvs[index]),
                ))
            })
            .collect();
    }
    let [x, y, z] = size.map(|v| v.abs() * 0.5);
    let faces = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 4, 7, 3],
        [1, 2, 6, 5],
        [0, 1, 5, 4],
        [3, 7, 6, 2],
    ];
    let vertices = [
        [-x, -y, -z],
        [x, -y, -z],
        [x, y, -z],
        [-x, y, -z],
        [-x, -y, z],
        [x, -y, z],
        [x, y, z],
        [-x, y, z],
    ]
    .map(|local| pose.transform_point(local));
    let mut triangles = Vec::with_capacity(faces.len() * 2);
    for [a, b, c, d] in faces {
        triangles.push(engine(Triangle::new([
            vertices[a],
            vertices[b],
            vertices[c],
        ]))?);
        triangles.push(engine(Triangle::new([
            vertices[a],
            vertices[c],
            vertices[d],
        ]))?);
    }
    Ok(triangles)
}

fn asset_or_warn<T>(result: Result<T>, warnings: &mut HashSet<String>) -> Option<T> {
    match result {
        Ok(asset) => Some(asset),
        Err(error) => {
            let message = format!("{error:#}");
            if !warnings.contains(&message) {
                eprintln!("{message}");
                warnings.insert(message);
            }
            None
        }
    }
}

struct Textures {
    // Each cached texture uses the current project sampling mode.
    filter: TextureFilter,
    entries: HashMap<String, Option<(GpuTexture, bool)>>,
    gltf: HashMap<(String, usize), (GpuTexture, bool)>,
}

impl Textures {
    fn new(pixel_art: bool) -> Self {
        Self {
            filter: if pixel_art {
                TextureFilter::Nearest
            } else {
                TextureFilter::Linear
            },
            entries: HashMap::new(),
            gltf: HashMap::new(),
        }
    }

    fn imported(&mut self, path: &str, index: usize, texture: &GltfTexture, mode: AlphaMode, factor: f32, renderer: &Renderer<'_>) -> Result<&(GpuTexture, bool)> {
        let key = (path.to_owned(), index);
        if self.gltf.len() >= 128 && !self.gltf.contains_key(&key) { self.gltf.clear(); }
        match self.gltf.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(entry.into_mut()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let image = &texture.image;
                let converted = if mode != AlphaMode::Blend {
                    let mut rgba = image.rgba8().to_vec();
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel[3] = match mode {
                            AlphaMode::Mask { cutoff } if f32::from(pixel[3]) / 255. * factor < cutoff => 0,
                            _ => 255,
                        };
                    }
                    Some(engine(Texture::from_rgba8(image.width(), image.height(), &rgba))?)
                } else { None };
                let image = converted.as_ref().unwrap_or(image);
                let gpu = engine(engine(renderer.texture_device())?.upload_with_filter(image, texture.mag_filter))?;
                Ok(entry.insert((gpu, image.is_fully_opaque())))
            }
        }
    }

    fn get(
        &mut self,
        root: &Path,
        path: &str,
        device: impl FnOnce() -> Result<TextureDevice>,
    ) -> Option<&(GpuTexture, bool)> {
        if self.entries.len() >= 128 && !self.entries.contains_key(path) {
            self.entries.clear();
        }
        self.entries
            .entry(path.to_owned())
            .or_insert_with(|| {
                let load = || -> Result<(GpuTexture, bool)> {
                    let asset = resolve_project_file(root, path, None)?;
                    let texture = engine(Texture::from_file(asset))?;
                    let uploaded = engine(device()?.upload_with_filter(&texture, self.filter))?;
                    Ok((uploaded, texture.is_fully_opaque()))
                };
                match load() {
                    Ok(texture) => Some(texture),
                    Err(error) => {
                        eprintln!("{path}: {error:#}");
                        None
                    }
                }
            })
            .as_ref()
    }
}

fn tile_color(id: u16) -> [u8; 3] {
    let hash = u32::from(id).wrapping_mul(0x9e3779b9);
    [0, 8, 16].map(|shift| 60 + ((hash >> shift) & 0x7f) as u8)
}

fn v2(p: Vec2) -> V2 {
    V2 { x: p.x, y: p.y }
}

fn engine<T>(result: std::result::Result<T, String>) -> Result<T> {
    result.map_err(anyhow::Error::msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_sprite_cache_loads_jpeg_with_project_sampling() {
        let device = match TextureDevice::new_standalone() {
            Ok(device) => device,
            Err(error) => {
                eprintln!("SKIPPED_PROJECT_SPRITE_UPLOAD: {error}");
                return;
            }
        };
        let root = tempfile::tempdir().unwrap();
        let relative = "assets/textures/sprite.jpg";
        let path = root.path().join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::save_buffer(&path, &[255, 0, 0, 0, 0, 255], 2, 1, image::ColorType::Rgb8).unwrap();

        for (pixel_art, expected) in [
            (true, TextureFilter::Nearest),
            (false, TextureFilter::Linear),
        ] {
            let mut cache = Textures::new(pixel_art);
            let (texture, opaque) = cache
                .get(root.path(), relative, || Ok(device.clone()))
                .unwrap();
            assert!(*opaque);
            assert_eq!((texture.width(), texture.height()), (2, 1));
            assert_eq!(texture.filter(), expected);
            let (cached, _) = cache
                .get(root.path(), relative, || {
                    panic!("cache re-uploaded an existing texture")
                })
                .unwrap();
            assert_eq!(cached.filter(), expected);
        }
        eprintln!("PROJECT_SPRITE_UPLOAD_OK");
    }
}
