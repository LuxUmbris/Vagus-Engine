#![cfg(feature = "project-runtime")]

use std::{
    fs,
    path::{Path, PathBuf},
};
use vagus::scene::project::geometry::{
    GeometryAssets,
    gltf::{self, AlphaMode, ClipSample, WrapMode},
    load_mesh,
};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/gltf_character")
}

fn near(actual: [f32; 3], expected: [f32; 3]) {
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 1e-5),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn static_gltf_reads_external_buffers_textures_uv_sets_and_materials() {
    let mut cache = GeometryAssets::new(fixtures());
    let asset = cache.gltf("panel.gltf").unwrap();
    let pose = asset.rest_pose().unwrap();
    let mut parts = pose.primitives();
    let panel = parts.next().unwrap();
    let primitive = panel.primitive();
    assert_eq!(primitive.triangles(), &[[0, 1, 3], [3, 1, 2]]);
    assert_eq!(primitive.tex_coords(0).unwrap(), &[[0., 0.]; 4]);
    assert_eq!(
        primitive.tex_coords(1).unwrap(),
        &[[0., 1.], [1., 1.], [1., 0.], [0., 0.]]
    );
    assert_eq!(
        panel.positions().unwrap(),
        [[2., 3., 0.], [4., 3., 0.], [4., 4., 0.], [2., 4., 0.]]
    );
    let material = asset.material(primitive);
    assert_eq!(material.base_color_factor, [0.8, 0.7, 0.5, 0.75]);
    assert_eq!(material.alpha_mode, AlphaMode::Mask { cutoff: 0.4 });
    assert!(material.double_sided);
    assert_eq!(
        (material.metallic_factor, material.roughness_factor),
        (0.2, 0.65)
    );
    let binding = material.base_color_texture.as_ref().unwrap();
    assert_eq!(binding.tex_coord, 1);
    let texture = asset.texture(binding);
    assert_eq!(texture.wrap_s, WrapMode::ClampToEdge);
    assert_eq!(texture.wrap_t, WrapMode::Repeat);
    assert_eq!((texture.image.width(), texture.image.height()), (2, 2));
    assert_eq!(
        texture.image.rgba8(),
        &[
            240, 60, 40, 255, 40, 180, 240, 255, 250, 200, 40, 255, 45, 225, 100, 255
        ]
    );
    assert!(
        asset
            .material(parts.next().unwrap().primitive())
            .base_color_texture
            .is_none()
    );
    assert!(parts.next().is_none());
    let mesh = load_mesh(&fixtures(), "panel.gltf").unwrap();
    let fitted: Vec<_> = mesh.triangles([4., 1., 3.]).collect();
    assert_eq!(fitted.len(), 3);
    assert_eq!(fitted[0], [[-2., -0.5, 0.], [0., -0.5, 0.], [-2., 0.5, 0.]]);
}

#[test]
fn glb_samples_skin_and_blends_joint_local_poses() {
    let asset = gltf::load(&fixtures(), "robot.glb").unwrap();
    let wave = asset.clip_index("Wave").unwrap();
    let bob = asset.clip_index("Bob").unwrap();
    let stretch = asset.clip_index("Stretch").unwrap();
    assert_eq!(asset.clips()[wave].duration, 2.0);
    let sample = |clip, time, looping| ClipSample {
        clip,
        time,
        looping,
    };
    let arm_tip =
        |pose: gltf::GltfPose<'_>| pose.primitives().next().unwrap().positions().unwrap()[18];
    near(arm_tip(asset.rest_pose().unwrap()), [1.15, 0.55, 0.]);
    let d = (0.5_f32).sqrt() * 0.75;
    near(
        arm_tip(asset.sample_pose(sample(wave, 0.5, false)).unwrap()),
        [0.4 + d, 0.55 + d, 0.],
    );
    near(
        arm_tip(asset.sample_pose(sample(wave, -1., true)).unwrap()),
        [0.4, 1.3, 0.],
    );
    near(
        arm_tip(asset.sample_pose(sample(wave, 4., false)).unwrap()),
        [1.15, 0.55, 0.],
    );
    near(
        arm_tip(asset.sample_pose(sample(bob, 0.5, false)).unwrap()),
        [1.15, 0.75, 0.],
    );
    near(
        arm_tip(asset.sample_pose(sample(stretch, 0.5, false)).unwrap()),
        [1.15, 0.55, 0.],
    );
    near(
        arm_tip(asset.sample_pose(sample(stretch, 1.5, false)).unwrap()),
        [1.15, 0.825, 0.],
    );
    let waved = asset.sample_pose(sample(wave, 1., false)).unwrap();
    near(
        waved.primitives().next().unwrap().positions().unwrap()[16],
        [0.4 + 0.18 * 128. / 255., 0.55 - 0.18 * 127. / 255., 0.],
    );
    let mixed = asset
        .blend_poses(sample(wave, 1., false), sample(bob, 1., false), 0.5)
        .unwrap();
    near(arm_tip(mixed), [0.4 + d, 0.75 + d, 0.]);
    let material = asset.rest_pose().unwrap();
    let material = asset.material(material.primitives().next().unwrap().primitive());
    let image = &asset
        .texture(material.base_color_texture.as_ref().unwrap())
        .image;
    assert_eq!(&image.rgba8()[..4], &[240, 60, 40, 255]);
    assert!(asset.sample_pose(sample(100, 0., false)).is_err());
    assert!(asset.sample_pose(sample(wave, f32::NAN, false)).is_err());
}

