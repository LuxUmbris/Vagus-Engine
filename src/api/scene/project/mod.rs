//! Shared, UI-independent Vagus authoring and play runtime.

mod audio_player;
pub mod frame;
pub mod geometry;
mod live_shader;
mod model;
mod prefab;
mod physics;
mod runtime;
mod standalone;

pub use audio_player::SceneAudio;
pub use model::{Entity, EntityKind, Mode, ProjectConfig, Scene};
pub use prefab::{Prefab, PrefabInstance, PrefabOverride};
pub use runtime::{Runtime, ScriptError};
pub use standalone::{GameRender, run};
