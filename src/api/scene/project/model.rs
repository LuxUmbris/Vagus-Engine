use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use crate::scene::vesf::{VesfDocument, VesfEntity, VesfKind, VesfTileLayer};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    #[serde(alias = "2d", alias = "2D", alias = "d2")]
    D2,
    #[serde(alias = "3d", alias = "3D", alias = "d3")]
    D3,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub name: String,
    pub mode: Mode,
    pub scene: String,
    #[serde(default)]
    pub pixel_art: bool,
}

impl ProjectConfig {
    pub const FILE_NAME: &'static str = "vagus.toml";

    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(Self::FILE_NAME);
        let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let config: Self = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        self.validate()?;
        let path = root.join(Self::FILE_NAME);
        let text = toml::to_string_pretty(self)?;
        atomic_write(&path, text.as_bytes())
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty() && !self.name.contains('\0'), "invalid project name");
        validate_relative(&self.scene, Some("vesf")).context("invalid project scene path")
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum EntityKind {
    Sprite,
    Mesh,
    Camera,
    Light,
    Audio,
    #[default]
    Empty,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub id: u64,
    pub parent: Option<u64>,
    pub name: String,
    /// Local position. Sprite and mesh geometry is centered around the pivot.
    pub position: [f32; 3],
    /// Local Euler angles in radians (X, then Y, then Z). 2D uses Z only.
    pub rotation: [f32; 3],
    /// Geometry dimensions, not hierarchy scale.
    pub size: [f32; 3],
    pub color: [u8; 4],
    pub visible: bool,
    pub kind: EntityKind,
    pub asset: Option<String>,
    pub script: Option<String>,
    pub properties: BTreeMap<String, Value>,
    /// World-space linear velocity, in scene units per second.
    pub velocity: [f32; 3],
    pub gravity: bool,
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            id: 0,
            parent: None,
            name: "Entity".into(),
            position: [0.; 3],
            rotation: [0.; 3],
            size: [1.; 3],
            color: [255; 4],
            visible: true,
            kind: EntityKind::Empty,
            asset: None,
            script: None,
            properties: BTreeMap::new(),
            velocity: [0.; 3],
            gravity: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub mode: Mode,
    pub entities: Vec<Entity>,
    pub kind: VesfKind,
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    pub tiles: Vec<u16>,
    pub layers: Vec<VesfTileLayer>,
    pub hitboxes: Vec<u8>,
    pub tile_textures: Vec<Option<String>>,
    pub(super) next_id: u64,
}

impl Scene {
    pub fn new(mode: Mode) -> Self {
        let kind = match mode {
            Mode::D2 => VesfKind::Scene2D,
            Mode::D3 => VesfKind::Scene3D,
        };
        Self::from_vesf(VesfDocument::new(kind, 960, 540, 16).expect("valid default scene"))
    }

    pub fn starter(mode: Mode) -> Self {
        let mut scene = Self::new(mode);
        scene.spawn("Player");
        let player = &mut scene.entities[0];
        player.size = match mode {
            Mode::D2 => [1., 1., 1.],
            Mode::D3 => [1., 1., 1.],
        };
        player.color = [83, 161, 250, 255];
        scene
    }

    pub fn entity(&self, id: u64) -> Option<&Entity> {
        self.entities.iter().find(|e| e.id == id)
    }

