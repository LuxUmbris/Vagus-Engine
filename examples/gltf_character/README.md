# glTF character example

```sh
cargo run --features project-runtime --example gltf_character
```

The headless example loads `robot.glb`, samples the `Wave` and `Bob` clips at the
same time, and prints the posed arm tip at three cross-fade weights (0, 0.5, 1).
The GLB includes two joints, an embedded PNG, and separate painted and visor
materials. `panel.gltf` is a static scene with an external `.bin` and PNG, two
UV sets, and two primitives. The fixtures are original to Vagus. Regenerate
both with `python3 examples/gltf_character/generate.py` from the repository root.

## Project integration

Use a project-relative `.gltf` or `.glb` as the `asset` on a 3D mesh entity.
Editor Play and the standalone game render the selected UV set and base-color
texture through the same Vulkan path. Both sample animation at the runtime's
simulation time. `GeometryAssets::gltf` also exposes the full asset to custom
renderers; `GeometryAssets::mesh` returns its geometry-only rest pose.
`fit_to_size` uses rest bounds so fitting does not cancel animation motion.

Entity properties accepted by `pose_for_entity`:

| Property | Meaning |
| --- | --- |
| `animation` | Clip name or zero-based index; omit for the rest pose |
| `animation_loop` | Boolean (default `true`) |
| `animation_speed` | Multiplier on elapsed seconds (default `1`) |
| `animation_time` | Optional sample time in seconds, overriding elapsed time and speed |
| `animation_blend` | Optional second clip name or index |
| `animation_blend_weight` | Weight of the second clip, from `0` to `1` (default `0.5`) |

For two independently timed clips, call `GltfAsset::blend_poses` with separate
`ClipSample` values instead. The asset loader supports glTF 2.0 triangle lists,
strips and fans, PNG/JPEG base-color images, and CPU skeletal deformation using
inverse-bind matrices. It retains base-color, alpha, sidedness, sampler, and
metallic/roughness/emissive factors. The shared renderer uses flat lighting and
the base-color image; it does not implement a full PBR pipeline, other texture
maps, mipmaps, morph targets, compressed meshes, or required extensions.
External URIs must resolve within the project root. The editor packages referenced
buffers and images alongside registered models, preserving their relative paths.
Missing, ignored, hidden, or symlinked sidecars cannot be added by Export.
