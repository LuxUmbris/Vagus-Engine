use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Entity, EntityKind, Mode, Scene,
    model::{Hierarchy, atomic_write, stage_write},
};

const VERSION: u32 = 1;

/// A reusable, single-root authored subtree, without scene tiles or a link to its original parent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prefab {
    version: u32,
    mode: Mode,
    root: u64,
    entities: Vec<Entity>,
}

/// Overrides for one prefab-local entity. Unspecified fields retain their template values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrefabOverride {
    pub name: Option<String>,
    pub position: Option<[f32; 3]>,
    pub rotation: Option<[f32; 3]>,
    pub size: Option<[f32; 3]>,
    pub color: Option<[u8; 4]>,
    pub visible: Option<bool>,
    pub kind: Option<EntityKind>,
    /// `Some(None)` clears the template's asset.
    pub asset: Option<Option<String>>,
    /// `Some(None)` clears the template's script.
    pub script: Option<Option<String>>,
    /// Per-key changes: `None` removes the key, `Some(Value::Null)` sets JSON null.
    pub properties: BTreeMap<String, Option<Value>>,
    pub velocity: Option<[f32; 3]>,
    pub gravity: Option<bool>,
}

/// IDs allocated in the destination scene for one instantiation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefabInstance {
    pub root: u64,
    /// Maps prefab-local IDs to destination entity IDs.
    pub ids: BTreeMap<u64, u64>,
}

impl Prefab {
    pub const EXTENSION: &'static str = "vprefab";

    /// Copies the root and all descendants in scene order, retaining their local transforms.
    pub fn from_subtree(scene: &Scene, root: u64) -> Result<Self> {
        let hierarchy = scene.hierarchy()?;
        let root_index = *hierarchy
            .indices
            .get(&root)
            .with_context(|| format!("unknown entity {root}"))?;
        let mut included = vec![false; scene.entities.len()];
        for i in hierarchy.order {
            included[i] =
                i == root_index || hierarchy.parents[i].is_some_and(|parent| included[parent]);
        }
        let entities = scene
            .entities
            .iter()
            .zip(included)
            .filter(|(_, include)| *include)
            .map(|(entity, _)| {
                let mut entity = entity.clone();
                if entity.id == root {
                    entity.parent = None;
                }
                entity
            })
            .collect();
        let prefab = Self {
            version: VERSION,
            mode: scene.mode,
            root,
            entities,
        };
        prefab.validate()?;
        Ok(prefab)
    }

    pub fn root_id(&self) -> u64 {
        self.root
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    /// Writes a versioned `.vprefab` file, replacing the destination atomically.
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        atomic_write(path, &serde_json::to_vec_pretty(self)?)
    }

    /// Writes a new prefab, failing without replacing an existing file.
    pub fn save_new(&self, path: &Path) -> Result<()> {
        self.validate()?;
        stage_write(path, &serde_json::to_vec_pretty(self)?)?
            .persist_noclobber(path)
            .with_context(|| format!("creating prefab {}", path.display()))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let read = || -> Result<Self> {
            let prefab: Self = serde_json::from_reader(fs::File::open(path)?)?;
            prefab.validate()?;
            Ok(prefab)
        };
        read().with_context(|| format!("loading prefab {}", path.display()))
    }

    /// Inserts an independent copy under `parent` (or at the scene root). Overrides are
    /// baked into normal scene entities; subsequent edits to the prefab or another instance
    /// do not propagate. Only hierarchy parent links are remapped, not IDs in custom JSON.
    /// An error leaves the destination and its ID allocator unchanged.
    pub fn instantiate(
        &self,
        scene: &mut Scene,
        parent: Option<u64>,
        overrides: &BTreeMap<u64, PrefabOverride>,
    ) -> Result<PrefabInstance> {
        let template = self.validate()?;
        ensure!(
            self.mode == scene.mode,
            "prefab dimension does not match scene"
        );
        let target = scene.hierarchy()?;
        if let Some(parent) = parent {
            ensure!(
                target.indices.contains_key(&parent),
                "unknown prefab destination parent {parent}"
            );
        }
        for id in overrides.keys() {
            ensure!(
                template.indices.contains_key(id),
                "unknown prefab override entity {id}"
            );
        }

        let mut next_id = scene.allocator_next();
        let mut ids = BTreeMap::new();
        for entity in &self.entities {
            // Keep prefab-local and destination IDs distinct even in a brand-new scene.
            while template.indices.contains_key(&next_id) {
                next_id += 1; // template IDs cannot be u64::MAX
            }
            ids.insert(entity.id, next_id);
            next_id = next_id
                .checked_add(1)
                .context("scene entity ID space exhausted")?;
        }

        let mut entities = Vec::with_capacity(self.entities.len());
        for template in &self.entities {
            let mut entity = template.clone();
            if let Some(fields) = overrides.get(&template.id) {
                fields.apply(&mut entity);
                validate_entity(&entity)?;
            }
            entity.id = ids[&template.id];
            entity.parent = template.parent.map(|id| ids[&id]).or(parent);
            entities.push(entity);
        }
        scene.entities.extend(entities);
        scene.next_id = next_id;
        Ok(PrefabInstance {
            root: ids[&self.root],
            ids,
        })
    }

    fn validate(&self) -> Result<Hierarchy> {
        ensure!(
            self.version == VERSION,
            "unsupported prefab version {}",
            self.version
        );
        let hierarchy = Hierarchy::new(&self.entities)?;
        ensure!(
            hierarchy.indices.contains_key(&self.root),
            "missing prefab root {}",
            self.root
        );
        for entity in &self.entities {
            ensure!(
                entity.parent.is_none() == (entity.id == self.root),
                "prefab must have exactly one root"
            );
            validate_entity(entity)?;
        }
        Ok(hierarchy)
    }
}

fn validate_entity(entity: &Entity) -> Result<()> {
    ensure!(
        !entity.name.is_empty()
            && entity.name.len() <= u16::MAX as usize
            && !entity.name.contains('\0'),
        "invalid prefab entity name for {}",
        entity.id
    );
    entity.validate_fields()
}

impl PrefabOverride {
    fn apply(&self, entity: &mut Entity) {
        macro_rules! apply_fields {
            ($($field:ident),+ $(,)?) => { $(
                if let Some(value) = &self.$field { entity.$field = value.clone(); }
            )+ };
        }
        apply_fields!(
            name, position, rotation, size, color, visible, kind, asset, script, velocity, gravity
        );
        for (key, value) in &self.properties {
            if let Some(value) = value {
                entity.properties.insert(key.clone(), value.clone());
            } else {
                entity.properties.remove(key);
            }
        }
    }
}