    pub fn entity_mut(&mut self, id: u64) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|e| e.id == id)
    }

    pub fn spawn(&mut self, name: &str) -> u64 {
        let id = self.allocator_next();
        self.next_id = id.checked_add(1).expect("scene entity ID space exhausted");
        self.entities.push(Entity {
            id,
            name: if name.is_empty() { "Entity" } else { name }.to_owned(),
            kind: default_kind(self.mode),
            size: [1.; 3],
            ..Entity::default()
        });
        id
    }

    /// Changes the parent without changing the entity's local transform.
    pub fn reparent(&mut self, id: u64, parent: Option<u64>) -> Result<()> {
        let hierarchy = self.hierarchy()?;
        let index = *hierarchy.indices.get(&id).with_context(|| format!("unknown entity {id}"))?;
        let mut ancestor = parent;
        while let Some(current) = ancestor {
            ensure!(current != id, "reparenting entity {id} would create a cycle");
            let i = *hierarchy.indices.get(&current).with_context(|| format!("unknown parent {current}"))?;
            ancestor = self.entities[i].parent;
        }
        self.entities[index].parent = parent;
        Ok(())
    }

    /// Removes the entity and all its descendants; unknown IDs are a no-op.
    pub fn remove(&mut self, id: u64) {
        if self.entity(id).is_none() { return; }
        self.next_id = self.allocator_next();
        let mut children = HashMap::<u64, Vec<u64>>::new();
        for entity in &self.entities {
            if let Some(parent) = entity.parent {
                children.entry(parent).or_default().push(entity.id);
            }
        }
        let mut stack = vec![id];
        let mut removed = HashSet::new();
        while let Some(current) = stack.pop() {
            if removed.insert(current) && let Some(owned) = children.remove(&current) {
                stack.extend(owned);
            }
        }
        self.entities.retain(|e| !removed.contains(&e.id));
    }

    pub fn validate(&self) -> Result<()> {
        self.hierarchy()?;
        self.validate_entities()?;
        self.to_vesf().encode().map_err(anyhow::Error::msg)?;
        Ok(())
    }

    pub fn metadata_path(path: &Path) -> PathBuf {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(".meta.json");
        PathBuf::from(sidecar)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let base = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let sidecar = Self::metadata_path(path);
        let metadata = match fs::read(&sidecar) {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error).with_context(|| format!("reading {}", sidecar.display())),
        };
        Self::decode_pair(&base, metadata.as_deref()).with_context(|| format!("loading scene {}", path.display()))
    }

    /// Writes ordinary engine VESF plus an optional-to-the-engine editor sidecar.
    pub fn save(&self, path: &Path) -> Result<()> {
        let (base, metadata) = self.encode_pair()?;
        let sidecar = Self::metadata_path(path);
        // Stage both before replacing anything. Each rename is atomic; if interrupted
        // between renames the digest prevents applying the wrong editor data.
        let staged_base = stage_write(path, &base)?;
        let staged_meta = stage_write(&sidecar, &metadata)?;
        persist(staged_meta, &sidecar)?;
        persist(staged_base, path)
    }

    /// Encodes VESF and its editor metadata together for Play and transport.
    pub fn snapshot(&self) -> Result<Vec<u8>> {
        let (base, metadata) = self.encode_pair()?;
        let mut out = Vec::new();
        out.try_reserve_exact(12 + base.len() + metadata.len())?;
        out.extend_from_slice(b"VGS1");
        out.extend_from_slice(&u64::try_from(base.len())?.to_le_bytes());
        out.extend_from_slice(&base);
        out.extend_from_slice(&metadata);
        Ok(out)
    }

    pub fn from_snapshot(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() >= 12 && bytes.starts_with(b"VGS1"), "invalid game scene snapshot header");
        let base_len = usize::try_from(u64::from_le_bytes(bytes[4..12].try_into()?))?;
        let (base, metadata) = bytes[12..].split_at_checked(base_len).context("truncated game scene snapshot")?;
        Self::decode_pair(base, Some(metadata))
    }

    pub fn to_vesf(&self) -> VesfDocument {
        VesfDocument {
            kind: match (self.mode, self.kind) {
                (Mode::D2, VesfKind::Tilemap2D) => VesfKind::Tilemap2D,
                (Mode::D2, VesfKind::Map2D | VesfKind::Map3D) => VesfKind::Map2D,
                (Mode::D3, VesfKind::Map2D | VesfKind::Map3D) => VesfKind::Map3D,
                (Mode::D2, _) => VesfKind::Scene2D,
                (Mode::D3, _) => VesfKind::Scene3D,
            },
            width: self.width,
            height: self.height,
            tile_size: self.tile_size,
            tiles: self.tiles.clone(),
            layers: self.layers.clone(),
            hitboxes: self.hitboxes.clone(),
            tile_textures: self.tile_textures.clone(),
            entities: self.entities.iter().map(|entity| VesfEntity {
                name: entity.name.clone(), position: entity.position, size: entity.size, color: entity.color,
            }).collect(),
        }
    }

    pub fn from_vesf(doc: VesfDocument) -> Self {
        let mode = match doc.kind {
            VesfKind::Scene3D | VesfKind::Map3D => Mode::D3,
            _ => Mode::D2,
        };
        let entities: Vec<_> = doc.entities.into_iter().enumerate().map(|(i, row)| Entity {
            id: i as u64 + 1,
            name: row.name, position: row.position, size: row.size, color: row.color,
            kind: default_kind(mode),
            ..Entity::default()
        }).collect();
        Self {
            mode, kind: doc.kind, width: doc.width, height: doc.height, tile_size: doc.tile_size,
            tiles: doc.tiles, layers: doc.layers, hitboxes: doc.hitboxes, tile_textures: doc.tile_textures,
            next_id: entities.len() as u64 + 1, entities,
        }
    }

    pub(crate) fn hierarchy(&self) -> Result<Hierarchy> {
        Hierarchy::new(&self.entities)
    }

    pub(super) fn allocator_next(&self) -> u64 {
        self.next_id.max(self.entities.iter().map(|e| e.id).max().unwrap_or(0).saturating_add(1))
    }

    fn validate_entities(&self) -> Result<()> {
        self.entities.iter().try_for_each(Entity::validate_fields)
    }
}

