# Vagus Engine

<p align="center">
  <img src="vagus_logo.svg" alt="Vagus Engine logo" width="400">
</p>

<p align="center"><strong>A modular Rust game-engine workspace for building worlds, simulations, and interactive graphics.</strong></p>

Vagus Engine brings its public engine API together with native backends and low-level Rust utilities. The project is under active development, so APIs and backend support are evolving.

## What’s inside

| Area | Public API |
| --- | --- |
| Windows and input | Native events, named actions, and saved keyboard, mouse, and gamepad bindings |
| World and simulation | Stable scene handles, 2D/3D collision layers, trigger events, and ray and shape-overlap queries |
| Rendering | Renderer, textures, shaders, and ray-tracing interfaces |
| Audio | Audio output configuration, streaming writes, and draining |
| World generation | Heightmaps, material composition, seeded value noise, and fBm |

These describe the API areas available in the workspace; backend and hardware support can vary by platform and feature.

## Workspace crates

| Crate | Role |
| --- | --- |
| `vagus` | Main library and public engine API. |
| `nucleus` | Native platform, audio, and graphics backend implementation. |
| `vagus_essential` | Foundational allocator, collections, async, and window utilities. |
| `soa_derive` | Procedural derive macro supporting structure-of-arrays data. |

The `vagus` crate re-exports its API modules, including `audio`, `ecs`, `event`, `heightmap`, `material`, `math`, `physics`, `proc_gen`, `render`, `rtx`, `scene`, `shader`, `texture`, and `window`.

## Build and test

You’ll need a Rust toolchain and Cargo with support for Rust edition 2024. Linux X11 builds also require the XInput2 development library (`libXi`). Run from the repository root:

```sh
cargo build -p vagus
cargo test -p vagus
```

The integration tests are in `tests/` and exercise the public APIs as well as core utilities.

## Try the engine features

- Physics Playground: `cargo run -p demo`. Add `--features gamepad` for controller polling (requires libudev development files on Linux).
- Save the playground's default bindings with `cargo run -p demo -- --write-bindings bindings.json`. Edit the file and use `cargo run -p demo -- --bindings bindings.json` to load it.
- Run the [glTF character example](examples/gltf_character/README.md) with `cargo run --features project-runtime --example gltf_character`.
- In a Rust scene, prefer `spawn`/`despawn` and handle-based component access for persistent object references. `raycast` and `overlap_shape` return those same handles.

## Project status

Vagus Engine is actively being built. Expect interfaces to change, and check the relevant API and platform backend before relying on a feature in a production application.

## License
Apache 2.0