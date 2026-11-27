#![cfg(feature = "project-runtime")]

use vagus::{
    render::Renderer,
    scene::project::{EntityKind, GameRender, Mode, Scene},
};

fn sprite_texture(root: &std::path::Path, blue_alpha: u8) {
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, blue_alpha, 255, 255, 0, 255,
    ];
    let file = std::fs::File::create(root.join("sprite.png")).unwrap();
    let mut png = png::Encoder::new(file, 2, 2);
    png.set_color(png::ColorType::Rgba);
    png.write_header().unwrap().write_image_data(&rgba).unwrap();
}

#[test]
fn perspective_sprite_keeps_mirrored_uvs_and_blends_over_depth_tested_geometry() {
    let root = tempfile::tempdir().unwrap();
    sprite_texture(root.path(), 0);
    std::fs::write(root.path().join("flat.toml"), "ambient = 1.0").unwrap();
    let mut scene = Scene::new(Mode::D3);
    let id = scene.spawn("Mirrored perspective sprite");
    let sprite = scene.entity_mut(id).unwrap();
    sprite.kind = EntityKind::Sprite;
    sprite.size = [-8., 8., 1.];
    sprite.asset = Some("sprite.png".into());
    sprite
        .properties
        .insert("material".into(), "flat.toml".into());
    let id = scene.spawn("Background mesh");
    let mesh = scene.entity_mut(id).unwrap();
    mesh.kind = EntityKind::Mesh;
    mesh.position[2] = 2.;
    mesh.size = [10., 10., 1.];
    mesh.color = [255, 0, 255, 255];
    mesh.properties
        .insert("material".into(), "flat.toml".into());

    let mut renderer = Renderer::new_offscreen(100, 100).unwrap();
    let (_, pixels) = GameRender::new(root.path(), true)
        .readback(&mut renderer, &scene)
        .unwrap();
    let at = |x, y| pixels[y * 100 + x];
    assert_eq!(at(30usize, 30usize), [0, 255, 0, 255]);
    assert_eq!(at(70, 30), [255, 0, 0, 255]);
    assert_eq!(at(70, 70), [255, 0, 255, 255]);
    assert_eq!(at(30, 70), [255, 255, 0, 255]);
}

#[test]
fn game_renderer_samples_rotated_mirrored_sprite_and_preserves_painter_order() {
    let root = tempfile::tempdir().unwrap();
    sprite_texture(root.path(), 255);

    let mut scene = Scene::new(Mode::D2);
    let id = scene.spawn("Rotated and mirrored");
    let sprite = scene.entity_mut(id).unwrap();
    sprite.kind = EntityKind::Sprite;
    sprite.asset = Some("sprite.png".into());
    sprite.size = [-6., 4., 1.];
    sprite.rotation[2] = std::f32::consts::FRAC_PI_2;
    sprite.color = [255; 4];

    // Insert the plain background after the texture; the deeper Z must still draw first.
    let id = scene.spawn("Background");
    let background = scene.entity_mut(id).unwrap();
    background.kind = EntityKind::Sprite;
    background.position[2] = 1.;
    background.size = [5., 7., 1.];
    background.color = [255, 0, 255, 255];

    let mut renderer = Renderer::new_offscreen(100, 100).expect("offscreen Vulkan device");
    let mut game = GameRender::new(root.path(), true);
    let (count, pixels) = game.readback(&mut renderer, &scene).unwrap();
    assert_eq!(count, 2);
    let at = |x, y| pixels[y * 100 + x];
    assert_eq!(at(40usize, 35usize), [255, 0, 0, 255]);
    assert_eq!(at(40, 65), [0, 255, 0, 255]);
    assert_eq!(at(60, 35), [0, 0, 255, 255]);
    assert_eq!(at(60, 65), [255, 255, 0, 255]);
    assert_eq!(at(28, 50), [255, 0, 255, 255]);
    assert_ne!(at(4, 4), at(28, 50));

    renderer.resize_offscreen(200, 100).unwrap();
    scene.entity_mut(id).unwrap().visible = false;
    let (count, pixels) = game.readback(&mut renderer, &scene).unwrap();
    assert_eq!(count, 1);
    assert_eq!(pixels.len(), 20_000);
    assert_eq!(pixels[35 * 200 + 90], [255, 0, 0, 255]);
    assert_eq!(pixels[50 * 200 + 78], pixels[0]);
}

#[test]
fn shared_game_renderer_draws_gltf_textures_and_samples_skinned_glb() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/gltf_character");
    let mut renderer = Renderer::new_offscreen(128, 128).unwrap();
    let mut game = GameRender::new(root, true);
    let mut scene = Scene::new(Mode::D3);
    let id = scene.spawn("Imported mesh");
    let mesh = scene.entity_mut(id).unwrap();
    mesh.kind = EntityKind::Mesh;
    mesh.size = [8., 8., 4.];
    mesh.asset = Some("panel.gltf".into());
    let (count, pixels) = game.readback_at(&mut renderer, &scene, 0.).unwrap();
    assert_eq!(count, 3);
    assert!(pixels.iter().any(|p| p[0] > p[2].saturating_add(30)));
    assert!(pixels.iter().any(|p| p[2] > p[0].saturating_add(30)));

    let mesh = scene.entity_mut(id).unwrap();
    mesh.asset = Some("robot.glb".into());
    mesh.properties.insert("animation".into(), "Wave".into());
    mesh.properties.insert("animation_blend".into(), "Bob".into());
    mesh.properties.insert("animation_blend_weight".into(), 0.5.into());
    let (count, start) = game.readback_at(&mut renderer, &scene, 0.).unwrap();
    let (_, next) = game.readback_at(&mut renderer, &scene, 1.).unwrap();
    assert!(count > 0);
    assert_ne!(start, next, "the skinned pose must change pixels on the shared path");
}