impl Hierarchy {
    pub(super) fn new(entities: &[Entity]) -> Result<Self> {
        let count = entities.len();
        let mut indices = HashMap::with_capacity(count);
        for (i, e) in entities.iter().enumerate() {
            ensure!(e.id != 0 && e.id != u64::MAX, "invalid entity ID {}", e.id);
            ensure!(indices.insert(e.id, i).is_none(), "duplicate entity ID {}", e.id);
        }
        let mut parents = Vec::with_capacity(count);
        let mut children = vec![Vec::new(); count];
        let mut order = Vec::with_capacity(count);
        for (i, e) in entities.iter().enumerate() {
            let parent = e.parent.map(|id| indices.get(&id).copied().ok_or_else(|| anyhow!("entity {} has missing parent {id}", e.id))).transpose()?;
            if let Some(parent) = parent {
                children[parent].push(i);
            } else {
                order.push(i);
            }
            parents.push(parent);
        }
        let mut cursor = 0;
        while cursor < order.len() {
            order.extend(&children[order[cursor]]);
            cursor += 1;
        }
        ensure!(order.len() == count, "scene hierarchy contains a cycle");
        Ok(Hierarchy { indices, parents, order })
    }
}

impl Entity {
    pub(super) fn validate_fields(&self) -> Result<()> {
        ensure!(self.position.iter().chain(&self.rotation).chain(&self.size).chain(&self.velocity).all(|n| n.is_finite()), "entity {} has a non-finite transform or velocity", self.id);
        if let Some(asset) = &self.asset {
            validate_relative(asset, None).with_context(|| format!("entity {} asset path", self.id))?;
        }
        if let Some(script) = &self.script {
            validate_relative(script, Some("py")).with_context(|| format!("entity {} script path", self.id))?;
        }
        Ok(())
    }
}

impl Scene {
    fn encode_pair(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        self.hierarchy()?;
        self.validate_entities()?;
        let base = self.to_vesf().encode().map_err(anyhow::Error::msg)?;
        let metadata = Metadata {
            version: 1, vesf_sha256: digest(&base), next_id: self.allocator_next(),
            entities: self.entities.iter().map(EditorEntity::from).collect(),
        };
        Ok((base, serde_json::to_vec_pretty(&metadata)?))
    }

