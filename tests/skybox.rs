use vagus::{
    skybox::{Skybox, SkyboxView},
    texture::Texture,
};

fn solid(color: [u8; 4]) -> Texture {
    Texture::from_rgba8(1, 1, &color).expect("valid 1x1 cubemap face")
}

fn skybox() -> Skybox {
    Skybox::new([
        solid([255, 0, 0, 255]),
        solid([0, 255, 0, 255]),
        solid([0, 0, 255, 255]),
        solid([255, 255, 0, 255]),
        solid([255, 0, 255, 255]),
        solid([0, 255, 255, 255]),
    ])
    .expect("valid square cubemap faces")
}

#[test]
fn cubemap_samples_the_face_for_each_axis_direction() {
    let skybox = skybox();

    assert_eq!(
        skybox.sample_direction([1.0, 0.0, 0.0]),
        Some([255, 0, 0, 255])
    );
    assert_eq!(
        skybox.sample_direction([-1.0, 0.0, 0.0]),
        Some([0, 255, 0, 255])
    );
    assert_eq!(
        skybox.sample_direction([0.0, 1.0, 0.0]),
        Some([0, 0, 255, 255])
    );
    assert_eq!(
        skybox.sample_direction([0.0, -1.0, 0.0]),
        Some([255, 255, 0, 255])
    );
    assert_eq!(
        skybox.sample_direction([0.0, 0.0, 1.0]),
        Some([255, 0, 255, 255])
    );
    assert_eq!(
        skybox.sample_direction([0.0, 0.0, -1.0]),
        Some([0, 255, 255, 255])
    );
    assert_eq!(skybox.sample_direction([0.0, 0.0, 0.0]), None);
    assert_eq!(skybox.sample_direction([f32::INFINITY, 0.0, 0.0]), None);
}

#[test]
fn renders_a_view_facing_positive_z_from_the_matching_cubemap_face() {
    let view =
        SkyboxView::new([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 90.0, 1, 1).expect("valid skybox view");
    let image = skybox().render(&view).expect("render 1x1 skybox view");

    assert_eq!(image.width(), 1);
    assert_eq!(image.height(), 1);
    assert_eq!(image.rgba8(), &[255, 0, 255, 255]);
}

#[test]
fn renders_a_rotated_view_and_rejects_invalid_views() {
    let view = SkyboxView::new([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], 90.0, 2, 2)
        .expect("valid rotated skybox view");
    let image = skybox().render(&view).expect("render rotated skybox view");
    assert_eq!(image.rgba8(), &[0, 255, 255, 255].repeat(4));

    assert!(SkyboxView::new([0.0; 3], [0.0, 1.0, 0.0], 90.0, 1, 1).is_err());
    assert!(SkyboxView::new([0.0, 0.0, 1.0], [0.0, 0.0, 1.0], 90.0, 1, 1).is_err());
    assert!(SkyboxView::new([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 180.0, 1, 1).is_err());
    assert!(SkyboxView::new([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 90.0, 0, 1).is_err());
}

#[test]
fn rejects_nonsquare_or_inconsistent_cubemap_faces() {
    let non_square =
        Texture::from_rgba8(2, 1, &[1, 2, 3, 4, 1, 2, 3, 4]).expect("valid nonsquare texture");
    assert!(
        Skybox::new([
            non_square,
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
        ])
        .is_err()
    );

    let larger_square = Texture::from_rgba8(2, 2, &[0; 16]).expect("valid 2x2 texture");
    assert!(
        Skybox::new([
            larger_square,
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
            solid([0, 0, 0, 0]),
        ])
        .is_err()
    );
}
