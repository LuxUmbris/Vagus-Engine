use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use vagus::texture::{Texture, TextureAsset};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

fn png_fixture() -> PathBuf {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vagus-texture-{}-{id}.png", std::process::id()));
    let file = fs::File::create(&path).unwrap();
    let mut encoder = png::Encoder::new(file, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[12, 34, 56, 255])
        .unwrap();
    path
}

#[test]
fn png_file_becomes_an_owned_rgba_texture() {
    let path = png_fixture();

    let texture = Texture::from_file(&path).unwrap();

    assert_eq!((texture.width(), texture.height()), (1, 1));
    assert_eq!(texture.rgba8(), &[12, 34, 56, 255]);
    fs::remove_file(path).unwrap();
}

#[test]
fn texture_asset_lazily_loads_and_dereferences_to_texture() {
    let path = png_fixture();
    let path_string = path.to_string_lossy().into_owned();
    let asset = TextureAsset::new(Box::leak(path_string.into_boxed_str()));

    fn accepts_texture(_: &Texture) {}
    accepts_texture(&asset);

    let first = asset.get().unwrap();
    let second = asset.get().unwrap();
    assert!(std::ptr::eq(first, second));
    assert_eq!(first.rgba8(), &[12, 34, 56, 255]);
    fs::remove_file(path).unwrap();
}

#[test]
fn unsupported_or_malformed_image_files_return_contextual_errors() {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vagus-texture-{}-{id}.txt", std::process::id()));
    fs::write(&path, b"not a png").unwrap();

    let error = Texture::from_file(&path).unwrap_err();

    assert!(error.contains(&path.display().to_string()));
    fs::remove_file(path).unwrap();
}

#[test]
fn jpeg_file_and_typed_handle_decode_opaque_rgba() {
    let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("vagus-texture-{}-{id}.JpEg", std::process::id()));
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 100)
        .encode(&[210, 50, 20].repeat(4), 2, 2, image::ExtendedColorType::Rgb8)
        .unwrap();
    fs::write(&path, bytes).unwrap();

    let decoded = Texture::from_file(&path);
    let handle = TextureAsset::new(Box::leak(path.to_string_lossy().into_owned().into_boxed_str()));
    let typed = handle.get();
    fs::remove_file(path).unwrap();
    let decoded = decoded.unwrap();
    assert_eq!(typed.unwrap(), &decoded);
    assert_eq!((decoded.width(), decoded.height()), (2, 2));
    for pixel in decoded.rgba8().chunks_exact(4) {
        assert!(pixel[0].abs_diff(210) <= 3 && pixel[1].abs_diff(50) <= 3 && pixel[2].abs_diff(20) <= 3);
        assert_eq!(pixel[3], 255);
    }
}