    fn decode_pair(base: &[u8], metadata: Option<&[u8]>) -> Result<Self> {
        let mut scene = Self::from_vesf(VesfDocument::decode(base).map_err(anyhow::Error::msg)?);
        if let Some(bytes) = metadata {
            let metadata: Metadata = serde_json::from_slice(bytes).context("invalid scene metadata JSON")?;
            ensure!(metadata.version == 1, "unsupported scene metadata version {}", metadata.version);
            ensure!(metadata.vesf_sha256 == digest(base) && metadata.entities.len() == scene.entities.len(), "VESF and editor metadata mismatch");
            for (row, fields) in scene.entities.iter_mut().zip(metadata.entities) {
                fields.apply_to(row);
            }
            scene.next_id = metadata.next_id;
            ensure!(scene.next_id != 0 && scene.next_id >= scene.allocator_next(), "invalid next entity ID in metadata");
        }
        scene.hierarchy()?;
        scene.validate_entities()?;
        Ok(scene)
    }
}

pub(crate) struct Hierarchy {
    pub indices: HashMap<u64, usize>,
    pub parents: Vec<Option<usize>>,
    pub order: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
struct Metadata {
    version: u32,
    vesf_sha256: String,
    next_id: u64,
    entities: Vec<EditorEntity>,
}

#[derive(Serialize, Deserialize)]
struct EditorEntity {
    id: u64,
    parent: Option<u64>,
    rotation: [f32; 3],
    visible: bool,
    kind: EntityKind,
    asset: Option<String>,
    script: Option<String>,
    properties: BTreeMap<String, Value>,
    velocity: [f32; 3],
    gravity: bool,
}

impl From<&Entity> for EditorEntity {
    fn from(entity: &Entity) -> Self {
        Self {
            id: entity.id, parent: entity.parent, rotation: entity.rotation, visible: entity.visible,
            kind: entity.kind, asset: entity.asset.clone(), script: entity.script.clone(),
            properties: entity.properties.clone(), velocity: entity.velocity, gravity: entity.gravity,
        }
    }
}

impl EditorEntity {
    fn apply_to(self, entity: &mut Entity) {
        entity.id = self.id;
        entity.parent = self.parent;
        entity.rotation = self.rotation;
        entity.visible = self.visible;
        entity.kind = self.kind;
        entity.asset = self.asset;
        entity.script = self.script;
        entity.properties = self.properties;
        entity.velocity = self.velocity;
        entity.gravity = self.gravity;
    }
}

fn default_kind(mode: Mode) -> EntityKind {
    match mode { Mode::D2 => EntityKind::Sprite, Mode::D3 => EntityKind::Mesh }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub(crate) fn validate_relative(path: &str, extension: Option<&str>) -> Result<()> {
    ensure!(!path.is_empty() && !path.contains(['\0', '\\', ':']) && path.split('/').all(|segment| !matches!(segment, "" | "." | "..")), "expected a project-relative path: {path:?}");
    if let Some(ext) = extension && !Path::new(path).extension().and_then(|value| value.to_str()).is_some_and(|value| value.eq_ignore_ascii_case(ext)) {
        bail!("expected a project-relative .{ext} path: {path:?}");
    }
    Ok(())
}

pub(crate) fn resolve_project_file(root: &Path, path: &str, extension: Option<&str>) -> Result<PathBuf> {
    validate_relative(path, extension)?;
    let root = root.canonicalize().with_context(|| format!("resolving project root {}", root.display()))?;
    let candidate = root.join(path).canonicalize().with_context(|| format!("resolving {path}"))?;
    ensure!(candidate.starts_with(&root) && candidate.is_file(), "invalid project file {path:?}");
    Ok(candidate)
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    persist(stage_write(path, bytes)?, path)
}

pub(super) fn stage_write(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let operation = || -> Result<tempfile::NamedTempFile> {
        let dir = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut staged = tempfile::NamedTempFile::new_in(dir)?;
        staged.write_all(bytes)?;
        staged.as_file().sync_all()?;
        Ok(staged)
    };
    operation().with_context(|| format!("staging {}", path.display()))
}

fn persist(staged: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    staged.persist(path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}
