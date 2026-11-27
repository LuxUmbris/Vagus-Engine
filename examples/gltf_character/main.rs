//! Headless example: load an actual embedded GLB and cross-fade two clips.

use std::path::Path;

use anyhow::{Context, Result};
use vagus::scene::project::geometry::{GeometryAssets, gltf::ClipSample};

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/gltf_character");
    let mut assets = GeometryAssets::new(root);
    let robot = assets.gltf("robot.glb")?;
    let sample = |name| -> Result<ClipSample> {
        Ok(ClipSample {
            clip: robot
                .clip_index(name)
                .with_context(|| format!("missing clip {name}"))?,
            time: 1.,
            looping: true,
        })
    };
    let wave = sample("Wave")?;
    let bob = sample("Bob")?;
    for weight in [0., 0.5, 1.] {
        let pose = robot.blend_poses(wave, bob, weight)?;
        let body = pose.primitives().next().context("missing robot mesh")?;
        let positions = body.positions()?;
        let texture = body
            .primitive()
            .material()
            .base_color_texture
            .as_ref()
            .context("missing robot paint texture")?;
        println!(
            "Wave → Bob {weight:.1}: arm tip {:?}, paint texture {}×{}, UV set {}",
            positions[18],
            texture.texture.image.width(),
            texture.texture.image.height(),
            texture.tex_coord
        );
    }
    Ok(())
}
