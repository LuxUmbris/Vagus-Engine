//! Typed file references used by project-generated asset registries.

use std::{marker::PhantomData, path::Path};

use crate::{scene::vesf::VesfDocument, texture::Texture};

/// The category of an indexed project asset.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AssetKind {
    Texture,
    Font,
    Shader,
    Material,
    Model,
    Map,
    Scene,
    Prefab,
    Audio,
    Script,
}

/// A typed, static file reference. Creating a handle does not open or decode the file.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct AssetHandle<K> {
    path: &'static str,
    kind: PhantomData<K>,
}

impl<K> Copy for AssetHandle<K> {}

impl<K> Clone for AssetHandle<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> AssetHandle<K> {
    pub const fn new(path: &'static str) -> Self {
        Self {
            path,
            kind: PhantomData,
        }
    }

    pub const fn path(&self) -> &'static str {
        self.path
    }
}

impl<K> AsRef<Path> for AssetHandle<K> {
    fn as_ref(&self) -> &Path {
        Path::new(self.path)
    }
}

macro_rules! kinds {
    ($($marker:ident => $handle:ident),+ $(,)?) => {
        /// Distinct types identifying what each asset handle refers to.
        pub mod kind {
            $(#[derive(Debug, PartialEq, Eq, Hash)] pub enum $marker {})+
        }
        $(#[doc = concat!("A typed ", stringify!($marker), " file reference.")]
          pub type $handle = AssetHandle<kind::$marker>;)+
    };
}

kinds! {
    Texture => TextureAsset,
    Font => FontAsset,
    Shader => ShaderAsset,
    Material => MaterialAsset,
    Model => ModelAsset,
    Map => MapAsset,
    Scene => SceneAsset,
    Prefab => PrefabAsset,
    Audio => AudioAsset,
    Script => ScriptAsset,
}

impl TextureAsset {
    /// Reads a PNG through the engine's texture decoder.
    pub fn load(&self) -> Result<Texture, String> {
        Texture::from_file(self)
    }
}

impl SceneAsset {
    /// Reads a Vagus Engine Binary Scene Format document.
    pub fn load(&self) -> Result<VesfDocument, String> {
        VesfDocument::load(self)
    }
}

impl MapAsset {
    /// Reads a VESF map. Other map formats require their own decoder.
    pub fn load_vesf(&self) -> Result<VesfDocument, String> {
        VesfDocument::load(self)
    }
}

#[cfg(feature = "project-runtime")]
impl PrefabAsset {
    /// Reads a versioned Vagus prefab subtree.
    pub fn load(&self) -> anyhow::Result<crate::scene::project::Prefab> {
        crate::scene::project::Prefab::load(self.as_ref())
    }
}