#[test]
fn rejects_malformed_binary_layout_and_non_project_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    let doc = fs::read_to_string(fixtures().join("panel.gltf")).unwrap();
    for (uri, diagnostic) in [
        ("%2e%2e/evil.bin", "project"),
        ("https://host/example.bin", "project"),
        ("panel.bin", "byteLength"),
    ] {
        fs::write(
            dir.path().join("custom.gltf"),
            doc.replace("panel.bin", uri),
        )
        .unwrap();
        fs::write(dir.path().join("panel.bin"), [1, 2]).unwrap();
        let error = format!("{:#}", gltf::load(dir.path(), "custom.gltf").unwrap_err());
        assert!(
            error.contains("custom.gltf") && error.contains(diagnostic),
            "{error}"
        );
    }
    let binary = fs::read(fixtures().join("robot.glb")).unwrap();
    fs::write(
        dir.path().join("truncated.glb"),
        &binary[..binary.len() - 1],
    )
    .unwrap();
    assert!(gltf::load(dir.path(), "truncated.glb").is_err());
}

#[test]
fn gltf_resources_can_be_inline_data_uris() {
    use base64::Engine;
    let dir = tempfile::tempdir().unwrap();
    let document = fs::read_to_string(fixtures().join("panel.gltf")).unwrap();
    let encode = |file| {
        base64::engine::general_purpose::STANDARD.encode(fs::read(fixtures().join(file)).unwrap())
    };
    let document = document
        .replace(
            "panel.bin",
            &format!(
                "data:application/octet-stream;base64,{}",
                encode("panel.bin")
            ),
        )
        .replace(
            "paint%20swatches.png",
            &format!("data:image/png;base64,{}", encode("paint swatches.png")),
        );
    fs::write(dir.path().join("inline.gltf"), document).unwrap();
    let asset = gltf::load(dir.path(), "inline.gltf").unwrap();
    let pose = asset.rest_pose().unwrap();
    let panel = pose.primitives().next().unwrap();
    assert_eq!(panel.primitive().triangles().len(), 2);
    let binding = panel
        .primitive()
        .material()
        .base_color_texture
        .as_ref()
        .unwrap();
    assert_eq!(&binding.texture.image.rgba8()[..4], &[240, 60, 40, 255]);
}

#[test]
fn project_entity_animation_properties_select_clips_and_blend() {
    use vagus::scene::project::Entity;
    let asset = gltf::load(&fixtures(), "robot.glb").unwrap();
    let mut entity = Entity::default();
    let tip = |entity: &Entity, elapsed| {
        asset
            .pose_for_entity(entity, elapsed)
            .unwrap()
            .primitives()
            .next()
            .unwrap()
            .positions()
            .unwrap()[18]
    };
    near(tip(&entity, 1.), [1.15, 0.55, 0.]);
    entity.properties.insert("animation".into(), "Wave".into());
    entity.properties.insert("animation_speed".into(), 2.into());
    near(tip(&entity, 0.5), [0.4, 1.3, 0.]);
    entity
        .properties
        .insert("animation_blend".into(), "Bob".into());
    entity
        .properties
        .insert("animation_blend_weight".into(), 0.5.into());
    entity.properties.insert("animation_time".into(), 1.into());
    let d = (0.5_f32).sqrt() * 0.75;
    near(tip(&entity, 5.), [0.4 + d, 0.75 + d, 0.]);
    entity.properties.insert("animation".into(), "typo".into());
    assert!(
        asset
            .pose_for_entity(&entity, 0.)
            .unwrap_err()
            .to_string()
            .contains("typo")
    );
}
